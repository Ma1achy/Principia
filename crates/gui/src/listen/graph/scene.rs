//! What the graph is told: the scene to sound, whose newest replaces the one before, and the moments in it, events and
//! beats, of which none may be lost that way.

use std::sync::{Arc, Mutex};

use super::recipes::Instrument;
use super::shots::Shot;
use super::{Graph, BANKS, TRACKED};

/// How many lines a scene has at most: a chord's 32 peaks an ear.
pub const LINES: usize = 64;

/// The lines to voice: their pitches in Hz, their levels and their pans.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lines {
    pub n: usize,
    pub hz: [f32; LINES],
    pub level: [f32; LINES],
    pub pan: [f32; LINES],
}

impl Lines {
    pub const NONE: Lines = Lines {
        n: 0,
        hz: [0.0; LINES],
        level: [0.0; LINES],
        pan: [0.0; LINES],
    };

    /// Adds a line; one past [`LINES`] is dropped.
    pub fn push(&mut self, hz: f32, level: f32, pan: f32) {
        if self.n < LINES {
            (self.hz[self.n], self.level[self.n], self.pan[self.n]) = (hz, level, pan);
            self.n += 1;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (f32, f32, f32)> + '_ {
        (0..self.n).map(|i| (self.hz[i], self.level[i], self.pan[i]))
    }
}

impl Default for Lines {
    fn default() -> Self {
        Self::NONE
    }
}

/// How the lines are voiced.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Play {
    /// Nothing sounds.
    #[default]
    Nothing,
    /// The lines as one chord at the gain `loud`: a new `serial` is another chord, crossed over to.
    Chord { serial: u32, loud: f32 },
    /// The lines followed by standing voices.
    Follow,
}

/// The effects (`principia_listen.md` §9), as the graph applies them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    /// The reverb's gain.
    pub wet: f32,
    /// The Doppler shift of every voice, in cents.
    pub cents: f32,
    /// The crush's bits; 16 is none.
    pub bits: u8,
    /// The stereo width: 0 is mono, 1 as panned.
    pub width: f32,
}

impl Default for Effects {
    fn default() -> Self {
        Effects {
            wet: 0.0,
            cents: 0.0,
            bits: 16,
            width: 1.0,
        }
    }
}

/// What to sound.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scene {
    pub instrument: Instrument,
    pub play: Play,
    pub lines: Lines,
    /// The seconds a chord crosses over in.
    pub fade: f32,
    pub volume: f32,
    pub effects: Effects,
}

impl Scene {
    /// Whether every number in it is one.
    pub fn finite(&self) -> bool {
        let e = &self.effects;
        let loud = match self.play {
            Play::Chord { loud, .. } => loud,
            Play::Nothing | Play::Follow => 0.0,
        };
        let alone = [loud, self.fade, self.volume, e.wet, e.cents, e.width];
        let mut lines = self.lines.iter();
        alone.iter().all(|x| x.is_finite())
            && lines.all(|(hz, level, pan)| hz.is_finite() && level.is_finite() && pan.is_finite())
    }
}

/// Every voice the graph can have at once: each chord's and both follow tracks'.
const VOICES: usize = BANKS * LINES + 2 * TRACKED;

/// Below this gain, −100 dB, a voice is not heard.
const UNHEARD: f32 = 1e-5;

/// The voices heard at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voices {
    n: usize,
    hz: [f32; VOICES],
    ears: [[f32; 2]; VOICES],
    /// The blocks the graph had computed by then: an output that has stopped calling adds none.
    pub blocks: u64,
    /// The version of what was told that it sounds.
    pub version: u64,
}

impl Voices {
    /// Empties it, `blocks` computed.
    pub fn clear(&mut self, blocks: u64) {
        (self.n, self.blocks) = (0, blocks);
    }

    /// Adds a voice, if it is heard.
    pub fn push(&mut self, hz: f32, ears: [f32; 2]) {
        if self.n < VOICES && ears[0].max(ears[1]) >= UNHEARD {
            (self.hz[self.n], self.ears[self.n]) = (hz, ears);
            self.n += 1;
        }
    }

    /// Each voice's pitch in Hz and its gain in each ear.
    pub fn iter(&self) -> impl Iterator<Item = (f32, [f32; 2])> + '_ {
        (0..self.n).map(|i| (self.hz[i], self.ears[i]))
    }
}

impl Default for Voices {
    fn default() -> Self {
        Voices {
            n: 0,
            hz: [0.0; VOICES],
            ears: [[0.0; 2]; VOICES],
            blocks: 0,
            version: 0,
        }
    }
}

/// The events kept for the audio's next callback.
const KEPT: usize = 16;

/// The scene and its moments, as the audio reads them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Told {
    version: u64,
    pub scene: Scene,
    /// How many beats and events there have been, and the newest events with their levels, a ring.
    pub beats: u64,
    pub fired: u64,
    shots: [Option<(Shot, f32)>; KEPT],
}

/// Between the app and the audio.
#[derive(Default)]
pub struct Shared {
    told: Mutex<Told>,
    voices: Mutex<Voices>,
    /// The thread the audio was last computed on.
    #[cfg(test)]
    pub heard_on: Mutex<Option<std::thread::ThreadId>>,
}

impl Shared {
    /// The voices heard at the audio's last callback.
    pub fn voices(&self) -> Voices {
        self.voices.lock().map_or_else(|v| *v.into_inner(), |v| *v)
    }

    /// The version of what was told last.
    pub fn version(&self) -> u64 {
        self.told.lock().map_or(0, |t| t.version)
    }

    /// Tells the audio `scene`, whether a beat fell, and the events passed with their level.
    ///
    /// Don't pass on a number that is not finite: a smoothed gain, a filter or the room never leaves NaN, so one would
    /// silence the graph for good. Such a scene is dropped and the one before it sounds on.
    pub fn tell(&self, scene: &Scene, beat: bool, shots: impl IntoIterator<Item = (Shot, f32)>) {
        if let Ok(mut told) = self.told.lock() {
            told.version += 1;
            if scene.finite() {
                told.scene = *scene;
            }
            told.beats += u64::from(beat);
            for shot in shots
                .into_iter()
                .filter(|s| s.1.is_finite() && s.0.finite())
            {
                let place = told.fired as usize % KEPT;
                told.shots[place] = Some(shot);
                told.fired += 1;
            }
        }
    }
}

#[cfg(test)]
impl Shared {
    /// What was told last.
    pub fn told(&self) -> Told {
        *self.told.lock().unwrap()
    }

    /// The newest `n` events.
    pub fn newest(&self, n: u64) -> Vec<(Shot, f32)> {
        let told = self.told();
        assert!(n <= KEPT as u64, "{n} events in one frame");
        (told.fired - n..told.fired)
            .filter_map(|i| told.shots[i as usize % KEPT])
            .collect()
    }

    /// Runs `op` with the lock held, as the frame loop has it while it tells.
    pub fn holding(&self, op: impl FnOnce()) {
        let _told = self.told.lock().unwrap();
        let _voices = self.voices.lock().unwrap();
        op();
    }
}

/// What the audio callback runs: hears what was told, and sounds the graph.
pub struct Voicer {
    pub graph: Graph,
    shared: Arc<Shared>,
    version: u64,
    beats: u64,
    fired: u64,
}

impl Voicer {
    pub fn new(rate: f32, shared: Arc<Shared>) -> Self {
        // What passed before the output opened is not sounded late.
        let (beats, fired) = shared.told.lock().map_or((0, 0), |t| (t.beats, t.fired));
        // macOS allocates a mutex at its first lock, which must not be the callback's.
        drop(shared.voices.lock());
        #[cfg(test)]
        drop(shared.heard_on.lock());
        Voicer {
            graph: Graph::new(rate),
            shared,
            version: 0,
            beats,
            fired,
        }
    }

    /// One callback: what was told since the last, then the buffer, then the voices heard at its end. Don't wait for a
    /// lock: held by the frame loop, it would stall the audio; what is missed is heard, or shown, next time.
    pub fn fill(&mut self, out: &mut [f32], channels: usize) {
        #[cfg(test)]
        {
            *self.shared.heard_on.lock().unwrap() = Some(std::thread::current().id());
        }
        let news = match self.shared.told.try_lock() {
            Ok(told) if told.version != self.version => Some(*told),
            _ => None,
        };
        if let Some(told) = news {
            self.version = told.version;
            let missed = (told.fired - self.fired).min(KEPT as u64);
            for i in told.fired - missed..told.fired {
                if let Some((shot, level)) = told.shots[i as usize % KEPT] {
                    self.graph.fire(shot, level);
                }
            }
            if told.beats != self.beats {
                self.graph.beat();
            }
            (self.beats, self.fired) = (told.beats, told.fired);
            self.graph.play(&told.scene);
        }
        self.graph.fill(out, channels);
        if let Ok(mut voices) = self.shared.voices.try_lock() {
            self.graph.voices(&mut voices);
            voices.version = self.version;
        }
    }
}
