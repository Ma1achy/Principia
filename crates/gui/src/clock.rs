//! The GUI's clock: it reads `ViewUI`'s transport and, while playing, moves `RenderState`'s playhead through a
//! `SetField` marked "no history", a whole number of landings a frame (`engine::frame::transport`). Its time source, the
//! engine side's, paces the frames; with none, or one held, the clock holds. At the horizon it stops, and the app pauses
//! the transport, or with the loop on it starts again from 0.

/// The wall clocks: the standard library's natively, and web-time's in the browser, where the standard library's panic.
pub mod time {
    #[cfg(not(target_arch = "wasm32"))]
    pub use std::time::{Instant, SystemTime, UNIX_EPOCH};
    #[cfg(target_arch = "wasm32")]
    pub use web_time::{Instant, SystemTime, UNIX_EPOCH};
}

use engine::contract::render_state::Playhead;
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::sim_config::Horizon;
use engine::contract::view_ui::Transport;
use engine::frame::transport::{Figure, Playback, Settings, Step};

/// A time source the clock reads, in seconds: it paces the frames of playback and is no measure of `t`.
pub trait TimeSource {
    /// Moves the source on by one frame's tick.
    fn tick(&mut self);
    /// The source's time now.
    fn now(&self) -> f64;
    /// How many frames of playback a second is: the app asks for a frame that often while playing.
    fn rate_hz(&self) -> f64;
    /// The seconds what turns at a rate in degrees per second (the shape sphere, REQ-GUI-157) is held at, for a source
    /// frozen as capture mode runs it; `None`, by default, for a running source, and what turns then reads the wall
    /// clock, so it turns at its rate in real time whatever the frame rate.
    fn held_seconds(&self) -> Option<f64> {
        None
    }
}

/// What the clock reads for one frame: `ViewUI`'s transport, the snapshot's playhead and horizon, and where the figure
/// stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    /// The transport.
    pub transport: Transport,
    /// The latest snapshot's playhead.
    pub t: f64,
    /// The sim key's horizon and landing grid.
    pub horizon: Horizon,
    /// Where the figure stands.
    pub figure: Figure,
}

/// How much of a frame short of a whole one still counts as one: the source's times are floats, and sixty of a
/// sixtieth of a second must be sixty frames.
const FRAME_SLACK: f64 = 1e-6;

/// The GUI's clock.
#[derive(Debug, Default)]
pub struct Clock {
    /// The source's time at the previous frame.
    last: Option<f64>,
    /// The playhead the clock last wrote, while playing; `None` until it next reads the snapshot's.
    t: Option<f64>,
    /// The frames of playback the source's time has come to and not yet taken, at most two.
    frames: f64,
    /// The part of a landing owed at speeds between whole ones.
    playback: Playback,
}

impl Clock {
    /// A clock that has read no tick yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// One app frame: ticks `source` and, while the transport plays and a frame of playback is due (the source's
    /// [`TimeSource::rate_hz`] a second, at most one an app frame), returns the no-history `SetField` that moves the
    /// playhead ([`Playback::frame`]). The time a frame waits for the figure is not made up afterwards: every landing
    /// is shown, slower.
    pub fn frame(&mut self, source: &mut dyn TimeSource, now: &Playing) -> Option<SetField> {
        source.tick();
        let at = source.now();
        let last = self.last.replace(at);
        if !now.transport.playing {
            self.resync();
            return None;
        }
        self.frames = (self.frames + (at - last?) * source.rate_hz()).min(2.0);
        if self.frames < 1.0 - FRAME_SLACK {
            return None;
        }
        let from = self.playhead(now.t);
        let settings = Settings {
            speed: now.transport.speed,
            looping: now.transport.looping,
        };
        let step = self
            .playback
            .frame(&now.horizon, from, settings, now.figure);
        // Don't drop the part of a frame left over: app frames come a little early as often as late, and a clock that
        // forgot it would skip every other one. A frame spent waiting for the figure stays due and no more pile up.
        self.frames = if now.figure.at_playhead {
            (self.frames - 1.0).max(0.0)
        } else {
            1.0
        };
        let t = match step {
            Step::Hold => return None,
            Step::To(t) => t,
            Step::Restart => 0.0,
        };
        self.t = Some(t);
        Some(SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t })),
            no_history: true,
        })
    }

    /// Where the playhead is, `t` the snapshot's. Don't read the snapshot alone while playing: it is taken every few
    /// frames, and just after a loop it still stands at the horizon.
    pub fn playhead(&self, t: f64) -> f64 {
        self.t.unwrap_or(t)
    }

    /// Forgets the playhead the clock last wrote and what it owes, so its next advance starts from the snapshot's:
    /// after an undo, a redo or an undoable edit has moved it.
    pub fn resync(&mut self) {
        self.t = None;
        self.frames = 0.0;
        self.playback = Playback::default();
    }
}

/// How often the wall clock asks for a frame while playing.
pub const WALL_HZ: f64 = 60.0;

/// The real engine's time source: the wall clock's seconds since its first tick. Held, it never moves, as capture mode runs it.
#[derive(Debug)]
pub struct WallClock {
    start: Option<time::Instant>,
    now: f64,
    held: bool,
}

impl WallClock {
    /// A clock that reads the wall clock at every tick.
    pub fn running() -> Self {
        Self {
            start: None,
            now: 0.0,
            held: false,
        }
    }

    /// A clock held at 0.
    pub fn held() -> Self {
        Self {
            held: true,
            ..Self::running()
        }
    }
}

impl TimeSource for WallClock {
    fn tick(&mut self) {
        if !self.held {
            self.now = self
                .start
                .get_or_insert_with(time::Instant::now)
                .elapsed()
                .as_secs_f64();
        }
    }

    fn now(&self) -> f64 {
        self.now
    }

    fn rate_hz(&self) -> f64 {
        WALL_HZ
    }

    /// `None` even held: what turns reads the frame's own time, which capture mode already steps by a fixed amount, so
    /// holding this clock changes no capture but the playhead's.
    fn held_seconds(&self) -> Option<f64> {
        None
    }
}
