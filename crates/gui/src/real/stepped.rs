//! The field service's browser backend: the same view-changed trigger ([`Trigger`]) and the same two passes
//! ([`plan`]: a fixed coarse one, then the full pass at the figure's size) as [`engine::field_service::FieldService`],
//! computed on the calling thread a share a frame by [`Progress`], since the page has no worker threads. A key change
//! drops the job in hand where it stands, so nothing of the older key is ever drawn. Don't give it a thread, and don't
//! deliver [`Progress`]'s own intermediate lattice pictures: the service's frames are its two passes only.

use std::collections::VecDeque;
use std::time::Duration;

use engine::contract::sim_config::SimConfig;
use engine::field_service::{plan, Body, Frame, Pass, Passes, Trigger};

use super::progress::Progress;
use crate::clock::time::Instant;

/// The pass in hand.
struct Job {
    sim: SimConfig,
    generation: u64,
    /// The passes still to run after the one in `progress`.
    rest: VecDeque<(Pass, [usize; 2])>,
    pass: Pass,
    size: [usize; 2],
    progress: Progress,
}

/// The browser's field backend, driven by [`Stepped::step`] once a frame.
pub struct Stepped {
    passes: Passes,
    trigger: Trigger,
    generation: u64,
    job: Option<Job>,
    frames: VecDeque<Frame>,
    failure: Option<String>,
}

impl Stepped {
    /// A backend with `passes`' coarse size.
    pub fn new(passes: Passes) -> Self {
        Self {
            passes,
            trigger: Trigger::default(),
            generation: 0,
            job: None,
            frames: VecDeque::new(),
            failure: None,
        }
    }

    /// Asks for the field of `sim` at `size`: a job starts, the older one dropped, where the key differs from the last
    /// request's. Whether one started. Never computes.
    pub fn request(&mut self, sim: &SimConfig, size: [usize; 2]) -> bool {
        self.ask(sim, size, false)
    }

    /// [`Stepped::request`] where the key is the last one's too, as a Recompute asks.
    pub fn restart(&mut self, sim: &SimConfig, size: [usize; 2]) {
        self.ask(sim, size, true);
    }

    fn ask(&mut self, sim: &SimConfig, size: [usize; 2], restart: bool) -> bool {
        if !self.trigger.fires(sim, size, restart) {
            return false;
        }
        self.drop_work();
        let mut rest: VecDeque<_> = plan(size, self.passes).into();
        let (pass, first) = rest.pop_front().expect("a plan has a pass");
        match Progress::new(sim, first) {
            Ok(progress) => {
                self.job = Some(Job {
                    sim: sim.clone(),
                    generation: self.generation,
                    rest,
                    pass,
                    size: first,
                    progress,
                });
            }
            Err(why) => self.failure = Some(why),
        }
        true
    }

    /// Drops the job and the frames not taken; the key stays the last one's, as [`FieldService::cancel`] keeps it.
    ///
    /// [`FieldService::cancel`]: engine::field_service::FieldService::cancel
    pub fn cancel(&mut self) {
        self.drop_work();
    }

    fn drop_work(&mut self) {
        self.generation += 1;
        self.job = None;
        self.frames.clear();
    }

    /// Computes for up to `budget`, at least one sample, delivering a frame at the end of each pass.
    pub fn step(&mut self, budget: Duration) {
        let begun = Instant::now();
        while let Some(job) = &mut self.job {
            match job.progress.step(budget.saturating_sub(begun.elapsed())) {
                Err(why) => {
                    self.failure = Some(why);
                    self.job = None;
                }
                Ok(Some(picture)) if picture.finished => {
                    self.frames.push_back(Frame {
                        generation: job.generation,
                        pass: job.pass,
                        size: job.size,
                        body: Body::Stored(picture.stored),
                    });
                    match job.rest.pop_front() {
                        None => self.job = None,
                        Some((pass, size)) => match Progress::new(&job.sim, size) {
                            Ok(progress) => {
                                job.pass = pass;
                                job.size = size;
                                job.progress = progress;
                            }
                            Err(why) => {
                                self.failure = Some(why);
                                self.job = None;
                            }
                        },
                    }
                }
                Ok(_) => {}
            }
            if begun.elapsed() >= budget {
                break;
            }
        }
    }

    /// The frames delivered since the last call, in order.
    pub fn drain(&mut self) -> Vec<Frame> {
        self.frames.drain(..).collect()
    }

    /// Whether a job is in hand.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Why the last job failed, taken.
    pub fn take_failure(&mut self) -> Option<String> {
        self.failure.take()
    }
}
