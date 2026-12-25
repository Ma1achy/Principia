//! The app shell (render_gui_spec §G1, §G2; R-390): generic over the engine side, it reads snapshots and sends
//! `SetField`s and undo / redo requests only (gui_state_contract §1). egui is a toggleable debug layer (F3) over the
//! figure, which takes 01_main.png's central rect with the layer shown and fills the window with it hidden, more of the
//! field at the same scale, each point where the shown layout puts it (R-406); the toggle is `ViewUI`'s, sending no
//! `SetField`. The GUI's clock reads `ViewUI`'s transport and advances the playhead (R-101; RQ-246).
//! The keyboard layer (render_gui_spec §G3) takes its keys before egui's pass and moves `ViewUI`'s focus; its ring and
//! the breadcrumb's focus path are drawn only while keyboard navigation is on, which a key press turns on and a click
//! or a drag off, a window the mouse opened taking the focus with no ring (R-460, R-464). The
//! Manifold view, the compass and the figure's gestures send their edits through [`App::set_field`], as any control;
//! a click on the figure, or P over it, pins the sample there in the Trajectory panel through the engine side's
//! `computeIC`, sending none (R-453).
//! The windows (`crate::windows`; §G5, §G7, §G8, §G12) open from their entries and take the focus, which goes back to
//! their opener when they close; an error opens the console by itself, taking no focus (R-405). Export & share's
//! present mode hides all chrome until Esc, which returns the focus to Present (applied per R-369), its figure filling
//! the window as with F3 (R-406). Stain mode draws
//! the node-graph editor (`crate::stain`), whose graph edits are `SetField`s as any control's. Every window but the
//! console is moved and resized by the pointer, its place the GUI's own, saved to the GUI's settings as each drag ends
//! and read back when the next GUI starts (R-461; `crate::settings`). Every panel boundary on the Explore page is a
//! splitter (`crate::layout`), dragged, double-clicked to reset it, and all reset by View › reset layout; the layout is
//! saved to the same settings as each drag ends and at each reset (R-462). The field keeps its place on the screen
//! whatever the splitters, so a resized canvas shows more or less of it at the same scale, and the engine side is told
//! the span shown, computing only what it newly exposes: no `SetField` (R-462 J4). The console's top edge is a splitter
//! as well, on either page, its height remembered with the layout and reset with it; its maximise button and M toggle
//! the height below the top bar, over the panels and the figure until toggled back (R-463).

use std::sync::Arc;

use eframe::egui::{self, Color32, Id, Key, LayerId, Order};
use eframe::egui_wgpu;
use engine::contract::canvas::Canvas;
use engine::contract::interface::EngineInterface;
use engine::contract::log::{LogEntry, Severity, Source};
use engine::contract::set_field::{Edit, HistoryKey, RenderField, SetField};
use engine::contract::sim_config::SimConfig;
use engine::contract::snapshot::Snapshot;
use engine::contract::view_ui::{
    Backdrop, DebugCategories, FigureMarks, Focus, Inspector, KeptOrbits, KeyMode, LinkedViews,
    Mode, Selection, Transport, ViewUI, Window, Windows,
};

use crate::clock::{Clock, Playing};
use crate::explore;
use crate::keyboard::scopes::ScopeId;
use crate::keyboard::Keyboard;
use crate::layout::{Layout, Splits};
use crate::settings::{Settings, Store};
use crate::shaders::Shaders;
use crate::side::EngineSide;
use crate::stain;
use crate::windows;

/// The big scopes the console leaves when it covers the page (R-463 K2): the bars, and a measured run's panel, which is
/// beside the page and in no tree without a session.
const UNCOVERED_BIGS: [ScopeId; 3] = [
    explore::top_bar::TOP_BAR,
    explore::footer::FOOTER,
    crate::measure::PANEL_SCOPE,
];

/// How often the app reads a snapshot: the engine posts it throttled to ~10 Hz, never per frame (caching contract
/// Part 6a; gui_state_contract §1).
pub const SNAPSHOT_INTERVAL_S: f64 = 0.1;

/// The most rows the console keeps; the oldest go first. The footer's counts are kept apart and lose nothing.
pub const CONSOLE_ROWS: usize = 10_000;

/// The window's title: "Principia", and "— mock engine" on the mock, so the tag is never out of sight while the egui
/// layer is hidden.
pub fn window_title(is_mock: bool) -> &'static str {
    if is_mock {
        "Principia — mock engine"
    } else {
        crate::explore::top_bar::WORDMARK
    }
}

/// The colour the window is cleared to: what shows wherever nothing is drawn. egui's dark theme's darkest background.
pub fn clear_colour(visuals: &egui::Visuals) -> Color32 {
    visuals.extreme_bg_color
}

/// The app's initial `ViewUI`: the Explore mode, the transport paused, no scope focused (the keyboard in navigation
/// mode), and every other group empty.
pub fn initial_view() -> ViewUI {
    ViewUI {
        backdrop: Backdrop {},
        debug_categories: DebugCategories {},
        focus: Focus {
            path: Vec::new(),
            mode: KeyMode::Navigation,
        },
        selection: Selection {},
        kept_orbits: KeptOrbits::default(),
        marks: FigureMarks::default(),
        inspector: Inspector::default(),
        windows: Windows { open: Vec::new() },
        linked_views: LinkedViews {},
        transport: Transport {
            playing: false,
            speed: explore::time::SPEED_DEFAULT,
            looping: false,
        },
        mode: Mode::Explore,
        f3_fill: Default::default(),
    }
}

/// The warnings and errors logged since the session began (gui_state_contract §2), until the console's clear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// `warn` entries.
    pub warnings: u32,
    /// `error` entries.
    pub errors: u32,
}

/// The app.
pub struct App<S: EngineSide> {
    side: S,
    /// How the hover trace is drawn.
    pub trace_style: explore::trace_draw::TraceStyle,
    /// The GUI's own state, which the engine never reads.
    pub view: ViewUI,
    clock: Clock,
    /// Whether the egui layer is shown (F3).
    pub shown: bool,
    /// The line system's settings: the contour sets, the axes and whether the lines show.
    pub lines: explore::lines::LinesState,
    /// The quality settings: the device tier the check chose.
    pub quality: engine::contract::quality::QualitySettings,
    /// The device prompt's labels and values while it is up: nothing computes until its OK.
    device_prompt: Option<Vec<(&'static str, String)>>,
    /// Whether the console is open.
    pub console_open: bool,
    /// Whether the About window is open.
    pub about_open: bool,
    /// The windows' own state: their drafts and choices.
    pub windows: windows::State,
    /// The windows' places: each moved or resized, or remembered (R-461).
    pub places: windows::place::Places,
    /// Where the splitters are (R-462): dragged, reset, or remembered.
    pub splits: Splits,
    /// While a drag holds a splitter: its edge, in points, and its place when the drag began. egui ends one drag, a
    /// frame with none, before it begins another, so this is the held splitter's.
    splitting: Option<(f32, f32)>,
    /// While a drag holds the console's top edge: the edge when it began, in points, and the place and maximised state
    /// the drag started from, for a drag back to where it began (R-463 K1).
    console_drag: Option<(f32, Option<f32>, bool)>,
    /// Whether the console opened by itself since the last frame.
    console_auto_opened: bool,
    /// Where the GUI's settings are kept (R-461 I4).
    store: Store,
    /// The Chart builder's saved presets as last written, to write them again when the list changes.
    saved_chart_presets: Vec<crate::windows::chart_builder::Preset>,
    /// Whether a save of the settings has failed this session: it is logged once.
    save_failed: bool,
    /// Whether Export & share's present mode hides all chrome (render_gui_spec §G5); Esc returns.
    pub present: bool,
    /// An image export asked for and not yet given to the paint callback's slot.
    pub(crate) pending_png: Option<windows::export::Act>,
    /// The export the figure's paint callback runs on the next frame that is rendered, and the note it leaves.
    pub(crate) png: Arc<std::sync::Mutex<PngSlot>>,
    /// F3's fill as each load set it, undone and redone with the load's history entry.
    fills: Fills,
    /// Log entries from snapshots read only for the undo depth, for the next [`App::read`] to show first.
    pub(crate) held_log: Vec<LogEntry>,
    /// The keyboard layer.
    pub keyboard: Keyboard,
    /// The Manifold view's and the compass's own scratch state.
    pub manifold: explore::manifold_view::Scratch,
    /// The Trajectory panel's own state.
    pub trajectory: explore::trajectory::Scratch,
    /// Where the CPU / GPU comparison runs: `engine::inspector::gpu_trace::runs_for`, swapped only by tests.
    pub precision_hosts: fn(engine::inspector::gpu_trace::Host) -> bool,
    /// The Stain editor's own state.
    pub stain: stain::Scratch,
    /// The stain's problems and notes the console was last told.
    stain_said: Vec<String>,
    /// The Measure tool: its region and count.
    pub dimension: crate::dimension::Tool,
    /// What the engine says of the selected node's controls.
    pub standings: stain::standing::Standings,
    /// Your shaders' folder; none unless given ([`App::with_shaders`]).
    pub shaders: Shaders,
    /// Whether the Stain page was shown last frame.
    on_stain: bool,
    /// The overlay set Overlays ▾'s save as default kept, for the session (applied per R-369: it is not among the GUI's
    /// settings, which keep the windows' places, R-461; every launch starts with every overlay off).
    pub overlay_default: engine::contract::render_state::Overlays,
    /// The hover last sent: the cursor's figure point, or none.
    hover_sent: Option<[f64; 2]>,
    /// The focus path the windows last scrolled to, and the frames left to keep scrolling to it: a window scrolls to
    /// its focused element only for a few frames after the focus moves there, so the wheel can scroll it away after.
    scrolled_to: (Vec<String>, u8),
    snapshot: Snapshot,
    console: Vec<LogEntry>,
    /// The footer's latest message, kept apart from the console's rows, which the hover's edits push out.
    latest: Option<LogEntry>,
    /// The notices to post once the edits they report are read back: a pinned chart's load.
    notices: Vec<String>,
    counts: Counts,
    last_read: Option<f64>,
    reread: bool,
    /// The history key of the pointer's hold, while a button is held: every edit sent from the press to the release goes
    /// under it, so a drag is one history entry (gui_state_contract §2; R-458 F1).
    hold: Option<HistoryKey>,
    /// The last history key taken.
    last_key: u64,
    /// Whether the hold edited the stain graph with auto-recompile on: it recompiles once, at the release.
    recompile_at_release: bool,
    /// Whether an undo or a redo was requested since the snapshot was last read.
    stepped: bool,
    format: wgpu::TextureFormat,
    /// Listen: the hovered IC's run heard, and its window.
    pub(crate) listen: crate::listen::Listen,
    /// The chart's time axis while it is one: the playhead's controls dim and `RenderState`'s playhead is not written.
    pub time_axis: Option<explore::time_mode::TimeAxis>,
    /// The time axis as last sent to the engine, so a pan or zoom of the window is sent once, as navigation.
    time_sent: Option<engine::contract::render_state::TimeAxisSpec>,
    /// Set by an undo or a redo: the next snapshot's time axis is the chart's, entered or left by that step.
    adopt_time_axis: bool,
    /// The lock badge after leaving a time axis while the lock stands: the IC kept, `t` dropped.
    left_lock: Option<String>,
    /// The time the pinned sample's column was read at, the hovered row's boundary: Open full viewer and the IC
    /// Inspector open at it.
    pinned_t: Option<f64>,
}

/// The app's actions from one frame's controls.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Actions {
    /// Toggle the egui layer, as F3 does.
    pub toggle_layer: bool,
    /// Open the window each of these controls opens, as their clicks did (`windows::opened_by`).
    pub open: Vec<ScopeId>,
    /// Switch to this mode.
    pub mode: Option<Mode>,
    /// Open the `?` shortcuts.
    pub shortcuts: bool,
    /// Open the About window.
    pub about: bool,
    /// Close the window.
    pub quit: bool,
    /// Set the overlay set to this: a toggle, or all off, one `SetField` (Overlays ▾).
    pub overlays: Option<engine::contract::render_state::Overlays>,
    /// Keep the overlay set as the default (Overlays ▾'s save as default).
    pub save_overlays: bool,
    /// Toggle the debug view, one `SetField` (View › Debug view, R-467 D5).
    pub debug_view: bool,
    /// Save view as chart (View's entry).
    pub save_view: bool,
    /// Return every splitter to its default (View › reset layout, R-462 J3).
    pub reset_layout: bool,
    /// Home: the Home key or View › Home.
    pub home: bool,
    /// The fill View's row chose (R-468 E4): `ViewUI`'s, so no `SetField`.
    pub f3_fill: Option<engine::contract::view_ui::F3Fill>,
    /// What Overlays ▾ asked for: display settings the app holds, never the engine.
    pub lines: Vec<explore::lines::Act>,
    /// What Overlays ▾ asked of the points of interest.
    pub points: Vec<explore::points::Act>,
    /// File › Save IC… or Open IC….
    pub ic_file: Option<windows::inspector::ic_file::Request>,
}

impl<S: EngineSide> App<S> {
    /// The app on `side`, drawing the figure on targets of `format`; it reads its first snapshot at once.
    pub fn new(mut side: S, format: wgpu::TextureFormat) -> Self {
        let mut console = Vec::new();
        let mut counts = Counts::default();
        let snapshot = side.engine().snapshot();
        let errored = absorb(&snapshot, &mut console, &mut counts);
        let latest = explore::footer::latest(&snapshot.log).cloned();
        let mut windows = windows::State::default();
        windows.run.stand_in = side.stand_in();
        windows.run.gpu = side.on_gpu();
        windows.run.gpu_refused = side.gpu_refused();
        Self {
            side,
            view: initial_view(),
            clock: Clock::new(),
            shown: true,
            lines: Default::default(),
            quality: Default::default(),
            device_prompt: None,
            console_open: errored,
            about_open: false,
            windows,
            places: Default::default(),
            splits: Splits::default(),
            splitting: None,
            console_drag: None,
            console_auto_opened: false,
            store: Store::default(),
            saved_chart_presets: Vec::new(),
            save_failed: false,
            present: false,
            pending_png: None,
            png: Default::default(),
            fills: Fills::default(),
            held_log: Vec::new(),
            scrolled_to: (Vec::new(), 0),
            keyboard: Keyboard::new(),
            manifold: Default::default(),
            trajectory: Default::default(),
            precision_hosts: engine::inspector::gpu_trace::runs_for,
            stain: Default::default(),
            stain_said: Vec::new(),
            dimension: Default::default(),
            standings: Default::default(),
            shaders: Shaders::default(),
            on_stain: false,
            overlay_default: Default::default(),
            hover_sent: None,
            snapshot,
            trace_style: explore::trace_draw::TraceStyle::default(),
            console,
            latest,
            notices: Vec::new(),
            counts,
            last_read: None,
            reread: false,
            hold: None,
            last_key: 0,
            recompile_at_release: false,
            stepped: false,
            format,
            listen: crate::listen::Listen::new(),
            time_axis: None,
            time_sent: None,
            adopt_time_axis: false,
            left_lock: None,
            pinned_t: None,
        }
    }

    /// The app on `side`, as [`App::new`], its settings kept in `store` and read from it now: each window at its
    /// remembered place, each splitter at its remembered place; a file that cannot be read ignored, with one line in the
    /// console (R-461 I4; R-462 J5).
    pub fn with_settings(side: S, format: wgpu::TextureFormat, store: Store) -> Self {
        let mut app = Self::new(side, format);
        let loaded = store.load();
        app.places = loaded.settings.places;
        app.splits = loaded.settings.layout;
        app.manifold.centre_on_pin = loaded.settings.centre_on_pin;
        app.manifold.charts.set_list(loaded.settings.saved_charts);
        app.manifold.charts.preset_pins = loaded.settings.preset_pins;
        app.windows
            .chart
            .set_user_presets(loaded.settings.chart_presets);
        app.saved_chart_presets = app.windows.chart.user_presets().cloned().collect();
        app.store = store;
        if let Some(line) = loaded.ignored {
            app.log_warning(line);
        }
        app
    }

    /// The app on the tier `check` chose. On the CPU tier (no GPU, or a weak one) the prompt is up first and nothing
    /// computes until its OK; on the GPU tier nothing is asked. The field is computed on the CPU in both until the GPU
    /// backend is wired in.
    pub fn with_device_check(mut self, check: &crate::device::Check) -> Self {
        self.quality = check.settings;
        if check.prompts() {
            self.device_prompt = Some(check.rows());
            self.side.hold_compute(true);
        }
        self
    }

    /// Whether the device prompt is up.
    pub fn device_prompt_up(&self) -> bool {
        self.device_prompt.is_some()
    }

    /// The device prompt: modal, drawn over the frame; its OK releases the computing.
    fn device_prompt_ui(&mut self, ctx: &egui::Context) {
        let Some(rows) = &self.device_prompt else {
            return;
        };
        let mut ok = false;
        egui::Modal::new(egui::Id::new("device_prompt")).show(ctx, |ui| {
            ui.heading("Device check");
            egui::Grid::new("device_prompt_rows")
                .num_columns(2)
                .show(ui, |ui| {
                    for (label, value) in rows {
                        ui.label(*label);
                        ui.label(value);
                        ui.end_row();
                    }
                });
            ui.label(crate::device::PROMPT_NOTE);
            ok = ui.button("OK").clicked();
        });
        if ok {
            self.device_prompt = None;
            self.side.hold_compute(false);
        }
    }

    /// The app with your shaders in `shaders`.
    pub fn with_shaders(mut self, shaders: Shaders) -> Self {
        self.shaders = shaders;
        self
    }

    /// The app with your stains in `stains`.
    pub fn with_stains(mut self, stains: stain::your_stains::Stains) -> Self {
        self.stain.stains = stains;
        self
    }

    /// The GUI's settings as they stand: what is saved.
    pub fn settings(&self) -> Settings {
        Settings {
            places: self.places.clone(),
            layout: self.splits,
            centre_on_pin: self.manifold.centre_on_pin,
            saved_charts: self.manifold.charts.list().cloned().collect(),
            chart_presets: self.windows.chart.user_presets().cloned().collect(),
            preset_pins: self.manifold.charts.preset_pins.clone(),
        }
    }

    /// Saves the GUI's settings to its store; a failure is logged to the console, once a session.
    pub fn save_settings(&mut self) {
        if let Err(why) = self.store.save(&self.settings()) {
            if !std::mem::replace(&mut self.save_failed, true) {
                self.log_warning(why);
            }
        }
    }

    /// Logs `message` to the console as the app's notice, shown as the footer's latest message.
    pub(crate) fn log_info(&mut self, message: String) {
        self.say(Severity::Info, Source::App, message);
    }

    /// Logs `message` to the console as the app's warning, counted in the footer.
    pub(crate) fn log_warning(&mut self, message: String) {
        self.say(Severity::Warn, Source::App, message);
    }

    /// Logs `message`, info or a warning, to the console.
    fn say(&mut self, severity: Severity, source: Source, message: String) {
        let at = crate::clock::time::SystemTime::now()
            .duration_since(crate::clock::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let entry = LogEntry {
            severity,
            at,
            source,
            message,
        };
        self.console.push(entry.clone());
        self.latest = Some(entry);
        if severity == Severity::Warn {
            self.counts.warnings = self.counts.warnings.saturating_add(1);
        }
    }

    /// Carries out the console's command `typed`, its answer read down from it.
    fn command(&mut self, typed: &str) {
        match typed {
            "" => return,
            "clear" => {
                self.console.clear();
                self.latest = None;
                self.counts = Counts::default();
                return;
            }
            "frame" => self.stain.canvas.look = Some(stain::canvas::Look::All),
            _ => {}
        }
        let content = self.side.stain_content();
        let answer = stain::status::answer(typed, &self.snapshot.render.stain_graph, content);
        // The log is newest first, so what is said last is read first.
        for line in answer.into_iter().rev() {
            self.say(Severity::Info, Source::Stain, line);
        }
        self.say(Severity::Info, Source::Stain, format!("› {typed}"));
    }

    /// The engine side.
    pub fn side(&mut self) -> &mut S {
        &mut self.side
    }

    /// The latest snapshot the app read.
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// The footer's latest message.
    pub fn latest(&self) -> Option<&LogEntry> {
        self.latest.as_ref()
    }

    /// The console's rows, oldest first.
    pub fn console(&self) -> &[LogEntry] {
        &self.console
    }

    /// The footer's counts.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Sends a `SetField`; an undoable one rereads the snapshot next frame and resyncs the clock.
    pub fn set_field(&mut self, edit: engine::contract::set_field::SetField) {
        if !edit.no_history {
            self.clock.resync();
            self.reread = true;
        }
        self.manifold.charts.edited(edit.no_history, None);
        self.fills.edited(edit.no_history);
        self.side.engine().set_field(edit);
    }

    /// A history key not taken before.
    pub(crate) fn fresh_key(&mut self) -> HistoryKey {
        self.last_key += 1;
        HistoryKey(self.last_key)
    }

    /// Sends one command's edits under one history key, so they are one history entry (gui_state_contract §2; R-458
    /// F1, R-466): the pointer's hold's while a button is held, so every frame of a drag joins one entry, else a fresh
    /// key, ended at once. An undoable edit rereads the snapshot and resyncs the clock, as [`App::set_field`]'s.
    fn send(&mut self, command: Vec<SetField>) {
        match self.hold {
            Some(key) => self.send_under(command, key),
            None => self.send_fresh(command),
        }
    }

    /// Sends one command's edits under a key of its own, ended at once, whatever the pointer holds: a reset's or Home's
    /// (R-466 K10). A command of no edits takes no key.
    fn send_fresh(&mut self, command: Vec<SetField>) {
        if command.is_empty() {
            return;
        }
        let key = self.fresh_key();
        self.send_under(command, key);
        self.manifold.charts.ended(key);
        self.side.engine().end_key(key);
    }

    /// Sends a change of the active chart as one entry, marks it active and saves the settings.
    fn switch_chart(&mut self, switch: explore::manifold_view::saved::Switch, sim: &SimConfig) {
        if let Some((command, chart)) = self.manifold.charts.switch(switch, sim) {
            self.send_fresh(command);
            self.manifold.charts.mark(chart);
            self.save_settings();
        }
        if let Some(notice) = self.manifold.charts.notice.take() {
            self.notices.push(notice);
        }
    }

    /// Sends `command`'s edits under `key`.
    fn send_under(&mut self, command: Vec<SetField>, key: HistoryKey) {
        for edit in command {
            if !edit.no_history {
                self.clock.resync();
                self.reread = true;
            }
            self.manifold.charts.edited(edit.no_history, Some(key));
            self.fills.edited(edit.no_history);
            self.side.engine().set_field_under(edit, key);
        }
    }

    /// Makes the chart a time axis: one undoable chart change, the transport stopped and the playhead left as it is, so
    /// leaving restores it exactly.
    pub fn enter_time_axis(&mut self, chart: explore::time_mode::TimeAxis) {
        self.view.transport.playing = false;
        self.left_lock = None;
        let spec = chart.spec();
        self.time_axis = Some(chart);
        self.time_sent = Some(spec.clone());
        self.send_fresh(vec![time_axis_edit(Some(spec), false)]);
    }

    /// Leaves the time axis: one undoable chart change, the transport paused and the playhead the one entry found. A
    /// lock keeps its IC and drops its `t`, and says so.
    pub fn leave_time_axis(&mut self) {
        self.view.transport.playing = false;
        if let Some(chart) = self.time_axis.take() {
            if chart.lock.is_some() {
                let ic = format!("{} {:.3}", chart.ic_axis, chart.lock_ic().unwrap_or(0.0));
                let held = self.snapshot.render.playhead.t;
                let text = explore::time_mode::TimeAxis::lock_badge_left(&ic, held);
                self.log_info(text.clone());
                self.left_lock = Some(text);
            }
            self.time_sent = None;
            self.pinned_t = None;
            self.send_fresh(vec![time_axis_edit(None, false)]);
        }
    }

    /// Each frame: the horizon `T` followed, and a pan or zoom of the window sent once as navigation (no history).
    fn sync_time_axis(&mut self) {
        let horizon = self.snapshot.sim.horizon.t;
        let quantum = self.snapshot.sim.horizon.delta_sync;
        let Some(chart) = self.time_axis.as_mut() else {
            return;
        };
        if chart.horizon != horizon && horizon > 0.0 {
            let _ = chart.set_horizon(horizon);
        }
        if chart.quantum != quantum {
            let _ = chart.set_quantum(quantum);
        }
        let spec = chart.spec();
        if self.time_sent.as_ref() != Some(&spec) {
            self.time_sent = Some(spec.clone());
            self.side
                .engine()
                .set_field(time_axis_edit(Some(spec), true));
        }
    }

    /// After an undo or redo: the held chart is the snapshot's.
    fn adopt_time_axis_from_snapshot(&mut self) {
        let sim = &self.snapshot.sim;
        let spec = self.snapshot.render.time_axis.clone();
        self.time_axis = spec.as_ref().and_then(|s| {
            let mut chart =
                explore::time_mode::TimeAxis::from_spec(sim.plane.clone(), sim.horizon.t, s)
                    .ok()?;
            chart.set_quantum(sim.horizon.delta_sync).ok()?;
            Some(chart)
        });
        if self.time_axis.is_some() {
            self.view.transport.playing = false;
        }
        self.time_sent = spec;
    }

    /// The Chart builder's Time button on screen axis `axis`: leaves the time axis if it is that axis, otherwise enters
    /// it there over the whole of `[0, T]`, the IC axis named by the plane's computed axis.
    fn builder_time(&mut self, axis: engine::time_coordinate::Axis) {
        use engine::time_coordinate::Axis;
        if let Some(chart) = &self.time_axis {
            if chart.time_on == axis {
                self.leave_time_axis();
            } else {
                self.log_info(explore::time_mode::ONE_TIME_AXIS.to_owned());
            }
            return;
        }
        let sim = &self.snapshot.sim;
        let ic = match axis {
            Axis::Horizontal => 1,
            Axis::Vertical => 0,
        };
        let name = explore::axis_labels::axes(&sim.plane)[ic].name.clone();
        let range = explore::time_mode::Range {
            t_lo: 0.0,
            t_hi: sim.horizon.t,
            warp: explore::time_mode::Warp::Linear,
            rows: explore::time_mode::DEFAULT_ROWS,
        };
        match explore::time_mode::TimeAxis::new(
            sim.plane.clone(),
            &name,
            sim.horizon.t,
            axis,
            range,
        ) {
            Ok(chart) => self.enter_time_axis(chart),
            Err(refused) => self.log_warning(format!("time axis refused: {refused:?}")),
        }
    }

    /// The Figure's arrows and zoom keys on a time-axis chart (§G3): an arrow along the time axis pans time, Ctrl with
    /// `+` or `−` zooms time, and the figure's own handler keeps the IC axis. A zoom stopped at one boundary says why.
    fn time_axis_keys(&mut self, events: &[egui::Event]) {
        use explore::time_mode::Route;
        let Some(chart) = self.time_axis.as_mut() else {
            return;
        };
        let mut floor = None;
        for event in events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            match key {
                Key::Plus | Key::Equals | Key::Minus
                    if explore::time_mode::TimeAxis::zoom_route(*modifiers) == Route::Time =>
                {
                    let steps = if *key == Key::Minus { -1.0 } else { 1.0 };
                    if let Ok(zoom) =
                        chart.zoom_time(steps * explore::time_mode::multiplier(*modifiers))
                    {
                        floor = zoom.floor.or(floor);
                    }
                }
                _ => {}
            }
        }
        if let Some(reason) = floor {
            self.log_info(reason);
        }
    }

    /// Posts the reason the playhead's controls are dimmed to the footer, once per call.
    fn post_held_reason(&mut self) {
        if let Some(chart) = &self.time_axis {
            let reason = chart.reason().to_owned();
            self.log_info(reason);
        }
    }

    /// The engine's undo depth now. A snapshot hands over the engine's log, so its entries are held for the next
    /// [`App::read`], which puts them first: don't read the depth from a snapshot that is then dropped, or the console
    /// and the footer's counts lose them.
    fn undo_depth(&mut self) -> u32 {
        let mut snapshot = self.side.engine().snapshot();
        self.held_log.append(&mut snapshot.log);
        snapshot.history.undo_depth
    }

    /// Requests undo, rereading the snapshot next frame.
    pub fn undo(&mut self) {
        let from = self.undo_depth();
        self.side.engine().undo();
        let to = self.undo_depth();
        if let Some(fill) = self.fills.undone(from, to) {
            self.view.f3_fill = fill;
        }
        self.adopt_time_axis = true;
        self.manifold.charts.undone();
        self.clock.resync();
        self.reread = true;
        self.stepped = true;
    }

    /// Requests redo, rereading the snapshot next frame.
    pub fn redo(&mut self) {
        let from = self.undo_depth();
        self.side.engine().redo();
        let to = self.undo_depth();
        if let Some(fill) = self.fills.redone(from, to) {
            self.view.f3_fill = fill;
        }
        self.adopt_time_axis = true;
        self.manifold.charts.redone();
        self.clock.resync();
        self.reread = true;
        self.stepped = true;
    }

    /// Reads a snapshot: its entries join the console and the counts; an error among them opens the console, taking
    /// no focus (§G3; §G12). After an undo or a redo that changed the stain graph, auto-recompile recompiles it, as an
    /// edit of it does.
    fn read(&mut self) {
        let mut snapshot = self.side.engine().snapshot();
        if !self.held_log.is_empty() {
            let mut log = std::mem::take(&mut self.held_log);
            log.append(&mut snapshot.log);
            snapshot.log = log;
        }
        let before = std::mem::replace(&mut self.snapshot, snapshot);
        self.manifold.charts.follow(&self.snapshot);
        self.fills.depth = self.snapshot.history.undo_depth;
        if std::mem::take(&mut self.adopt_time_axis) {
            self.adopt_time_axis_from_snapshot();
        }
        let (was, is) = (
            &before.render.stain_graph,
            &self.snapshot.render.stain_graph,
        );
        if std::mem::take(&mut self.stepped) && was != is {
            stain::stepped(&mut self.stain, is);
            // A step that changes any node's shader may be a load's, and an offer shown again costs less than one hidden.
            let held = |g: &engine::contract::render_state::StainGraph| {
                let nodes = g.nodes().map(|n| (n.id, n.kind, n.occupant.clone()));
                nodes.collect::<Vec<_>>()
            };
            if held(was) != held(is) {
                self.shaders.loaded();
            }
            if self.stain.auto_recompile {
                self.side.recompile();
            }
        }
        if let Some(latest) = explore::footer::latest(&self.snapshot.log) {
            self.latest = Some(latest.clone());
        }
        // After the snapshot's lines, so a notice is the footer's latest, past the edit it reports.
        for notice in std::mem::take(&mut self.notices) {
            self.log_info(notice);
        }
        if absorb(&self.snapshot, &mut self.console, &mut self.counts) {
            self.console_auto_opened |= !self.console_open;
            self.console_open = true;
        }
    }

    /// Whether `window` is open.
    pub fn is_open(&self, window: Window) -> bool {
        match window {
            Window::Console => self.console_open,
            w => self.view.windows.open.contains(&w),
        }
    }

    /// Opens `window`, opened by control `opener`, and gives it the focus on its first section (render_gui_spec §G3;
    /// R-405); the focus goes back to `opener` when it closes. A window newly open is seeded: the Chart builder from
    /// the chart, Run's `T_horizon` from the horizon, the Inspector from the orbit the Trajectory panel shows.
    pub fn open_window(&mut self, ctx: &egui::Context, window: Window, opener: Option<ScopeId>) {
        if !self.is_open(window) {
            match window {
                Window::ChartBuilder => self.windows.chart.seed(&self.snapshot.sim.plane),
                Window::Run => self.windows.run.seed(&self.snapshot.sim.horizon),
                Window::Inspector => {
                    let shown = explore::trajectory::shown(
                        self.trajectory.tab,
                        self.trajectory.first(),
                        &self.view.kept_orbits,
                    );
                    self.windows.inspector.seed(shown);
                    self.windows.inspector.picked_on(&self.snapshot.sim);
                    // The picked IC enters through `computeIC`, once.
                    let orbit = shown.and_then(|s| self.side.inspect_ic(&self.snapshot.sim, &s.ic));
                    self.windows.inspector.opened(orbit);
                    self.view.inspector.t_cursor = 0.0;
                    // Opened from a pin on a time-axis chart, it opens at the row's boundary time.
                    if let (Some(t), true) = (self.pinned_t, self.time_axis.is_some()) {
                        let orbit = self.windows.inspector.orbit.as_ref();
                        windows::inspector::timeline::scrub(
                            &mut self.view.inspector.t_cursor,
                            t,
                            orbit,
                        );
                    }
                }
                _ => {}
            }
            match window {
                Window::Console => self.console_open = true,
                w => self.view.windows.open.push(w),
            }
        }
        let tree = self.keyboard.tree(self.view.mode);
        let opener = opener.map(|id| tree.path_to(id)).unwrap_or_default();
        let scope = windows::entry(window).scope;
        self.keyboard
            .open_window(ctx, self.view.mode, &mut self.view.focus, scope, opener);
    }

    /// Closes `window`: with the focus in it, the focus goes back to the scope that opened it.
    pub fn close_window(&mut self, ctx: &egui::Context, window: Window) {
        match window {
            Window::Console => self.console_open = false,
            w => self.view.windows.open.retain(|o| *o != w),
        }
        let scope = windows::entry(window).scope;
        self.keyboard
            .close_window(ctx, self.view.mode, &mut self.view.focus, scope);
    }

    /// Before each frame's egui pass: the keyboard layer takes its keys out of `raw` while the layer is shown, and not
    /// in present mode, whose Esc is egui's to read; then it only follows keyboard navigation (R-460, R-464).
    pub fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.shown && !self.present {
            self.keyboard.take_keys(ctx, raw);
        } else {
            self.keyboard.follow_input(raw);
        }
    }

    /// Present mode: the figure only, every chrome hidden (render_gui_spec §G5), filling the window as with F3 (R-406);
    /// Esc returns, the focus on Present, in navigation mode (applied per R-369).
    fn presenting(&mut self, ctx: &egui::Context, layout: &Layout) {
        self.keyboard.stand_down();
        self.send_hover(None);
        if self.view.mode == Mode::Explore {
            self.paint_figure(ctx, layout, false);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.present = false;
            let tree = self.keyboard.tree(self.view.mode);
            self.view.focus.path = tree.path_to(windows::export::PRESENT);
            self.view.focus.mode = KeyMode::Navigation;
        }
    }

    /// One frame on the root `ui`. The first frame a pointer button is held takes the hold's history key, which every
    /// edit sent until the release goes under, the release frame's too; the release frame ends it after its edits, so
    /// the drag's entry closes and the engine logs it once (R-458 F1). A press released within one frame holds nothing:
    /// its edits are commands, each under a fresh key. The snapshot is read again after the frame's edits, so it, the
    /// console and every control read the edit at once.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.collect_png_note();
        if self.is_open(Window::Measure) {
            self.dimension.follow(&self.snapshot.sim);
            self.dimension.backend = self.side.measure_backend();
            if self.dimension.run() {
                ctx.request_repaint();
            }
        } else {
            self.dimension.clear();
        }
        let down = ctx.input(|i| i.pointer.any_down());
        if self.hold.is_none() && down {
            self.hold = Some(self.fresh_key());
        }
        self.frame(ui);
        self.device_prompt_ui(&ctx);
        if !down {
            if let Some(key) = self.hold.take() {
                self.manifold.charts.ended(key);
                self.side.engine().end_key(key);
                self.reread = true;
            }
            if std::mem::take(&mut self.recompile_at_release) {
                self.side.recompile();
            }
        }
        if std::mem::take(&mut self.reread) {
            self.read();
        }
        // At the end, so a compile this frame began asks for the next.
        if self.side.compiling() || self.side.computing() {
            ctx.request_repaint();
        }
        // The frame after an answer too, which draws it.
        if self.standings.pending() {
            self.standings.poll();
            ctx.request_repaint();
        }
    }

    /// The frame's work on the root `ui`, between the hold's start and end.
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Ctrl +/- zooms time on a time-axis chart, so egui's own UI zoom on those keys stands aside; and no path
        // leaves the transport playing, as time is the axis then.
        if let Some(axis) = self.windows.chart.time_click.take() {
            self.builder_time(axis);
        }
        if let Some(warning) = self.windows.chart.warning.take() {
            self.log_warning(warning);
        }
        self.sync_time_axis();
        let held = self.time_axis.is_some();
        ctx.options_mut(|o| o.zoom_with_keyboard = !held);
        if held {
            self.view.transport.playing = false;
        }
        // Held, F3 toggles once: the system's repeats are not presses.
        let f3 = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: Key::F3,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            })
        });
        if !self.present && f3 {
            self.shown = !self.shown;
        }
        // A request of the GUI's own moved the state: read it before the clock advances from it.
        if std::mem::take(&mut self.reread) {
            self.read();
        }
        // Play stops at the horizon however it came there: a scrub, or the loop turned off while it stood there. The clock
        // only holds, so no edit of its tells.
        if !self.view.transport.looping
            && self.clock.playhead(self.snapshot.render.playhead.t) >= self.snapshot.sim.horizon.t
        {
            self.view.transport.playing = false;
        }
        let transport = self.view.transport;
        let playing = Playing {
            transport,
            t: self.snapshot.render.playhead.t,
            horizon: self.snapshot.sim.horizon.clone(),
            figure: self.side.standing(transport),
        };
        let orbit = explore::trajectory::shown(
            self.trajectory.tab,
            self.trajectory.first(),
            &self.view.kept_orbits,
        );
        let span = orbit.map_or(0.0, |o| o.path_t);
        let moving = self.trajectory.moving(orbit.is_some())
            || (self.is_open(Window::Inspector) && self.windows.inspector.moving());
        // One tick a frame: a discarded pass's rerun of the frame is not another (the mock's clock counts ticks).
        let first_pass = ctx.current_pass_index() == 0;
        let ticked = self.side.time_source().map(|source| {
            (
                first_pass
                    .then(|| self.clock.frame(source, &playing))
                    .flatten(),
                source.rate_hz(),
                source.held_seconds(),
            )
        });
        let now = ctx.input(|i| i.time);
        // What turns reads the wall clock, unless the source holds it (capture mode's frozen clock).
        let mut seconds = now;
        if let Some((edit, rate_hz, held)) = ticked {
            seconds = held.unwrap_or(now);
            if transport.playing || moving {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(1.0 / rate_hz));
            }
            if let Some(edit) = edit {
                if let Edit::Render(RenderField::Playhead(p)) = &edit.edit {
                    // At the horizon the clock stops, and so does the transport, unless it loops.
                    if p.t >= playing.horizon.t && !transport.looping {
                        self.view.transport.playing = false;
                    }
                }
                self.side.engine().set_field(edit);
            }
        } else if moving {
            ctx.request_repaint();
        }
        let due = self
            .last_read
            .is_none_or(|last| now - last >= SNAPSHOT_INTERVAL_S);
        if due {
            self.read();
            self.last_read = Some(now);
        }
        if !due {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(SNAPSHOT_INTERVAL_S));
        }
        self.follow_sample();
        self.trajectory.advance(seconds, span);
        self.windows
            .inspector
            .advance(seconds, &mut self.view.inspector.t_cursor);
        // Only Explore's shown layer lays the splitters' handles, so only there can a drag take one; one that began
        // there is followed to its end, wherever the pointer and the layer then are.
        let held = Layout::with_splits(ui.max_rect(), ctx.pixels_per_point(), &self.splits);
        self.follow_splitter(&ctx, &held);
        self.follow_console_edge(&ctx, &held);
        self.lower_auto_opened_console(&held);
        let layout = Layout::with_splits(ui.max_rect(), ctx.pixels_per_point(), &self.splits);
        if self.present {
            self.presenting(&ctx, &layout);
            return;
        }
        if !self.shown {
            // Hidden, no console changes what covers the figure: it is painted now. Shown, once the frame's keys and
            // controls have settled the console (below).
            if self.view.mode == Mode::Explore {
                self.paint_figure(&ctx, &layout, false);
            }
            // Hidden, the layer takes no key: it forgets the ones it held, whose releases now go to egui. The hover,
            // the layer's, goes with it.
            self.keyboard.stand_down();
            self.send_hover(None);
            return;
        }
        let mut actions = Actions::default();
        let mut out = explore::manifold_view::Out {
            tilting: self.manifold.charts.tilting(&self.snapshot.sim).cloned(),
            ..Default::default()
        };
        let mut edits = Vec::new();
        explore::manifold_view::join(self.keyboard.tree_mut(Mode::Explore));
        explore::manifold_view::join_targets(
            self.keyboard.tree_mut(Mode::Explore),
            &self.manifold.charts.choices(&self.snapshot.sim),
        );
        explore::manifold_view::saved::join(
            self.keyboard.tree_mut(Mode::Explore),
            &self.manifold.charts,
            &self.snapshot.sim,
        );
        explore::trajectory::join_kept(
            self.keyboard.tree_mut(Mode::Explore),
            self.view.kept_orbits.orbits.len(),
        );
        explore::trajectory::join(self.keyboard.tree_mut(Mode::Explore), &self.trajectory);
        explore::compass::join(
            self.keyboard.tree_mut(Mode::Explore),
            &self.manifold.compass,
            &self.snapshot.sim,
            &mut self.view.focus,
        );
        windows::chart_builder::join_presets(
            self.keyboard.tree_mut(self.view.mode),
            self.windows.chart.presets.len(),
        );
        windows::run::join(
            self.keyboard.tree_mut(self.view.mode),
            &self.windows.run.quality,
        );
        let mut content = self.side.stain_content();
        self.follow_shaders(&ctx, content.as_mut());
        if let Some(content) = content.as_mut().filter(|_| self.view.mode == Mode::Stain) {
            let graph = &self.snapshot.render.stain_graph;
            let selected = self.stain.selected().and_then(|id| graph.node(id));
            self.standings.list(content, selected);
        }
        let mut stain_out = stain::Out::default();
        stain::join(
            self.keyboard.tree_mut(Mode::Stain),
            &self.snapshot.render.stain_graph,
            &self.stain,
            content.as_ref(),
        );
        self.follow_console_cover(&layout);
        let activated = self
            .keyboard
            .run(&ctx, self.view.mode, &mut self.view.focus, now);
        // A grid view's cell cursor follows interaction mode on the compass (R-452 C6).
        explore::compass::follow_focus(
            &self.view.focus,
            &self.snapshot.sim,
            &mut self.manifold.compass,
        );
        let mut window_edits = Vec::new();
        let mut acts = Acts::default();
        for scope in self.keyboard.left().to_vec() {
            if let Some(e) = windows::REGISTRY.iter().find(|e| e.scope == scope) {
                self.close_window(&ctx, e.window);
            }
        }
        for id in &activated {
            // × in a window, Enter on it: the window closes through the window rule, the focus back on its opener.
            if let Some(window) = windows::closed_by(id) {
                self.close_window(&ctx, window);
            }
            self.activate_in_window(id, &mut window_edits, &mut acts);
            if windows::opened_by(id).is_some() {
                actions.open.push(id);
            }
        }
        for id in activated {
            explore::top_bar::activate(id, &mut actions);
            explore::overlays_menu::activate(id, &self.snapshot.render.overlays, &mut actions);
            explore::manifold_view::activate(id, &self.snapshot, &mut self.manifold, &mut out);
            if self.time_axis.is_none() {
                explore::time::activate(id, &self.snapshot, &mut self.view.transport, &mut edits);
            }
            explore::trajectory::activate(id, &mut self.view.kept_orbits, &mut self.trajectory);
            let graph = &self.snapshot.render.stain_graph;
            stain::activate(id, &mut self.stain, graph, content.as_ref(), &mut stain_out);
        }
        for adjust in self.keyboard.adjusted().to_vec() {
            let tilt_mode = self.manifold.compass.mode == explore::manifold_view::Touch::Tilt
                && self.manifold.compass.view == explore::compass::views::CompassView::Cube;
            match self
                .time_axis
                .as_mut()
                .map_or(explore::time_mode::Taken::Pass, |c| {
                    c.take(&adjust, tilt_mode)
                }) {
                explore::time_mode::Taken::Panned => continue,
                explore::time_mode::Taken::Refused(reason) => {
                    self.log_info(reason.to_owned());
                    continue;
                }
                explore::time_mode::Taken::Pass => {}
            }
            explore::manifold_view::adjust(&adjust, &self.snapshot, &mut self.manifold, &mut out);
            if self.time_axis.is_none() {
                explore::time::adjust(
                    &adjust,
                    &self.snapshot,
                    &mut self.view.transport,
                    &mut edits,
                );
            } else if matches!(adjust.scope, explore::time::SCRUBBER | explore::time::SPEED) {
                // ← → on Time do nothing and say why, once while the reason is the footer's latest line.
                let reason = self.time_axis.as_ref().map(|c| c.reason().to_owned());
                if let Some(reason) = reason {
                    if self.latest.as_ref().map(|l| l.message.as_str()) != Some(reason.as_str()) {
                        self.log_info(reason);
                    }
                }
            }
            explore::trajectory::adjust(&adjust, span, &mut self.trajectory);
            windows::run::adjust(&adjust, &mut self.windows.run);
            windows::chart_builder::adjust(&adjust, &mut self.windows.chart);
            windows::decoder::adjust(&adjust, &mut self.windows.decoder, &self.snapshot.sim.links);
            windows::inspector::adjust(
                &adjust,
                &mut self.windows.inspector,
                &mut self.view.inspector.t_cursor,
            );
            stain::adjust(
                &adjust,
                &self.stain,
                &self.snapshot.render.stain_graph,
                content.as_ref(),
                &mut stain_out,
            );
        }
        for scroll in self.keyboard.scrolled().to_vec() {
            windows::console::scroll(&scroll, &mut self.windows.console, &self.console);
        }
        self.undo_keys(&ctx);
        self.shortcuts(&ctx, &mut actions, &mut edits, &mut out);
        self.console_shortcut(&ctx);
        if let Some(due) = self.keyboard.next_repeat_s() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((due - now).max(0.0)));
        }
        self.keyboard.clear_places();
        let tree = self.keyboard.tree(self.view.mode);
        // The breadcrumb's focus path is drawn only while keyboard navigation is on, as the ring is (R-460 H4).
        let breadcrumb = if self.keyboard.navigating() {
            explore::breadcrumb::text(tree, &self.view.focus)
        } else {
            String::new()
        };
        let at = self.manifold.charts.at(&self.snapshot.sim);
        explore::top_bar::show(
            ui,
            layout.top_bar,
            &self.snapshot,
            &explore::top_bar::TopBar {
                mode: self.view.mode,
                breadcrumb: &breadcrumb,
                keys: self.view.focus.mode,
                f3_fill: self.view.f3_fill,
                home_dimmed: (!explore::manifold_view::reset::home_enabled(at))
                    .then(|| explore::manifold_view::reset::dimmed_because(at)),
                refused: None,
                lines: &self.lines,
            },
            &mut self.keyboard,
            &mut actions,
        );
        // The console the keys or the top bar asked for is over the page, whose hover is read below.
        self.open_asked_console(&ctx, &mut actions);
        let focused = self.scroll_focus();
        if self.view.mode == Mode::Explore {
            // The figure is painted after the panels: the quads it draws are taken in first, so Time reads the share of
            // the figure painted this frame, not the last one.
            self.side.collect();
        }
        match self.view.mode {
            Mode::Explore => self.explore(ui, &layout, focused.clone(), &mut out, &mut edits),
            Mode::Stain => {
                let free = self.footer(ui, &layout, &mut actions);
                self.log_problems(content.as_ref());
                self.stain_page(
                    ui,
                    (&layout, free),
                    content.as_ref(),
                    focused.clone(),
                    &mut stain_out,
                    &mut actions,
                );
                self.send_hover(None);
            }
        }
        self.shader_asks(&mut stain_out);
        stain::settle(
            &mut self.stain,
            &self.snapshot.render.stain_graph,
            &mut stain_out,
        );
        if stain_out.loads {
            self.shaders.loaded();
        }
        let stain_edited = !stain_out.edits.is_empty();
        edits.append(&mut stain_out.edits);
        // During a hold, a param's drag edits the graph every frame: auto-recompile waits for the hold's end, one
        // recompile per drag (applied per R-369).
        if stain_edited && self.stain.auto_recompile && self.hold.is_some() && !stain_out.recompile
        {
            self.recompile_at_release = true;
        }
        let recompile = stain_out.recompile
            || (stain_edited && self.stain.auto_recompile && self.hold.is_none());
        if self.view.mode == Mode::Explore {
            self.footer(ui, &layout, &mut actions);
        }
        // And the footer's click.
        self.open_asked_console(&ctx, &mut actions);
        let (closed, held) =
            self.draw_windows(&ctx, &layout, focused, &mut window_edits, &mut acts);
        // The engine side, not the window, computes: the window only says what was pressed, by a click or a key.
        if std::mem::take(&mut self.windows.run.recompute) {
            self.side.recompute();
        }
        if std::mem::take(&mut self.windows.run.cancel) {
            self.side.cancel_compute();
            // Don't let play go on: the next landing asks for its quads and undoes the cancel.
            self.view.transport.playing = false;
        }
        // Pane 1's edit, once over: the IC as built integrated through `computeICState`, and the orbit handed back.
        if let Some(ic) = self.windows.inspector.take_request() {
            match self.side.inspect_state(&self.snapshot.sim, &ic) {
                Some(routed) => self
                    .windows
                    .inspector
                    .integrated(routed, &mut self.view.inspector.t_cursor),
                None => self.windows.inspector.unintegrated = true,
            }
        }
        self.follow_inspector();
        let ic_request = actions.ic_file.take();
        self.follow_ic_file(&ctx, ic_request);
        // A move or resize ended: the places are saved (R-461 I4).
        if !held && self.places.release() {
            self.save_settings();
        }
        for window in closed {
            self.close_window(&ctx, window);
        }
        self.act(&ctx, acts);
        // The console is settled for the frame: what it leaves of the figure is known (R-463 K2).
        if self.view.mode == Mode::Explore {
            self.paint_figure(&ctx, &layout, true);
            self.paint_reticle(&ctx, &layout);
        } else {
            self.follow_preview(&ctx, &layout);
        }
        // A click on a text field starts typing in it, on every page and in every window (R-456).
        self.keyboard
            .follow_text_clicks(&ctx, self.view.mode, &mut self.view.focus);
        self.follow_console_cover(&layout);
        self.draw_ring(&ctx);
        if let Some(overlays) = actions.overlays.take() {
            edits.push(engine::contract::set_field::SetField {
                edit: Edit::Render(RenderField::Overlays(overlays)),
                no_history: false,
            });
        }
        if std::mem::take(&mut actions.debug_view) {
            edits.push(explore::top_bar::debug_view_edit(
                !self.snapshot.render.debug_view,
            ));
        }
        if std::mem::take(&mut actions.save_overlays) {
            self.overlay_default = self.snapshot.render.overlays.clone();
        }
        if std::mem::take(&mut actions.home) {
            out.fresh.push(explore::manifold_view::reset::home(
                self.manifold.charts.at(&self.snapshot.sim),
            ));
        }
        if std::mem::take(&mut actions.save_view) {
            out.chart = Some(explore::manifold_view::saved::Switch::Save);
        }
        let asked = std::mem::take(&mut actions.open);
        self.apply(&ctx, actions);
        for edit in edits {
            self.send(vec![edit]);
        }
        // After the frame's edits, so it is the edited graph that is compiled.
        if recompile {
            self.side.recompile();
        }
        // Locked, every basis edit turns about the pin (render_gui_spec §G4): the Manifold view's and the windows'. Each
        // is sent with its recentring as one command, one history entry.
        for edit in window_edits {
            out.send_edit(edit);
        }
        // In the order the routes asked, each against the state the sends before it leave (`Out::sends`).
        for command in out.sends(&self.snapshot.sim) {
            self.send(command);
        }
        for command in std::mem::take(&mut out.fresh) {
            self.send_fresh(command);
        }
        if let Some(switch) = out.chart.take() {
            let now = out.now(&self.snapshot.sim);
            self.switch_chart(switch, &now);
        }
        for line in std::mem::take(&mut out.refusals) {
            self.log_warning(line);
        }
        self.notices.append(&mut out.notices);
        self.manifold.charts.preset_home = self.windows.chart.applied_home;
        let presets: Vec<_> = self.windows.chart.user_presets().cloned().collect();
        if std::mem::take(&mut out.save_settings) || presets != self.saved_chart_presets {
            self.saved_chart_presets = presets;
            self.save_settings();
        }
        // The windows asked for, each with the control that opened it: a click, Enter, or the Manifold view's and the
        // Trajectory panel's own openers.
        let mut opens: Vec<(Window, Option<ScopeId>)> = Vec::new();
        for id in asked {
            if let Some(w) = windows::opened_by(id) {
                opens.push((w, Some(id)));
            }
        }
        for window in std::mem::take(&mut out.windows) {
            let opener = match window {
                Window::ChartBuilder => explore::manifold_view::BUILDER,
                Window::Decoder => explore::manifold_view::DECODER,
                _ => explore::manifold_view::OPEN_INSPECTOR,
            };
            opens.push((window, Some(opener)));
        }
        if let Some(opener) = self.trajectory.open_inspector.take() {
            opens.push((Window::Inspector, Some(opener)));
        }
        for (window, opener) in opens {
            self.open_window(&ctx, window, opener);
        }
        if self.keyboard.shortcuts_open {
            let rows = self.keyboard.tree(self.view.mode).shortcuts();
            let rect = crate::keyboard::overlay::show(&ctx, rows);
            self.keyboard.overlay_drawn(rect);
        }
        if self.about_open {
            crate::about::show(&ctx, &mut self.about_open);
        }
    }

    /// The Explore page below the top bar: the Manifold view, the figure's gestures, its axis labels and the lock's
    /// reticle, the compass, and the regions later tasks fill.
    fn explore(
        &mut self,
        ui: &mut egui::Ui,
        layout: &Layout,
        focused: Option<String>,
        out: &mut explore::manifold_view::Out,
        edits: &mut Vec<engine::contract::set_field::SetField>,
    ) {
        explore::place(&mut self.keyboard, layout);
        self.manifold.console_top = self.console_open.then(|| self.console_rect(layout).min.y);
        // The figure's canvas is `layout.figure`; its points are read in `layout.field`, which no splitter moves.
        let (canvas, field) = (layout.figure, layout.field);
        // Each panel draws in a child of its own, so how many widgets it draws (the trajectory panel's change with the
        // orbit shown) never moves the ids of the widgets drawn after it, and a click that lands as the panel changes
        // still reaches its widget.
        let mut own =
            |salt: &str| ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(ui.max_rect()));
        explore::trajectory::show(
            &mut own("trajectory"),
            layout.trajectory,
            &mut explore::trajectory::Panel {
                kept: &mut self.view.kept_orbits,
                scratch: &mut self.trajectory,
                keyboard: &mut self.keyboard,
                trace: &self.trace_style,
                library: &self.lines.library,
            },
        );
        explore::time::show(
            &mut own("time"),
            layout.time,
            &mut explore::time::Panel {
                snapshot: &self.snapshot,
                transport: &mut self.view.transport,
                keyboard: &mut self.keyboard,
                edits,
                held: self.time_axis.as_ref().map(|c| c.reason()),
                refining: self.side.refining(),
            },
        );
        explore::legend::show(
            &mut own("legend"),
            layout.legend,
            &self.snapshot.legend,
            &mut self.keyboard,
        );
        let focused_figure = self
            .view
            .focus
            .path
            .last()
            .is_some_and(|f| f == explore::FIGURE);
        // The Measure tool owns the figure's drag while its window is open: no pan or zoom under it.
        let pin = if self.is_open(Window::Measure) {
            self.dimension
                .gesture(ui, canvas, field, &self.side, &self.snapshot.sim);
            None
        } else {
            explore::manifold_view::navigate::figure(
                ui,
                canvas,
                field,
                focused_figure,
                &self.snapshot,
                &mut self.manifold,
                out,
            )
        };
        if let Some(at) = pin {
            self.pin_at(at);
        }
        // The compass takes its drag before the Manifold view is drawn, and the view reads the state as the frame's
        // edits leave it, the drag's among them, so its sliders show the drag's target in the frame the pointer moves,
        // with the snapshot and the compass's readout (REQ-GUI-206).
        explore::compass::take(
            ui,
            layout.compass,
            &self.snapshot.sim,
            &mut self.manifold,
            out,
        );
        let targeted;
        let shown = if out.edits.is_empty() && out.commands.is_empty() {
            &self.snapshot
        } else {
            let mut snapshot = self.snapshot.clone();
            snapshot.sim = out.now(&snapshot.sim);
            targeted = snapshot;
            &targeted
        };
        let locked = self.snapshot.sim.lock.locked;
        // The lock edit lands a read later: keep the pin until the snapshot says locked.
        let pin = if locked {
            self.manifold.lock_at.take()
        } else {
            None
        };
        self.manifold.time_lock_text = self.time_axis.as_mut().and_then(|chart| {
            chart.follow(&self.snapshot.sim.plane);
            match (locked, pin) {
                (false, _) => chart.lock = None,
                (true, Some(pin)) => {
                    let _ = chart.lock_at(pin);
                }
                (true, None) => {}
            }
            chart.lock_badge_held()
        });
        if self.time_axis.is_none() {
            if !locked {
                self.left_lock = None;
            }
            self.manifold.time_lock_text = self.left_lock.clone();
        }
        let mut panel = explore::manifold_view::Panel {
            snapshot: shown,
            scratch: &mut self.manifold,
            keyboard: &mut self.keyboard,
            focus: &self.view.focus.path,
            out,
        };
        explore::manifold_view::show(ui, layout.manifold_view, &mut panel);
        if let Some(id) = out.focus.take() {
            let tree = self.keyboard.tree(self.view.mode);
            self.view.focus.path = tree.path_to(id);
            self.view.focus.mode = KeyMode::Navigation;
        }
        self.manifold.compass.hover = self.hover_sent;
        let now = out.now(&self.snapshot.sim);
        explore::compass::show(
            ui,
            layout.compass,
            &now,
            &mut windows::Keys {
                keyboard: &mut self.keyboard,
                focused,
            },
            &mut self.manifold,
            out,
        );
        // The axes stand against the figure's own edges, the view square's, not the canvas's around it.
        let (figure, span) = explore::axis_labels::figure_in(canvas, field);
        let (strip_x, strip_y) = explore::axis_labels::strips(figure);
        let sim = &self.snapshot.sim;
        let ticks = self.lines.visible && !self.lines.axes.ends_only;
        let figure_axes = self.figure_axes(figure, span);
        let left = explore::axis_labels::left_room(figure, layout.axis_y);
        if ticks {
            let tick_rects = explore::lines::tick_rects(
                &self.lines,
                ui.painter(),
                figure,
                left,
                &figure_axes.scales,
            );
            let titles = explore::axis_labels::titles(sim);
            explore::axis_labels::paint_titles(
                &ui.painter_at(explore::axis_labels::axes_room(figure, left)),
                ui.style(),
                figure,
                &tick_rects,
                &titles,
            );
        } else {
            let labels = figure_axes
                .labels()
                .unwrap_or_else(|| explore::axis_labels::axes_of(sim, span));
            explore::axis_labels::show(ui, strip_x, strip_y, figure, &labels);
        }
        let (hover_x, hover_y) =
            explore::axis_labels::hover_strips((strip_x, strip_y), canvas, left);
        explore::axis_labels::hover(ui, hover_x, hover_y, figure, &figure_axes);
        let off = !engine::contract::links::off_default(&sim.links).is_empty();
        let mut text = explore::badge::text(&sim.links);
        if let Some(mode) = &self.time_axis {
            let time = mode.badge(self.snapshot.render.playhead.t);
            text = if text.is_empty() {
                format!("[{time}]")
            } else {
                format!("{text}   [{time}]")
            };
        }
        let strip_item = self.time_axis.as_ref().map(|m| m.strip());
        let tooltip = explore::badge::tooltip(&sim.links);
        explore::badge::show(ui, layout.header, &text, off, tooltip);
        if let Some(item) = strip_item {
            explore::time_mode::strip_item(ui, layout.header, &item);
        }
        if ticks {
            // The strips' share of the ticks, and the corner under the vertical strip, where the end labels of both
            // rulers overhang; the figure's layer draws the share over the canvas. The clips are disjoint, so no label
            // is drawn twice.
            let room_y = egui::Rect::from_min_max(egui::pos2(left, strip_y.min.y), strip_y.max);
            let corner = egui::Rect::from_min_max(
                egui::pos2(left, strip_x.min.y),
                egui::pos2(strip_x.min.x, strip_x.max.y),
            );
            for strip in [strip_x, room_y, corner] {
                explore::lines::paint_axes(
                    &self.lines,
                    &ui.painter_at(strip),
                    figure,
                    left,
                    &figure_axes.scales,
                );
            }
        }
        // The splitters' handles, after the panels, so they take the pointer at the boundaries; a double-click resets
        // one, and the layout is saved (R-462 J3, J5).
        let resets = crate::layout::splitters(ui, layout);
        let default = Layout::new(layout.window, ui.ctx().pixels_per_point());
        for splitter in &resets {
            layout.reset(&default, *splitter, &mut self.splits);
        }
        if !resets.is_empty() {
            self.save_settings();
        }
        let ctx = ui.ctx().clone();
        let uncovered = self.uncovered(canvas, layout);
        let pointer = ctx.pointer_hover_pos();
        // A pointer carrying a window, by its title bar or an edge, hovers no figure point (R-461; gui_state_contract
        // §2's hover is the figure point under the cursor), nor one on a splitter or dragging it (R-462).
        let carrying = windows::REGISTRY
            .iter()
            .any(|e| windows::held(&ctx, e).is_some())
            || self.splitting.is_some()
            || self.console_drag.is_some()
            || pointer.and_then(|p| layout.splitter_at(p)).is_some()
            || pointer.is_some_and(|p| {
                self.console_open
                    && crate::layout::console_handle(self.console_rect(layout)).contains(p)
            });
        let over_figure = !carrying
            && pointer
                .and_then(|p| ctx.layer_id_at(p))
                .is_none_or(|layer| layer == ui.layer_id());
        // The figure point is read in the field, over the whole canvas.
        self.lines.points.last_hover = self.hover_sent.or(self.lines.points.last_hover);
        self.send_hover(explore::hover_label::figure_point(
            uncovered,
            field,
            pointer.filter(|p| uncovered.contains(*p)),
            over_figure,
        ));
        if let (Some(sample), Some(cursor), Some(_)) =
            (&self.snapshot.sample, pointer, self.hover_sent)
        {
            let mut text = explore::hover_label::text(
                sample,
                self.snapshot.render.playhead.t,
                self.snapshot.sim.horizon.t,
            );
            if let (Some(mode), Some([s, u])) = (&self.time_axis, self.hover_sent) {
                if let Some(line) = mode.hover_line(s, u) {
                    text = format!("{line}\n{text}");
                }
            }
            if self.windows.display.crosshair {
                explore::hover_label::crosshair(&ctx, uncovered, cursor);
            }
            explore::hover_label::show(&ctx, uncovered, cursor, text);
        }
        self.follow_listen(&ctx, layout);
        self.draw_orbits(&ctx, uncovered, field);
        // The real engine's hover: the trajectory under the cursor traced on the figure, the pixel's outcome beside it.
        if let (Some(path), Some(cursor), Some(_)) =
            (self.side.hover_path(), pointer, self.hover_sent)
        {
            let start = self.side.hover_start().map(|(start, _)| start);
            let path = match start.and_then(|start| self.longer_path(&start)) {
                Some(longer) => crate::side::HoverPath {
                    label: path.label,
                    ..longer
                },
                None => path,
            };
            let head = self.trajectory_playhead();
            explore::trace_draw::draw(
                &ctx,
                (uncovered, field),
                &path,
                &self.trace_style,
                &self.lines.library,
                head,
            );
            if let Some(label) = path.label {
                explore::hover_label::show(&ctx, uncovered, cursor, label);
            }
        }
    }

    /// Listen's frame, before the traces are drawn: a run that went on changes its line and its sound in one frame.
    fn follow_listen(&mut self, ctx: &egui::Context, layout: &Layout) {
        let on = self.trajectory.listen;
        let head = self.trajectory_playhead().or(self
            .view
            .transport
            .playing
            .then_some(self.snapshot.render.playhead.t));
        // The plan is unclear on a cursor over the map while an orbit is pinned; chose the pin because it is what the
        // panel shows and plays.
        let source = match &self.trajectory.pin {
            Some(pin) => Some(crate::listen::Source {
                start: pin.sample.start,
                budget: None,
                held: true,
                at: pin.sample.at,
            }),
            None => self
                .hover_sent
                .filter(|_| self.trajectory.follow)
                .zip(self.side.hover_start())
                .map(|(at, (start, budget))| crate::listen::Source {
                    start,
                    budget,
                    held: false,
                    at,
                }),
        };
        self.listen.update(crate::listen::Frame {
            on,
            source,
            sim: &self.snapshot.sim,
            site: self.side.trace_site().filter(|_| on),
            head,
            now: ctx.input(|i| i.time),
            // Quads marched on the CPU, or drawn from the browser's one thread, would wait for the run.
            idle: !self.side.computing()
                || (self.side.on_gpu() && cfg!(not(target_arch = "wasm32"))),
        });
        if on {
            // Below the listen row, so the toggle that opened the window stays reachable.
            let mut rect = layout.trajectory;
            rect.min.y =
                (self.trajectory.listen_bottom + 4.0).clamp(rect.min.y, rect.max.y - 120.0);
            crate::listen::view::window(&mut self.listen, ctx, rect, head);
        }
        if let Some(known) = self.listen.known.take() {
            let start = known.start();
            let asked = crate::listen::known::unread(start);
            match self.side.reintegrate(&asked) {
                Some(sample) => {
                    let inputs = explore::trajectory::Inputs::of(&self.snapshot);
                    self.trajectory.pin(sample, inputs);
                }
                None => self.listen.failure = Some("no orbit is traced on this chart".into()),
            }
        }
        if self.listen.busy() {
            ctx.request_repaint();
        } else if self.listen.voices().next().is_some() {
            // An output that stops tells nobody: look again, so what it left is not shown as sounding.
            ctx.request_repaint_after_secs(crate::listen::STOPPED as f32);
        }
    }

    /// The line of the run from `start` as Listen has it, where it has gone on past the map's horizon.
    fn longer_path(
        &self,
        start: &engine::contract::sample::Start,
    ) -> Option<crate::side::HoverPath> {
        let (heard, site, line) = self.listen.line()?;
        let shown = heard.onward() && heard.key.start == *start;
        let (sim, ending) = (&self.snapshot.sim, heard.outcome());
        crate::side::HoverPath::along(line, site, sim, ending).filter(|_| shown)
    }

    /// Draws the kept orbits' traces on the figure, the pinned one's over them, and the sweep's.
    fn draw_orbits(&mut self, ctx: &egui::Context, figure: egui::Rect, field: egui::Rect) {
        let kept = &self.view.kept_orbits.orbits;
        let pin = self.trajectory.pin.as_ref().map(|p| p.sample.start);
        let orbits: Vec<_> = kept.iter().map(|s| s.start).chain(pin).collect();
        let (style, library) = (&self.trace_style, &self.lines.library);
        let count = kept.len();
        // The Trajectory panel plays the orbit of the tab it shows.
        let shown = match self.trajectory.tab {
            explore::trajectory::Tab::UnderCursor => count,
            explore::trajectory::Tab::Kept(i) => i,
        };
        let head = self.trajectory_playhead();
        let mut paths = self.side.orbit_paths(&orbits);
        if let (Some(pin), Some(path)) = (&pin, paths.last_mut()) {
            if let Some(longer) = self.longer_path(pin) {
                *path = Some(longer);
            }
        }
        if let Some((heard, site, line)) = self.listen.line().filter(|_| self.listen.sweeping()) {
            let path =
                crate::side::HoverPath::along(line, site, &self.snapshot.sim, heard.outcome());
            if let Some(path) = path {
                explore::trace_draw::draw(ctx, (figure, field), &path, style, library, None);
            }
        }
        for (i, path) in paths.iter().enumerate() {
            let Some(path) = path else { continue };
            let style = if i < count {
                style.kept(i, library)
            } else {
                style.pinned()
            };
            let head = head.filter(|_| i == shown);
            explore::trace_draw::draw(ctx, (figure, field), path, &style, library, head);
        }
    }

    /// The time the trace's head stands at: the Trajectory panel's playhead while it plays, none otherwise.
    fn trajectory_playhead(&self) -> Option<f64> {
        self.trajectory.playing.then_some(self.trajectory.orbit_t)
    }

    /// This frame's splitter drag, read before anything is drawn, so the layout is drawn where the drag puts it, under
    /// the pointer: the splitter at its edge when the drag began moved by the pointer's travel since its press, held to
    /// its range, the panels on each side of it at their minimums (R-462 J1, J2); back where it began, at its place
    /// then. When the drag ends the layout is saved (J5).
    fn follow_splitter(&mut self, ctx: &egui::Context, layout: &Layout) {
        match crate::layout::held(ctx) {
            Some((splitter, delta)) => {
                let (start, from) = *self
                    .splitting
                    .get_or_insert_with(|| (layout.edge(splitter), self.splits.get(splitter)));
                let fraction = if delta == 0.0 {
                    from
                } else {
                    layout.dragged(splitter, start, delta)
                };
                self.splits.set(splitter, fraction);
            }
            None => {
                if self.splitting.take().is_some() {
                    self.save_settings();
                }
            }
        }
    }

    /// Opens the console if a control in `actions` asked for it, so that it is drawn in this frame, not the next (R-463).
    fn open_asked_console(&mut self, ctx: &egui::Context, actions: &mut Actions) {
        let (console, others): (Vec<_>, Vec<_>) = std::mem::take(&mut actions.open)
            .into_iter()
            .partition(|id| windows::opened_by(id) == Some(Window::Console));
        actions.open = others;
        for opener in console {
            // The page is drawn by now: a basis editor it asked for would paint over the console for this frame.
            if !self.console_open && self.manifold.editing.contains(&true) {
                ctx.request_discard("the console opened over a basis editor");
            }
            self.open_window(ctx, Window::Console, Some(opener));
        }
    }

    /// The Inspector's IC file and clipboard (`windows::inspector::ic_file`): File › Save IC… and Open IC…, a dropped
    /// record, Copy as text, and Ctrl+C and Ctrl+V while the Inspector holds the focus or the pointer and no text field
    /// holds the keyboard, which then keeps both chords as its own.
    fn follow_ic_file(
        &mut self,
        ctx: &egui::Context,
        request: Option<windows::inspector::ic_file::Request>,
    ) {
        use windows::inspector::ic_file::{self, Request};
        use windows::inspector::WINDOW;
        if let Some(text) = self.windows.inspector.copy.take() {
            ctx.copy_text(text);
        }
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            let files = i.raw.dropped_files.iter().map(|f| f.path().to_path_buf());
            files
                .filter(|p| p.to_string_lossy().ends_with(engine::ic_record::EXTENSION))
                .collect()
        });
        let dir = ic_file::default_dir();
        // Save opens the window too: it saves the IC the window holds, and its outcome line is shown there.
        let wants_window = request.is_some() || !dropped.is_empty();
        if wants_window && !self.is_open(Window::Inspector) {
            self.open_window(ctx, Window::Inspector, None);
        }
        let state = &mut self.windows.inspector;
        let sim = &self.snapshot.sim;
        match (request, ic_file::path_in(state, dir.as_deref())) {
            (Some(Request::Save), Some(path)) => {
                state.said = Some(match ic_file::save(state, sim, &ic_file::now(), &path) {
                    Ok(()) => format!("saved {}", path.display()),
                    Err(why) => format!("not saved · {why}"),
                });
            }
            (Some(Request::Open), Some(path)) => ic_file::open_path(state, &path),
            (Some(_), None) => state.said = Some("no folder for IC files: type a path".to_owned()),
            (None, _) => {}
        }
        for path in &dropped {
            ic_file::open_path(state, path);
        }
        let tree = self.keyboard.tree(self.view.mode);
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let ours = tree.window_of(&self.view.focus.path) == Some(WINDOW)
            || pointer.is_some_and(|p| state.shown_at.is_some_and(|r| r.contains(p)));
        let typing = self.keyboard.typing().is_some() || ctx.egui_wants_keyboard_input();
        if !(self.view.windows.open.contains(&Window::Inspector) && ours) || typing {
            return;
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::Copy if state.ic.is_some() => {
                    match ic_file::copy_json(state, sim, &ic_file::now()) {
                        Ok(text) => ctx.copy_text(text),
                        Err(why) => state.said = Some(format!("not copied · {why}")),
                    }
                }
                egui::Event::Paste(text) => ic_file::open_text(state, &text),
                _ => {}
            }
        }
    }

    /// Create & locate's actions the Inspector queued this frame, and its comparison: asked for once per orbit while on,
    /// and taken when delivered for the current request.
    fn follow_inspector(&mut self) {
        use windows::inspector::create_locate::{lock_command, Locate};
        for action in std::mem::take(&mut self.windows.inspector.outbox) {
            match action {
                Locate::Lock(z) => self.send_fresh(lock_command(z)),
                Locate::Mark(z) => self.view.marks.toggle(z),
                Locate::Keep(z) => {
                    let at =
                        windows::inspector::create_locate::placement(&z, &self.snapshot.sim.plane)
                            .at
                            .map_or([0.5, 0.5], |(s, t)| [s, t]);
                    let kept = &mut self.view.kept_orbits;
                    if let Some(sample) = self.side.compute_ic(&z, at) {
                        if !kept.orbits.contains(&sample)
                            && kept.orbits.len() < explore::trajectory::MAX_KEPT
                        {
                            kept.orbits.push(sample);
                        }
                    }
                }
            }
        }
        let inspector = &mut self.windows.inspector;
        if inspector.precision && std::mem::take(&mut inspector.compare_due) {
            if let Some(start) = inspector.trace_start() {
                let key = engine::inspector::gpu_trace::TraceKey {
                    sim: self.snapshot.sim.clone(),
                    start,
                    marks: (
                        engine::inspector::gpu_trace::FAITHFUL,
                        engine::inspector::gpu_trace::PARTED,
                    ),
                };
                if !self.side.compare(key) {
                    inspector.comparison =
                        Some(Err("no comparison on this engine side".to_owned()));
                }
            }
        }
        self.follow_pin();
        if let Some(delivered) = self.side.compared() {
            if self.trajectory.precision_for.as_ref() == Some(&delivered.key) {
                self.trajectory.precision = Some(delivered.result.clone());
            }
            if self.windows.inspector.trace_start() == Some(delivered.key.start) {
                self.windows.inspector.comparison = Some(delivered.result);
            }
        }
    }

    /// The pinned trajectory's comparison, asked for once per pin and sim key while the Inspector is closed (the Inspector, when
    /// open, holds the one job in flight); the panel following the cursor asks for none (`self.precision_hosts`).
    fn follow_pin(&mut self) {
        use engine::inspector::gpu_trace::{Host, Start, TraceKey, FAITHFUL, PARTED};
        let pin = self.trajectory.pin.as_ref().map(|p| p.sample.ic);
        let (host, shown) = match pin {
            Some(z) => (Host::Pinned, Some(z)),
            None => (Host::Following, self.trajectory.last.as_ref().map(|s| s.ic)),
        };
        let key = shown.map(|z| TraceKey {
            sim: self.snapshot.sim.clone(),
            start: Start::Latent(z),
            marks: (FAITHFUL, PARTED),
        });
        // A reading is shown only for the pin and sim key it was asked under: drop it as either changes, the Inspector
        // open or not.
        if self.trajectory.precision_for.is_some() && self.trajectory.precision_for != key {
            self.trajectory.precision_for = None;
            self.trajectory.precision = None;
        }
        if pin.is_none() {
            self.trajectory.precision = None;
        }
        let inspector_open = self
            .view
            .windows
            .open
            .contains(&engine::contract::view_ui::Window::Inspector);
        if inspector_open {
            // A request of the Inspector's replaces the pin's: ask again once it closes.
            if self.trajectory.precision.is_none() {
                self.trajectory.precision_for = None;
            }
            return;
        }
        let Some(key) = key else {
            return;
        };
        if !(self.precision_hosts)(host) || self.trajectory.precision_for.as_ref() == Some(&key) {
            return;
        }
        self.trajectory.precision = None;
        // An engine side that runs no comparison delivers none, so the panel leaves the line out.
        self.side.compare(key.clone());
        self.trajectory.precision_for = Some(key);
    }

    /// The lock's reticle on the figure, and the Inspector's marks, on what the console leaves of it.
    fn paint_reticle(&self, ctx: &egui::Context, layout: &Layout) {
        let sim = &self.snapshot.sim;
        let uncovered = self.uncovered(layout.figure, layout);
        for z in &self.view.marks.marks {
            let at = windows::inspector::create_locate::mark_at(z, &sim.plane, layout.field);
            if let Some(at) = at.filter(|at| uncovered.contains(*at)) {
                windows::inspector::create_locate::crosshair(ctx, uncovered, at);
            }
        }
        let reticle = explore::lock::reticle_at(&sim.lock, &sim.plane, layout.field);
        if let Some(at) = reticle.filter(|at| uncovered.contains(*at)) {
            explore::lock::reticle(ctx, uncovered, at);
        }
    }

    /// Where the console is in `layout`: at its dragged height, or the whole height below the top bar (R-463 K1, K2).
    pub fn console_rect(&self, layout: &Layout) -> egui::Rect {
        if self.windows.console.maximised {
            layout.page
        } else {
            layout.console
        }
    }

    /// A console that opened by itself takes no focus (§G3), so it does not open over the page: a maximised one opens
    /// at its docked height, and one dragged to the top at the default height (applied per R-369).
    fn lower_auto_opened_console(&mut self, layout: &Layout) {
        if std::mem::take(&mut self.console_auto_opened) {
            self.windows.console.maximised = false;
            if layout.console.min.y <= layout.page.min.y {
                self.splits.set_console_top(None);
                self.save_settings();
            }
        }
    }

    /// The console over the whole page, maximised or dragged to the top, leaves [`UNCOVERED_BIGS`]: the panels under it
    /// cannot be reached, by Tab or the arrows, and a focus on one moves to the console, so no ring or key lands on a
    /// panel it covers (R-463 K2; applied per R-369). The focus is not put back when it lowers or closes.
    fn follow_console_cover(&mut self, layout: &Layout) {
        let covering = self.console_open && self.console_rect(layout).min.y <= layout.page.min.y;
        let left = covering.then_some(&UNCOVERED_BIGS[..]);
        self.keyboard.tree_mut(Mode::Explore).leave_uncovered(left);
        self.keyboard.tree_mut(Mode::Stain).leave_uncovered(left);
        let tree = self.keyboard.tree(self.view.mode);
        if tree.is_covered(&self.view.focus.path) {
            self.view.focus.path = tree.window_landing(windows::console::WINDOW);
            self.view.focus.mode = KeyMode::Navigation;
        }
    }

    /// The requests of the points of interest over the figure `clip` showing `span`: a star for each saved point and the
    /// contours of the properties picked, through the line system like every other line.
    pub(crate) fn points_requests(
        &self,
        clip: egui::Rect,
        span: [f64; 4],
    ) -> Vec<engine::render::lines::draw::Request> {
        let points = &self.lines.points;
        if !points.show || points.store.points().is_empty() {
            return Vec::new();
        }
        let plane = &self.snapshot.sim.plane;
        let stars = points.stars(plane);
        let mut requests =
            explore::points::similar_requests(points, &self.lines.library, plane, clip, span);
        requests.extend(explore::points::star_requests(
            &self.lines.library,
            &stars,
            clip,
            span,
        ));
        requests
    }

    /// The computed axes of the figure at `figure` showing `span`: the chart is the latent one until a chart switch or a
    /// blend puts another in the view's place ([`explore::axis_labels::FigureChart`]).
    fn figure_axes(&self, figure: egui::Rect, span: [f64; 4]) -> explore::axis_labels::FigureAxes {
        use engine::render::lines::model::Major;
        let min_px = match self.lines.axes.major.which {
            Major::Auto(px) => px,
            _ => 56.0,
        };
        explore::axis_labels::FigureAxes::compute(
            &explore::axis_labels::FigureChart::of(&self.snapshot.sim),
            span,
            [f64::from(figure.width()), f64::from(figure.height())],
            min_px,
        )
    }

    /// The figure's canvas as it shows: `canvas`, less what an open console covers (R-463 K2). The figure and its marks
    /// are drawn on layers above the windows', so they are clipped to this.
    fn uncovered(&self, canvas: egui::Rect, layout: &Layout) -> egui::Rect {
        let mut shown = canvas;
        if self.console_open {
            shown.max.y = shown.max.y.min(self.console_rect(layout).min.y);
        }
        shown
    }

    /// This frame's drag on the console's top edge, read before anything is drawn, as a splitter's: from its edge when
    /// the drag began by the pointer's travel since its press, held to its range; a maximised console drops to the
    /// height the drag gives. Back where it began, it is as it was. When the drag ends the layout is saved (R-463 K1).
    fn follow_console_edge(&mut self, ctx: &egui::Context, layout: &Layout) {
        let Some(delta) = windows::console_held(ctx) else {
            if self.console_drag.take().is_some() {
                self.save_settings();
            }
            return;
        };
        let rect = self.console_rect(layout);
        let (start, top, maximised) = *self.console_drag.get_or_insert((
            rect.min.y,
            self.splits.console_top(),
            self.windows.console.maximised,
        ));
        if delta == 0.0 {
            self.splits.set_console_top(top);
            self.windows.console.maximised = maximised;
        } else {
            let fraction = layout.console_dragged(start, delta);
            self.splits.set_console_top(Some(fraction));
            self.windows.console.maximised = false;
        }
    }

    /// M, the console scope's shortcut: with the focus in the console, in either mode, on either page, toggles its full
    /// height, as its button does; a search field being typed in keeps its 'm', and the `?` overlay takes every key
    /// (§G3; R-463 K2). The system's repeats of a held press are not presses.
    fn console_shortcut(&mut self, ctx: &egui::Context) {
        let in_console = self
            .view
            .focus
            .path
            .first()
            .is_some_and(|f| f == windows::console::WINDOW);
        if !in_console || ctx.text_edit_focused() || self.keyboard.shortcuts_open {
            return;
        }
        let presses = ctx.input(|i| {
            i.events
                .iter()
                .filter(|e| {
                    matches!(e, egui::Event::Key { key: Key::M, pressed: true, repeat: false, modifiers, .. }
                        if modifiers.is_none())
                })
                .count()
        });
        for _ in 0..presses {
            let console = &mut self.windows.console;
            console.maximised = !console.maximised;
        }
    }

    /// Follows your shaders' folder: read as the Stain page opens and as the window gets the focus back on it, and what
    /// it holds put in `content`.
    // The plan is unclear here; chose these moments, and the panel's Read again, rather than watching the folder, because
    // a file is edited in another window, and nothing is read while nothing can have changed it.
    fn follow_shaders(&mut self, ctx: &egui::Context, content: Option<&mut stain::Content>) {
        let here = self.view.mode == Mode::Stain;
        let back = ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)));
        if here && (back || !self.on_stain) {
            self.shaders.read();
        }
        self.on_stain = here;
        self.shaders.poll();
        if let Some(content) = content.filter(|_| here) {
            self.shaders
                .list(content, &self.snapshot.render.stain_graph);
        }
    }

    /// Does what your shaders' controls asked this frame, and takes one save that came back.
    fn shader_asks(&mut self, out: &mut stain::Out) {
        use stain::yours::Ask;
        for ask in std::mem::take(&mut out.asks) {
            let graph = &self.snapshot.render.stain_graph;
            match ask {
                Ask::Read => self.shaders.read(),
                Ask::Choose { id, file } => self.shaders.choose(id, file),
                Ask::Keep(node) => self.shaders.keep(graph, node),
                Ask::Update(node) | Ask::Revert(node) => {
                    let edit = match ask {
                        Ask::Update(_) => self.shaders.update(graph, node),
                        _ => self.shaders.revert(graph, node),
                    };
                    match edit {
                        Ok((edit, reset)) => {
                            out.edits.push(edit);
                            if !reset.is_empty() {
                                let reset = reset.join(", ");
                                let line = format!("back to the file's own values: {reset}");
                                self.stain.yours.say(Some(node), line, false);
                            }
                        }
                        Err(why) => self.stain.yours.say(Some(node), why, true),
                    }
                }
                Ask::SaveAs {
                    node,
                    id,
                    name,
                    author,
                } => self.shaders.save_as(graph, node, id, name, author),
                Ask::SaveFile(node) => self.shaders.save_file(graph, node),
            }
        }
        // An edit writes the whole graph, so a save's waits for a frame with no other, and outside a drag's one entry.
        if !out.edits.is_empty() || self.hold.is_some() {
            return;
        }
        let Some(saved) = self.shaders.finished() else {
            return;
        };
        out.edits
            .extend(saved.taken(&self.snapshot.render.stain_graph));
        let node = Some(saved.node);
        match saved.result {
            Ok(made) => {
                let form = &mut self.stain.yours.form;
                form.take_if(|f| f.node == saved.node);
                let line = format!("saved as {} in {}", made.id, made.file);
                self.stain.yours.say(node, line, false);
            }
            Err(why) => self.stain.yours.say(node, why, true),
        }
    }

    /// The Stain page (`crate::stain`): its controls clicked act through the one path Enter takes.
    fn stain_page(
        &mut self,
        ui: &mut egui::Ui,
        (layout, free): (&Layout, egui::Rect),
        content: Option<&stain::Content>,
        focused: Option<String>,
        out: &mut stain::Out,
        actions: &mut Actions,
    ) {
        let page = stain::Page {
            graph: &self.snapshot.render.stain_graph,
            content,
            preview: self.side.preview().map(|c| (c, self.format)),
            viewport: layout.figure,
            focus: &self.view.focus.path,
        };
        let mut keys = windows::Keys {
            keyboard: &mut self.keyboard,
            focused,
        };
        let mut clicked = Vec::new();
        stain::show(
            ui,
            layout,
            &page,
            &mut self.stain,
            &mut keys,
            &mut clicked,
            out,
        );
        keys.keyboard.place(stain::STATUS, free);
        stain::status::show(
            ui,
            free,
            page.graph,
            content,
            self.stain.auto_recompile,
            &mut keys,
            &mut clicked,
        );
        for id in clicked {
            if windows::opened_by(id).is_some() {
                actions.open.push(id);
            }
            stain::activate(id, &mut self.stain, page.graph, content, out);
        }
    }

    /// Draws the footer; the room in it left free, which is the stain's status line's in Stain mode.
    fn footer(&mut self, ui: &mut egui::Ui, layout: &Layout, actions: &mut Actions) -> egui::Rect {
        let latest = self.latest.as_ref();
        let footer = explore::footer::Footer {
            counts: self.counts,
            latest: latest.filter(|_| self.view.mode == Mode::Explore),
            memory: self.snapshot.frame.live_memory,
            is_mock: self.side.is_mock(),
            console_open: self.console_open,
        };
        explore::footer::show(ui, layout.footer, &footer, &mut self.keyboard, actions)
    }

    /// Logs each problem and note of the stain as it appears. While it compiles its problems are not known, so one that
    /// is there again after is not a new one.
    fn log_problems(&mut self, content: Option<&stain::Content>) {
        let Some(c) = content.filter(|c| !c.compiling) else {
            return;
        };
        let now = [(Severity::Warn, &c.problems), (Severity::Info, &c.notes)];
        let told = std::mem::take(&mut self.stain_said);
        for (severity, lines) in now {
            for line in lines.iter().filter(|l| !told.contains(l)) {
                self.say(severity, Source::Stain, line.clone());
            }
        }
        self.stain_said = c.problems.iter().chain(&c.notes).cloned().collect();
    }

    /// The focused scope while a focus that moved is still to be scrolled to: for [`windows::SCROLL_FRAMES`] frames
    /// after it moves (a new window's first frame is egui's sizing pass, and its scroll target is lost); after that
    /// the wheel is the user's.
    fn scroll_focus(&mut self) -> Option<String> {
        if self.scrolled_to.0 != self.view.focus.path {
            self.scrolled_to = (self.view.focus.path.clone(), windows::SCROLL_FRAMES);
        }
        let scrolling = self.scrolled_to.1 > 0;
        self.scrolled_to.1 = self.scrolled_to.1.saturating_sub(1);
        self.view.focus.path.last().filter(|_| scrolling).cloned()
    }

    /// Follows the snapshot's sample into the Trajectory panel: the last hovered kept while the pointer is off the
    /// figure, and the pinned IC re-integrated when what its integration read has changed (R-453 D3, D5).
    fn follow_sample(&mut self) {
        let traced = self.side.hover_sample(&self.snapshot);
        self.trajectory
            .hovered(self.snapshot.sample.as_ref().or(traced.as_ref()));
        let inputs = explore::trajectory::Inputs::of(&self.snapshot);
        let side = &mut self.side;
        self.trajectory
            .repin(inputs, |sample| side.reintegrate(sample));
    }

    /// Pins the sample at the figure point `at`, `(s, t)`, in the Trajectory panel: its IC on the chart as it stands,
    /// integrated through the engine side's `computeIC`, held as `ViewUI` state, sending no `SetField` (R-453 D1, D5).
    /// Nothing when the engine side has no `computeIC`.
    pub fn pin_at(&mut self, at: [f64; 2]) {
        self.pinned_t = self
            .time_axis
            .as_ref()
            .and_then(|c| c.open_at(at[0], at[1]));
        let ic = explore::manifold_view::point(&self.snapshot.sim.plane, at[0], at[1]);
        if let Some(sample) = self.side.compute_ic(&ic, at) {
            let inputs = explore::trajectory::Inputs::of(&self.snapshot);
            self.trajectory.pin(sample, inputs);
        }
    }

    /// Sends the hover `at` when it differs from the one last sent: one no-history `SetField` (R-101).
    fn send_hover(&mut self, at: Option<[f64; 2]>) {
        if at != self.hover_sent {
            self.hover_sent = at;
            self.side
                .engine()
                .set_field(explore::hover_label::hover_edit(at));
        }
    }

    /// The letter, Space and Alt+digit shortcuts (render_gui_spec §G2, §G3; R-409 F1): with the focus in the Figure,
    /// Space keeps the orbit under the cursor, or the pinned one, and L toggles listen; in Time, Space plays; on the
    /// compass in the Plücker view's interaction mode, Space steers to the cell cursor (R-452 C6); anywhere, Alt+digit
    /// toggles an overlay. Each acts in either mode, but not while a text field holds the keyboard or the `?`
    /// overlay is open. And + and − zoom a Trajectory view in interaction mode on it (R-453 D6).
    /// Ctrl+Z (Cmd+Z): one undo from the contract's history a press, on either page and in either keyboard mode,
    /// except while a text field holds the keyboard, whose own edit it undoes, or while the `?` overlay, which takes
    /// every key, is open (§G3; R-409 G5; R-52). The system's repeats of a held press are not presses.
    fn undo_keys(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || self.keyboard.shortcuts_open {
            return;
        }
        let presses = ctx.input(|i| {
            i.events
                .iter()
                .filter(|e| {
                    matches!(e, egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                        if crate::keyboard::keymap::undoes(*key, *modifiers))
                })
                .count()
        });
        for _ in 0..presses {
            self.undo();
        }
    }

    fn shortcuts(
        &mut self,
        ctx: &egui::Context,
        actions: &mut Actions,
        edits: &mut Vec<engine::contract::set_field::SetField>,
        out: &mut explore::manifold_view::Out,
    ) {
        if ctx.text_edit_focused()
            || self.keyboard.shortcuts_open
            || self.view.mode != Mode::Explore
        {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        let mut overlays = self.snapshot.render.overlays.clone();
        let presses = explore::overlays_menu::shortcut_presses(&events);
        for i in &presses {
            overlays = explore::overlays_menu::toggled(&overlays, *i);
        }
        if !presses.is_empty() {
            actions.overlays = Some(overlays);
        }
        let pressed = |key: Key| {
            events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, modifiers, .. }
                    if *k == key && modifiers.is_none())
            })
        };
        let scope = self.view.focus.path.first().map(String::as_str);
        // + and − on a Trajectory view in interaction mode zoom it (R-453 D6).
        if self.view.focus.mode == KeyMode::Interaction {
            if let Some(id) = self.view.focus.path.last() {
                for times in explore::trajectory::zoom_presses(&events) {
                    explore::trajectory::zoom_view(id, times, &mut self.trajectory);
                }
            }
        }
        let mut held_space = false;
        if pressed(Key::Space) {
            match scope {
                Some(explore::FIGURE) => {
                    // The first tab's orbit: the pinned one, or the one under the cursor (R-453 D2).
                    explore::trajectory::keep_first(
                        &mut self.view.kept_orbits,
                        &mut self.trajectory,
                    );
                }
                Some(explore::time::TIME) if self.time_axis.is_some() => held_space = true,
                Some(explore::time::TIME) => {
                    explore::time::toggle_play(&self.snapshot, &mut self.view.transport, edits)
                }
                Some(explore::COMPASS) => explore::compass::space(
                    &self.view.focus,
                    &out.now(&self.snapshot.sim),
                    &mut self.manifold,
                    out,
                ),
                _ => {}
            }
        }
        if pressed(Key::L) && scope == Some(explore::FIGURE) {
            self.trajectory.listen = !self.trajectory.listen;
        }
        let in_figure = scope == Some(explore::FIGURE);
        if held_space {
            self.post_held_reason();
        }
        if in_figure && self.view.focus.mode == KeyMode::Interaction {
            self.time_axis_keys(&events);
        }
    }

    /// Enter on control `id` of a window, as its click: each window acts on its own ids.
    fn activate_in_window(&mut self, id: &str, edits: &mut Vec<SetField>, acts: &mut Acts) {
        let w = &mut self.windows;
        w.run.mirror(&self.snapshot.sim.escape);
        w.run.mirror_occupant(&self.snapshot.sim.integrator);
        w.run.mirror_quality(&self.snapshot.sim.quality);
        w.run.mirror_collision(&self.snapshot.sim.collision);
        windows::run::activate(id, &mut w.run, &self.snapshot.sim.horizon, edits);
        windows::profiler::activate(id, &mut w.profiler);
        windows::display::activate(id, &mut w.display);
        let plane = &self.snapshot.sim.plane;
        windows::chart_builder::activate(id, &mut w.chart, plane, edits);
        windows::decoder::activate(id, &mut w.decoder, &self.snapshot.sim.links, edits);
        windows::inspector::activate(
            id,
            &mut w.inspector,
            &mut self.view.inspector.t_cursor,
            &mut self.view.kept_orbits,
            edits,
        );
        let sidecar =
            crate::share::Sidecar::of(&self.snapshot.sim, &self.snapshot.render, self.view.f3_fill);
        if let Some(act) = windows::export::activate(id, &mut w.export, &sidecar) {
            acts.export.push(act);
        }
        if let Some(act) = windows::console::activate(id, &mut w.console, &self.console) {
            acts.console.push(act);
        }
    }

    /// Draws the open windows, the console last, each at its place (R-461): moved or resized by a drag on its title bar
    /// or its edges. Returns those closed by their ×, and whether a drag holds one.
    fn draw_windows(
        &mut self,
        ctx: &egui::Context,
        layout: &Layout,
        focused: Option<String>,
        edits: &mut Vec<SetField>,
        acts: &mut Acts,
    ) -> (Vec<Window>, bool) {
        let mut closed = Vec::new();
        let mut held = false;
        let mut resets = false;
        let mut open = self.view.windows.open.clone();
        if self.console_open {
            open.push(Window::Console);
        }
        let ppp = ctx.pixels_per_point();
        let view_px =
            [layout.figure.width(), layout.figure.height()].map(|v| (v * ppp).round() as u32);
        let console_rect = self.console_rect(layout);
        let mut keys = windows::Keys {
            keyboard: &mut self.keyboard,
            focused,
        };
        for window in open {
            let e = windows::entry(window);
            let default = if window == Window::Console {
                console_rect
            } else {
                windows::rect(window, layout)
            };
            let mut rect = if windows::place::movable(window) {
                self.places.shown(window, default, layout.window)
            } else {
                default
            };
            // This frame's drag first, so the window is drawn under the pointer, never a frame behind it.
            if let Some(grip) = windows::held(ctx, e) {
                let total = ctx
                    .input(|i| i.pointer.total_drag_delta())
                    .unwrap_or_default();
                self.places.drag(window, grip, rect, total, layout.window);
                rect = self.places.shown(window, default, layout.window);
                held = true;
            }
            let w = &mut self.windows;
            let dimension = &mut self.dimension;
            let snapshot = &self.snapshot;
            let time_axis = &self.time_axis;
            let still = windows::frame(
                ctx,
                e,
                rect,
                &mut keys,
                window != Window::Console,
                |ui, keys| match window {
                    Window::Run => {
                        w.run.mirror(&snapshot.sim.escape);
                        w.run.mirror_occupant(&snapshot.sim.integrator);
                        w.run.mirror_quality(&snapshot.sim.quality);
                        w.run.mirror_collision(&snapshot.sim.collision);
                        windows::run::show(
                            ui,
                            keys,
                            &mut w.run,
                            &snapshot.sim.horizon,
                            time_axis.as_ref(),
                            edits,
                        )
                    }
                    Window::Profiler => {
                        windows::profiler::show(ui, keys, &mut w.profiler, self.side.trace())
                    }
                    Window::Export => {
                        let sidecar = crate::share::Sidecar::of(
                            &snapshot.sim,
                            &snapshot.render,
                            self.view.f3_fill,
                        );
                        if let Some(act) =
                            windows::export::show(ui, keys, &mut w.export, &sidecar, view_px)
                        {
                            acts.export.push(act);
                        }
                    }
                    Window::Display => windows::display::show(ui, keys, &mut w.display),
                    Window::Measure => windows::measure::show(ui, keys, dimension),
                    Window::ChartBuilder => {
                        let view = windows::chart_builder::View {
                            plane: &snapshot.sim.plane,
                            viewport: layout.figure.size(),
                            time_axis: time_axis.as_ref(),
                        };
                        windows::chart_builder::show(ui, keys, &mut w.chart, &view, edits)
                    }
                    Window::Decoder => windows::decoder::show(
                        ui,
                        keys,
                        &mut w.decoder,
                        (&snapshot.sim.links, &snapshot.sim.plane),
                        edits,
                    ),
                    Window::Inspector => windows::inspector::show(
                        ui,
                        keys,
                        &mut w.inspector,
                        &mut self.view.inspector.t_cursor,
                        (&mut self.view.kept_orbits, edits, &snapshot.sim.plane),
                        explore::trace_draw::Look {
                            trace: &self.trace_style.trace,
                            library: &self.lines.library,
                        },
                    ),
                    Window::Console => {
                        let view = windows::console::View {
                            entries: &self.console,
                            counts: self.counts,
                            commands: self.view.mode == Mode::Stain,
                        };
                        let shown = windows::console::show(ui, keys, &mut w.console, &view);
                        acts.console.extend(shown);
                    }
                },
            );
            if !still {
                closed.push(window);
            }
            // The console's top edge: a double-click resets the height, and the layout is saved (R-463 K1; R-462 J3).
            if window == Window::Console && windows::console_edge(ctx, rect) {
                self.splits.set_console_top(None);
                self.windows.console.maximised = false;
                resets = true;
                // As its maximise click: drawn, and the figure clipped, at the new height in this frame.
                ctx.request_discard("the console's edge double-clicked");
            }
        }
        if resets {
            self.save_settings();
        }
        (closed, held)
    }

    /// Carries out what the windows' controls asked: a copy to the clipboard, the console's clear, present mode.
    fn act(&mut self, ctx: &egui::Context, acts: Acts) {
        for act in acts.console {
            match act {
                windows::console::Act::Copy(text) => ctx.copy_text(text),
                windows::console::Act::Clear => {
                    self.console.clear();
                    self.latest = None;
                    self.counts = Counts::default();
                }
                windows::console::Act::Close => {
                    self.close_window(ctx, Window::Console);
                    // A click on × lands as the console is drawn: the frame's second pass draws it gone, so it closes
                    // in the click's frame, as Esc does (R-463). egui gives a second pass no input to act on twice.
                    ctx.request_discard("the console closed by its ×");
                }
                windows::console::Act::Node(id) => {
                    self.view.mode = Mode::Stain;
                    self.stain.view = stain::View::Graph;
                    self.stain.canvas.look = Some(stain::canvas::Look::Node(id));
                }
                windows::console::Act::Command(typed) => self.command(typed.trim()),
                windows::console::Act::Focus(id) => self.keyboard.focus_by_click(
                    ctx,
                    self.view.mode,
                    &mut self.view.focus,
                    windows::console::WINDOW,
                    id,
                ),
            }
        }
        for act in acts.export {
            if let Some(text) = self.act_export(act) {
                ctx.copy_text(text);
            }
        }
    }

    /// Carries out what Export & share asked, but a copy, whose text it returns for the clipboard: present mode, a
    /// PNG drawn at the next figure paint, a snapshot written, a view loaded.
    pub(crate) fn act_export(&mut self, act: windows::export::Act) -> Option<String> {
        match act {
            windows::export::Act::Copy(text) => return Some(text),
            windows::export::Act::Present => self.present = true,
            png @ windows::export::Act::SavePng { .. } => self.pending_png = Some(png),
            windows::export::Act::SaveSnapshot(path) => {
                let sidecar = crate::share::Sidecar::of(
                    &self.snapshot.sim,
                    &self.snapshot.render,
                    self.view.f3_fill,
                );
                let wrote = sidecar
                    .to_json()
                    .and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()));
                self.windows.export.note = Some(match wrote {
                    Ok(()) => format!("wrote {}", path.display()),
                    Err(why) => format!("not written: {why}"),
                });
            }
            windows::export::Act::Load(from) => {
                let note = match self.load(&from) {
                    Ok(note) => note,
                    Err(why) => format!("not loaded: {why}"),
                };
                self.windows.export.note = Some(note);
            }
        }
        None
    }

    /// Loads the view `from` holds, a share link or the path of a PNG or a snapshot: every `SimConfig` and `RenderState`
    /// group in one command, one undo entry, and F3's fill mode. What it says of the load, the occupant's warning
    /// included.
    pub fn load(&mut self, from: &str) -> Result<String, String> {
        use engine::contract::set_field::SimField;
        let (sidecar, carrier) = if from.starts_with(crate::share::LINK_PREFIX) {
            (crate::share::Sidecar::from_link(from)?, None)
        } else {
            crate::share::read_any(&windows::export::read_saved(from)?)?
        };
        let (sim, render) = (sidecar.sim, sidecar.render);
        // No edit path sets the kernel variant: a view under another one is refused, never drawn under this one.
        if sim.kernel_variant != self.snapshot.sim.kernel_variant {
            return Err(format!("kernel variant {:?}", sim.kernel_variant));
        }
        // Nor the compute math mode.
        if sim.fast_math != self.snapshot.sim.fast_math {
            return Err(format!("compute math mode {:?}", sim.fast_math));
        }
        let at = |edit| SetField {
            edit,
            no_history: false,
        };
        let mut command: Vec<SetField> = [
            SimField::Chart(sim.chart),
            SimField::Z0(sim.plane.z0),
            SimField::Basis {
                q1: sim.plane.q1,
                q2: sim.plane.q2,
            },
            SimField::SliceFrame {
                frame: sim.slice.frame,
                basis: None,
            },
            SimField::Lock(sim.lock),
            SimField::Links(sim.links),
            SimField::Integrator(sim.integrator),
            SimField::Horizon(sim.horizon),
            SimField::Collision(sim.collision),
            SimField::Escape(sim.escape),
            SimField::Quality(sim.quality),
        ]
        .into_iter()
        .map(|f| at(Edit::Sim(f)))
        .collect();
        command.extend(
            [
                RenderField::StainGraph(render.stain_graph),
                RenderField::Overlays(render.overlays),
                RenderField::Playhead(render.playhead),
                RenderField::DebugView(render.debug_view),
                RenderField::TimeAxis(render.time_axis),
            ]
            .into_iter()
            .map(|f| at(Edit::Render(f))),
        );
        // The hover, like every hover, enters no history.
        command.push(SetField {
            edit: Edit::Render(RenderField::Hover(render.hover)),
            no_history: true,
        });
        self.send_fresh(command);
        // The fill is the app's, not the engine's: it joins the load's entry here, by that entry's depth.
        let depth = self.undo_depth();
        self.fills.loaded(depth, self.view.f3_fill, sidecar.f3_fill);
        self.view.f3_fill = sidecar.f3_fill;
        let mut note = match carrier {
            Some(crate::share::Carrier::Pixels) => format!("loaded {from} · from its pixels"),
            Some(crate::share::Carrier::Chunk) => format!("loaded {from} · from its text chunk"),
            None if from.starts_with(crate::share::LINK_PREFIX) => "loaded the link".to_owned(),
            None => format!("loaded {from}"),
        };
        for line in sidecar.notes.iter().chain(&sidecar.warning) {
            note.push_str(&format!(" · {line}"));
        }
        Ok(note)
    }

    /// The axes' share that lies over the canvas, painted with `painter` on the figure's layer: the ticks over the
    /// figure, and the strips' part inside the canvas round the square, where what the panel draws lies under the
    /// canvas. With the lines off the ends-only labels stand there as the panel shows them. An export paints the same
    /// with its own painter ([`Self::export_overlay`]).
    fn paint_axes_over(&self, painter: &egui::Painter, style: &egui::Style, layout: &Layout) {
        let (figure, span) = explore::axis_labels::figure_in(layout.figure, layout.field);
        let strips = explore::axis_labels::strips(figure);
        let axes = self.figure_axes(figure, span);
        if !self.lines.visible || self.lines.axes.ends_only {
            let labels = axes
                .labels()
                .unwrap_or_else(|| explore::axis_labels::axes_of(&self.snapshot.sim, span));
            explore::axis_labels::paint_ends(painter, style, strips, figure, &labels);
        } else {
            let left = explore::axis_labels::left_room(figure, layout.axis_y);
            let ticks =
                explore::lines::tick_rects(&self.lines, painter, figure, left, &axes.scales);
            let titles = explore::axis_labels::titles(&self.snapshot.sim);
            explore::axis_labels::paint_titles(painter, style, figure, &ticks, &titles);
            explore::lines::paint_axes(&self.lines, painter, figure, left, &axes.scales);
        }
    }

    /// The axes' share over the canvas for an export at `multiple` times the window's pixels, clipped to the figure's
    /// `clip`: painted on a context of its own at `multiple` times `ctx`'s pixels per point, in `ctx`'s theme and style,
    /// so the text is laid out and rasterised at the export's scale. Don't reuse the window's shapes at k×: their
    /// galleys are laid out at the window's pixels per point, and drawn at k× they are its glyphs magnified.
    pub(crate) fn export_overlay(
        &self,
        ctx: &egui::Context,
        layout: &Layout,
        clip: egui::Rect,
        multiple: u32,
    ) -> crate::share::Overlay {
        let pixels_per_point = ctx.pixels_per_point() * multiple as f32;
        let export = egui::Context::default();
        crate::theme::install(&export);
        export.set_theme(ctx.theme());
        let style = ctx.global_style();
        export.set_global_style(Arc::clone(&style));
        let mut input = egui::RawInput {
            screen_rect: Some(layout.window),
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(pixels_per_point);
        let mut output = export.run_ui(input, |ui| {
            let painter = ui
                .ctx()
                .layer_painter(LayerId::new(Order::Middle, Id::new("figure")))
                .with_clip_rect(clip);
            self.paint_axes_over(&painter, &style, layout);
        });
        let primitives = export.tessellate(std::mem::take(&mut output.shapes), pixels_per_point);
        let textures = std::mem::take(&mut output.textures_delta.set)
            .into_iter()
            .flat_map(|(id, deltas)| deltas.into_iter().map(move |delta| (id, delta)))
            .collect();
        output.textures_delta.clear();
        crate::share::Overlay {
            primitives,
            textures,
            pixels_per_point,
        }
    }

    /// Puts the export asked for in the paint callback's slot, and moves a job still waiting there to where the figure
    /// is this frame: `frame` on the window, `clear` the window's clear colour. A job stays in the slot until a
    /// rendered frame's callback takes it, since a frame can be laid out and never rendered (a headless step, a pass
    /// egui discards). Whether a job is waiting.
    fn queue_png(
        &mut self,
        ctx: &egui::Context,
        layout: &Layout,
        clip: egui::Rect,
        clear: [u8; 4],
    ) -> bool {
        let frame = crate::share::Frame::of(layout.window, clip, ctx.pixels_per_point());
        let job = match self.pending_png.take() {
            Some(windows::export::Act::SavePng {
                path,
                multiple,
                pxpack,
                wgsl,
            }) => Some(PngJob {
                path,
                multiple,
                pxpack,
                wgsl: wgsl
                    .then(|| self.side.stain_content().map(|c| c.pipeline))
                    .flatten(),
                sidecar: crate::share::Sidecar::of(
                    &self.snapshot.sim,
                    &self.snapshot.render,
                    self.view.f3_fill,
                ),
                frame,
                clear,
                overlay: Default::default(),
            }),
            _ => None,
        };
        let png = Arc::clone(&self.png);
        let Ok(mut slot) = png.lock() else {
            return false;
        };
        if job.is_some() {
            slot.job = job;
        }
        if let Some(waiting) = slot.job.as_mut() {
            waiting.frame = frame;
            waiting.clear = clear;
            waiting.overlay = self.export_overlay(ctx, layout, clip, waiting.multiple);
        }
        slot.job.is_some()
    }

    /// Shows the note of an export the paint callback has run since the last frame.
    pub(crate) fn collect_png_note(&mut self) {
        let note = self
            .png
            .lock()
            .map(|mut slot| slot.note.take())
            .unwrap_or_default();
        if note.is_some() {
            self.windows.export.note = note;
        }
    }

    /// Draws the focus ring on the focused scope, where it was drawn this frame, while keyboard navigation is on
    /// (R-460 H4, R-464).
    pub(crate) fn draw_ring(&self, ctx: &egui::Context) {
        if !self.keyboard.navigating() {
            return;
        }
        let tree = self.keyboard.tree(self.view.mode);
        let path = &self.view.focus.path;
        let Some(id) = path[..tree.valid_prefix(path)].last() else {
            return;
        };
        let (Some(scope), Some(place)) = (tree.get(id), self.keyboard.place_of(id)) else {
            return;
        };
        explore::breadcrumb::ring(ctx, place, scope.ring, self.view.focus.mode);
    }

    fn apply(&mut self, ctx: &egui::Context, actions: Actions) {
        if actions.toggle_layer {
            self.shown = !self.shown;
        }
        if let Some(mode) = actions.mode {
            self.view.mode = mode;
        }
        if let Some(fill) = actions.f3_fill {
            self.view.f3_fill = fill;
        }
        self.lines.follow_chart(
            &self.snapshot.sim,
            engine::chart_authoring::symmetry::opens_on,
        );
        for act in &actions.lines {
            // Don't flip the filter on a chart with no pair: Enter on its greyed entry would leave it on, unseen,
            // for the next chart.
            if *act == explore::lines::Act::Symmetry
                && !matches!(
                    self.lines.symmetry_mask.entry(&self.snapshot.sim),
                    Some(explore::symmetry_overlay::Entry::Live(_))
                )
            {
                continue;
            }
            self.lines.apply(act);
        }
        for act in &actions.points {
            self.lines.points.apply(act, &self.snapshot.sim.plane);
        }
        if actions.shortcuts {
            self.keyboard.shortcuts_open = true;
        }
        if actions.about {
            self.about_open = true;
        }
        if actions.reset_layout {
            self.splits = Splits::default();
            self.windows.console.maximised = false;
            self.save_settings();
        }
        if actions.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Tells the engine side what is drawn, so it computes what of it it does not hold: `drawn`'s span, at the Run
    /// window's settings.
    fn follow_figure(&mut self, ctx: &egui::Context, drawn: &crate::layout::Drawn, shown: bool) {
        self.side.fit(drawn.fit);
        // The add-ons are read from the snapshot here too, not only while the Run window is drawn: an undo or a loaded
        // view with the window closed still sets `E`.
        self.windows.run.mirror_quality(&self.snapshot.sim.quality);
        let quality = self.windows.run.quality.shown();
        self.side.set_quad_resolution(quality.n as usize);
        self.side.set_copies(quality.e);
        self.side.layer_shown(shown);
        self.side.set_planner(crate::side::PlannerControls {
            foveation: self.windows.run.foveation,
            focus_weight: self.windows.run.focus_weight,
            stand_in: self.windows.run.stand_in,
            gpu: self.windows.run.gpu,
            motion: self.windows.run.motion,
            refine: self.windows.run.refine,
            max_rel_depth: quality.max_rel_depth,
            frame_budget_ms: quality.frame_budget_ms,
            time: ctx.input(|i| i.time),
        });
        self.side.show_span(drawn.span);
        self.windows.run.marched = self.side.marched();
        self.windows.run.memory = self.side.memory();
        self.windows.run.checkerboard = crate::side::checkerboard();
    }

    /// Asks for the field the Stain page's preview shows, at the preview's own size, and marks it while it is computed.
    fn follow_preview(&mut self, ctx: &egui::Context, layout: &Layout) {
        let Some(rect) = self.stain.preview else {
            return;
        };
        let ppp = ctx.pixels_per_point();
        let mut drawn = layout.drawn(true, self.view.f3_fill, ppp);
        self.follow_figure(ctx, &drawn, true);
        drawn.clip = rect;
        let [r, g, b, _] = clear_colour(&ctx.global_style().visuals).to_array();
        let view = crate::side::FigureView::of_drawn(layout, &drawn, ppp, [r, g, b]);
        self.side.figure_view(view);
        if let Some(why) = self.side.failure() {
            crate::loading::finished(ctx, "preview");
            show_failure(ctx, "preview failure", rect, why);
        } else if self.side.computing() {
            let fraction = crate::loading::fraction(self.side.progress());
            crate::loading::show(ctx, rect, "preview", "Field", fraction);
        } else {
            crate::loading::finished(ctx, "preview");
        }
    }

    /// Draws the figure through the engine side's figure canvas, above the regions' frames, so nothing of theirs
    /// reaches it. The canvas draws over the whole window, the field at the default layout's placement, and is clipped
    /// to the figure's rect as it stands: the canvas with the egui layer `shown`, else the window. So over the
    /// canvas the two states draw the same pixels, and a splitter that resizes the canvas re-frames the figure, never
    /// moving or scaling the field. The engine side is told the span shown first, to compute only what it
    /// does not hold, then the figure's view with its background. Hidden in Fit, the field is at the view's
    /// square and clipped to it, the window's clear colour around it; present mode is hidden too.
    fn paint_figure(&mut self, ctx: &egui::Context, layout: &Layout, shown: bool) {
        let drawn = layout.drawn(shown, self.view.f3_fill, ctx.pixels_per_point());
        self.follow_figure(ctx, &drawn, shown);
        let background = clear_colour(&ctx.global_style().visuals).to_array();
        let [r, g, b, _] = background;
        let view =
            crate::side::FigureView::of_drawn(layout, &drawn, ctx.pixels_per_point(), [r, g, b]);
        self.side.figure_view(view);
        if let Some(why) = self.side.failure() {
            // A job that failed is over: the next one's delay starts afresh.
            crate::loading::finished(ctx, "figure");
            show_failure(ctx, "figure failure", drawn.clip, why);
            return;
        }
        // The job in hand, on the figure it computes: the mark, and the bar where the job knows how far it is. Not while
        // the transport plays: a job is always in hand then, and the mark would cover the picture play is there to show.
        if (self.side.computing() && !self.view.transport.playing) || self.side.compiling() {
            let fraction = crate::loading::fraction(self.side.progress());
            let label = if self.side.computing() {
                "Field"
            } else {
                "Stain"
            };
            crate::loading::show(ctx, drawn.clip, "figure", label, fraction);
        } else {
            crate::loading::finished(ctx, "figure");
        }
        let Some(canvas) = self.side.figure(drawn.placement) else {
            return;
        };
        // The note comes back from the paint callback after this frame: draw one more to show it.
        // A picture the view has left is not the view's: the export waits for its own.
        let export = shown && !self.side.stale();
        if export && self.queue_png(ctx, layout, drawn.clip, background) {
            ctx.request_repaint();
        }
        // The console covers what it is over, on a layer this one draws above; hidden, the layer has none.
        let clip = if shown {
            self.uncovered(drawn.clip, layout)
        } else {
            drawn.clip
        };
        let callback = egui_wgpu::Callback::new_paint_callback(
            layout.window,
            FigureCallback {
                canvas,
                format: self.format,
                // A hidden figure is placed for its own layer, not the window's: a waiting job is drawn by a shown frame.
                export: if export {
                    Arc::clone(&self.png)
                } else {
                    Default::default()
                },
            },
        );
        let painter = ctx
            .layer_painter(LayerId::new(Order::Middle, Id::new("figure")))
            .with_clip_rect(clip);
        painter.add(callback);
        let grid = self.snapshot.render.overlays.grid;
        if let Some(ground) = self.side.figure_ground([r, g, b]) {
            let axes = explore::axis_labels::axes_of(&self.snapshot.sim, drawn.span);
            // Every record is read for these: only for a line that shows them.
            let scalars = self
                .lines
                .reads_playhead()
                .then(|| self.side.figure_scalars())
                .flatten();
            let plane = self.side.figure_plane();
            // The quad lines are lines of the engine like the grid's: the same pass draws them, each toggle its own.
            let outline = explore::chart_outline::requests(
                explore::chart_outline::on(
                    &self.snapshot.render.overlays,
                    self.snapshot.render.debug_view,
                ),
                &self.lines.library,
                self.side.chart_square(),
                layout.window,
                drawn.placement,
                clip,
            );
            let quads = explore::quad_overlay::requests(
                &self.snapshot.render.overlays,
                self.side.quad_overlay().as_ref(),
                self.side.quad_queue().as_ref(),
                &explore::quad_overlay::Frame {
                    library: &self.lines.library,
                    window: layout.window,
                    placement: drawn.placement,
                    clip,
                    pixels_per_point: ctx.pixels_per_point(),
                },
            );
            // Under the lines: a blank cell is the figure's, and the lines over it still read.
            if self.lines.symmetry_painted(&self.snapshot.sim) {
                explore::symmetry_overlay::paint(
                    &self.lines.symmetry_mask,
                    &painter,
                    &self.snapshot.sim,
                    clip,
                    drawn.span,
                );
            }
            explore::lines::paint_figure(
                &self.lines,
                (&painter, self.format),
                drawn.clip,
                drawn.span,
                &axes,
                grid,
                (
                    &ground,
                    plane.as_ref(),
                    scalars.as_ref(),
                    outline
                        .into_iter()
                        .chain(quads)
                        .chain(self.points_requests(clip, drawn.span))
                        .chain(explore::landmarks::requests(
                            &self.lines.library,
                            &self.snapshot.sim,
                            (self.lines.landmarks, self.lines.equator),
                            clip,
                            drawn.span,
                        ))
                        .collect(),
                ),
            );
        }
        if shown {
            self.paint_axes_over(&painter, &ctx.global_style(), layout);
        }
        if self.is_open(Window::Measure) {
            self.dimension.paint(&painter, layout.field);
        }
        if self.snapshot.render.overlays.quad_lines {
            if let Some(quad) = self.side.quad_overlay() {
                explore::quad_overlay::paint_summary(
                    &painter,
                    &quad,
                    layout.window,
                    drawn.placement,
                    clip,
                );
            }
        }
        if self.snapshot.render.overlays.unresolved {
            if let Some(quad) = self.side.quad_overlay() {
                let pointer = painter.ctx().input(|i| i.pointer.hover_pos());
                explore::quad_overlay::paint_resolve_readout(
                    &painter,
                    &quad,
                    pointer,
                    layout.window,
                    drawn.placement,
                    clip,
                );
            }
        }
    }
}

/// What the windows' controls asked of the app this frame.
#[derive(Debug, Default)]
struct Acts {
    console: Vec<windows::console::Act>,
    export: Vec<windows::export::Act>,
}

/// Adds `snapshot`'s log entries to the console and the counts; returns whether an error was among them.
fn absorb(snapshot: &Snapshot, console: &mut Vec<LogEntry>, counts: &mut Counts) -> bool {
    for entry in &snapshot.log {
        match entry.severity {
            Severity::Warn => counts.warnings = counts.warnings.saturating_add(1),
            Severity::Error => counts.errors = counts.errors.saturating_add(1),
            Severity::Info => {}
        }
    }
    console.extend(snapshot.log.iter().cloned());
    let excess = console.len().saturating_sub(CONSOLE_ROWS);
    console.drain(..excess);
    snapshot.log.iter().any(|e| e.severity == Severity::Error)
}

/// The figure, drawn by the canvas into egui-wgpu's pass with its viewport set to the callback's rect: the figure's,
/// or the Stain editor's preview's.
pub(crate) struct FigureCallback {
    pub(crate) canvas: Arc<dyn Canvas>,
    pub(crate) format: wgpu::TextureFormat,
    /// The image export waiting to be drawn with this frame's canvas, before the window's pass.
    pub(crate) export: Arc<std::sync::Mutex<PngSlot>>,
}

/// The image export waiting for the figure's paint callback, and the note of the last one it ran.
#[derive(Default)]
pub(crate) struct PngSlot {
    pub(crate) job: Option<PngJob>,
    note: Option<String>,
}

/// Shows `why` where the picture would stand, in `rect`: the settings around it stay live, so no canvas, and an area
/// that takes no input.
fn show_failure(ctx: &egui::Context, id: &str, rect: egui::Rect, why: String) {
    egui::Area::new(Id::new(id))
        .order(Order::Middle)
        .interactable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(rect.center())
        .show(ctx, |ui| {
            ui.colored_label(ctx.global_style().visuals.error_fg_color, why);
        });
}

/// F3's fill as loads set it, kept beside the engine's history, which holds only `SimConfig` and `RenderState`: each
/// mark is the undo depth of a load's entry, with the fill before and after it. An undo that leaves that depth puts the
/// fill back; a redo that returns to it sets the loaded one again; a new entry over an undone load drops its mark, as
/// the engine drops the entry.
#[derive(Default)]
struct Fills {
    marks: Vec<FillMark>,
    /// The undo depth as the app last knew it: where a new entry starts.
    depth: u32,
}

struct FillMark {
    depth: u32,
    before: engine::contract::view_ui::F3Fill,
    after: engine::contract::view_ui::F3Fill,
}

impl Fills {
    /// A load's entry, at `depth`, changed the fill from `before` to `after`.
    fn loaded(
        &mut self,
        depth: u32,
        before: engine::contract::view_ui::F3Fill,
        after: engine::contract::view_ui::F3Fill,
    ) {
        self.marks.retain(|m| m.depth < depth);
        self.marks.push(FillMark {
            depth,
            before,
            after,
        });
        self.depth = depth;
    }

    /// An edit was sent: an undoable one starts or joins the entry above `depth`, so marks above that are gone.
    fn edited(&mut self, no_history: bool) {
        if !no_history {
            let depth = self.depth;
            self.marks.retain(|m| m.depth <= depth);
        }
    }

    /// An undo took the depth from `from` to `to`: the fill before the load whose entry it undid, if it was one.
    fn undone(&mut self, from: u32, to: u32) -> Option<engine::contract::view_ui::F3Fill> {
        self.depth = to;
        (to < from)
            .then(|| {
                self.marks
                    .iter()
                    .find(|m| m.depth == from)
                    .map(|m| m.before)
            })
            .flatten()
    }

    /// A redo took the depth from `from` to `to`: the loaded fill, if the entry it redid was a load's.
    fn redone(&mut self, from: u32, to: u32) -> Option<engine::contract::view_ui::F3Fill> {
        self.depth = to;
        (to > from)
            .then(|| self.marks.iter().find(|m| m.depth == to).map(|m| m.after))
            .flatten()
    }
}

/// An image export for the figure's paint callback: what to write and where the figure is on the window.
pub(crate) struct PngJob {
    path: std::path::PathBuf,
    multiple: u32,
    pxpack: bool,
    wgsl: Option<String>,
    sidecar: crate::share::Sidecar,
    frame: crate::share::Frame,
    clear: [u8; 4],
    /// The axes over the figure, laid out at the export's scale.
    overlay: crate::share::Overlay,
}

impl PngJob {
    /// Draws the figure through `canvas` at the export's size and writes the file: the note for the Export window.
    fn draw_and_write(self, canvas: &dyn Canvas, format: wgpu::TextureFormat) -> String {
        let wrote = crate::share::read_figure(
            canvas,
            format,
            self.frame,
            self.multiple,
            self.clear,
            &self.overlay,
        )
        .and_then(|image| {
            let file = std::fs::File::create(&self.path).map_err(|e| e.to_string())?;
            let pixels = crate::share::write_png(
                &image,
                &self.sidecar,
                self.pxpack,
                self.wgsl.as_deref(),
                std::io::BufWriter::new(file),
            )?;
            Ok((image.width, image.height, pixels))
        });
        use engine::render::embed::png::PixelEmbed;
        match wrote {
            Ok((w, h, pixels)) => {
                let embedded = match pixels {
                    PixelEmbed::Off => "pxpack off".to_owned(),
                    PixelEmbed::Embedded(e) => format!("pxpack {} records: {e}", e.placed.rgb),
                    PixelEmbed::TooSmall { side } => format!("pxpack not embedded: tile {side} px"),
                };
                format!("wrote {} · {w} × {h} · {embedded}", self.path.display())
            }
            Err(why) => format!("not written: {why}"),
        }
    }
}

impl egui_wgpu::CallbackTrait for FigureCallback {
    /// The export draws here, with this frame's canvas, and reads the device only on a frame that has a job. Don't
    /// move it into `paint_figure`: the frame's own functions would then reach a device read, which the readback lint
    /// in xtask refuses.
    fn prepare(
        &self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let job = self.export.lock().ok().and_then(|mut slot| slot.job.take());
        if let Some(job) = job {
            let note = job.draw_and_write(self.canvas.as_ref(), self.format);
            if let Ok(mut slot) = self.export.lock() {
                slot.note = Some(note);
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
        self.canvas.draw_figure(render_pass, self.format);
    }
}

impl<S: EngineSide + 'static> eframe::App for App<S> {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        App::ui(self, ui);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        App::raw_input_hook(self, ctx, raw_input);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        clear_colour(visuals).to_normalized_gamma_f32()
    }
}

/// The `RenderState` edit that sets the time axis: entering and leaving are chart changes, one undo entry each; a pan or
/// zoom of the window is navigation, `no_history`.
fn time_axis_edit(
    spec: Option<engine::contract::render_state::TimeAxisSpec>,
    no_history: bool,
) -> SetField {
    SetField {
        edit: engine::contract::set_field::Edit::Render(
            engine::contract::set_field::RenderField::TimeAxis(spec),
        ),
        no_history,
    }
}
