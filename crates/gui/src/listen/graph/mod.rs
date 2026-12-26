//! Listen's synthesis graph (`principia_listen.md` §5, §8, §9), transcribed from the demo's Web Audio nodes: the one
//! source of Listen's samples, natively and in the browser.
//!
//! ```text
//! chords (banks) ┐                                       ┌──────────────┐
//! follow voices ─┴ volume ─┬ crush ─ width ─┬────────────┴ compressor ─ out
//!                   events ┘                └ room ─ wet ┘
//! ```
//!
//! It is computed [`dsp::BLOCK`] frames at a time and handed out in whatever buffers the platform asks for, so a render
//! with no device gives the device's samples. Everything it plays with is made when it is: [`Graph::play`],
//! [`Graph::beat`], [`Graph::fire`] and [`Graph::fill`] allocate nothing, since they run in the audio callback.

pub mod dsp;
pub mod press;
pub mod recipes;
pub mod room;
pub mod scene;
pub mod shots;
pub mod voice;

use dsp::{along, Mono, Param, Random, Waves, BLOCK};
use press::Press;
use recipes::Instrument;
use room::Room;
use scene::{Lines, Play, Scene, Voices, LINES};
use shots::{Shot, Shots};
use voice::{Shared, Voice};

/// The follow track's voices.
pub const TRACKED: usize = 32;
/// The chords that sound at once: one, and those it is crossing over from.
pub const BANKS: usize = 8;

/// A line glides at this time constant, in seconds, and a new one comes in at twice it.
const GLIDE: f32 = 0.035;
/// The volume's time constant,
const VOLUME: f32 = 0.05;
/// the follow track's as its run ends or the sound goes off,
const HUSH: f32 = 0.04;
/// and as another instrument takes over.
const HAND_OVER: f32 = 0.03;

/// A whole run's chord: a voice a line, crossed over to as one.
pub struct Bank {
    pub gain: Param,
    pub voices: Vec<Voice>,
    /// The blocks left before it stops, once it is left.
    left: Option<u32>,
}

/// The standing voices of the follow track.
pub struct Track {
    pub instrument: Instrument,
    pub gain: Param,
    pub voices: Vec<Voice>,
    left: Option<u32>,
}

impl Track {
    fn sounds(&self) -> bool {
        self.voices.iter().any(|v| v.on)
    }
}

/// The graph.
pub struct Graph {
    rate: f32,
    /// A block's length, in seconds.
    dt: f32,
    blocks: u64,
    waves: Waves,
    /// Two seconds of white noise, played over and over.
    noise: Vec<f32>,
    pub banks: Vec<Bank>,
    /// The chord sounding or waiting, by its serial, and the scene of one that waits for a bank.
    chord: Option<u32>,
    waiting: Option<Scene>,
    /// The track being played, the last, and the one it took over from.
    pub tracks: [Track; 2],
    pub shots: Shots,
    volume: Param,
    cents: Param,
    bits: u8,
    width: Param,
    wet: Param,
    room: Room,
    press: Press,
    block: [Mono; 2],
    /// The frames of `block` handed out.
    given: usize,
}

impl Graph {
    pub fn new(rate: f32) -> Self {
        let waves = Waves::new();
        let mut random = Random::seeded(0x9e37_79b9);
        let instrument = Instrument::default();
        let voices = |n: usize| -> Vec<Voice> {
            (0..n)
                .map(|_| Voice::new(instrument.recipe(), &waves, rate))
                .collect()
        };
        let track = || Track {
            instrument,
            gain: Param::at(0.0),
            voices: voices(TRACKED),
            left: Some(0),
        };
        Graph {
            rate,
            dt: BLOCK as f32 / rate,
            blocks: 0,
            noise: (0..2 * rate as usize)
                .map(|_| random.noise() as f32)
                .collect(),
            banks: (0..BANKS)
                .map(|_| Bank {
                    gain: Param::at(0.0),
                    voices: Vec::with_capacity(LINES),
                    left: Some(0),
                })
                .collect(),
            chord: None,
            waiting: None,
            tracks: [
                track(),
                Track {
                    gain: Param::at(1.0),
                    left: None,
                    ..track()
                },
            ],
            shots: Shots::new(Random::seeded(0x2545_f491)),
            volume: Param::at(0.0),
            cents: Param::at(0.0),
            bits: 16,
            width: Param::at(1.0),
            wet: Param::at(0.0),
            room: Room::new(rate, &mut Random::seeded(0x7f4a_7c15)),
            press: Press::new(rate),
            block: [[0.0; BLOCK]; 2],
            given: BLOCK,
            waves,
        }
    }

    /// Takes `scene`: the lines, how they are voiced, the volume and the effects.
    pub fn play(&mut self, scene: &Scene) {
        let dt = self.dt;
        self.volume.to(scene.volume, VOLUME, dt);
        self.wet.to(scene.effects.wet, 0.15, dt);
        self.cents.to(scene.effects.cents, 0.08, dt);
        self.width.to(scene.effects.width, 0.1, dt);
        self.bits = scene.effects.bits;
        match scene.play {
            Play::Chord { serial, .. } => {
                self.hush();
                if self.chord != Some(serial) {
                    self.chord = Some(serial);
                    self.leave_chords(scene.fade);
                    self.waiting = Some(*scene);
                    self.begin_waiting();
                }
            }
            Play::Follow => {
                self.leave_chord(scene.fade);
                self.follow(scene.instrument, &scene.lines);
            }
            Play::Nothing => {
                self.leave_chord(scene.fade);
                self.hush();
            }
        }
    }

    /// Lets the follow track sound again at its lines: a struck voice is struck, a retriggered one starts its envelopes.
    pub fn beat(&mut self) {
        for v in self.tracks[1].voices.iter_mut().filter(|v| v.on) {
            v.beat(self.dt);
        }
    }

    /// Sounds an event at `level`.
    pub fn fire(&mut self, shot: Shot, level: f32) {
        self.shots.fire(shot, level, self.rate, self.dt);
    }

    fn hush(&mut self) {
        for v in self.tracks[1].voices.iter_mut().filter(|v| v.on) {
            v.silence(HUSH, self.dt);
        }
    }

    fn leave_chord(&mut self, fade: f32) {
        self.waiting = None;
        if self.chord.take().is_some() {
            self.leave_chords(fade);
        }
    }

    /// Fades out every chord not fading already, at a third of the cross-fade, and stops it after six of them.
    fn leave_chords(&mut self, fade: f32) {
        let tau = fade / 3.0;
        for bank in self.banks.iter_mut().filter(|b| b.left.is_none()) {
            bank.gain.to(0.0, tau, self.dt);
            bank.left = Some(libm::ceilf(6.0 * tau / self.dt) as u32);
        }
    }

    /// Begins the chord that waits, if a bank is free. With every bank fading, the newest chord waits for one: cutting a
    /// bank short to make room would click.
    fn begin_waiting(&mut self) {
        let Some(scene) = &self.waiting else { return };
        let Some(bank) = self.banks.iter_mut().find(|b| b.left == Some(0)) else {
            return;
        };
        let Play::Chord { loud, .. } = scene.play else {
            return;
        };
        let (dt, recipe) = (self.dt, scene.instrument.recipe());
        bank.left = None;
        bank.gain = Param::at(0.0);
        bank.gain.to(loud, scene.fade / 3.0, dt);
        bank.voices.clear();
        for (hz, level, pan) in scene.lines.iter() {
            let mut v = Voice::new(recipe, &self.waves, self.rate);
            v.on = true;
            v.begin(hz, dt);
            v.set_pan(pan, 0.001, dt);
            if v.struck() {
                v.strike(level, dt);
            } else {
                v.set_level(level, 0.01, dt);
            }
            bank.voices.push(v);
        }
        self.waiting = None;
    }

    /// Partial tracking: each sounding voice glides to the nearest line within a semitone, or fades out; each line left
    /// takes a silent voice. So a line that drifts is one voice gliding, never a run of attacks.
    fn follow(&mut self, instrument: Instrument, lines: &Lines) {
        let (dt, rate) = (self.dt, self.rate);
        if self.tracks[1].instrument != instrument {
            self.tracks.swap(0, 1);
            let [old, new] = &mut self.tracks;
            old.gain.to(0.0, HAND_OVER, dt);
            old.left = Some(libm::ceilf(0.2 / dt) as u32);
            new.instrument = instrument;
            new.gain = Param::at(1.0);
            new.left = None;
            for v in &mut new.voices {
                *v = Voice::new(instrument.recipe(), &self.waves, rate);
            }
        }
        let voices = &mut self.tracks[1].voices;
        let mut taken = [false; LINES];
        for v in voices.iter_mut().filter(|v| v.on) {
            let mut nearest: Option<(usize, f32)> = None;
            for (i, (hz, ..)) in lines.iter().enumerate() {
                let d = libm::fabsf(libm::log2f(hz / v.hz));
                if !taken[i] && d < nearest.map_or(1.0 / 12.0, |n| n.1) {
                    nearest = Some((i, d));
                }
            }
            let Some((i, _)) = nearest else {
                v.silence(GLIDE, dt);
                continue;
            };
            taken[i] = true;
            v.glide(lines.hz[i], GLIDE, dt);
            v.set_pan(lines.pan[i], GLIDE, dt);
            v.set_level(lines.level[i], GLIDE, dt);
            v.moved(lines.level[i], dt);
        }
        for (i, (hz, level, pan)) in lines.iter().enumerate() {
            if taken[i] {
                continue;
            }
            // A voice still fading out is not taken: its pitch would jump while it is heard.
            let Some(v) = voices.iter_mut().find(|v| !v.on && v.gain.value < 1e-3) else {
                return;
            };
            v.on = true;
            v.begin(hz, dt);
            v.sounded = hz;
            v.set_pan(pan, 0.001, dt);
            if v.struck() {
                v.strike(level, dt);
            } else {
                v.set_level(level, 2.0 * GLIDE, dt);
            }
        }
    }

    /// Writes every voice heard now into `out`: both follow tracks' and every chord's, those fading out too, at the
    /// levels they enter the mix with: before the crush, the width, the reverb and the compressor.
    pub fn voices(&self, out: &mut Voices) {
        out.clear(self.blocks);
        let banks = self.banks.iter().map(|b| (&b.gain, &b.voices, b.left));
        let tracks = self.tracks.iter().map(|t| (&t.gain, &t.voices, t.left));
        for (gain, voices, _) in tracks.chain(banks).filter(|b| b.2 != Some(0)) {
            let bus = gain.value * self.volume.value;
            for v in voices {
                let (hz, ears) = v.heard(self.cents.value);
                out.push(hz, ears.map(|x| x * bus));
            }
        }
    }

    /// Whether anything is heard but the room.
    pub fn sounds(&self) -> bool {
        self.banks.iter().any(|b| b.left != Some(0))
            || self.tracks.iter().any(Track::sounds)
            || !self.shots.silent()
    }

    /// The next block.
    fn turn(&mut self) {
        let (rate, dt) = (self.rate, self.dt);
        self.begin_waiting();
        let mut noise = [0.0; BLOCK];
        for (i, n) in noise.iter_mut().enumerate() {
            *n = self.noise[(self.blocks as usize * BLOCK + i) % self.noise.len()];
        }
        self.blocks += 1;
        self.cents.advance();
        let shared = Shared {
            waves: &self.waves,
            rate,
            dt,
            time: (self.blocks * BLOCK as u64) as f64 / f64::from(rate),
            noise: &noise,
            cents: self.cents.value,
        };
        let mut x = [[0.0f32; BLOCK]; 2];
        let sources = self
            .banks
            .iter_mut()
            .map(|b| (&mut b.gain, &mut b.voices, &mut b.left))
            .chain(
                self.tracks
                    .iter_mut()
                    .map(|t| (&mut t.gain, &mut t.voices, &mut t.left)),
            );
        for (gain, voices, left) in sources {
            if *left == Some(0) {
                continue;
            }
            let bus = gain.advance();
            for v in voices.iter_mut() {
                v.render(&shared, bus, &mut x);
            }
            if let Some(left) = left {
                *left -= 1;
            }
        }
        let (v0, v1) = self.volume.advance();
        for ear in &mut x {
            for (i, x) in ear.iter_mut().enumerate() {
                *x *= v0 + (v1 - v0) * along(i);
            }
        }
        self.shots
            .render(&self.waves, &self.noise, rate, dt, &mut x);
        for x in x.iter_mut().flatten() {
            *x = crush(*x, self.bits);
        }
        let (w0, w1) = self.width.advance();
        let [left, right] = &mut x;
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let w = w0 + (w1 - w0) * along(i);
            (*l, *r) = (
                0.5 * ((1.0 + w) * *l + (1.0 - w) * *r),
                0.5 * ((1.0 - w) * *l + (1.0 + w) * *r),
            );
        }
        let (d0, d1) = self.wet.advance();
        let late = self.room.run(&x, d0 > 0.0 || d1 > 0.0);
        for (x, late) in x.iter_mut().zip(&late) {
            for (i, (x, late)) in x.iter_mut().zip(late).enumerate() {
                *x += late * (d0 + (d1 - d0) * along(i));
            }
        }
        self.press.run(&mut x);
        self.block = x;
        self.given = 0;
    }

    /// The next stereo frame.
    #[inline]
    pub fn frame(&mut self) -> [f32; 2] {
        if self.given == BLOCK {
            self.turn();
        }
        let i = self.given;
        self.given += 1;
        [self.block[0][i], self.block[1][i]]
    }

    /// Fills `out`, interleaved at `channels`: one channel hears both ears mixed, and those past the second nothing.
    ///
    /// The compressor holds the sound under 1 but for the odd peak at the loudest settings, and what a device does with
    /// a sample past 1 is its own affair: it is cut off here, as a browser cuts the demo's.
    pub fn fill(&mut self, out: &mut [f32], channels: usize) {
        for frame in out.chunks_mut(channels) {
            let [l, r] = self.frame().map(|x| x.clamp(-1.0, 1.0));
            match frame {
                [one] => *one = 0.5 * (l + r),
                [left, right, rest @ ..] => {
                    (*left, *right) = (l, r);
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
    }
}

/// `x` rounded to `bits` bits through Web Audio's shaper: a curve of 4096 points over `[−1, 1]`, straight between them.
/// At 16 bits the curve is straight, and what is past 1 is still cut off there.
#[inline]
fn crush(x: f32, bits: u8) -> f32 {
    let x = x.clamp(-1.0, 1.0);
    if bits >= 16 {
        return x;
    }
    let q = (1u32 << (bits.max(1) - 1)) as f32;
    // `as i32` rounds towards 0, so the number is made positive first.
    let round = |x: f32| (x + 65_536.5) as i32 as f32 - 65_536.0;
    let point = |i: f32| round((i / 4095.0 * 2.0 - 1.0) * q) / q;
    let at = (x + 1.0) * 0.5 * 4095.0;
    let i = at as i32 as f32;
    let (a, b) = (point(i), point((i + 1.0).min(4095.0)));
    a + (b - a) * (at - i)
}

#[cfg(test)]
impl Graph {
    /// At the volume 1 and `effects` from the start, as the demo's chains are measured.
    pub fn settled(rate: f32, effects: scene::Effects) -> Self {
        let mut graph = Self::new(rate);
        graph.volume = Param::at(1.0);
        graph.wet = Param::at(effects.wet);
        graph.width = Param::at(effects.width);
        graph.bits = effects.bits;
        graph
    }

    /// One voice straight to the ears, as the demo's voices are measured.
    pub fn alone(&mut self, voice: &mut Voice) -> [Mono; 2] {
        let mut noise = [0.0; BLOCK];
        for (i, n) in noise.iter_mut().enumerate() {
            *n = self.noise[(self.blocks as usize * BLOCK + i) % self.noise.len()];
        }
        self.blocks += 1;
        let mut out = [[0.0; BLOCK]; 2];
        let shared = Shared {
            waves: &self.waves,
            rate: self.rate,
            dt: self.dt,
            time: (self.blocks * BLOCK as u64) as f64 / f64::from(self.rate),
            noise: &noise,
            cents: 0.0,
        };
        voice.render(&shared, (1.0, 1.0), &mut out);
        out
    }

    /// Back to its first block, where the noise and the slow oscillators begin.
    pub fn rewind(&mut self) {
        self.blocks = 0;
    }

    /// A voice of this graph, by any recipe of the table's waves.
    pub fn voice(&self, recipe: &'static recipes::Recipe) -> Voice {
        Voice::new(recipe, &self.waves, self.rate)
    }
}
