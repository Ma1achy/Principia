//! Listen in the app (`principia_listen.md` §5's chord and §14's output): the hovered IC's run is analysed off the frame
//! loop (`engine::inspector::sonify`), its lines are voiced by one synthesis graph, and the graph's samples go to the
//! platform's audio: `cpal` natively (CoreAudio, WASAPI, ALSA under the `audio` feature) and, in the browser, cpal's
//! WebAudio backend.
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

use engine::contract::sim_config::SimConfig;
use engine::inspector::sonify::{self, Branch, Listening, Run, Settings, Sound};

/// How many lines sound at once: the follow track's 32 voices, doubled for a chord's two sides.
pub const MAX_LINES: usize = 64;

/// The lines to sound: pitch in Hz and the gain of each ear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// How many of the arrays are in use.
    pub n: usize,
    pub hz: [f32; MAX_LINES],
    pub left: [f32; MAX_LINES],
    pub right: [f32; MAX_LINES],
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

    /// Whether the two sound the same, whatever their version.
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
    /// The graph at `rate` Hz: gains reached at a time constant of 40 ms (a third of a 120 ms cross-fade), pitches at
    /// 35 ms.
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
        s.smooth(0.040, 0.035);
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

// ---------------------------------------------------------------------------------------------------------------
// The analysis worker and the readout
// ---------------------------------------------------------------------------------------------------------------

/// What one hover's run came to.
#[derive(Clone, Debug)]
pub struct Analysed {
    pub listening: Listening,
    pub run_end: f64,
    /// The spectrogram of the follow track, drawn once per analysis.
    pub spectrogram: eframe::egui::ColorImage,
}

/// A request: the key it is computed under, the figure point, the settings.
#[derive(Clone)]
struct Job {
    sim: SimConfig,
    at: [f64; 2],
    settings: Settings,
    /// How far the run goes, in time units.
    horizon: f64,
}

fn analyse(job: &Job) -> Result<Analysed, String> {
    let mut sim = job.sim.clone();
    sim.horizon.t = job.horizon;
    let run = Run::at(&sim, job.at).map_err(|e| e.0)?;
    let end = run.t_end();
    let listening = Listening::of(&run, &job.settings);
    let spectrogram = crate::listen_view::spectrogram(&listening);
    Ok(Analysed {
        listening,
        run_end: end,
        spectrogram,
    })
}

/// Where the analysis runs: a thread natively, the caller's thread in the browser, which has none.
enum Worker {
    #[cfg(not(target_arch = "wasm32"))]
    Thread {
        jobs: std::sync::mpsc::Sender<Job>,
        done: std::sync::mpsc::Receiver<Result<Analysed, String>>,
    },
    #[cfg(target_arch = "wasm32")]
    Inline(Option<Result<Analysed, String>>),
}

impl Worker {
    #[cfg(not(target_arch = "wasm32"))]
    fn new() -> Self {
        let (jobs, rx) = std::sync::mpsc::channel::<Job>();
        let (tx, done) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("listen analysis".into())
            .spawn(move || {
                // Only the newest request: a hover that moved on is not worth computing.
                while let Ok(mut job) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        job = newer;
                    }
                    if tx.send(analyse(&job)).is_err() {
                        break;
                    }
                }
            })
            .expect("the listen worker");
        Worker::Thread { jobs, done }
    }

    #[cfg(target_arch = "wasm32")]
    fn new() -> Self {
        Worker::Inline(None)
    }

    fn submit(&mut self, job: Job) {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Worker::Thread { jobs, .. } => {
                let _ = jobs.send(job);
            }
            #[cfg(target_arch = "wasm32")]
            Worker::Inline(slot) => *slot = Some(analyse(&job)),
        }
    }

    fn poll(&mut self) -> Option<Result<Analysed, String>> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Worker::Thread { done, .. } => done.try_iter().last(),
            #[cfg(target_arch = "wasm32")]
            Worker::Inline(slot) => slot.take(),
        }
    }
}

/// Listen's state in the app.
pub struct Listen {
    worker: Worker,
    shared: Arc<Shared>,
    #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32",
        feature = "audio"
    ))]
    output: Option<Result<Output, String>>,
    asked: Option<(SimConfig, [f64; 2], Settings, f64)>,
    pending: bool,
    pub settings: Settings,
    pub volume: f64,
    /// How far the run goes, in time units: 20, 60, 150 or 400.
    pub horizon: f64,
    /// Puts the controls above the readouts and the plots (a capture's step, which has no scrolling).
    pub controls_first: bool,
    pub(crate) analysed: Option<Analysed>,
    /// Counts the analyses that landed, so the spectrogram's texture is rebuilt once per analysis.
    pub(crate) generation: u64,
    pub(crate) texture: Option<(u64, eframe::egui::TextureHandle)>,
    failure: Option<String>,
    on: bool,
    last: Target,
}

impl Default for Listen {
    fn default() -> Self {
        Self::new()
    }
}

impl Listen {
    pub fn new() -> Self {
        Listen {
            worker: Worker::new(),
            shared: Arc::new(Shared::default()),
            #[cfg(any(
                target_os = "macos",
                target_os = "windows",
                target_arch = "wasm32",
                feature = "audio"
            ))]
            output: None,
            asked: None,
            pending: false,
            settings: Settings::default(),
            volume: 0.6,
            horizon: 60.0,
            controls_first: false,
            analysed: None,
            generation: 0,
            texture: None,
            failure: None,
            on: false,
            last: Target::default(),
        }
    }

    /// Whether Listen is sounding.
    pub fn on(&self) -> bool {
        self.on
    }

    /// Whether an analysis is under way, so the app draws on until it lands.
    pub fn busy(&self) -> bool {
        self.pending
    }

    /// One frame: `on` is the Trajectory panel's listen toggle, `at` the cursor's figure point, `head` the playhead's
    /// time while the trace plays or scrubs. A new hover point is asked of the worker, whose answer replaces the sound
    /// when it lands; nothing re-triggers per pixel.
    pub fn update(&mut self, on: bool, at: Option<[f64; 2]>, sim: &SimConfig, head: Option<f64>) {
        if on && !self.on {
            self.open_output();
        }
        self.on = on;
        if !on {
            self.silence();
            return;
        }
        if let Some(at) = at {
            let key = sim.keyed();
            let same = self.asked.as_ref().is_some_and(|(s, a, set, h)| {
                *s == key && *a == at && *set == self.settings && *h == self.horizon
            });
            if !same {
                self.asked = Some((key, at, self.settings, self.horizon));
                self.pending = true;
                self.worker.submit(Job {
                    sim: sim.clone(),
                    at,
                    settings: self.settings,
                    horizon: self.horizon,
                });
            }
        }
        if let Some(result) = self.worker.poll() {
            self.pending = false;
            match result {
                Ok(a) => {
                    self.analysed = Some(a);
                    self.generation += 1;
                    self.failure = None;
                }
                Err(e) => self.failure = Some(e),
            }
        }
        let sound = self.analysed.as_ref().map_or_else(
            || Sound {
                lines: vec![],
                level: 0.0,
                entropy: 0.0,
            },
            |a| a.listening.sound(head),
        );
        let target = Target::of(&sound, self.volume);
        if !target.same(&self.last) {
            self.last = target;
            self.shared.set(target);
        }
    }

    fn silence(&mut self) {
        if self.last.n != 0 {
            self.last = Target::default();
            self.shared.set(Target::default());
        }
    }

    #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32",
        feature = "audio"
    ))]
    fn open_output(&mut self) {
        if !matches!(self.output, Some(Ok(_))) {
            self.output = Some(Output::open(self.shared.clone()));
        }
    }

    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32",
        feature = "audio"
    )))]
    fn open_output(&mut self) {}

    /// What sounds now, with no head: the whole run's chord.
    pub fn last_sound(&self) -> Sound {
        self.analysed.as_ref().map_or_else(
            || Sound {
                lines: vec![],
                level: 0.0,
                entropy: 0.0,
            },
            |a| a.listening.sound(None),
        )
    }

    /// Where the sound goes.
    pub fn output_line(&self) -> String {
        #[cfg(any(
            target_os = "macos",
            target_os = "windows",
            target_arch = "wasm32",
            feature = "audio"
        ))]
        {
            return match &self.output {
                Some(Ok(o)) => o.name.clone(),
                Some(Err(e)) => e.clone(),
                None => "off".into(),
            };
        }
        #[allow(unreachable_code)]
        "not built with audio".into()
    }

    /// The analysis that sounds: the whole run's, or in follow mode the frame at the head.
    pub(crate) fn analysis_of(l: &Listening, head: Option<f64>) -> &sonify::Analysis {
        match head {
            Some(t) if l.settings.listen == sonify::Listen::Follow => {
                let i = l
                    .frames
                    .partition_point(|(ft, _)| *ft <= t)
                    .saturating_sub(1);
                l.frames.get(i).map_or(&l.whole, |f| &f.1)
            }
            _ => &l.whole,
        }
    }

    /// The window's labels and values.
    pub fn rows(&self, head: Option<f64>) -> Vec<(&'static str, String)> {
        let mut rows = vec![("Output", self.output_line())];
        if let Some(e) = &self.failure {
            rows.push(("Run", format!("none: {e}")));
        }
        let Some(a) = &self.analysed else {
            rows.push((
                "State",
                if self.pending {
                    "analysing".into()
                } else {
                    "no run".into()
                },
            ));
            return rows;
        };
        let l = &a.listening;
        let s = &l.settings;
        let sound = l.sound(head);
        let whole = head.is_none() || s.listen == sonify::Listen::WholeRun;
        let analysis = Self::analysis_of(l, head);
        rows.push((
            "State",
            if self.pending {
                "analysing".into()
            } else if sound.lines.is_empty() {
                "silent".into()
            } else {
                "sounding".into()
            },
        ));
        rows.push((
            "Window",
            if whole {
                "whole run".into()
            } else {
                format!(
                    "at the head · t {:.2}–{:.2}",
                    analysis.span[0], analysis.span[1]
                )
            },
        ));
        rows.push(("t_c", format!("{:.4}", l.pitch.t_c)));
        rows.push((
            "t_c from",
            match l.pitch.branch {
                Branch::Bound => "E (bound)".into(),
                Branch::Unbound => "I (E ≥ 0)".into(),
            },
        ));
        rows.push(("1/t_c →", format!("{} Hz", s.f_ref)));
        rows.push(("Octave shift", format!("{:+}", l.pitch.shift)));
        rows.push(("Entropy", format!("{:.3}", analysis.entropy)));
        rows.push((
            "Movement",
            if sound.level > 0.0 {
                format!(
                    "shape rms {:.3} → level {:.0} %",
                    analysis.rms,
                    100.0 * sound.level
                )
            } else {
                "the shape does not move, so there is nothing to play".into()
            },
        ));
        rows.push((
            "Periods per window",
            if analysis.periods > 0.0 && analysis.periods < 20.0 {
                format!(
                    "{:.1} (under 20: too short to resolve a note)",
                    analysis.periods
                )
            } else {
                format!("{:.1}", analysis.periods)
            },
        ));
        let mut lines = sound.lines.clone();
        lines.sort_by(|x, y| y.weight.total_cmp(&x.weight));
        for (i, line) in lines.iter().take(4).enumerate() {
            rows.push((["Peak 1", "Peak 2", "Peak 3", "Peak 4"][i], note(line.hz)));
        }
        if let Some(name) = analysis.named_interval() {
            rows.push(("Interval", name.into()));
        }
        rows.push(("Run", format!("t = 0–{:.2}", a.run_end)));
        rows
    }
}

/// A pitch as its note, its cents and its Hz: "A3 +0¢ 220 Hz".
pub fn note(hz: f64) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let m = 69.0 + 12.0 * libm::log2(hz / 440.0);
    let n = libm::round(m);
    let cents = (m - n) * 100.0;
    let n = n as i64;
    format!(
        "{}{} {:+.0}¢ {:.1} Hz",
        NAMES[n.rem_euclid(12) as usize],
        n.div_euclid(12) - 1,
        cents,
        hz
    )
}
