//! The pinned and kept orbits on the real engine: each one's run, marched once, and its line on the figure's plane.
//!
//! A run is of the start its sample was kept with, whatever plane, links and hold the view shows ([`orbit_key`]), so a
//! move of the plane places its states again and marches nothing. A native build marches on a worker of its own, one
//! orbit at a time; the browser build has no worker threads and marches one orbit a frame on the page's thread.
//!
//! Placing a long run takes tens of milliseconds, so a native build places each line on a thread of its own and shows
//! the last one placed meanwhile. Don't place them on the UI thread: a tilt places every line again each frame.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use engine::contract::sample::Start;
use engine::contract::sim_config::SimConfig;
use engine::hover::path::Line;
#[cfg(not(target_arch = "wasm32"))]
use engine::hover::HoverService;
use engine::hover::{orbit_key, HoverKey, Trace};

/// Where a line is drawn: the sim whose plane it is on, and the gap and view of [`HoverKey`].
pub type Site = (SimConfig, f64, [f64; 4]);

struct Orbit {
    key: HoverKey,
    /// None where the march was refused, so it is not asked for again.
    trace: Option<Arc<Trace>>,
    placed: Option<Placed>,
    #[cfg(not(target_arch = "wasm32"))]
    placing: Option<Receiver<Placed>>,
}

/// A line and where it was placed; none where the chart shows no trace, so it is not asked for again.
struct Placed {
    site: Site,
    line: Option<Line>,
}

impl Placed {
    fn new(trace: &Trace, site: &Site) -> Self {
        let (on, gap, view) = site;
        Self {
            site: site.clone(),
            line: trace.line_on(on, *gap, *view).ok(),
        }
    }
}

impl Orbit {
    /// Whether its line is still to be placed at `site`, asking for it where it isn't asked for.
    #[cfg(not(target_arch = "wasm32"))]
    fn place(&mut self, site: &Site) -> bool {
        let Some(trace) = &self.trace else {
            return false;
        };
        match self.placing.as_ref().map(Receiver::try_recv) {
            Some(Ok(placed)) => {
                self.placed = Some(placed);
                self.placing = None;
            }
            Some(Err(TryRecvError::Empty)) => return true,
            // The placing panicked.
            Some(Err(TryRecvError::Disconnected)) => {
                self.trace = None;
                self.placing = None;
                return false;
            }
            None => {}
        }
        if self.placed.as_ref().is_some_and(|p| p.site == *site) {
            return false;
        }
        let (done, placing) = channel();
        let (trace, site) = (Arc::clone(trace), site.clone());
        std::thread::spawn(move || {
            // Nobody is listening where the orbit went meanwhile.
            let _ = done.send(Placed::new(&trace, &site));
        });
        self.placing = Some(placing);
        true
    }

    #[cfg(target_arch = "wasm32")]
    fn place(&mut self, site: &Site) -> bool {
        if let Some(trace) = &self.trace {
            if self.placed.as_ref().is_none_or(|p| p.site != *site) {
                self.placed = Some(Placed::new(trace, site));
            }
        }
        false
    }
}

/// The runs of the orbits last asked for.
#[derive(Default)]
pub struct OrbitTraces {
    #[cfg(not(target_arch = "wasm32"))]
    service: Option<HoverService>,
    held: Vec<Orbit>,
    marching: bool,
    placing: bool,
}

impl OrbitTraces {
    /// The orbits marched by `service`.
    #[cfg(test)]
    pub fn on(service: HoverService) -> Self {
        Self {
            service: Some(service),
            ..Self::default()
        }
    }

    /// Whether an orbit asked for has no run yet, or its line is still to be placed.
    pub fn pending(&self) -> bool {
        self.marching || self.placing
    }

    /// Whether an orbit asked for has no run yet.
    #[cfg(test)]
    pub fn marching(&self) -> bool {
        self.marching
    }

    /// One frame: the orbits `wanted` under `sim`. The runs of others go, and the first with no run is marched.
    pub fn follow(&mut self, wanted: &[Start], sim: &SimConfig) {
        let keys: Vec<HoverKey> = wanted
            .iter()
            .filter_map(|start| orbit_key(sim, start).ok())
            .collect();
        self.held.retain(|o| keys.contains(&o.key));
        self.take(&keys);
        let missing = keys.iter().find(|k| self.held(k).is_none());
        self.marching = missing.is_some();
        match missing {
            Some(key) => self.ask(key),
            None => self.rest(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn take(&mut self, keys: &[HoverKey]) {
        let Some(done) = self.service.as_ref().and_then(HoverService::take) else {
            return;
        };
        if keys.contains(&done.key) {
            self.hold(done.key, done.result.ok());
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn take(&mut self, _keys: &[HoverKey]) {}

    #[cfg(not(target_arch = "wasm32"))]
    fn ask(&mut self, key: &HoverKey) {
        let service = self.service.get_or_insert_with(HoverService::new);
        // Asked for before, and the worker is idle with nothing to deliver: the march panicked. Don't leave it asked
        // for, or no orbit after it is ever marched.
        if !service.request(key) && !service.busy() {
            self.hold(key.clone(), None);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn ask(&mut self, key: &HoverKey) {
        let trace = engine::hover::trace(key, &|| false).ok();
        self.hold(key.clone(), trace);
    }

    /// Stops a march no longer wanted.
    fn rest(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(service) = &self.service {
            service.clear();
        }
    }

    fn held(&self, key: &HoverKey) -> Option<usize> {
        self.held.iter().position(|o| o.key == *key)
    }

    /// Takes in the run of `key`.
    pub fn hold(&mut self, key: HoverKey, trace: Option<Trace>) {
        if self.held(&key).is_none() {
            self.held.push(Orbit {
                key,
                trace: trace.map(Arc::new),
                placed: None,
                #[cfg(not(target_arch = "wasm32"))]
                placing: None,
            });
        }
    }

    /// Has every run's line placed at `site`.
    pub fn place(&mut self, site: &Site) {
        self.placing = false;
        for orbit in &mut self.held {
            self.placing |= orbit.place(site);
        }
    }

    /// The run from `start` under `sim`, and its line as last placed with where that was; none before the first is placed, or
    /// where the chart shows no trace.
    pub fn line(&self, start: &Start, sim: &SimConfig) -> Option<(&Trace, &Site, &Line)> {
        let orbit = &self.held[self.held(&orbit_key(sim, start).ok()?)?];
        let placed = orbit.placed.as_ref()?;
        Some((orbit.trace.as_ref()?, &placed.site, placed.line.as_ref()?))
    }
}
