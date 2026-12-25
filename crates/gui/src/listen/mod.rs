//! Listen in the app (`principia_listen.md` §5, §10 to §12): the run the figure traces, under the cursor or pinned, is
//! read as sound ([`run`]), its lines and what happens along it are conducted ([`voicing`]) into one synthesis graph
//! ([`graph`]), whose samples go to the platform's audio ([`output`]), and its spectrum, spectrogram and values are drawn
//! below the listen row ([`view`]).
//!
//! **One run, two horizons.** The run heard is the one traced: the same start by the same march. A cursor held still, or a
//! pin, sends it on past the map's horizon to Listen's own, and the longer line and the longer sound come in in one
//! frame: [`Listen::update`] takes a made run whole, and the app draws [`Listen::line`] after it. A run its event ended
//! has nowhere to go on to.

pub mod graph;
pub mod known;
pub mod output;
pub mod run;
pub mod spectrogram;
pub mod spectrum;
pub mod view;
pub mod voicing;
pub mod voicing_view;

use std::sync::Arc;

use engine::contract::sample::Start;
use engine::contract::sim_config::SimConfig;
use engine::hover::path::Line;
use engine::inspector::sonify::{self, Branch, Listening, Settings, Sound};

use crate::real::orbits::Site;
use graph::scene::{Shared, Voices};
use known::{Known, Sweep};
use output::Output;
use run::{Heard, Job, Key, Worker};
use view::note;
use voicing::{Change, Conductor, Cue, Voicing};

/// How long the cursor is held on a start before its run goes on, in seconds.
pub const DWELL: f64 = 0.280;

/// An output that has not called for this long, in seconds, has stopped.
pub const STOPPED: f64 = 0.5;

/// The run to hear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub start: Start,
    /// The boundaries its trace is cut at while the cursor moves.
    pub budget: Option<u32>,
    /// Whether it is pinned.
    pub held: bool,
    /// Its figure point.
    pub at: [f64; 2],
}

/// What Listen reads each frame.
pub struct Frame<'a> {
    /// The listen toggle.
    pub on: bool,
    /// The pinned run, or the one under the cursor; none leaves the last one sounding.
    pub source: Option<Source>,
    pub sim: &'a SimConfig,
    /// Where the figure draws traces.
    pub site: Option<Site>,
    /// The time the trace's head stands at while it plays.
    pub head: Option<f64>,
    /// The frame's time, in seconds.
    pub now: f64,
    /// Whether the map has nothing to compute that a run going on would delay.
    pub idle: bool,
}

/// What a run was asked for with.
#[derive(Clone, PartialEq)]
struct Asked {
    key: Key,
    settings: Settings,
    site: Option<Site>,
}

/// Listen's state in the app.
pub struct Listen {
    worker: Worker,
    shared: Arc<Shared>,
    output: Option<Result<Output, String>>,
    /// Plays to no device: a capture's, and a test's.
    pub quiet: bool,
    /// The voices last heard, when the output last called, and whether it still does.
    voices: Box<Voices>,
    called: f64,
    calls: bool,
    /// Whether the voices heard are still changing, so the app draws on.
    moving: bool,
    asked: Option<Asked>,
    pending: bool,
    /// The run last sent here, and since when it has been that start.
    source: Option<(Source, f64)>,
    /// Whether a frame is due for a dwell still running.
    ripening: bool,
    pub settings: Settings,
    pub voicing: Voicing,
    conductor: Conductor,
    pub volume: f64,
    /// How far a held run goes, in time units: 20, 60, 150 or 400.
    pub horizon: f64,
    /// The seconds a sweep takes.
    pub sweep_seconds: f64,
    pub(crate) sweep: Option<Sweep>,
    sweep_asked: bool,
    /// The known orbit asked for, for the app to pin.
    pub(crate) known: Option<Known>,
    /// Puts the controls above the readouts and the plots (a capture's step, which has no scrolling).
    pub controls_first: bool,
    /// Puts the known orbits, the sweep and the readouts above the plots, for a capture too.
    pub readout_first: bool,
    pub(crate) heard: Option<Heard>,
    /// Counts the readings that came in, so the spectrogram's texture is made once for each.
    generation: u64,
    texture: Option<(u64, eframe::egui::TextureHandle)>,
    pub(crate) failure: Option<String>,
    /// What the reading heard is to the one before it.
    change: Change,
    on: bool,
}

impl Default for Listen {
    fn default() -> Self {
        Self::new()
    }
}

impl Listen {
    pub fn new() -> Self {
        Self::on_worker(Worker::new())
    }

    /// Its runs made in frame slices, as in the browser.
    pub fn in_frames() -> Self {
        Self::on_worker(Worker::frames())
    }

    fn on_worker(worker: Worker) -> Self {
        let shared = Arc::new(Shared::default());
        Listen {
            worker,
            conductor: Conductor::new(shared.clone()),
            shared,
            voicing: Voicing::default(),
            output: None,
            quiet: cfg!(test),
            voices: Box::default(),
            called: 0.0,
            calls: false,
            moving: false,
            asked: None,
            pending: false,
            source: None,
            ripening: false,
            settings: Settings::default(),
            volume: 0.6,
            horizon: 60.0,
            sweep_seconds: 10.0,
            sweep: None,
            sweep_asked: false,
            known: None,
            controls_first: false,
            readout_first: false,
            heard: None,
            generation: 0,
            texture: None,
            failure: None,
            change: Change::Run,
            on: false,
        }
    }

    /// Whether Listen is sounding.
    pub fn on(&self) -> bool {
        self.on
    }

    /// Whether a run is being made, a dwell is running, a sweep is under way or the voices are changing, so the app draws
    /// on.
    pub fn busy(&self) -> bool {
        self.on && (self.pending || self.ripening || self.sweep.is_some() || self.moving)
    }

    /// Whether a run is being made.
    #[cfg(test)]
    pub fn pending(&self) -> bool {
        self.pending
    }

    /// Whether a longer run is shown or in the making, the map's horizon `map`.
    #[cfg(test)]
    pub fn going_on(&self, map: f64) -> bool {
        let asked = self.asked.as_ref();
        self.pending && asked.is_some_and(|a| a.key.horizon > map)
            || self.heard.as_ref().is_some_and(Heard::onward)
    }

    /// Starts a sweep along the current run's row, or stops the one under way.
    pub fn press_sweep(&mut self) {
        if self.sweep.take().is_none() {
            self.sweep_asked = true;
        }
    }

    /// One frame ([`Frame`]): asks for the run to hear, takes in what was made, and sets the sound to it.
    pub fn update(&mut self, frame: Frame<'_>) {
        if frame.on && !self.on {
            self.open_output(frame.now);
        }
        self.on = frame.on;
        if !frame.on {
            self.sweep = None;
            self.conductor.hush();
            self.cancel();
            return;
        }
        if std::mem::take(&mut self.sweep_asked) {
            let row = self.source.as_ref().map(|(s, _)| s.at[1]);
            self.sweep = Some(Sweep::begin(frame.now, row, self.sweep_seconds));
        }
        let swept = self.swept(&frame);
        let source = swept
            .or(frame.source)
            .filter(|source| source.start.is_finite());
        if let Some(source) = source {
            let since = match &self.source {
                Some((was, since)) if was.start == source.start => *since,
                _ => frame.now,
            };
            self.source = Some((source, since));
        }
        self.ripening = false;
        self.ask(&frame, source.is_some(), swept.is_some());
        self.take();
        match &self.heard {
            Some(heard) => self.conductor.conduct(&Cue {
                reading: self.generation,
                change: self.change,
                listening: &heard.read.listening,
                moments: &heard.read.moments,
                head: frame.head,
                volume: self.volume,
                voicing: &self.voicing,
            }),
            None => self.conductor.hush(),
        }
        self.hear(frame.now);
    }

    /// The run of the sweep's point, which ends once it is across.
    fn swept(&mut self, frame: &Frame<'_>) -> Option<Source> {
        let sweep = self.sweep?;
        let Some(at) = sweep.at(frame.now) else {
            self.sweep = None;
            return None;
        };
        Some(Source {
            start: sweep.start(frame.sim, frame.now)?,
            budget: None,
            held: false,
            at,
        })
    }

    /// Asks for the run to hear where it is not the one heard or asked for. `present`: the source is still there, not
    /// kept from a cursor that left; `sweeping`: it is the sweep's.
    fn ask(&mut self, frame: &Frame<'_>, present: bool, sweeping: bool) {
        let Some((source, since)) = self.source else {
            return;
        };
        let now = match Key::new(source.start, frame.sim, source.budget) {
            Ok(key) => key,
            Err(e) => {
                self.failure = Some(e);
                return;
            }
        };
        let near = now.to(frame.sim.horizon.t);
        let onward = now.to(self.horizon);
        let current = self.heard.as_ref().filter(|h| h.near == near);
        // A run heard whole is not cut again.
        let mut want = match current {
            Some(_) if now.budget.is_some() => near.clone(),
            _ => now,
        };
        let whole = current.filter(|h| h.key.budget.is_none());
        if let Some(heard) = whole.filter(|_| self.horizon > frame.sim.horizon.t) {
            if heard.bounded() {
                // The plan is unclear on a run kept from a cursor that left; it follows a change of the horizon, because
                // it is the run shown, but goes on no further by itself.
                let held = source.held || frame.now - since >= DWELL;
                let goes = heard.onward() || (present && !sweeping && held);
                if goes && (frame.idle || heard.key == onward) {
                    want = onward;
                } else if goes {
                    // It waits for the map, as far as it has gone.
                    want = heard.key.clone();
                    self.ripening = true;
                } else {
                    self.ripening = present && !sweeping;
                }
            } else if heard.marched.run.t_end() <= self.horizon {
                want = heard.key.clone();
            }
        }
        if current.is_some_and(|h| h.key.budget.is_some()) && want == near && !present {
            want = current.expect("just read").key.clone();
        }
        let goes_on = want.budget.is_none() && want != near;
        let asked = Asked {
            // Only a line the figure has no other trace for is placed: a longer run's and the sweep's.
            site: match current.filter(|_| goes_on && !frame.idle) {
                Some(heard) => heard.placed.as_ref().map(|p| p.0.clone()),
                None => frame.site.clone().filter(|_| goes_on || sweeping),
            },
            key: want,
            settings: self.settings,
        };
        if self.asked.as_ref() == Some(&asked) {
            return;
        }
        let made = self.heard.as_ref().is_some_and(|h| {
            h.key == asked.key
                && h.read.listening.settings == asked.settings
                && (asked.site.is_none() || h.placed.as_ref().map(|p| &p.0) == asked.site.as_ref())
        });
        self.asked = Some(asked.clone());
        self.pending = !made;
        if made {
            self.worker.cancel();
            return;
        }
        self.worker.submit(Job {
            key: asked.key,
            near,
            sim: frame.sim.clone(),
            settings: asked.settings,
            site: asked.site,
            have: self.heard.clone().map(Arc::new),
        });
    }

    fn cancel(&mut self) {
        self.worker.cancel();
        self.asked = None;
        self.pending = false;
        self.ripening = false;
    }

    /// Takes in what was made.
    fn take(&mut self) {
        let Some((key, made)) = self.worker.poll() else {
            return;
        };
        // Don't take it in: with nothing pending the run heard is the one asked for, and what comes is of a change put back
        // since, which nothing would ask to replace.
        if !self.pending {
            return;
        }
        let Some(asked) = &self.asked else { return };
        let wanted = asked.key == key;
        match made {
            // A run going on that nothing asks for any more is dropped; one the cursor has moved on from still sounds.
            Ok(heard) if wanted || !heard.onward() => {
                let read = heard.read.listening.settings;
                let placed = heard.placed.as_ref().map(|p| &p.0) == asked.site.as_ref();
                if wanted && read == asked.settings && (asked.site.is_none() || placed) {
                    self.pending = false;
                }
                let was = self.heard.as_ref();
                if !was.is_some_and(|was| Arc::ptr_eq(&was.read, &heard.read)) {
                    self.generation += 1;
                    self.change = match was {
                        Some(was) if was.key == heard.key => Change::Setting,
                        Some(was) if was.near == heard.near && heard.onward() => Change::Longer,
                        _ => Change::Run,
                    };
                }
                self.heard = Some(heard);
                self.failure = None;
            }
            Ok(_) => {}
            Err(e) => {
                if wanted {
                    self.pending = false;
                    self.heard = None;
                    self.failure = Some(e);
                }
            }
        }
    }

    /// The line of the run heard, and where it was placed, where the figure has no other trace of it.
    pub fn line(&self) -> Option<(&Heard, &Site, &Line)> {
        let heard = self.heard.as_ref().filter(|_| self.on)?;
        let placed = heard.placed.as_ref()?;
        Some((heard, &placed.0, placed.1.as_ref()?))
    }

    /// Whether the line of [`Listen::line`] is the sweep's.
    pub fn sweeping(&self) -> bool {
        self.sweep.is_some()
    }

    fn open_output(&mut self, now: f64) {
        if !matches!(self.output, Some(Ok(_))) {
            let shared = self.shared.clone();
            self.output = Some(if self.quiet {
                Output::silent(shared)
            } else {
                Output::open(shared)
            });
            self.called = now;
        }
    }

    /// Reads the voices heard, none where the output has stopped calling.
    fn hear(&mut self, now: f64) {
        let voices = self.shared.voices();
        if voices.blocks != self.voices.blocks {
            self.called = now;
        }
        let open = matches!(self.output, Some(Ok(_)));
        self.calls = open && now - self.called < STOPPED;
        let changed = !voices.iter().eq(self.voices.iter());
        self.moving = self.calls && (changed || voices.version != self.shared.version());
        *self.voices = voices;
    }

    /// The voices heard: each one's pitch in Hz and its gain in each ear, before the crush, the width, the reverb and
    /// the compressor.
    pub fn voices(&self) -> impl Iterator<Item = (f64, [f64; 2])> + '_ {
        let heard = self.voices.iter().filter(|_| self.on && self.calls);
        heard.map(|(hz, ears)| (f64::from(hz), ears.map(f64::from)))
    }

    /// The loudest gain the audio was told, which the voices are drawn against.
    pub fn loudest(&self) -> f64 {
        let lines = self.conductor.lines();
        let most = lines.iter().fold(0.0, |most: f32, l| most.max(l.1));
        f64::from(most)
    }

    /// What sounds with the head at `head`; the whole run's chord with none.
    pub fn sound(&self, head: Option<f64>) -> Sound {
        self.heard.as_ref().map_or_else(
            || Sound {
                lines: vec![],
                level: 0.0,
                entropy: 0.0,
            },
            |h| h.read.listening.sound(head),
        )
    }

    /// What the audio was told last.
    #[cfg(test)]
    pub fn told(&self) -> graph::scene::Told {
        self.shared.told()
    }

    /// Where the sound goes.
    pub fn output_line(&self) -> String {
        match &self.output {
            Some(Ok(o)) => o.name.clone(),
            Some(Err(e)) => e.clone(),
            None => "off".into(),
        }
    }

    /// Closes the output.
    #[cfg(test)]
    pub fn close_output(&mut self) {
        self.output = None;
    }

    /// Stops the output's calls, as a device that goes away does, and leaves it open.
    #[cfg(test)]
    pub fn stop_output(&self) {
        if let Some(Ok(output)) = &self.output {
            output.stop();
        }
    }

    /// Whether the voices heard are still changing.
    #[cfg(test)]
    pub fn moving(&self) -> bool {
        self.moving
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
        let Some(heard) = &self.heard else {
            let state = match (&self.failure, self.pending) {
                (_, true) => "analysing".into(),
                (Some(why), _) => format!("silent: not a system ({why})"),
                (None, _) => "no run".into(),
            };
            rows.push(("State", state));
            return rows;
        };
        let l = &heard.read.listening;
        let s = &l.settings;
        let sound = l.sound(head);
        let a = Self::analysis_of(l, head);
        let follows = head.is_some() && s.listen == sonify::Listen::Follow;
        let state = match self.silence_of(heard, &sound, head.filter(|_| follows)) {
            _ if self.pending => "analysing".into(),
            _ if self.voices().next().is_some() => "sounding".into(),
            Some(why) => format!("silent: {why}"),
            None if !matches!(self.output, Some(Ok(_))) => "silent: the output is closed".into(),
            None if !self.calls => "silent: the output is not running".into(),
            None => "silent".into(),
        };
        rows.push(("State", state));
        rows.push(("Run", run_line(heard)));
        rows.push((
            "Window",
            if std::ptr::eq(a, &l.whole) {
                "whole run".into()
            } else {
                format!("at the head · t {:.2}–{:.2}", a.span[0], a.span[1])
            },
        ));
        rows.push((
            "Pitch",
            format!("1/t_c → {} Hz, {:+} oct", s.f_ref, l.pitch.shift),
        ));
        let branch = match l.pitch.branch {
            Branch::Bound => "from E (bound)",
            Branch::Unbound => "from I (E ≥ 0)",
        };
        rows.push(("t_c", format!("{:.4} {branch}", l.pitch.t_c)));
        rows.push(("Entropy", format!("{:.3}", a.entropy)));
        rows.push(("Effects", self.conductor.effects_line()));
        let clamps = format!("{:.0}–{:.0} %", 100.0 * s.min_level, 100.0 * s.max_level);
        rows.push((
            "Movement",
            if sound.level > 0.0 {
                let level = 100.0 * sound.level;
                format!("shape rms {:.3} → level {level:.0} % of {clamps}", a.rms)
            } else {
                format!("shape rms {:.1e} → level 0 %", a.rms)
            },
        ));
        rows.push((
            "Periods per window",
            if a.periods > 0.0 && a.periods < 20.0 {
                format!("{:.1} (under 20)", a.periods)
            } else {
                format!("{:.1}", a.periods)
            },
        ));
        rows.push(("Voices", format!("{}", self.voices().count())));
        rows.push((
            "Levels",
            "before crush, width, reverb and compressor".into(),
        ));
        // A row for each, and for the interval, there or not: the controls are under these and must not move.
        let mut strongest = self.strongest().into_iter();
        for label in VOICES {
            rows.push((label, strongest.next().map_or("—".into(), voice_line)));
        }
        rows.push(("Interval", a.named_interval().unwrap_or("—").into()));
        rows
    }

    /// The voices heard, those at one pitch together, the loudest first.
    pub fn strongest(&self) -> Vec<(f64, [f64; 2])> {
        at_one_pitch(self.voices().collect())
    }

    /// Why nothing sounds, where nothing does: `head` the playhead's time while the sound follows it.
    fn silence_of(&self, heard: &Heard, sound: &Sound, head: Option<f64>) -> Option<String> {
        let end = heard.marched.run.t_end();
        if heard.marched.refused() {
            Some("not a system".into())
        } else if head.is_some_and(|t| t > end) {
            Some(match ended_by(heard) {
                Some(by) => format!("the run ended at t = {end:.2} by {by}"),
                None => format!("the run ended at t = {end:.2}"),
            })
        } else if sound.lines.is_empty() || sound.level == 0.0 {
            Some("the shape does not move".into())
        } else {
            None
        }
    }
}

/// `from` with those within a cent of each other added up, the loudest first. A line of both ears is a voice in each,
/// and the two start together, so their gains add.
pub fn at_one_pitch(mut from: Vec<(f64, [f64; 2])>) -> Vec<(f64, [f64; 2])> {
    from.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut voices: Vec<(f64, [f64; 2])> = Vec::with_capacity(from.len());
    for (hz, ears) in from {
        match voices.last_mut() {
            Some((at, sum)) if 1200.0 * libm::log2(hz / *at) < 1.0 => {
                *sum = [sum[0] + ears[0], sum[1] + ears[1]];
            }
            _ => voices.push((hz, ears)),
        }
    }
    let power = |v: &(f64, [f64; 2])| v.1[0] * v.1[0] + v.1[1] * v.1[1];
    voices.sort_by(|a, b| power(b).total_cmp(&power(a)));
    voices
}

/// The labels of the strongest voices.
const VOICES: [&str; 4] = ["Voice 1", "Voice 2", "Voice 3", "Voice 4"];

/// A gain in decibels.
pub fn decibels(gain: f64) -> f64 {
    20.0 * libm::log10(gain)
}

/// A voice's pitch and its level, both ears together.
fn voice_line((hz, [left, right]): (f64, [f64; 2])) -> String {
    let level = decibels(libm::hypot(left, right));
    format!("{} · {level:.0} dB", note(hz)).replace('-', "−")
}

/// The event that ended a run before its horizon, if one did.
fn ended_by(heard: &Heard) -> Option<&'static str> {
    let ending = heard.marched.ending.filter(|_| !heard.bounded())?;
    engine::contract::display::name_of(ending.state, ending.detail)
}

/// How far the run went, of how far it was asked to, and how it ended.
fn run_line(heard: &Heard) -> String {
    let end = heard.marched.run.t_end();
    let how = match (heard.marched.ending, ended_by(heard)) {
        (None, _) => "truncated: coarser",
        (Some(_), Some(by)) => by,
        (Some(_), None) => "bounded",
    };
    format!("t = 0–{end:.2} of {} · {how}", heard.key.horizon)
}
