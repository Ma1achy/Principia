//! Time (render_gui_spec §G2, §G3; 01_main.png): bottom centre, restart, step back, play, step, loop, speed and a
//! scrubber. Transport, play / pause, speed and loop, is `ViewUI`'s: not undoable, never read by the engine. The GUI's
//! clock advances the playhead by whole landings through `SetField`s marked "no history" while playing
//! (`crate::clock`); a step or a restart is one `SetField`, and a scrub is live, the playhead edit sent every frame the
//! dragged time changes, so the display time follows the drag, and the whole drag is one coalesced entry, the app
//! sending each frame's edit under the pointer's hold's key. While a scrub re-integrates, its progress, the engine
//! side's ([`crate::side::EngineSide::refining`]), reads "refining · N%" under the scrubber.
//!
//! Its keys (§G3): Time is a scope with children, in the order drawn. In navigation mode the arrows move between them
//! and step no time; Enter on a button acts as its click; Enter on the scrubber or on speed starts interaction mode, in
//! which ← → step the time by `TimeStep`, 1/100 of `[0, T]`, or the speed by `Bounded`, 1/100 of its range. Space plays
//! with the focus on Time or any element in it, in either mode.

use eframe::egui::{self, Button, Rect, RichText, Slider, Ui, UiBuilder};
use engine::contract::render_state::Playhead;
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::snapshot::Snapshot;
use engine::contract::view_ui::Transport;

use crate::keyboard::scopes::{Adjust, Base, Scope, ScopeId, ScopeTree, StepKind};
use crate::keyboard::Keyboard;

/// Time's big scope.
pub const TIME: ScopeId = "time";
/// Restart: the playhead to 0.
pub const RESTART: ScopeId = "time_restart";
/// Step back one `TimeStep`.
pub const BACK: ScopeId = "time_back";
/// Play / pause.
pub const PLAY: ScopeId = "time_play";
/// Step on one `TimeStep`.
pub const STEP: ScopeId = "time_step";
/// Loop, on or off.
pub const LOOP: ScopeId = "time_loop";
/// The playback speed.
pub const SPEED: ScopeId = "time_speed";
/// The scrubber.
pub const SCRUBBER: ScopeId = "time_scrubber";

/// The title, as 01_main.png's.
pub const TITLE: &str = "Time";
/// The scrubber's hover tip.
pub const SCRUB_TIP: &str = "Scrubbing back re-integrates";
/// The scrub's progress, before its percentage.
pub const REFINING: &str = "refining";
/// The restart button's label.
pub const RESTART_LABEL: &str = "⟲";
/// The loop button's label.
pub const LOOP_LABEL: &str = "🔁";
/// The step-back button's label (01_main.png's ⏮).
pub const BACK_LABEL: &str = "⏮";
/// The play button's label while paused.
pub const PLAY_LABEL: &str = "▶";
/// The play button's label while playing.
pub const PAUSE_LABEL: &str = "⏸";
/// The step button's label (01_main.png's ⏭).
pub const STEP_LABEL: &str = "⏭";

/// The playback speed's range, in landings per frame. Below 1 the playhead rests on each landing for several frames.
/// The plan is unclear here; chose an eighth to eight, because at the default grid that is about one unit of `t` a
/// second up to sixty.
pub const SPEED_RANGE: (f64, f64) = (0.125, 8.0);
/// The speed the transport starts at: one landing per frame.
pub const SPEED_DEFAULT: f64 = 1.0;
/// The speed's hover tip.
pub const SPEED_TIP: &str = "Landings per frame";

/// A transport button's least width, in points, and the gap between them.
const BUTTON_W: f32 = 28.0;
const BUTTON_GAP: f32 = 4.0;

/// The panel's margin, in points (a look choice, R-390).
pub const MARGIN: f32 = 12.0;

/// Joins Time's elements to `tree` under its big scope, in the order drawn, with its rows of the `?` overlay.
pub fn register(tree: &mut ScopeTree) {
    tree.register(None, Scope::group(TIME, TITLE));
    tree.register(Some(TIME), Scope::control(RESTART, "restart"));
    tree.register(Some(TIME), Scope::control(BACK, "step back"));
    tree.register(Some(TIME), Scope::control(PLAY, "play"));
    tree.register(Some(TIME), Scope::control(STEP, "step"));
    tree.register(Some(TIME), Scope::control(LOOP, "loop"));
    tree.register(Some(TIME), Scope::value(SPEED, "speed", StepKind::Bounded));
    tree.register(
        Some(TIME),
        Scope::value(SCRUBBER, "scrubber", StepKind::TimeStep),
    );
    for (key, action) in SHORTCUTS {
        tree.register_shortcut(key, action);
    }
}

/// The rows Time adds to the `?` overlay (§G3, R-409 F1).
pub const SHORTCUTS: [(&str, &str); 2] = [
    ("Time: Space", "play / pause, in either mode"),
    ("Time: ← →", "step the time, after Enter on the scrubber"),
];

/// The playhead edit to `t`: a manual move, so it enters the history, one entry (R-96).
pub fn playhead_edit(t: f64) -> SetField {
    SetField {
        edit: Edit::Render(RenderField::Playhead(Playhead { t })),
        no_history: false,
    }
}

/// One `TimeStep`'s length on the scrubber `[0, t_max]`: R-404's 1/100 of the range.
pub fn time_step(t_max: f64) -> f64 {
    let Base::OfRange(fraction) = StepKind::TimeStep.base() else {
        unreachable!("the time step is a fraction of the scrubber's range")
    };
    fraction * t_max
}

/// `t` moved by `delta`, kept on the scrubber `[0, t_max]`.
pub fn moved(t: f64, delta: f64, t_max: f64) -> f64 {
    (t + delta).clamp(0.0, t_max)
}

/// The speed after an adjustment of `fraction` of [`SPEED_RANGE`], kept in it.
pub fn speed_after(speed: f64, fraction: f64) -> f64 {
    let (lo, hi) = SPEED_RANGE;
    (speed + fraction * (hi - lo)).clamp(lo, hi)
}

/// Play or pause: from the horizon, play starts again from 0, one entry in the history.
pub fn toggle_play(snapshot: &Snapshot, transport: &mut Transport, edits: &mut Vec<SetField>) {
    if !transport.playing && snapshot.render.playhead.t >= snapshot.sim.horizon.t {
        edits.push(playhead_edit(0.0));
    }
    transport.playing = !transport.playing;
}

/// Enter on Time's control `id`, as its click: play and loop toggle, the steps step, restart puts the playhead at 0 and
/// leaves play and pause as they are.
///
/// The plan is unclear here; chose to give restart a history entry, as a step or a scrub has, because it is a move the
/// user made and undo brings the time back. The loop's own return to 0 is the clock's and has none.
pub fn activate(
    id: &str,
    snapshot: &Snapshot,
    transport: &mut Transport,
    edits: &mut Vec<SetField>,
) {
    let (t, t_max) = (snapshot.render.playhead.t, snapshot.sim.horizon.t);
    match id {
        RESTART => edits.push(playhead_edit(0.0)),
        LOOP => transport.looping = !transport.looping,
        PLAY => toggle_play(snapshot, transport, edits),
        BACK => edits.push(playhead_edit(moved(t, -time_step(t_max), t_max))),
        STEP => edits.push(playhead_edit(moved(t, time_step(t_max), t_max))),
        _ => {}
    }
}

/// The arrows on the scrubber or on speed, in interaction mode: the time by `TimeStep`, the speed by `Bounded`, each
/// times Shift's ×10 or Alt's ×0.1.
pub fn adjust(
    adjust: &Adjust,
    snapshot: &Snapshot,
    transport: &mut Transport,
    edits: &mut Vec<SetField>,
) {
    let Base::OfRange(fraction) = adjust.delta() else {
        return;
    };
    let t_max = snapshot.sim.horizon.t;
    match adjust.scope {
        SCRUBBER => edits.push(playhead_edit(moved(
            snapshot.render.playhead.t,
            fraction * t_max,
            t_max,
        ))),
        SPEED => transport.speed = speed_after(transport.speed, fraction),
        _ => {}
    }
}

/// The time readout: "t 12.40".
pub fn readout(t: f64) -> String {
    format!("t {t:.2}")
}

/// The playhead's boundary on the key's landing grid `quantum`, the integer the march reads there: "boundary 99 · Δ
/// 0.125". A time is read at the latest boundary at or before it, so the label names the state the playhead shows;
/// empty before `t = 0`.
pub fn boundary_readout(t: f64, quantum: f64) -> String {
    match engine::time_coordinate::index_at_or_before(quantum, t) {
        Ok(k) => format!("boundary {k} · Δ {quantum}"),
        Err(_) => String::new(),
    }
}

/// The scrub's progress `fraction`, `0` to `1`: "refining · 72%", the percentage whole and kept in `[0, 100]`.
pub fn refining_text(fraction: f64) -> String {
    format!("{REFINING} · {:.0}%", (100.0 * fraction).clamp(0.0, 100.0))
}

/// The speed readout, landings per frame: "1.00 /frame".
pub fn speed_readout(speed: f64) -> String {
    format!("{speed:.2} /frame")
}

/// The scrubber's tick labels: 0 to `t_max` in five equal steps, each as a whole number when it is one.
pub fn ticks(t_max: f64) -> Vec<(f64, String)> {
    (0..=5)
        .map(|i| {
            let t = t_max * f64::from(i) / 5.0;
            (t, number(t))
        })
        .collect()
}

/// `x` as a whole number when it is one, else with one decimal.
pub fn number(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{x:.0}")
    } else {
        format!("{x:.1}")
    }
}

/// What Time reads and records into.
pub struct Panel<'a> {
    /// The latest snapshot.
    pub snapshot: &'a Snapshot,
    /// The transport, `ViewUI`'s.
    pub transport: &'a mut Transport,
    /// The keyboard layer, for the places of the controls.
    pub keyboard: &'a mut Keyboard,
    /// The edits its controls make, in order.
    pub edits: &'a mut Vec<SetField>,
    /// While the chart's time is an axis, the reason the controls are dimmed, shown beside them: they act on nothing
    /// and the playhead is not written.
    pub held: Option<&'a str>,
    /// While a scrub back re-integrates, how far it has come, `0` to `1`.
    pub refining: Option<f64>,
}

/// Draws Time in `rect`.
pub fn show(ui: &mut Ui, rect: Rect, panel: &mut Panel<'_>) {
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 0.0, visuals.panel_fill);
    ui.painter().rect_stroke(
        rect,
        0.0,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    panel.keyboard.place(TIME, rect);
    let snapshot = panel.snapshot;
    let (t, t_max) = (snapshot.render.playhead.t, snapshot.sim.horizon.t);
    let body = rect.shrink(MARGIN);
    let mut column = ui.new_child(UiBuilder::new().max_rect(body));
    column.spacing_mut().item_spacing.y = 8.0;
    let held = panel.held;
    column.horizontal(|row| {
        row.label(RichText::new(TITLE).heading());
        row.add_space(8.0);
        row.add_enabled_ui(held.is_none(), |row| {
            row.label(RichText::new(readout(t)).monospace());
            row.label(
                RichText::new(boundary_readout(t, snapshot.sim.horizon.delta_sync)).monospace(),
            );
        });
    });
    column.add_enabled_ui(held.is_none(), |column| {
        column.horizontal(|row| {
            row.spacing_mut().item_spacing.x = BUTTON_GAP;
            let (playing, looping) = (panel.transport.playing, panel.transport.looping);
            let play = if playing { PAUSE_LABEL } else { PLAY_LABEL };
            for (id, label, on, tip) in [
                (RESTART, RESTART_LABEL, false, "Restart"),
                (BACK, BACK_LABEL, false, "Step back"),
                (PLAY, play, playing, "Play / pause"),
                (STEP, STEP_LABEL, false, "Step"),
                (LOOP, LOOP_LABEL, looping, "Loop"),
            ] {
                let button = row
                    .add(
                        Button::new(label)
                            .selected(on)
                            .min_size(egui::vec2(BUTTON_W, 0.0)),
                    )
                    .on_hover_text(tip);
                panel.keyboard.place_widget(id, &button);
                if button.clicked() {
                    activate(id, snapshot, panel.transport, panel.edits);
                }
            }
            row.add_space(8.0);
            let mut speed = panel.transport.speed;
            row.spacing_mut().slider_width = 70.0;
            let slider = row
                .add(
                    Slider::new(&mut speed, SPEED_RANGE.0..=SPEED_RANGE.1)
                        .show_value(false)
                        .logarithmic(true)
                        .text(RichText::new(speed_readout(panel.transport.speed)).monospace()),
                )
                .on_hover_text(SPEED_TIP);
            panel.keyboard.place_widget(SPEED, &slider);
            if slider.changed() {
                panel.transport.speed = speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1);
            }
        });
        let mut scrub = t;
        let width = column.available_width();
        column.spacing_mut().slider_width = (width - 70.0).max(40.0);
        let scrubber = column
            .horizontal(|row| {
                let s = row
                    .add(
                        Slider::new(&mut scrub, 0.0..=t_max.max(f64::MIN_POSITIVE))
                            .show_value(false),
                    )
                    .on_hover_text(SCRUB_TIP);
                row.label(RichText::new(format!("{t:.1}")).monospace());
                s
            })
            .inner;
        panel.keyboard.place_widget(SCRUBBER, &scrubber);
        let rail = scrubber.rect;
        let ticks_rect = Rect::from_min_size(rail.left_bottom(), egui::vec2(rail.width(), 14.0));
        for (tick, text) in ticks(t_max) {
            let x = rail.left() + rail.width() * (tick / t_max.max(f64::MIN_POSITIVE)) as f32;
            column.painter().text(
                egui::pos2(x, ticks_rect.center().y),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::monospace(10.0),
                visuals.weak_text_color(),
            );
        }
        column.add_space(14.0);
        // Under the ticks, not beside the scrubber: the rail is sized to leave room for the time alone, and a reading
        // that came and went beside it would clip at the panel's edge or move the rail under a drag.
        if let Some(fraction) = panel.refining {
            column.label(RichText::new(refining_text(fraction)).monospace().weak());
        }
        if let Some(edit) = scrub_edit(&scrubber, scrub).filter(|_| held.is_none()) {
            panel.edits.push(edit);
        }
    });
    // Beside the controls, never over the figure: Time sits below it.
    if let Some(reason) = held {
        column.label(RichText::new(reason).small().weak());
        column.label(
            RichText::new(format!("playhead held at {t:.2}, restored on leaving"))
                .small()
                .weak(),
        );
    }
}

/// A scrub: each frame the scrubber's value changes, dragged or clicked, one `SetField` to it, the drag's frames one
/// coalesced entry under the pointer's hold's key (R-96, R-458 F2).
pub fn scrub_edit(response: &egui::Response, value: f64) -> Option<SetField> {
    response.changed().then(|| playhead_edit(value))
}
