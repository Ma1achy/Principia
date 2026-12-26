//! One line voiced by one instrument: the demo's `makeVoice`, node for node.
//!
//! ```text
//! a + Σ unison·umix + b·mix ─ lvl ─ formants ∥ or low-pass or nothing ─┐
//!       ↑ b·depth (fm)                        noise ─ band-pass ─ breath ┴ tremolo ─ gain ─ pan
//! ```

use super::dsp::{along, panned, wrap, Filter, Mono, Param, Pass, Waves, BLOCK};
use super::recipes::Recipe;

/// What every voice shares in a block.
pub struct Shared<'a> {
    pub waves: &'a Waves,
    pub rate: f32,
    /// A block's length in seconds.
    pub dt: f32,
    /// The time at the block's end, for the slow oscillators: one a rate, in step across the voices.
    pub time: f64,
    pub noise: &'a Mono,
    /// The Doppler shift at the block's end, in cents.
    pub cents: f32,
}

impl Shared<'_> {
    /// The slow oscillator at `hz`.
    #[inline]
    fn slow(&self, hz: f32) -> f32 {
        let turns = self.time * f64::from(hz);
        self.waves.sine((turns - libm::floor(turns)) as f32)
    }
}

const UNISON: usize = 5;
const FORMANTS: usize = 3;

/// `2^(c/1200)`.
#[inline]
fn bend(cents: f32) -> f32 {
    libm::exp2f(cents / 1200.0)
}

/// What a block of a voice starts from, the last one's end.
#[derive(Clone, Copy, Debug, Default)]
struct Ends {
    a: f32,
    b: f32,
    /// The FM depth, in cycles a frame.
    depth: f32,
    tremolo: f32,
    pan: [f32; 2],
}

/// A voice.
#[derive(Clone, Debug)]
pub struct Voice {
    recipe: &'static Recipe,
    waves: [usize; 2],
    /// Whether it follows a line.
    pub on: bool,
    /// Its line, in Hz.
    pub hz: f32,
    /// Its line when it last sounded.
    pub sounded: f32,
    pub level: f32,
    /// How often it was struck, and how often its envelopes were started.
    pub strikes: u32,
    pub notes: u32,
    /// The gain it goes out at.
    pub gain: Param,
    pan: Param,
    /// The pitch of `a`: the line's, `oct` octaves away.
    pitch: Param,
    cutoff: Param,
    depth: Param,
    phase: [f32; 2],
    unison: [f32; UNISON],
    /// Each unison copy's frequency over `a`'s, and `b`'s.
    spread: [f32; UNISON],
    ratio: f32,
    low: Filter,
    formants: [Filter; FORMANTS],
    air: Filter,
    /// None before its first block.
    ends: Option<Ends>,
}

impl Voice {
    pub fn new(recipe: &'static Recipe, waves: &Waves, rate: f32) -> Self {
        let mut formants = [Filter::default(); FORMANTS];
        for (f, [hz, q]) in formants.iter_mut().zip(recipe.formant) {
            f.tune(Pass::Band, *hz, *q, rate);
        }
        let mut spread = [1.0; UNISON];
        for (s, cents) in spread.iter_mut().zip(recipe.unison) {
            *s = bend(*cents);
        }
        Voice {
            recipe,
            waves: [
                waves.index(recipe.a),
                waves.index(recipe.b.unwrap_or(recipe.a)),
            ],
            on: false,
            hz: 220.0,
            sounded: 0.0,
            level: 0.0,
            strikes: 0,
            notes: 0,
            gain: Param::at(0.0),
            pan: Param::at(0.0),
            pitch: Param::at(220.0),
            cutoff: Param::at(350.0),
            depth: Param::at(0.0),
            phase: [0.0; 2],
            unison: [0.0; UNISON],
            spread,
            ratio: recipe.ratio * bend(recipe.det),
            low: Filter::default(),
            formants,
            air: Filter::default(),
            ends: None,
        }
    }

    pub fn struck(&self) -> bool {
        self.recipe.strike.is_some()
    }

    fn sound_at(&self) -> f32 {
        self.hz * libm::exp2f(self.recipe.oct as f32)
    }

    /// Takes the line at `hz`, silent until then: its pitch set at once, and its envelopes started.
    pub fn begin(&mut self, hz: f32, dt: f32) {
        self.hz = hz;
        self.phase = [0.0; 2];
        self.unison = [0.0; UNISON];
        self.low.clear();
        self.air.clear();
        self.formants.iter_mut().for_each(Filter::clear);
        self.ends = None;
        let x = self.sound_at();
        self.pitch = Param::at(x);
        if let (Some(lp), None) = (self.recipe.lp, self.recipe.fenv) {
            self.cutoff = Param::at(top(x * lp));
        }
        if let (Some(fm), None) = (self.recipe.fm, self.recipe.fmenv) {
            self.depth = Param::at(x * fm);
        }
        self.start_envelopes(dt);
    }

    /// Glides to `hz` at the time constant `tau`.
    pub fn glide(&mut self, hz: f32, tau: f32, dt: f32) {
        self.hz = hz;
        let x = self.sound_at();
        let tau = tau.max(self.recipe.glide);
        self.pitch.to(x, tau, dt);
        if let (Some(lp), None) = (self.recipe.lp, self.recipe.fenv) {
            self.cutoff.to(top(x * lp), tau, dt);
        }
        if let (Some(fm), None) = (self.recipe.fm, self.recipe.fmenv) {
            self.depth.to(x * fm, tau, dt);
        }
    }

    /// A note event: the envelopes start again, the gain left alone.
    pub fn note(&mut self, dt: f32) {
        self.notes += 1;
        self.start_envelopes(dt);
    }

    fn start_envelopes(&mut self, dt: f32) {
        let x = self.sound_at();
        if let (Some([from, to, tau]), Some(_)) = (self.recipe.fenv, self.recipe.lp) {
            self.cutoff.value = top(x * from);
            self.cutoff.to(top(x * to), tau, dt);
        }
        if let (Some([from, to, tau]), Some(_)) = (self.recipe.fmenv, self.recipe.fm) {
            self.depth.value = x * from;
            self.depth.to(x * to, tau, dt);
        }
    }

    /// To `level` at `tau`, or the attack's; a struck voice's level moves only as it is struck.
    pub fn set_level(&mut self, level: f32, tau: f32, dt: f32) {
        self.level = level;
        if !self.struck() {
            self.gain.to(level, tau.max(self.recipe.att / 3.0), dt);
        }
    }

    /// Strikes it at `level`. It rings down to a held part of the level, never to nothing: a voice that died away would
    /// leave its line unheard, and one struck again by a clock would sound as a loop.
    pub fn strike(&mut self, level: f32, dt: f32) {
        let Some(strike) = self.recipe.strike else {
            return self.set_level(level, 0.02, dt);
        };
        self.strikes += 1;
        self.level = level;
        self.gain.to(level, 0.004, dt);
        self.gain
            .then(0.02, level * self.recipe.sus, strike / 3.0, dt);
    }

    /// Lets it sound again on a beat, at its level.
    pub fn beat(&mut self, dt: f32) {
        if self.struck() {
            self.strike(self.level, dt);
        } else if self.recipe.retrig {
            self.note(dt);
        }
    }

    /// Sounds it again at `level` where its line has moved by more than a quarter-tone since it last sounded.
    pub fn moved(&mut self, level: f32, dt: f32) {
        let far = libm::fabsf(libm::log2f(self.hz / self.sounded)) > 1.0 / 48.0;
        if far && self.struck() {
            self.strike(level, dt);
        } else if far && self.recipe.retrig {
            self.note(dt);
        }
        if far {
            self.sounded = self.hz;
        }
    }

    pub fn silence(&mut self, tau: f32, dt: f32) {
        self.level = 0.0;
        self.on = false;
        self.gain.to(0.0, tau, dt);
    }

    /// What is heard of it with the Doppler shift `cents`: its pitch in Hz, as its line glides and in its instrument's
    /// octave, and its gain in each ear. The instrument's own vibrato and tremolo, which sway about these, are left out.
    pub fn heard(&self, cents: f32) -> (f32, [f32; 2]) {
        let gain = self.gain.value;
        let ears = panned(self.pan.value).map(|p| p * gain);
        (self.pitch.value * bend(cents), ears)
    }

    pub fn set_pan(&mut self, pan: f32, tau: f32, dt: f32) {
        self.pan.to(pan, tau, dt);
    }

    /// Adds its next block to `out`, at the gain going from `bus.0` to `bus.1`.
    pub fn render(&mut self, shared: &Shared<'_>, bus: (f32, f32), out: &mut [Mono; 2]) {
        if self.gain.silent() {
            return;
        }
        let r = self.recipe;
        let (g0, g1) = self.gain.advance();
        let (_, x) = self.pitch.advance();
        let (_, depth) = self.depth.advance();
        let (_, cutoff) = self.cutoff.advance();
        self.pan.advance();

        let vibrato = r.vib.map_or(0.0, |[hz, cents]| cents * shared.slow(hz));
        let bent = bend(vibrato + shared.cents) / shared.rate;
        let own = r
            .bvib
            .map_or(1.0, |[hz, cents]| bend(cents * shared.slow(hz)));
        let to = Ends {
            a: (x * bent).min(0.5),
            b: (x * self.ratio * own * bent).min(0.5),
            depth: depth * bent,
            tremolo: r
                .trem
                .map_or(1.0, |[hz, d]| 1.0 - d / 2.0 + d / 2.0 * shared.slow(hz)),
            pan: panned(self.pan.value),
        };
        let from = self.ends.replace(to).unwrap_or(to);

        let mut sum = [0.0f32; BLOCK];
        if !r.osc_off {
            self.oscillators(shared, from, to, &mut sum);
        }
        if !r.formant.is_empty() {
            for s in &mut sum {
                let x = *s;
                *s = 0.0;
                for f in &mut self.formants[..r.formant.len()] {
                    *s += f.run(x);
                }
            }
        } else if r.lp.is_some() {
            let swept = r
                .fsweep
                .map_or(0.0, |[hz, depth]| x * depth * shared.slow(hz));
            self.low.tune(Pass::Low, cutoff + swept, r.q, shared.rate);
            for s in &mut sum {
                *s = self.low.run(*s);
            }
        }
        if let Some(breath) = r.breath {
            self.air.tune(Pass::Band, x, r.breath_q, shared.rate);
            for (s, n) in sum.iter_mut().zip(shared.noise) {
                *s += breath * self.air.run(*n);
            }
        }
        let gains = |e: Ends, g: f32| e.pan.map(|p| p * e.tremolo * g);
        let (start, end) = (gains(from, g0 * bus.0), gains(to, g1 * bus.1));
        for ((out, start), end) in out.iter_mut().zip(start).zip(end) {
            for (i, (y, s)) in out.iter_mut().zip(&sum).enumerate() {
                *y += s * (start + (end - start) * along(i));
            }
        }
    }

    /// `a`, its unison copies and `b`, summed at the instrument's level into `sum`.
    fn oscillators(&mut self, shared: &Shared<'_>, from: Ends, to: Ends, sum: &mut Mono) {
        let r = self.recipe;
        let read = |wave: usize, cycles: f32| {
            shared
                .waves
                .table(wave)
                .at(cycles * shared.rate, shared.rate)
        };
        let a = read(self.waves[0], to.a);
        let b = r.b.map(|_| read(self.waves[1], to.b));
        for (i, s) in sum.iter_mut().enumerate() {
            let u = along(i);
            let mut step = from.a + (to.a - from.a) * u;
            let mut y = 0.0;
            if let Some(b) = b {
                let x = b.sample(self.phase[1]);
                self.phase[1] = wrap(self.phase[1] + from.b + (to.b - from.b) * u);
                if r.fm.is_some() {
                    step += x * (from.depth + (to.depth - from.depth) * u);
                } else {
                    y += x * r.mix;
                }
            }
            y += a.sample(self.phase[0]);
            self.phase[0] = wrap(self.phase[0] + step.clamp(-0.5, 0.5));
            *s = y * r.lvl;
        }
        for (phase, spread) in self.unison.iter_mut().zip(self.spread).take(r.unison.len()) {
            let (from, to) = (from.a * spread, to.a * spread);
            for (i, s) in sum.iter_mut().enumerate() {
                *s += a.sample(*phase) * r.umix * r.lvl;
                *phase = wrap(*phase + from + (to - from) * along(i));
            }
        }
    }
}

/// The low-pass is held under 18 kHz.
fn top(hz: f32) -> f32 {
    hz.min(18_000.0)
}
