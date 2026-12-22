//! Listen's sound: the synthesis graph and the platform's audio, `cpal` natively (CoreAudio, WASAPI, ALSA under the
//! `audio` feature) and, in the browser, cpal's WebAudio backend.
//!
//! **The synthesis graph** ([`Synth`]) is a bank of sine voices that tracks partials: a new set of lines takes, for each
//! sounding voice, the nearest line within a semitone and glides to it; a line with no voice takes a silent one and
//! fades in; a voice with no line fades out. So a chord's replacement and the follow track's drift are the same
//! cross-fade, never a retrigger. Every voice's gain and pitch move by one-pole smoothing at the sample rate, so no
//! target change is a step. The callback allocates nothing: the voices, the sine table and the target are fixed arrays,
//! and the control thread hands a new target over a mutex the callback only `try_lock`s.
//!
//! **Don't call `sin` in the callback**: the table's linear interpolation is the sine at 16 bits and costs a lookup.
//! **Don't lock the target blocking in the callback**: a held lock would stall the audio thread; a missed update is
//! read next buffer.

use std::sync::{Arc, Mutex};

use engine::inspector::sonify::Sound;

/// How many lines sound at once: the follow track's 32 voices, doubled for a chord's two sides.
pub const MAX_LINES: usize = 64;

/// The cross-fades (`principia_listen.md` §5, §10), in seconds: to another run,
pub const NEW_RUN: f32 = 0.140;
/// to the same run gone on,
pub const LONGER_RUN: f32 = 0.260;
/// to another setting,
pub const SETTING: f32 = 0.160;
/// to the head's next frame, and in and out of silence at the run's end,
pub const FOLLOW: f32 = 0.120;
/// and from silence as listen comes on.
pub const TURNED_ON: f32 = 0.200;

/// A pitch's glide, its time constant in seconds.
const GLIDE: f32 = 0.035;

/// The lines to sound: pitch in Hz and the gain of each ear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// How many of the arrays are in use.
    pub n: usize,
    pub hz: [f32; MAX_LINES],
    pub left: [f32; MAX_LINES],
    pub right: [f32; MAX_LINES],
    /// The seconds the gains cross over to it in.
    pub fade: f32,
    /// Counts the changes, so the callback reads a target once.
    pub version: u64,
}

impl Default for Target {
    fn default() -> Self {
        Target {
            n: 0,
            hz: [0.0; MAX_LINES],
            left: [0.0; MAX_LINES],
            right: [0.0; MAX_LINES],
            fade: NEW_RUN,
            version: 0,
        }
    }
}

impl Target {
    /// The target of a sound at the master `volume`: each line at its weight × the level × the volume, panned by equal
    /// power.
    pub fn of(sound: &Sound, volume: f64) -> Target {
        let mut t = Target::default();
        for line in sound.lines.iter().take(MAX_LINES) {
            let gain = (line.weight * sound.level * volume) as f32;
            let angle = (line.pan.clamp(-1.0, 1.0) + 1.0) * core::f64::consts::FRAC_PI_4;
            t.hz[t.n] = line.hz as f32;
            t.left[t.n] = gain * libm::cos(angle) as f32;
            t.right[t.n] = gain * libm::sin(angle) as f32;
            t.n += 1;
        }
        t
    }

    /// Whether the two sound the same, whatever their fades and versions.
    pub fn same(&self, other: &Target) -> bool {
        self.n == other.n
            && self.hz[..self.n] == other.hz[..other.n]
            && self.left[..self.n] == other.left[..other.n]
            && self.right[..self.n] == other.right[..other.n]
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    phase: f32,
    hz: f32,
    left: f32,
    right: f32,
    target_hz: f32,
    target_left: f32,
    target_right: f32,
}

impl Voice {
    fn silent(&self) -> bool {
        self.target_left == 0.0 && self.target_right == 0.0 && self.left < 1e-5 && self.right < 1e-5
    }
}

/// The sine table's size, a power of two.
const TABLE: usize = 4096;

/// The synthesis graph: sine voices tracking the target's lines.
pub struct Synth {
    rate: f32,
    voices: [Voice; MAX_LINES],
    table: Box<[f32; TABLE + 1]>,
    /// The one-pole coefficients per sample for the gain and the pitch; 1 is no smoothing.
    gain_step: f32,
    glide_step: f32,
}

impl Synth {
    /// The graph at `rate` Hz.
    pub fn new(rate: f32) -> Self {
        let mut table = Box::new([0.0f32; TABLE + 1]);
        for (i, v) in table.iter_mut().enumerate() {
            *v = libm::sin(2.0 * core::f64::consts::PI * i as f64 / TABLE as f64) as f32;
        }
        let mut s = Synth {
            rate,
            voices: [Voice::default(); MAX_LINES],
            table,
            gain_step: 1.0,
            glide_step: 1.0,
        };
        s.smooth(NEW_RUN / 3.0, GLIDE);
        s
    }

    /// The time constants, in seconds; 0 steps at once (what a click is).
    pub fn smooth(&mut self, gain: f32, glide: f32) {
        let step = |tau: f32| {
            if tau <= 0.0 {
                1.0
            } else {
                1.0 - libm::expf(-1.0 / (self.rate * tau))
            }
        };
        self.gain_step = step(gain);
        self.glide_step = step(glide);
    }

    /// Takes `target`: each sounding voice goes to the nearest unused line within a semitone, each line left takes the
    /// first silent voice, and a voice with none fades out (§5). A line with no silent voice is not voiced.
    #[allow(clippy::needless_range_loop)]
    pub fn set_target(&mut self, target: &Target) {
        let mut claimed = [false; MAX_LINES];
        for v in self.voices.iter_mut() {
            v.target_left = 0.0;
            v.target_right = 0.0;
        }
        for i in 0..self.voices.len() {
            if self.voices[i].silent() {
                continue;
            }
            let mut best: Option<(usize, f32)> = None;
            for j in 0..target.n {
                if claimed[j] {
                    continue;
                }
                let d = libm::fabsf(libm::log2f(
                    target.hz[j] / self.voices[i].target_hz.max(1e-3),
                ));
                if d < 1.0 / 12.0 && best.is_none_or(|(_, e)| d < e) {
                    best = Some((j, d));
                }
            }
            if let Some((j, _)) = best {
                claimed[j] = true;
                let v = &mut self.voices[i];
                v.target_hz = target.hz[j];
                v.target_left = target.left[j];
                v.target_right = target.right[j];
            }
        }
        for j in 0..target.n {
            if claimed[j] {
                continue;
            }
            if let Some(v) = self.voices.iter_mut().find(|v| v.silent()) {
                v.hz = target.hz[j];
                v.target_hz = target.hz[j];
                v.target_left = target.left[j];
                v.target_right = target.right[j];
            }
        }
    }

    /// The next stereo frame.
    #[inline]
    pub fn frame(&mut self) -> (f32, f32) {
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for v in self.voices.iter_mut() {
            v.left += (v.target_left - v.left) * self.gain_step;
            v.right += (v.target_right - v.right) * self.gain_step;
            if v.left < 1e-7 && v.right < 1e-7 && v.target_left == 0.0 && v.target_right == 0.0 {
                continue;
            }
            v.hz += (v.target_hz - v.hz) * self.glide_step;
            v.phase += v.hz / self.rate;
            v.phase -= libm::floorf(v.phase);
            let x = v.phase * TABLE as f32;
            let i = x as usize;
            let frac = x - i as f32;
            let s = self.table[i] + (self.table[i + 1] - self.table[i]) * frac;
            l += s * v.left;
            r += s * v.right;
        }
        (l, r)
    }

    /// Fills `out`, interleaved at `channels`, the stereo frame mixed down to one channel and the others silent.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        for frame in out.chunks_mut(channels) {
            let (l, r) = self.frame();
            match frame.len() {
                1 => frame[0] = 0.5 * (l + r),
                _ => {
                    frame[0] = l;
                    frame[1] = r;
                    for x in &mut frame[2..] {
                        *x = 0.0;
                    }
                }
            }
        }
    }
}

/// The target the control thread writes and the audio callback reads.
#[derive(Default)]
pub struct Shared {
    target: Mutex<Target>,
}

impl Shared {
    /// Hands over a new target.
    pub fn set(&self, target: Target) {
        if let Ok(mut t) = self.target.lock() {
            let version = t.version + 1;
            *t = Target { version, ..target };
        }
    }

    /// The target if its version is not `seen` and the lock is free; never blocks.
    pub fn read(&self, seen: u64) -> Option<Target> {
        let t = self.target.try_lock().ok()?;
        (t.version != seen).then_some(*t)
    }
}

/// The audio the callback runs: reads the shared target, renders.
pub struct Voicer {
    synth: Synth,
    seen: u64,
    shared: Arc<Shared>,
}

impl Voicer {
    pub fn new(rate: f32, shared: Arc<Shared>) -> Self {
        Voicer {
            synth: Synth::new(rate),
            seen: 0,
            shared,
        }
    }

    /// One callback: the newest target, then the buffer.
    pub fn fill(&mut self, out: &mut [f32], channels: usize) {
        if let Some(t) = self.shared.read(self.seen) {
            self.seen = t.version;
            // Three time constants are the fade.
            self.synth.smooth(t.fade / 3.0, GLIDE);
            self.synth.set_target(&t);
        }
        self.synth.render(out, channels);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The platform's audio
// ---------------------------------------------------------------------------------------------------------------

/// An open output: the stream, kept alive, and the device's name.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    target_arch = "wasm32",
    feature = "audio"
))]
pub struct Output {
    _stream: cpal::Stream,
    pub name: String,
}

#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    target_arch = "wasm32",
    feature = "audio"
))]
impl Output {
    /// Opens the default output and plays `shared`'s target through it; an error as a line for the window.
    pub fn open(shared: Arc<Shared>) -> Result<Output, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "no audio output device".to_string())?;
        let config = device
            .default_output_config()
            .map_err(|e| format!("audio config: {e}"))?;
        let channels = usize::from(config.channels());
        let rate = config.sample_rate() as f32;
        let mut voicer = Voicer::new(rate, shared);
        let err = |e: cpal::Error| eprintln!("audio stream: {e}");
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config.config(),
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| voicer.fill(data, channels),
                err,
                None,
            ),
            other => return Err(format!("audio sample format {other} is not supported")),
        }
        .map_err(|e| format!("audio stream: {e}"))?;
        stream.play().map_err(|e| format!("audio start: {e}"))?;
        let name = device
            .id()
            .map(|d| d.to_string())
            .unwrap_or_else(|_| "default output".into());
        Ok(Output {
            _stream: stream,
            name,
        })
    }
}
