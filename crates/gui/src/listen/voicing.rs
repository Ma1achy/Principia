//! What Listen's audio is told (`principia_listen.md` §5, §8, §9): the instrument, the strikes, the events and the
//! effects chosen, and from them and the run heard, each frame, the scene the graph sounds ([`Conductor`]).
//!
//! The choices change the timbre and what is heard beside the lines, never the lines: those are the analysis's.

use std::sync::Arc;

use engine::inspector::sonify::{
    self, EffectInputs, EffectTrack, Ended, Ending, Event, Happening, Listening,
};

use super::graph::recipes::Instrument;
use super::graph::scene::{Effects, Lines, Play, Scene, Shared};
use super::graph::shots::Shot;

/// What the struck and the retriggered instruments sound again on, besides their line moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strikes {
    /// Each syzygy the head passes.
    Syzygy,
    /// Every crossing time, divided by [`Voicing::divisions`].
    Crossing,
    /// Nothing else.
    LineChange,
}

/// An effect's switch and its amount.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    pub on: bool,
    pub amount: f64,
}

/// The choices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voicing {
    pub instrument: Instrument,
    pub strikes: Strikes,
    /// 1, 2 or 4.
    pub divisions: u32,
    pub close: bool,
    pub collision: bool,
    pub escape: bool,
    pub syzygy: bool,
    /// The events' level, 0 to 1.5.
    pub event_level: f64,
    pub reverb: Effect,
    pub doppler: Effect,
    pub crush: Effect,
    pub width: Effect,
}

impl Default for Voicing {
    fn default() -> Self {
        let on = |amount: f64| Effect { on: true, amount };
        Voicing {
            instrument: Instrument::default(),
            strikes: Strikes::Syzygy,
            divisions: 2,
            close: true,
            collision: true,
            escape: true,
            syzygy: false,
            event_level: 0.8,
            reverb: on(1.4),
            doppler: on(1.5),
            crush: Effect {
                on: false,
                amount: 0.6,
            },
            width: on(1.5),
        }
    }
}

impl Voicing {
    /// Whether `shot`'s kind of event is on.
    fn hears(&self, shot: &Shot) -> bool {
        match shot {
            Shot::Close(..) => self.close,
            Shot::Collision(_) => self.collision,
            Shot::Escape(_) => self.escape,
            Shot::Syzygy(_) => self.syzygy,
        }
    }

    /// §9's mappings of the run's four quantities.
    pub fn effects(&self, x: &EffectInputs) -> Effects {
        // `f64::clamp` keeps a NaN; an effect of none is off.
        let or = |x: f64, off: f64| if x.is_finite() { x } else { off };
        let mut out = Effects::default();
        if self.reverb.on {
            let spread = (or(libm::log2(x.spread), 0.0) / 3.0).clamp(0.0, 1.0);
            out.wet = f64::min(1.6, self.reverb.amount * (0.12 + 0.9 * spread)) as f32;
        }
        if self.doppler.on {
            let a = self.doppler.amount;
            let most = 1200.0 * a.clamp(0.25, 2.0);
            out.cents = (-400.0 * a * or(x.doppler, 0.0)).clamp(-most, most) as f32;
        }
        if self.crush.on {
            let frayed = f64::max(0.0, or(x.entropy, 0.0) - 0.12);
            out.bits =
                libm::round((15.0 - 40.0 * self.crush.amount * frayed).clamp(3.0, 16.0)) as u8;
        }
        if self.width.on {
            out.width = (self.width.amount * or(x.width, 0.0) / 0.08).clamp(0.15, 2.0) as f32;
        }
        out
    }
}

/// What a run gives the sound besides its lines, read once.
#[derive(Clone, Debug, PartialEq)]
pub struct Moments {
    t_c: f64,
    /// What happens, in time order.
    pub shots: Vec<(f64, Shot)>,
    effects: EffectTrack,
}

impl Moments {
    /// Of the run whose syzygies and close approaches are `events`; no `ending` where its march was cut.
    pub fn of(events: &[Event], ending: Option<&Ending>, effects: EffectTrack) -> Self {
        let mut shots: Vec<(f64, Shot)> = events
            .iter()
            .map(|e| {
                let shot = match e.what {
                    Happening::Syzygy(body) => Shot::Syzygy(body),
                    Happening::Close(pair, depth) => {
                        Shot::Close([[0, 1], [0, 2], [1, 2]][usize::from(pair)], depth as f32)
                    }
                };
                (e.t, shot)
            })
            .collect();
        shots.extend(
            ending
                .and_then(|e| Some((e.t, e.what()?)))
                .map(|(t, what)| {
                    let shot = match what {
                        Ended::Collision(pair) => Shot::Collision(pair),
                        Ended::Escape(body) => Shot::Escape(body),
                    };
                    (t, shot)
                }),
        );
        shots.sort_by(|a, b| a.0.total_cmp(&b.0));
        Moments {
            t_c: effects.t_c,
            shots,
            effects,
        }
    }

    /// Those in `(from, to]`.
    fn passed(&self, from: f64, to: f64) -> &[(f64, Shot)] {
        let place = |t: f64| self.shots.partition_point(|s| s.0 <= t);
        &self.shots[place(from)..place(to).max(place(from))]
    }

    /// Whether `strikes` has a beat in `(from, to]`.
    fn beats(&self, voicing: &Voicing, from: f64, to: f64) -> bool {
        match voicing.strikes {
            Strikes::Syzygy => self
                .passed(from, to)
                .iter()
                .any(|s| matches!(s.1, Shot::Syzygy(_))),
            Strikes::Crossing => {
                let every = self.t_c / f64::from(voicing.divisions.max(1));
                libm::floor(to / every) > libm::floor(from / every)
            }
            Strikes::LineChange => false,
        }
    }
}

/// The cross-fades (§5, §10), in seconds: to another run,
const NEW_RUN: f32 = 0.140;
/// to the same run gone on,
const LONGER_RUN: f32 = 0.260;
/// to another setting,
const SETTING: f32 = 0.160;
/// between the head's sound and the chord,
const FOLLOW: f32 = 0.120;
/// and from silence as the sound comes on.
const TURNED_ON: f32 = 0.200;

/// What a reading is to the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Of another run.
    Run,
    /// Of the same run, gone on.
    Longer,
    /// Of the same run, by other settings.
    Setting,
}

/// What the conductor reads each frame.
#[derive(Clone, Copy)]
pub struct Cue<'a> {
    /// Another number is another run, or the run read by other settings.
    pub reading: u64,
    pub change: Change,
    pub listening: &'a Listening,
    pub moments: &'a Moments,
    /// The head's time while the trace plays.
    pub head: Option<f64>,
    pub volume: f64,
    pub voicing: &'a Voicing,
}

/// What sounded last.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    Nothing,
    Chord(u64, Instrument),
    /// The follow track, the reading it is of and the head's time.
    Head(u64, f64),
}

/// Turns each frame into what the audio is told.
pub struct Conductor {
    shared: Arc<Shared>,
    scene: Scene,
    heard: Heard,
    serial: u32,
    spread: f64,
}

impl Conductor {
    pub fn new(shared: Arc<Shared>) -> Self {
        Conductor {
            shared,
            scene: Scene::default(),
            heard: Heard::Nothing,
            serial: 0,
            spread: 1.0,
        }
    }

    /// The effects last told, as the window reads them out.
    pub fn effects_line(&self) -> String {
        super::voicing_view::line(&self.scene.effects, self.spread)
    }

    /// The lines told last, at the levels they are heard at before the effects; none where nothing sounds.
    pub fn lines(&self) -> Lines {
        let loud = match self.scene.play {
            Play::Nothing => return Lines::NONE,
            Play::Chord { loud, .. } => loud,
            Play::Follow => 1.0,
        };
        let mut lines = Lines::NONE;
        for (hz, level, pan) in self.scene.lines.iter() {
            lines.push(hz, level * loud * self.scene.volume, pan);
        }
        lines
    }

    /// Tells the audio nothing sounds.
    pub fn hush(&mut self) {
        self.heard = Heard::Nothing;
        self.tell(
            Scene {
                play: Play::Nothing,
                lines: Lines::NONE,
                fade: NEW_RUN,
                volume: 0.0,
                ..self.scene
            },
            false,
            Vec::new(),
        );
    }

    /// Tells the audio what `cue` sounds, and what the head passed since the last one.
    pub fn conduct(&mut self, cue: &Cue<'_>) {
        let Cue {
            listening,
            moments,
            voicing,
            ..
        } = *cue;
        let head = cue
            .head
            .filter(|_| listening.settings.listen == sonify::Listen::Follow);
        let sound = listening.sound(head);
        let inputs = moments.effects.inputs(sound.entropy, head);
        self.spread = inputs.spread;
        let mut scene = Scene {
            instrument: voicing.instrument,
            play: Play::Follow,
            lines: Lines::NONE,
            fade: self.scene.fade,
            volume: cue.volume as f32,
            effects: voicing.effects(&inputs),
        };
        let level = if head.is_some() { sound.level } else { 1.0 };
        for line in &sound.lines {
            let gain = (line.weight * level) as f32;
            scene.lines.push(line.hz as f32, gain, line.pan as f32);
        }
        let Some(t) = head else {
            let heard = Heard::Chord(cue.reading, voicing.instrument);
            if heard != self.heard {
                self.serial = self.serial.wrapping_add(1);
                scene.fade = match self.heard {
                    Heard::Nothing => TURNED_ON,
                    Heard::Head(..) => FOLLOW,
                    Heard::Chord(was, _) if was == cue.reading => SETTING,
                    Heard::Chord(..) => match cue.change {
                        Change::Run => NEW_RUN,
                        Change::Longer => LONGER_RUN,
                        Change::Setting => SETTING,
                    },
                };
            }
            self.heard = heard;
            scene.play = Play::Chord {
                serial: self.serial,
                loud: sound.level as f32,
            };
            return self.tell(scene, false, Vec::new());
        };
        let from = match self.heard {
            Heard::Head(reading, from)
                if (reading == cue.reading || cue.change != Change::Run) && from <= t =>
            {
                from
            }
            // Another run, or a head gone back: nothing was passed.
            _ => t,
        };
        self.heard = Heard::Head(cue.reading, t);
        scene.fade = FOLLOW;
        if t > listening.t_end {
            // The run is over: silence, never its last sound held.
            scene.play = Play::Nothing;
            scene.effects = self.scene.effects;
        }
        let shots: Vec<(Shot, f32)> = moments
            .passed(from, t)
            .iter()
            .filter(|s| voicing.hears(&s.1))
            .map(|s| (s.1, voicing.event_level as f32))
            .collect();
        self.tell(scene, moments.beats(voicing, from, t), shots);
    }

    fn tell(&mut self, scene: Scene, beat: bool, shots: Vec<(Shot, f32)>) {
        if scene != self.scene || beat || !shots.is_empty() {
            // The audio refuses a scene with a number that is not finite, and sounds the last.
            if scene.finite() {
                self.scene = scene;
            }
            self.shared.tell(&scene, beat, shots);
        }
    }
}
