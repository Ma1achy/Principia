//! The field service's browser backend: the same view-changed trigger ([`Trigger`]) and the same one pass at the key's
//! size as [`engine::field_service::FieldService`], computed on the calling thread a share a frame by [`Progress`],
//! since the page has no worker threads. A key change drops the job in hand where it stands, so nothing of the older
//! key is ever drawn. Don't give it a thread, and don't deliver [`Progress`]'s own intermediate lattice pictures: the
//! service's frames are its one pass only.

use std::collections::VecDeque;
use std::time::Duration;

use engine::contract::sim_config::SimConfig;
use engine::field_service::{Body, Failure, FieldKey, Frame, JobError, Trigger};

use super::progress::Progress;
use crate::clock::time::Instant;

/// The pass in hand.
struct Job {
    key: FieldKey,
    epoch: u64,
    progress: Progress,
}

/// The browser's field backend, driven by [`Stepped::step`] once a frame.
pub struct Stepped {
    trigger: Trigger,
    epoch: u64,
    job: Option<Job>,
    frames: VecDeque<Frame>,
    failure: Option<Failure>,
}

impl Stepped {
    /// A backend with no job.
    pub fn new() -> Self {
        Self {
            trigger: Trigger::default(),
            epoch: 0,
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
        match Progress::new(sim, size) {
            Ok(progress) => {
                self.job = Some(Job {
                    key: FieldKey {
                        sim: sim.clone(),
                        size,
                    },
                    epoch: self.epoch,
                    progress,
                });
            }
            Err(why) => self.fail(
                &FieldKey {
                    sim: sim.clone(),
                    size,
                },
                self.epoch,
                why,
            ),
        }
        true
    }

    /// [`FieldService::settle`]: `sim` at `size` is the key as it stands with no job, the work in hand dropped.
    ///
    /// [`FieldService::settle`]: engine::field_service::FieldService::settle
    pub fn settle(&mut self, sim: &SimConfig, size: [usize; 2]) {
        self.trigger.settle(sim, size);
        self.drop_work();
    }

    /// Drops the job and the frames not taken; the key stays the last one's, as [`FieldService::cancel`] keeps it.
    ///
    /// [`FieldService::cancel`]: engine::field_service::FieldService::cancel
    pub fn cancel(&mut self) {
        self.drop_work();
    }

    fn drop_work(&mut self) {
        self.epoch += 1;
        self.job = None;
        self.frames.clear();
    }

    /// Computes for up to `budget`, at least one sample, delivering a frame at the end of each pass.
    pub fn step(&mut self, budget: Duration) {
        let begun = Instant::now();
        while let Some(job) = &mut self.job {
            match job.progress.step(budget.saturating_sub(begun.elapsed())) {
                Err(why) => {
                    let (key, epoch) = (job.key.clone(), job.epoch);
                    self.job = None;
                    self.fail(&key, epoch, why);
                }
                Ok(Some(picture)) if picture.finished => {
                    self.frames.push_back(Frame {
                        key: job.key.clone(),
                        epoch: job.epoch,
                        size: job.key.size,
                        body: Body::Stored(picture.stored),
                    });
                    self.job = None;
                }
                Ok(_) => {}
            }
            if begun.elapsed() >= budget {
                break;
            }
        }
    }

    fn fail(&mut self, key: &FieldKey, epoch: u64, why: engine::field::FieldError) {
        self.failure = Some(Failure {
            key: key.clone(),
            epoch,
            error: JobError::Refused(why),
        });
    }

    /// Whether `frame` answers the current request.
    pub fn is_current(&self, frame: &Frame) -> bool {
        frame.epoch == self.epoch && self.trigger.is_last(&frame.key)
    }

    /// The frames delivered since the last call, in order.
    pub fn drain(&mut self) -> Vec<Frame> {
        self.frames.drain(..).collect()
    }

    /// Whether a job is in hand.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The samples done and the samples the job in hand marches, `(done, total)`.
    pub fn progress(&self) -> Option<(u64, u64)> {
        let job = self.job.as_ref()?;
        let total = (job.key.size[0] * job.key.size[1]) as u64;
        Some((job.progress.computed() as u64, total))
    }

    /// Why the last job failed, taken.
    pub fn take_failure(&mut self) -> Option<Failure> {
        let failure = self.failure.take()?;
        (failure.epoch == self.epoch && self.trigger.is_last(&failure.key)).then_some(failure)
    }
}

impl Default for Stepped {
    fn default() -> Self {
        Self::new()
    }
}
