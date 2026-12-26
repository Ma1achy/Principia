//! One run as Listen hears and draws it, made a step at a time ([`Work`]): marched, analysed, its spectrogram coloured,
//! its line placed. A native build makes it on a thread of its own; the browser build has no threads and makes it a
//! slice of a frame at a time ([`Worker`]).
//!
//! **Everything of a run is delivered at once**, so its line and its sound change in the same frame. Don't deliver the
//! march before the analysis: the trace would run on ahead of what is heard.

use std::sync::Arc;

use eframe::egui::ColorImage;
use engine::contract::sample::Start;
use engine::contract::sim_config::{Integrator, SimConfig};
use engine::field::chart::Held;
use engine::hover::path::{Drawing, Line, Thinning};
use engine::hover::placer;
use engine::hover::stepped::{Marched64, SteppedRun};
use engine::inspector::sonify::{events_among, Analyser, EffectTrack, Event, Listening, Settings};
use engine::precision::{march_key, MarchKey64};

use super::spectrogram::Columns;
use super::voicing::Moments;
use crate::clock::time::Instant;
use crate::real::orbits::Site;
use crate::side::Ending;

/// What a march is decided by: two equal keys march the same run.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub start: Start,
    march: MarchKey64,
    integrator: Integrator,
    /// How far it goes, in time units.
    pub horizon: f64,
    /// The sync boundaries it is cut at, if it is.
    pub budget: Option<u32>,
}

impl Key {
    /// The march of `start` under `sim`, to its horizon.
    pub fn new(start: Start, sim: &SimConfig, budget: Option<u32>) -> Result<Self, String> {
        Ok(Self {
            start,
            march: march_key(sim).map_err(|e| e.0)?,
            integrator: sim.integrator,
            horizon: sim.horizon.t,
            budget,
        })
    }

    /// The whole march on to `horizon`.
    pub fn to(&self, horizon: f64) -> Self {
        Self {
            horizon,
            budget: None,
            ..self.clone()
        }
    }
}

/// What to make: the run of `key` under `sim`, read under `settings`, its line at `site` where it is to be drawn.
#[derive(Clone)]
pub struct Job {
    pub key: Key,
    /// The key of the same start's whole march to the map's own horizon, `sim`'s.
    pub near: Key,
    pub sim: SimConfig,
    pub settings: Settings,
    pub site: Option<Site>,
    /// What was made last: whatever of it this job shares is not made again.
    pub have: Option<Arc<Heard>>,
}

impl Job {
    /// Whether it is a run gone on past the map's horizon: made only while nothing else is wanted.
    pub fn onward(&self) -> bool {
        self.key.budget.is_none() && self.key != self.near
    }
}

/// A run read.
#[derive(Debug, PartialEq)]
pub struct Read {
    pub listening: Listening,
    pub moments: Moments,
    /// The follow track's spectrogram, a pixel a frame and a row.
    pub image: ColorImage,
}

/// A run made.
#[derive(Clone, Debug)]
pub struct Heard {
    pub key: Key,
    pub near: Key,
    pub marched: Arc<Marched64>,
    pub events: Arc<Vec<Event>>,
    pub read: Arc<Read>,
    /// Its line, and where it was placed; no line where the chart shows no trace.
    pub placed: Option<Arc<(Site, Option<Line>)>>,
}

impl Heard {
    /// Whether nothing ended it before its horizon.
    pub fn bounded(&self) -> bool {
        Ending::of(self.outcome()) == Some(Ending::Horizon)
    }

    /// The payload's `state` and `detail` of its end; none where it was cut.
    pub fn outcome(&self) -> Option<(u32, u32)> {
        self.marched.ending.map(|e| e.outcome())
    }

    /// Whether it went on past the map's horizon.
    pub fn onward(&self) -> bool {
        self.key.budget.is_none() && self.key != self.near
    }
}

enum Stage {
    March(Box<SteppedRun>),
    /// The events so far, and the sample to look at next.
    Events(Vec<Event>, usize),
    Analyse(Box<Analyser>),
    Colour(Box<Listening>, Columns),
    Effects(Box<(Listening, ColorImage, EffectTrack)>),
    Place(Box<(Held, Drawing)>),
    Thin(Box<(Line, Thinning)>),
    Done,
}

/// A job in hand.
pub struct Work {
    pub job: Job,
    stage: Stage,
    marched: Option<Arc<Marched64>>,
    events: Option<Arc<Vec<Event>>>,
    read: Option<Arc<Read>>,
    placed: Option<Arc<(Site, Option<Line>)>>,
}

/// The samples a run is kept at, at most: past this many the marches of long horizons would be hundreds of megabytes.
const SAMPLES: f64 = 131_072.0;

/// The landings marched, the samples searched for events, the frames read, the columns coloured, the pieces placed and the points
/// thinned in one step.
const LANDINGS: u32 = 1;
const EVENT_SAMPLES: usize = 2048;
const COLUMNS: usize = 8;
const PIECES: usize = 4;
const THINNED: usize = 4096;

impl Work {
    pub fn new(job: Job) -> Result<Self, String> {
        let have = job.have.clone().filter(|h| h.key == job.key);
        let mut work = Self {
            marched: have.as_ref().map(|h| h.marched.clone()),
            events: have.as_ref().map(|h| h.events.clone()),
            read: have
                .as_ref()
                .filter(|h| h.read.listening.settings == job.settings)
                .map(|h| h.read.clone()),
            placed: have
                .and_then(|h| h.placed.clone())
                .filter(|p| job.site.as_ref() == Some(&p.0)),
            stage: Stage::Done,
            job,
        };
        work.stage = work.next()?;
        Ok(work)
    }

    /// The first thing still to make.
    fn next(&self) -> Result<Stage, String> {
        let job = &self.job;
        let Some(marched) = &self.marched else {
            let (key, sim) = (&job.key, &job.sim);
            let gap = f64::max(1e-3, key.horizon / SAMPLES);
            return SteppedRun::to(&key.start, sim, key.horizon, key.budget, gap)
                .map(|m| Stage::March(Box::new(m)))
                .map_err(|e| e.to_string());
        };
        if self.events.is_none() {
            return Ok(Stage::Events(Vec::new(), 1));
        }
        if self.read.is_none() {
            let analyser = Analyser::new(&marched.run, &job.settings);
            return Ok(Stage::Analyse(Box::new(analyser)));
        }
        Ok(match (&job.site, &self.placed) {
            (Some((sim, ..)), None) => match placer(sim) {
                Ok(chart) => {
                    let drawing = Drawing::new(&chart, &marched.vertices, None);
                    Stage::Place(Box::new((chart, drawing)))
                }
                // The chart shows no trace: the run sounds with none.
                Err(_) => Stage::Done,
            },
            _ => Stage::Done,
        })
    }

    /// What it is at.
    #[cfg(test)]
    pub fn phase(&self) -> &'static str {
        match self.stage {
            Stage::March(_) => "march",
            Stage::Events(..) => "events",
            Stage::Analyse(_) => "analyse",
            Stage::Colour(..) => "colour",
            Stage::Effects(..) => "effects",
            Stage::Place(_) => "place",
            Stage::Thin(_) => "thin",
            Stage::Done => "done",
        }
    }

    /// Makes a little more; whether all of it is made.
    pub fn step(&mut self) -> Result<bool, String> {
        let over = match &mut self.stage {
            Stage::March(march) => march.advance(LANDINGS),
            Stage::Events(found, next) => {
                let run = &self.marched.as_ref().expect("marched").run;
                let end = run.t.len().min(*next + EVENT_SAMPLES);
                found.extend(events_among(run, *next..end));
                *next = end;
                end == run.t.len()
            }
            Stage::Analyse(analyser) => {
                let run = &self
                    .marched
                    .as_ref()
                    .expect("marched before it is read")
                    .run;
                !analyser.frame(run)
            }
            Stage::Colour(listening, columns) => (0..COLUMNS).any(|_| !columns.next(listening)),
            Stage::Effects(made) => {
                let run = &self.marched.as_ref().expect("marched").run;
                made.2.more(run, EVENT_SAMPLES)
            }
            Stage::Place(place) => {
                let (chart, drawing) = place.as_mut();
                let vertices = &self.marched.as_ref().expect("marched").vertices;
                let (_, gap, view) = self.job.site.as_ref().expect("a site to place at");
                (0..PIECES).any(|_| !drawing.piece(chart, vertices, *gap, *view))
            }
            Stage::Thin(thin) => {
                let (line, thinning) = thin.as_mut();
                let (_, gap, view) = self.job.site.as_ref().expect("a site to place at");
                !thinning.more(line, *gap, *view, THINNED)
            }
            Stage::Done => return Ok(true),
        };
        if !over {
            return Ok(false);
        }
        match std::mem::replace(&mut self.stage, Stage::Done) {
            Stage::March(march) => {
                self.marched = Some(Arc::new(march.finish()));
            }
            Stage::Analyse(analyser) => {
                let listening = analyser.finish();
                let columns = Columns::new(&listening);
                self.stage = Stage::Colour(Box::new(listening), columns);
                return Ok(false);
            }
            Stage::Colour(listening, columns) => {
                let run = &self.marched.as_ref().expect("marched").run;
                let effects = EffectTrack::new(run, listening.pitch.t_c);
                self.stage = Stage::Effects(Box::new((*listening, columns.finish(), effects)));
                return Ok(false);
            }
            Stage::Effects(made) => {
                let (listening, image, effects) = *made;
                let ending = self.marched.as_ref().expect("marched").ending;
                let events = self.events.as_ref().expect("events before the reading");
                self.read = Some(Arc::new(Read {
                    listening,
                    moments: Moments::of(events, ending.as_ref(), effects),
                    image,
                }));
            }
            Stage::Place(place) => {
                let line = place.1.out;
                let thinning = Thinning::new(&line);
                self.stage = Stage::Thin(Box::new((line, thinning)));
                return Ok(false);
            }
            Stage::Thin(thin) => {
                let site = self.job.site.clone().expect("a site to place at");
                self.placed = Some(Arc::new((site, Some(thin.1.out))));
            }
            Stage::Events(found, _) => self.events = Some(Arc::new(found)),
            Stage::Done => {}
        }
        self.stage = self.next()?;
        Ok(matches!(self.stage, Stage::Done))
    }

    /// The run, once [`Work::step`] has said it is made.
    pub fn finish(self) -> Heard {
        let site = self.job.site;
        Heard {
            key: self.job.key,
            near: self.job.near,
            marched: self.marched.expect("a run made"),
            events: self.events.expect("a run made"),
            read: self.read.expect("a run made"),
            placed: self
                .placed
                .or_else(|| site.map(|site| Arc::new((site, None)))),
        }
    }
}

/// What a job came to, with its key.
pub type Made = (Key, Result<Heard, String>);

/// Where runs are made.
pub enum Worker {
    /// On a thread.
    #[cfg(not(target_arch = "wasm32"))]
    Thread {
        jobs: std::sync::mpsc::Sender<(u64, Job)>,
        made: std::sync::mpsc::Receiver<Made>,
        /// The number of the newest job, or of the cancel after it.
        newest: Arc<std::sync::atomic::AtomicU64>,
    },
    /// In [`Worker::poll`], a slice at a time: the browser's.
    Frames {
        work: Option<Box<Work>>,
        /// The newest job, waiting for the one in hand.
        next: Option<Box<Job>>,
        /// A job refused before it began.
        refused: Option<Box<Made>>,
    },
}

/// The part of a frame [`Worker::Frames`] takes, in seconds: more for the run under the cursor than for one going on.
const SLICE: f64 = 0.004;
const ONWARD_SLICE: f64 = 0.0005;

impl Worker {
    /// The build's own: a thread where there are threads.
    pub fn new() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        return Self::thread();
        #[cfg(target_arch = "wasm32")]
        Self::frames()
    }

    pub fn frames() -> Self {
        Self::Frames {
            work: None,
            next: None,
            refused: None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn thread() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::mpsc::channel;
        let (jobs, asked) = channel::<(u64, Job)>();
        let (tell, made) = channel();
        let newest = Arc::new(AtomicU64::new(0));
        let latest = newest.clone();
        std::thread::Builder::new()
            .name("listen".into())
            .spawn(move || {
                while let Ok(mut job) = asked.recv() {
                    // Only the newest: a run under a cursor that moved on is not worth making.
                    while let Ok(newer) = asked.try_recv() {
                        job = newer;
                    }
                    let (number, job) = job;
                    let key = job.key.clone();
                    // A run under the cursor is finished whatever comes after it, or a cursor that keeps moving would
                    // never be heard; one going on gives way at once.
                    let onward = job.onward();
                    let made = Work::new(job).and_then(|mut work| loop {
                        if onward && latest.load(Ordering::Relaxed) != number {
                            return Ok(None);
                        }
                        if work.step()? {
                            return Ok(Some(work.finish()));
                        }
                    });
                    let told = match made {
                        Ok(None) => Ok(()),
                        Ok(Some(heard)) => tell.send((key, Ok(heard))),
                        Err(e) => tell.send((key, Err(e))),
                    };
                    if told.is_err() {
                        break;
                    }
                }
            })
            .expect("the listen thread");
        Self::Thread { jobs, made, newest }
    }

    /// Asks for `job` in place of whatever was asked for before.
    pub fn submit(&mut self, job: Job) {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Thread { jobs, newest, .. } => {
                let number = newest.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                let _ = jobs.send((number, job));
            }
            Self::Frames { work, next, .. } => {
                if work.as_ref().is_some_and(|w| w.job.onward()) {
                    *work = None;
                }
                *next = Some(Box::new(job));
            }
        }
    }

    /// Stops a run going on.
    pub fn cancel(&mut self) {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Thread { newest, .. } => {
                newest.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Self::Frames { work, next, .. } => {
                if work.as_ref().is_some_and(|w| w.job.onward()) {
                    *work = None;
                }
                if next.as_ref().is_some_and(|job| job.onward()) {
                    *next = None;
                }
            }
        }
    }

    /// What was made since the last frame.
    pub fn poll(&mut self) -> Option<Made> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Thread { made, .. } => made.try_iter().last(),
            Self::Frames {
                work,
                next,
                refused,
            } => {
                if work.is_none() {
                    let job = next.take()?;
                    let key = job.key.clone();
                    match Work::new(*job) {
                        Ok(w) => *work = Some(Box::new(w)),
                        Err(e) => *refused = Some(Box::new((key, Err(e)))),
                    }
                }
                if let Some(made) = refused.take() {
                    return Some(*made);
                }
                let onward = work.as_ref()?.job.onward();
                let slice = if onward { ONWARD_SLICE } else { SLICE };
                let begun = Instant::now();
                loop {
                    let w = work.as_mut()?;
                    match w.step() {
                        Ok(true) => {
                            let w = work.take()?;
                            return Some((w.job.key.clone(), Ok(w.finish())));
                        }
                        Ok(false) => {}
                        Err(e) => {
                            let w = work.take()?;
                            return Some((w.job.key, Err(e)));
                        }
                    }
                    if begun.elapsed().as_secs_f64() >= slice {
                        return None;
                    }
                }
            }
        }
    }
}

impl Default for Worker {
    fn default() -> Self {
        Self::new()
    }
}
