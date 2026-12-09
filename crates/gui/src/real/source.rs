//! The tile sources the real side feeds: the field service's worker thread, the browser's stepped march, and the
//! engine's stand-in, behind one [`TileSource`].
//!
//! The service and the stepped march hold one job at a time (a new key drops the one in hand), so they are fed through
//! a queue: [`Source::submit`] queues, and the job at its head is the one the backend holds. The planner is given
//! [`Source::capacity`] as its in-flight limit, so the queue never grows past that one job; it is a seam, not a buffer.
//! Don't skip it by asking the backend for a key directly: the planner would not know what is in flight and could not
//! cancel it by job.

use std::collections::VecDeque;

use engine::field_service::{FieldKey, FieldService, Frame};
use engine::tile::planner::{Delivery, JobId, Request, StandIn, TileSource};

use super::stepped::Stepped;

/// What computes the tiles.
pub enum Engine {
    /// The worker thread's service.
    Service(FieldService),
    /// The browser's march, a share a frame.
    Stepped(Box<Stepped>),
    /// No engine: tiles of a hash, after counted polls.
    StandIn(StandIn),
}

/// A source: an [`Engine`] and the queue of jobs for the backends that hold one at a time.
pub struct Source {
    engine: Engine,
    queue: VecDeque<(JobId, Request)>,
    /// The job the backend holds and the key it computes.
    active: Option<(JobId, FieldKey)>,
    next: u64,
}

impl Source {
    /// A source over `engine`.
    pub fn new(engine: Engine) -> Self {
        Self {
            engine,
            queue: VecDeque::new(),
            active: None,
            next: 0,
        }
    }

    /// The jobs the planner may keep in flight: the backends hold one, the stand-in several.
    pub fn capacity(&self) -> usize {
        match self.engine {
            Engine::StandIn(_) => 4,
            _ => 1,
        }
    }

    /// The field service, where this source is one.
    pub fn service(&self) -> Option<&FieldService> {
        match &self.engine {
            Engine::Service(service) => Some(service),
            _ => None,
        }
    }

    /// Whether the backend is the browser's, marched by [`Source::step`].
    pub fn is_stepped(&self) -> bool {
        matches!(self.engine, Engine::Stepped(_))
    }

    /// Whether a job is in hand or waiting.
    pub fn busy(&self) -> bool {
        match &self.engine {
            Engine::Service(service) => service.busy() || !self.queue.is_empty(),
            Engine::Stepped(stepped) => stepped.busy() || !self.queue.is_empty(),
            Engine::StandIn(stand_in) => !stand_in.is_empty(),
        }
    }

    /// The samples done and to do of the job in hand.
    pub fn progress(&self) -> Option<(u64, u64)> {
        match &self.engine {
            Engine::Service(service) => service.progress(),
            Engine::Stepped(stepped) => stepped.progress(),
            Engine::StandIn(_) => None,
        }
    }

    /// The next share of the march where the backend is the browser's: the work a poll does not.
    pub fn step(&mut self, budget: std::time::Duration) {
        if let Engine::Stepped(stepped) = &mut self.engine {
            stepped.step(budget);
        }
    }

    /// Drops every job and the work in hand.
    pub fn cancel_all(&mut self) {
        self.queue.clear();
        self.active = None;
        match &mut self.engine {
            Engine::Service(service) => service.cancel(),
            Engine::Stepped(stepped) => stepped.cancel(),
            Engine::StandIn(stand_in) => stand_in.cancel_all(),
        }
    }

    /// Makes `key` the one the backend stands at with no job: its field is held already.
    pub fn settle(&mut self, key: &FieldKey) {
        self.queue.clear();
        self.active = None;
        match &mut self.engine {
            Engine::Service(service) => service.settle(&key.sim, key.size),
            Engine::Stepped(stepped) => stepped.settle(&key.sim, key.size),
            Engine::StandIn(stand_in) => stand_in.cancel_all(),
        }
    }

    /// Starts the job at the head of the queue where the backend holds none.
    fn pump(&mut self) {
        if self.active.is_some() {
            return;
        }
        let Some((job, request)) = self.queue.pop_front() else {
            return;
        };
        let key = FieldKey {
            sim: request.sim,
            size: request.tile.size(),
        };
        // A key the backend already stands at starts nothing on a request: the tile is not held, so it restarts.
        match &mut self.engine {
            Engine::Service(service) => {
                if !service.request(&key.sim, key.size) {
                    service.restart(&key.sim, key.size);
                }
            }
            Engine::Stepped(stepped) => {
                if !stepped.request(&key.sim, key.size) {
                    stepped.restart(&key.sim, key.size);
                }
            }
            Engine::StandIn(_) => return,
        }
        self.active = Some((job, key));
    }

    /// Whether `frame` answers the backend's current request.
    fn current(&self, frame: &Frame) -> bool {
        match &self.engine {
            Engine::Service(service) => service.is_current(frame),
            Engine::Stepped(stepped) => stepped.is_current(frame),
            Engine::StandIn(_) => false,
        }
    }
}

impl TileSource for Source {
    fn submit(&mut self, request: &Request) -> JobId {
        if let Engine::StandIn(stand_in) = &mut self.engine {
            return stand_in.submit(request);
        }
        let job = JobId(self.next);
        self.next += 1;
        self.queue.push_back((job, request.clone()));
        self.pump();
        job
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        let (frames, failure) = match &mut self.engine {
            Engine::StandIn(stand_in) => return stand_in.poll(budget),
            Engine::Service(service) => (service.drain(), service.take_failure()),
            Engine::Stepped(stepped) => (stepped.drain(), stepped.take_failure()),
        };
        let mut delivered = Vec::new();
        if let Some((job, key)) = self.active.clone() {
            // Only a finished pass of the current key is a tile: a cancelled one delivers nothing.
            if let Some(failure) = failure {
                delivered.push(Delivery {
                    job,
                    result: Err(failure.to_string()),
                });
                self.active = None;
            } else if let Some(frame) = frames
                .into_iter()
                .rev()
                .find(|f| f.key == key && self.current(f))
            {
                delivered.push(Delivery {
                    job,
                    result: Ok(frame.body),
                });
                self.active = None;
            }
        }
        self.pump();
        delivered.truncate(budget);
        delivered
    }

    fn cancel(&mut self, job: JobId) {
        if let Engine::StandIn(stand_in) = &mut self.engine {
            stand_in.cancel(job);
            return;
        }
        if self.active.as_ref().is_some_and(|(j, _)| *j == job) {
            self.active = None;
            match &mut self.engine {
                Engine::Service(service) => service.cancel(),
                Engine::Stepped(stepped) => stepped.cancel(),
                Engine::StandIn(_) => {}
            }
        } else {
            self.queue.retain(|(j, _)| *j != job);
        }
    }
}
