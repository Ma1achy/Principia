//! `deep_zoom_03`: a zoom of twenty octaves onto an edge of the start plane's collision region, then a hold, through the
//! quadtree the app draws from: its planner, its cache and its march (`docs/gui/principia_render_gui_spec.md`
//! § "Profiler" defines it).
//!
//! **Deterministic.** The camera is a function of the frame's index alone, and the march is the one on the calling
//! thread, whose poll is a count of samples. Don't use the threaded march, or a poll bounded by time: which quads land
//! in which frame would follow the machine's load, and two runs would differ in their events.
//!
//! **Headless.** The stages end at the bytes a device would be sent: there is no adapter and no present stage. Its
//! camera moves, so its report has the headline a still batch render's has not.

use std::hint::black_box;
use std::time::Instant;

use engine::contract::profile::{
    Event, FrameRecord, LiveKind, LiveMemory, PoolLive, Scope, StageMs, StageSections, Stages,
};
use engine::contract::sim_config::{Horizon, Plane, SimConfig};
use engine::exact;
use engine::field_service::Body;
use engine::memory::{budget, device::Available};
use engine::quadtree::cache::{QuadCache, QuadKey, Source};
use engine::quadtree::grid::{assemble, cell_bodies, Grid};
use engine::quadtree::march::Stepped;
use engine::quadtree::planner::{plan, Camera, JobId, Now, QuadSource, Settings, Wanted};
use engine::quadtree::{level_for, resolve, Quad, QuadBand};
use engine::telemetry::record::camera_delta;

use super::run::{ms_since, AdapterRequest, Out};

/// The horizon.
const T: f64 = 1.0;
/// What the camera zooms onto: on the edge between the starts that collide by [`T`] and those that do not, so every
/// depth shows both.
const TARGET: [f64; 2] = [0.385_985_102_066_27, 0.03];
/// The zoom's frames and its octaves; the camera holds still after them.
const ZOOM_FRAMES: u64 = 500;
const OCTAVES: f64 = 20.0;
/// The figure's side in points, and the size a quad is kept at in it: one or two quads across the view.
const FIGURE_PX: f64 = 64.0;
const BAND: (f64, f64) = (32.0, 64.0);
/// A quad's texels a side. Small, so that 600 frames are seconds in a debug build.
const N: usize = 4;
/// Samples marched a frame: about what a level's quads need in the 25 frames the camera is at it.
const SAMPLES_A_FRAME: usize = 4;
/// The most quads a view is covered by; the band asks for nine at most.
const MAX_QUADS: usize = 16;

/// The sim key: the start plane's, `z₀ = 0` over the first two latent axes, to [`T`].
pub(super) fn sim() -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| if i == k { 1.0 } else { 0.0 });
    SimConfig {
        plane: Plane {
            z0: [0.0; 8],
            q1: axis(0),
            q2: axis(1),
        },
        horizon: Horizon::at(T),
        ..super::run::skeleton().0
    }
}

/// The view at `frame`: a square about `target`, one plane unit wide at frame 0 and half as wide every
/// `ZOOM_FRAMES / OCTAVES` frames until the zoom ends.
fn view(target: [f64; 2], frame: u64) -> [f64; 4] {
    let depth = OCTAVES * frame.min(ZOOM_FRAMES) as f64 / ZOOM_FRAMES as f64;
    let half = 0.5 * exact::exp2(-depth);
    let [u, v] = target;
    [u - half, v - half, u + half, v + half]
}

/// A stage being measured: its scopes, one after another, and its events.
struct Sections {
    frame_start: Instant,
    start: Instant,
    sections: StageSections,
}

impl Sections {
    fn begin(frame_start: Instant) -> Self {
        Self {
            frame_start,
            start: Instant::now(),
            sections: StageSections {
                scopes: Vec::new(),
                gpu_passes: Vec::new(),
                allocations: Vec::new(),
                events: Vec::new(),
            },
        }
    }

    fn scope<R>(&mut self, name: &str, run: impl FnOnce() -> R) -> R {
        let start_ms = ms_since(self.frame_start);
        let start = Instant::now();
        let r = run();
        self.sections.scopes.push(Scope {
            name: name.to_owned(),
            start_ms,
            ms: ms_since(start),
            children: Vec::new(),
        });
        r
    }

    fn event(&mut self, name: &str) {
        self.sections.events.push(Event {
            name: name.to_owned(),
            at_ms: ms_since(self.frame_start),
            detail: None,
        });
    }

    fn end(self) -> (f64, StageSections) {
        (ms_since(self.start), self.sections)
    }
}

/// The run: [`frame`](Zoom::frame) for each frame, in order.
struct Zoom {
    anchor: SimConfig,
    settings: Settings,
    band: QuadBand,
    level: Option<i32>,
    cache: QuadCache,
    source: Stepped,
    in_flight: Vec<(JobId, QuadKey)>,
}

impl Zoom {
    fn new() -> Result<Self, String> {
        Ok(Self {
            anchor: sim(),
            settings: Settings {
                source: Source::cpu(),
                ..Settings::default()
            },
            band: QuadBand::new(BAND.0, BAND.1).ok_or("the band is under an octave")?,
            level: None,
            // A device that reports nothing, so a profile's evictions are the same on every machine.
            cache: QuadCache::with_budget(budget::cap(Available::assumed().bytes)),
            source: Stepped::new(SAMPLES_A_FRAME),
            in_flight: Vec::new(),
        })
    }

    fn frame(&mut self, index: u64) -> Result<FrameRecord, String> {
        let frame_start = Instant::now();
        let now = view(TARGET, index);
        let before = view(TARGET, index.saturating_sub(1));
        let moved = camera_delta(before, now);

        let mut integrate = Sections::begin(frame_start);
        let (grid, asked, held) = integrate.scope("quadtree", || {
            let level = level_for(FIGURE_PX / (now[2] - now[0]), self.band, self.level);
            self.level = Some(level);
            let grid = Grid::covering(now, level, MAX_QUADS);
            let wanted: Vec<Wanted> = grid
                .cells()
                .into_iter()
                .map(|address| Wanted {
                    address,
                    complexity: 0.0,
                })
                .collect();
            let camera = Camera {
                view: now,
                pointer: None,
                rested: moved == 0.0,
            };
            let asked = plan(
                &self.settings,
                &self.anchor,
                N,
                &Now {
                    camera: &camera,
                    wanted: &wanted,
                    cache: &self.cache,
                    in_flight: &self.in_flight,
                    failed: &|_| false,
                },
            );
            let held = wanted
                .iter()
                .filter(|w| {
                    let quad = Quad {
                        address: w.address,
                        n: N,
                    };
                    let key = QuadKey::from(&self.anchor, &quad, self.settings.source.clone());
                    self.cache.contains(&key)
                })
                .count();
            (grid, asked, held)
        });
        for job in asked.cancel {
            self.source.cancel(job);
            self.in_flight.retain(|(id, _)| *id != job);
            integrate.event("quad_cancelled");
        }
        for request in &asked.submit {
            let job = self.source.submit(request);
            self.in_flight.push((job, request.key.clone()));
            integrate.event("quad_submitted");
        }
        let delivered = integrate.scope("march", || self.source.poll(usize::MAX));
        let mut landed = Vec::with_capacity(delivered.len());
        for d in delivered {
            let at = self.in_flight.iter().position(|(id, _)| *id == d.job);
            let (_, key) = self
                .in_flight
                .swap_remove(at.ok_or("a job not in flight was delivered")?);
            let Body::Stored(stored) = d
                .result
                .map_err(|e| format!("deep_zoom_03: a quad failed: {e}"))?
            else {
                return Err("deep_zoom_03: the march kept no records".to_owned());
            };
            integrate.event("quad_computed");
            landed.push((key, stored));
        }
        let (integrate_ms, integrate) = integrate.end();

        let mut reduce = Sections::begin(frame_start);
        reduce.scope("resolve", || {
            landed.iter().try_for_each(|(key, stored)| {
                resolve::quad(&[stored], key.address.level, self.anchor.quality.tau)
                    .map(|r| drop(black_box(r)))
                    .map_err(|e| format!("deep_zoom_03: a quad has no resolve: {e:?}"))
            })
        })?;
        let (reduce_ms, reduce) = reduce.end();

        let quads = landed.len() as u64;
        let samples = landed.iter().map(|(_, s)| s.records.len() as u64).sum();
        let substeps = landed
            .iter()
            .flat_map(|(_, s)| &s.records)
            .map(|r| u64::from(r.sim.total_substeps))
            .sum();
        let mut fresh = Vec::with_capacity(landed.len());
        for (key, stored) in landed {
            self.cache.insert(key.clone(), Body::Stored(stored));
            fresh.push(key);
        }

        let mut colour = Sections::begin(frame_start);
        colour.scope("stain", || {
            let bodies = cell_bodies(&grid, &self.anchor, N, &self.settings.source, &self.cache);
            let bodies: Vec<Option<&Body>> = bodies.iter().map(|b| b.as_deref()).collect();
            black_box(assemble(&grid, N, &bodies).map(|b| b.field().rgba8()));
        });
        let (colour_ms, colour) = colour.end();

        let mut upload = Sections::begin(frame_start);
        upload.scope("records", || {
            for key in &fresh {
                if let Some(Body::Stored(stored)) = self.cache.peek(key) {
                    black_box(stored.bytes());
                }
            }
        });
        let (upload_ms, upload) = upload.end();

        let none = || PoolLive {
            bytes: 0,
            by_kind: Vec::new(),
        };
        let bytes = self.cache.bytes() as u64;
        let frame_ms = ms_since(frame_start);
        Ok(FrameRecord {
            frame: index,
            frame_ms,
            quads_computed: quads,
            quads_reused: held as u64,
            samples,
            substeps_total: substeps,
            // The default occupant's march has no substep cap a macro-step, so no pixel has a count to bin.
            substep_histogram: None,
            playhead_dt: 0.0,
            camera_delta: moved,
            tree_depth_max: grid.level.max(0) as u32,
            leaf_count: grid.len() as u64,
            // The CPU march's own pair is each write's, and can count nothing (`kernel::driver::cadence::monitored`).
            dmin_nan_unset: 0,
            dmin_negative_floored: 0,
            stage_ms: StageMs {
                integrate: integrate_ms,
                reduce: reduce_ms,
                colour: colour_ms,
                upload: upload_ms,
                present: None,
            },
            stages: Stages {
                integrate,
                reduce,
                colour,
                upload,
                present: None,
            },
            live_memory: LiveMemory {
                heap: none(),
                gpu: none(),
                quad_cache: PoolLive {
                    bytes,
                    by_kind: match self.cache.len() {
                        0 => Vec::new(),
                        count => vec![LiveKind {
                            kind: "quad".to_owned(),
                            count: count as u64,
                            bytes,
                        }],
                    },
                },
            },
        })
    }
}

/// Runs the scenario. It does no GPU work, so it never asks `gpu`.
pub(super) fn deep_zoom_03(
    frames: u32,
    _gpu: &mut AdapterRequest<'_>,
    out: &mut Out<'_>,
) -> Result<(), String> {
    out.begin(None)?;
    let mut zoom = Zoom::new()?;
    for index in 0..u64::from(frames) {
        out.frame(&zoom.frame(index)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use engine::contract::sim_config::Window;
    use engine::quadtree::march::Progress;

    use super::*;

    /// Every fifth octave's view of the zoom onto `target`, marched at 8 x 8 under the scenario's sim key, holds samples
    /// of two outcomes or more: the camera stays on the edge to the end.
    fn check_on_the_edge(target: [f64; 2]) {
        for frame in (0..=ZOOM_FRAMES).step_by(125) {
            let [u0, v0, u1, v1] = view(target, frame);
            let mut sim = sim();
            sim.chart.window = Window {
                centre: [0.5 * (u0 + u1), 0.5 * (v0 + v1)],
                half: [0.5 * (u1 - u0), 0.5 * (v1 - v0)],
            };
            let mut march = Progress::new(&sim, [8, 8]).expect("the view marches");
            let field = loop {
                match march.step(64).expect("the view marches") {
                    Some(p) if p.finished => break p.stored.field,
                    _ => {}
                }
            };
            let states: BTreeSet<u32> = field.outcomes.iter().map(|o| o.state).collect();
            assert!(
                states.len() > 1,
                "at frame {frame} the view holds one outcome alone: {states:?}"
            );
        }
    }

    #[test]
    fn deep_zoom_stays_on_the_edge() {
        check_on_the_edge(TARGET);
    }

    validation::negative_control!(
        deep_zoom_stays_on_the_edge,
        "a target a thousandth off the edge must fail at depth",
        expected = "the view holds one outcome alone",
        check_on_the_edge([TARGET[0] + 1e-3, TARGET[1]])
    );
}
