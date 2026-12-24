//! Listen in the app (`principia_listen.md` §5's chord and §14's output): the hovered IC's run is analysed off the frame
//! loop (`engine::inspector::sonify`), its lines and what happens along it are conducted ([`voicing`]) into one synthesis
//! graph ([`graph`]), and the graph's samples go to the platform's audio: `cpal` natively (CoreAudio, WASAPI, ALSA under
//! the `audio` feature) and, in the browser, cpal's WebAudio backend.

pub mod graph;
pub mod voicing;
pub mod voicing_view;

use std::sync::Arc;

use engine::contract::sim_config::SimConfig;
use engine::inspector::sonify::{self, Branch, Listening, Run, Settings};

use graph::scene::{Lines, Shared, Voicer};
use voicing::{Conductor, Cue, Moments, Voicing};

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
    /// Opens the default output and plays what `shared` is told through it; an error as a line for the window.
    pub fn open(shared: Arc<Shared>) -> Result<Output, String> {
        use cpal::traits::HostTrait;
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| "no audio output device".to_string())?;
        Self::on(&device, shared)
    }

    /// Plays what `shared` is told through `device`, on the thread the platform calls it on.
    pub fn on(device: &cpal::Device, shared: Arc<Shared>) -> Result<Output, String> {
        use cpal::traits::{DeviceTrait, StreamTrait};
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
    pub moments: Moments,
    pub run_end: f64,
    /// The figure point its run starts under.
    pub at: [f64; 2],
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
    let (run, ending) = Run::ended_at(&sim, job.at).map_err(|e| e.0)?;
    let end = run.t_end();
    let listening = Listening::of(&run, &job.settings);
    let spectrogram = crate::listen_view::spectrogram(&listening);
    Ok(Analysed {
        moments: Moments::of(&run, listening.pitch.t_c, &ending),
        listening,
        run_end: end,
        at: job.at,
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

/// What sounds, for whatever draws it.
pub struct Sounding<'a> {
    /// The run it is of.
    pub run: &'a Analysed,
    /// The voices: each one's pitch in Hz, before the Doppler shift, its level and its pan.
    pub lines: Lines,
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
    pub voicing: Voicing,
    conductor: Conductor,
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
    /// Whether the last analysis is of the run before it, by other settings.
    same_run: bool,
    on: bool,
}

impl Default for Listen {
    fn default() -> Self {
        Self::new()
    }
}

impl Listen {
    pub fn new() -> Self {
        let shared = Arc::new(Shared::default());
        Listen {
            worker: Worker::new(),
            conductor: Conductor::new(shared.clone()),
            shared,
            voicing: Voicing::default(),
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
            same_run: false,
            on: false,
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
            self.conductor.hush();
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
                    self.same_run = self.analysed.as_ref().is_some_and(|was| was.at == a.at);
                    self.analysed = Some(a);
                    self.generation += 1;
                    self.failure = None;
                }
                Err(e) => self.failure = Some(e),
            }
        }
        match &self.analysed {
            Some(a) => self.conductor.conduct(&Cue {
                reading: self.generation,
                same_run: self.same_run,
                listening: &a.listening,
                moments: &a.moments,
                head,
                volume: self.volume,
                voicing: &self.voicing,
            }),
            None => self.conductor.hush(),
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

    /// What sounds now; nothing while Listen is off, before a run lands and past a run's end.
    pub fn sounding(&self) -> Option<Sounding<'_>> {
        let lines = self.conductor.lines();
        let run = self.analysed.as_ref().filter(|_| lines.n > 0)?;
        Some(Sounding { run, lines })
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
        rows.push(("Effects", self.conductor.effects_line()));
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
