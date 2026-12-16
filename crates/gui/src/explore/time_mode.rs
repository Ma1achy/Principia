//! A time-axis chart in the GUI (render_gui_spec §G2 to §G8; chart_composition §19). Time is the last coordinate of
//! every map, and a time-axis chart is a view with one screen axis tilted 90° toward time
//! (`engine::time_coordinate::TimedPlane`): there is no chart-mode arm and no fifth axis kind, so this is a held view
//! beside the chart, and the rest of the GUI asks it what to dim, what to read and what to record.
//!
//! **The playhead is not the window's centre.** The window along time is `[t_lo, t_hi]`, centred on `(t_lo + t_hi)/2`,
//! and `TimedPlane` keeps that centre in its own time coordinate; `RenderState`'s playhead is never written while the
//! chart is a time axis, so leaving restores it exactly and the header badge reads it as it stands.
//!
//! The window's ticks are the computed axes' (`engine::computed_axes`): round values of a linear window, and
//! `solve_ticks` on the warp where it is log.

use eframe::egui::{Key, Modifiers};

use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::Adjust;
use engine::computed_axes::{round_values, solve_ticks};
use engine::contract::render_state::TimeAxisSpec;
use engine::contract::sim_config::Plane;
use engine::time_coordinate::{index_at_or_before, sync_quantum, Axis, TimeRefused, TimedPlane};
use engine::time_path::TimeLock;

/// Why the playhead's controls are dimmed, with time on the vertical axis (§G2's Time, the footer's line for Space).
pub const REASON_VERTICAL: &str = "time-axis chart: time is the vertical axis";
/// The same, with time on the horizontal axis.
pub const REASON_HORIZONTAL: &str = "time-axis chart: time is the horizontal axis";
/// Why Time is dimmed in the builder on the axis that is not the time axis.
pub const ONE_TIME_AXIS: &str = "one time axis per chart";
/// What the compass says of the time axis's tilt.
pub const NOT_TILTABLE: &str = "time is not tiltable here";
/// The rows the time axis starts with, one per screen row of a 1080p figure.
pub const DEFAULT_ROWS: u32 = 1080;
/// A pan along time moves the window by this fraction of its span, before Shift's ×10 and Alt's ×0.1.
pub const PAN_FRACTION: f64 = 0.05;
/// A time zoom step's factor on the window's span, before Shift and Alt: 2^(1/4), as the figure's zoom step.
pub const ZOOM_FACTOR: f64 = 1.189_207_115_002_721;
/// The bytes one stored row costs per column and copy, `SimStateBase` with FTLE (memory tiers §3).
pub const BYTES_PER_SAMPLE: u64 = 152;

/// How rows are spaced along the time axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warp {
    /// Equal steps of `t`.
    Linear,
    /// Equal steps of `ln t`: needs `t_lo` at one boundary or later.
    Log,
}

impl Warp {
    /// The sidecar's and the builder's name.
    pub fn name(self) -> &'static str {
        match self {
            Warp::Linear => "linear",
            Warp::Log => "log",
        }
    }
}

/// Why a time-axis window was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// The window is not `0 <= t_lo < t_hi <= T`, or a log window starts before one boundary.
    Window,
    /// The rows are none.
    Rows,
    /// The maths refused the view.
    Time(TimeRefused),
}

impl From<TimeRefused> for Refused {
    fn from(e: TimeRefused) -> Self {
        Refused::Time(e)
    }
}

/// The time axis's range, as the Run window's horizon row shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    /// The window's start; integration still starts at 0.
    pub t_lo: f64,
    /// The window's end, at most the horizon `T`.
    pub t_hi: f64,
    /// How rows are spaced.
    pub warp: Warp,
    /// The rows.
    pub rows: u32,
}

/// What a zoom did: where it stopped at one boundary, the reason to read.
#[derive(Clone, Debug, PartialEq)]
pub struct Zoom {
    /// `Some("one boundary: Δ_sync")` where a zoom in was stopped at one boundary.
    pub floor: Option<String>,
}

/// Where an arrow or a zoom key acts in the mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The IC axis: the plane's pan or zoom as ever.
    Ic,
    /// The time axis: this chart's window.
    Time,
}

/// What a time-axis chart did with an arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The window panned along time; the plane's own pan is not run.
    Panned,
    /// Nothing happened, and this is why.
    Refused(&'static str),
    /// Not the time axis's: the IC axis's, as ever.
    Pass,
}

/// A time-axis chart: the held view and the range it was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeAxis {
    /// The screen axis that is time.
    pub time_on: Axis,
    /// The IC axis's name, "ξ".
    pub ic_axis: String,
    /// The anchor the chart is locked at, where it is: `(IC, t)` recorded when K was pressed, held through every pan
    /// and zoom after it.
    pub lock: Option<TimeLock>,
    /// The horizon `T`, the top of the axis.
    pub horizon: f64,
    /// The landing grid `Δ_sync` the march is read on: the boundaries the playhead reads, the log warp's first time and
    /// the zoom's floor.
    pub quantum: f64,
    /// The window and its rows.
    pub range: Range,
    view: TimedPlane,
}

/// `x` to at most three decimals, without trailing zeros: 0.5, 13, 7.213.
fn trimmed(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The range as every strip writes it: "t 0.5–13".
pub fn range_text(t_lo: f64, t_hi: f64) -> String {
    format!("t {}–{}", trimmed(t_lo), trimmed(t_hi))
}

impl TimeAxis {
    /// The chart `plane` with time on screen axis `time_on`, the window `range` of `[0, horizon]`, the other axis the
    /// IC axis `ic_axis`. Refused where the window leaves `[0, T]`, a log window starts before one boundary, or the
    /// view would have two time axes.
    pub fn new(
        plane: Plane,
        ic_axis: &str,
        horizon: f64,
        time_on: Axis,
        range: Range,
    ) -> Result<Self, Refused> {
        let mut chart = Self {
            time_on,
            ic_axis: ic_axis.to_owned(),
            lock: None,
            horizon,
            quantum: sync_quantum(),
            range,
            view: TimedPlane::untilted(plane, horizon, 0.0)?.home_time_axis(time_on)?,
        };
        chart.set_range(range)?;
        Ok(chart)
    }

    /// The window and rows replaced: a change of navigation, off the sim key.
    pub fn set_range(&mut self, range: Range) -> Result<(), Refused> {
        let Range { t_lo, t_hi, .. } = range;
        let first = if range.warp == Warp::Log {
            self.quantum
        } else {
            0.0
        };
        if !(t_lo.is_finite() && t_hi.is_finite() && t_lo >= first && t_lo < t_hi)
            || t_hi > self.horizon
        {
            return Err(Refused::Window);
        }
        if range.rows == 0 {
            return Err(Refused::Rows);
        }
        let mut view = self.view.clone();
        view.time.playhead = 0.5 * (t_lo + t_hi);
        view.time.column[axis_index(self.time_on)] = (t_hi - t_lo) / self.horizon;
        self.view = view;
        self.range = range;
        Ok(())
    }

    /// The held view, for the engine to march and the figure to draw.
    pub fn view(&self) -> &TimedPlane {
        &self.view
    }

    /// Why the playhead's controls are dimmed: shown beside each, never over the figure.
    pub fn reason(&self) -> &'static str {
        match self.time_on {
            Axis::Vertical => REASON_VERTICAL,
            Axis::Horizontal => REASON_HORIZONTAL,
        }
    }

    /// The strip's horizon item and the badge's range: "t 0.5–13".
    pub fn strip(&self) -> String {
        range_text(self.range.t_lo, self.range.t_hi)
    }

    /// The header badge: "Time axis · t 0.5–13 · playhead held at 7.20", `playhead` the untouched `RenderState`'s.
    pub fn badge(&self, playhead: f64) -> String {
        format!(
            "Time axis · {} · playhead held at {playhead:.2}",
            self.strip()
        )
    }

    /// The Run window's horizon row: "Horizon T [13]  window t_lo [0.5] t_hi [13]  warp [log]".
    pub fn horizon_row(&self) -> String {
        format!(
            "Horizon T [{}]  window t_lo [{}] t_hi [{}]  warp [{}]  integration starts at t = 0",
            trimmed(self.horizon),
            trimmed(self.range.t_lo),
            trimmed(self.range.t_hi),
            self.range.warp.name()
        )
    }

    /// The time at the figure point `(s, u)` in the window's `[0, 1]²`, `u` up: the row's time on the warp. The
    /// window's centre and span make a linear row; a log row is `t_lo·(t_hi/t_lo)^v`, `v` the position along time.
    pub fn time_at(&self, s: f64, u: f64) -> f64 {
        let v = match self.time_on {
            Axis::Horizontal => s,
            Axis::Vertical => u,
        };
        let Range { t_lo, t_hi, .. } = self.range;
        match self.range.warp {
            Warp::Linear => self.view.time_at(s, u),
            Warp::Log => t_lo * libm::pow(t_hi / t_lo, v),
        }
    }

    /// The boundary the row at `(s, u)` reads, and its time: the latest at or before the row's time, so the hover's
    /// `t = 7.21` is a time the chart really holds. Refused where the row is before 0 or past `T`.
    pub fn boundary_at(&self, s: f64, u: f64) -> Result<(u64, f64), Refused> {
        let t = self.time_at(s, u);
        if t < 0.0 || t > self.horizon {
            return Err(Refused::Window);
        }
        let quantum = self.quantum;
        let k = index_at_or_before(quantum, t)?;
        Ok((k, k as f64 * quantum))
    }

    /// The hover readout's first line: "ξ 0.214 · t = 7.21", the IC read on the IC axis and the real boundary time.
    pub fn hover_line(&self, s: f64, u: f64) -> Option<String> {
        let (_, t) = self.boundary_at(s, u).ok()?;
        Some(format!(
            "{} {:.3} · t = {t:.2}",
            self.ic_axis,
            self.ic_value(s, u)
        ))
    }

    /// The IC axis's value at `(s, u)`: the latent point's component along the IC column's unit direction, the
    /// computed axis's one number in window units.
    pub fn ic_value(&self, s: f64, u: f64) -> f64 {
        self.ic_of(&self.view.point(s, u))
    }

    fn ic_of(&self, z: &[f64; 8]) -> f64 {
        let plane = &self.view.plane;
        let q = match self.time_on {
            Axis::Horizontal => &plane.q2,
            Axis::Vertical => &plane.q1,
        };
        let norm = q.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm == 0.0 {
            return 0.0;
        }
        z.iter().zip(q).map(|(z, q)| z * q / norm).sum()
    }

    /// What "Open full viewer…" and the Inspector open at: the hovered row's boundary time.
    pub fn open_at(&self, s: f64, u: f64) -> Option<f64> {
        self.boundary_at(s, u).ok().map(|(_, t)| t)
    }

    /// The axis's ticks in canonical time units, as `(value, position along the axis in [0, 1])`: the computed axes'
    /// round values on a linear window, and `solve_ticks` on the log warp's own mapping.
    pub fn ticks(&self, want: usize) -> Vec<(f64, f64)> {
        let Range {
            t_lo, t_hi, warp, ..
        } = self.range;
        match warp {
            Warp::Linear => round_values(t_lo, t_hi, want)
                .0
                .into_iter()
                .map(|v| (v, (v - t_lo) / (t_hi - t_lo)))
                .collect(),
            Warp::Log => {
                let at = |x: f64| t_lo * libm::pow(t_hi / t_lo, x);
                solve_ticks(&at, want, 1e-9)
                    .map(|(ticks, _)| ticks.into_iter().map(|t| (t.value, t.x)).collect())
                    .unwrap_or_default()
            }
        }
    }

    /// The label under the ticks: `gauge`'s paper time is not offered, so the axis reads canonical time.
    pub fn tick_unit(&self) -> &'static str {
        "t (canonical)"
    }

    /// The builder's row for the time axis: range, warp, rows.
    pub fn builder_row(&self) -> String {
        format!(
            "range {} – {}    warp {}    rows {}",
            trimmed(self.range.t_lo),
            trimmed(self.range.t_hi),
            self.range.warp.name(),
            self.range.rows
        )
    }

    /// The builder's store line: the bytes `multiple` times the visible rows cost over `columns` columns.
    pub fn store_text(&self, columns: u32, multiple: u32) -> String {
        let bytes = u64::from(columns)
            * u64::from(self.range.rows)
            * BYTES_PER_SAMPLE
            * u64::from(multiple);
        format!(
            "stored rows {multiple}× ≈ {:.1} GB at this tier",
            bytes as f64 / 1e9
        )
    }

    /// The export block's fragment, beside `range_policy: frozen`: the colour window is one over every row.
    pub fn export_block(&self) -> String {
        format!(
            "range_policy: frozen, time_axis: {{ ic_axis: {:?}, t_lo: {:?}, t_hi: {:?}, warp: {:?}, rows: {} }}",
            self.ic_axis,
            self.range.t_lo,
            self.range.t_hi,
            self.range.warp.name(),
            self.range.rows
        )
    }

    /// Where an arrow key acts: along the IC axis the plane pans, along the time axis the window does.
    pub fn arrow_route(&self, key: Key) -> Option<Route> {
        let screen = match key {
            Key::ArrowLeft | Key::ArrowRight => Axis::Horizontal,
            Key::ArrowUp | Key::ArrowDown => Axis::Vertical,
            _ => return None,
        };
        Some(if screen == self.time_on {
            Route::Time
        } else {
            Route::Ic
        })
    }

    /// Where `+` or `−` acts: Ctrl zooms time, the plain key the IC axis.
    pub fn zoom_route(modifiers: Modifiers) -> Route {
        if is_time_zoom(modifiers) {
            Route::Time
        } else {
            Route::Ic
        }
    }

    /// The window panned by `steps` pan steps along time (the key's own ±1, ×10 with Shift, ×0.1 with Alt, already
    /// applied), kept inside `[0, T]` at its span.
    pub fn pan_time(&mut self, steps: f64) -> Result<(), Refused> {
        let Range { t_lo, t_hi, .. } = self.range;
        let span = t_hi - t_lo;
        let first = if self.range.warp == Warp::Log {
            self.quantum
        } else {
            0.0
        };
        let moved = (t_lo + steps * PAN_FRACTION * span).clamp(first, self.horizon - span);
        self.set_range(Range {
            t_lo: moved,
            t_hi: moved + span,
            ..self.range
        })
    }

    /// The window zoomed by `steps` zoom steps (positive in, Shift and Alt applied) about its centre, floored at one boundary: nothing is
    /// finer than a boundary, so the span stops where a row's step reaches `Δ_sync`, and the floor's reason is read.
    /// The window is zoomed on the held view's own maths, so the floor is the engine's.
    pub fn zoom_time(&mut self, steps: f64) -> Result<Zoom, Refused> {
        let k = libm::pow(ZOOM_FACTOR, -steps);
        let rows = self.range.rows;
        let zoomed = self.view.zoom(k, self.quantum, [rows, rows])?;
        let column = zoomed.view.time.column[axis_index(self.time_on)];
        let span = (column * self.horizon).min(self.horizon);
        let centre = self.view.time.playhead;
        let lo = (centre - 0.5 * span).clamp(0.0, self.horizon - span);
        self.set_range(Range {
            t_lo: lo,
            t_hi: lo + span,
            ..self.range
        })?;
        Ok(Zoom {
            floor: zoomed.floor.map(|_| "one boundary: Δ_sync".to_owned()),
        })
    }

    /// The keyboard's arrow `adjust` on the Figure or on the compass in tilt mode, read against the time axis: an
    /// arrow along the time axis pans time and the plane's own pan is not run; a tilt arrow for the time axis does
    /// nothing and says why; every other arrow is the IC axis's, as ever.
    pub fn take(&mut self, adjust: &Adjust, compass_tilt: bool) -> Taken {
        let screen = match adjust.direction {
            Direction::Left | Direction::Right => Axis::Horizontal,
            Direction::Up | Direction::Down => Axis::Vertical,
        };
        match adjust.scope {
            crate::explore::FIGURE if screen == self.time_on => {
                let _ = self.pan_time(adjust.times);
                Taken::Panned
            }
            crate::explore::COMPASS_VIEW if compass_tilt => {
                let tau = if screen == Axis::Horizontal { 1 } else { 2 };
                match self.tilt(tau) {
                    Ok(()) => Taken::Pass,
                    Err(reason) => Taken::Refused(reason),
                }
            }
            _ => Taken::Pass,
        }
    }

    /// Whether the compass's tilt arrow for `tau` (1 for the horizontal axis, 2 for the vertical) acts: the time
    /// axis's own does nothing, and says why.
    pub fn tilt(&self, tau: u8) -> Result<(), &'static str> {
        let axis = if tau == 1 {
            Axis::Horizontal
        } else {
            Axis::Vertical
        };
        if axis == self.time_on {
            Err(NOT_TILTABLE)
        } else {
            Ok(())
        }
    }

    /// Locks at the pixel `pin`: the anchor `(IC, t)` the pin shows now, the time on the chart's own warp (a log row
    /// is not the linear view's time), recorded once and held.
    pub fn lock_at(&mut self, pin: [f64; 2]) -> Result<(), Refused> {
        let t = self.time_at(pin[0], pin[1]);
        let z = self.view.point(pin[0], pin[1]);
        if !(t.is_finite() && z.iter().all(|x| x.is_finite())) {
            return Err(Refused::Time(TimeRefused::NotFinite));
        }
        self.lock = Some(TimeLock { pin, z, t });
        Ok(())
    }

    /// The anchor's IC value, where locked.
    pub fn lock_ic(&self) -> Option<f64> {
        self.lock.map(|l| self.ic_of(&l.z))
    }

    /// The chart's parameters as `RenderState` holds them, the form entering and leaving write.
    pub fn spec(&self) -> TimeAxisSpec {
        TimeAxisSpec {
            time_vertical: self.time_on == Axis::Vertical,
            ic_axis: self.ic_axis.clone(),
            t_lo: self.range.t_lo,
            t_hi: self.range.t_hi,
            log: self.range.warp == Warp::Log,
            rows: self.range.rows,
        }
    }

    /// The chart `spec` describes, over `plane` and the horizon `horizon`: what an undo or redo of entering restores.
    pub fn from_spec(plane: Plane, horizon: f64, spec: &TimeAxisSpec) -> Result<Self, Refused> {
        let time_on = if spec.time_vertical {
            Axis::Vertical
        } else {
            Axis::Horizontal
        };
        let range = Range {
            t_lo: spec.t_lo,
            t_hi: spec.t_hi,
            warp: if spec.log { Warp::Log } else { Warp::Linear },
            rows: spec.rows,
        };
        Self::new(plane, &spec.ic_axis, horizon, time_on, range)
    }

    /// The key's landing grid `Δ_sync` followed: a log window that would start before its first boundary starts on it.
    pub fn set_quantum(&mut self, quantum: f64) -> Result<(), Refused> {
        if !(quantum.is_finite() && quantum > 0.0) {
            return Err(Refused::Window);
        }
        self.quantum = quantum;
        let mut range = self.range;
        if range.warp == Warp::Log && range.t_lo < quantum {
            range.t_lo = quantum.min(range.t_hi);
        }
        self.set_range(range)
    }

    /// The horizon `T` followed: the top of the axis moves with it, the window kept inside `[0, T]` (a window that no
    /// longer fits starts again at 0), the view's time scale with it.
    pub fn set_horizon(&mut self, horizon: f64) -> Result<(), Refused> {
        if !(horizon.is_finite() && horizon > 0.0) {
            return Err(Refused::Window);
        }
        self.horizon = horizon;
        self.view.time.horizon = horizon;
        let t_hi = self.range.t_hi.min(horizon);
        let t_lo = if self.range.t_lo < t_hi {
            self.range.t_lo
        } else {
            0.0
        };
        self.set_range(Range {
            t_lo,
            t_hi,
            ..self.range
        })
    }

    /// The lock badge while locked: "locked · IC ξ 0.214 · t 7.20", the anchor's own `t` and IC, so a pan or zoom of
    /// the window moves neither.
    pub fn lock_badge_held(&self) -> Option<String> {
        let lock = self.lock?;
        Some(format!(
            "locked · IC {} {:.3} · t {:.2}",
            self.ic_axis,
            self.ic_of(&lock.z),
            lock.t
        ))
    }

    /// Takes the plane as the snapshot now holds it (a pan or zoom of the IC axis, the compass's tilt), so the IC
    /// readouts follow the figure: the time axis's own latent column stays zero, and its time column and the window
    /// are kept.
    pub fn follow(&mut self, plane: &Plane) {
        let mut plane = plane.clone();
        match self.time_on {
            Axis::Horizontal => plane.q1 = [0.0; 8],
            Axis::Vertical => plane.q2 = [0.0; 8],
        }
        self.view.plane = plane;
    }

    /// The lock badge once the chart is IC-only again: the lock keeps the IC and drops `t`, and says so.
    pub fn lock_badge_left(ic: &str, playhead: f64) -> String {
        format!("locked · IC {ic} · t dropped, playhead restored at {playhead:.2}")
    }
}

fn axis_index(axis: Axis) -> usize {
    match axis {
        Axis::Horizontal => 0,
        Axis::Vertical => 1,
    }
}

/// Whether `+` or `−` with `modifiers` zooms time: Ctrl, or Command where that is the platform's. The figure's own zoom
/// skips the same keys, so one press never zooms both axes.
pub fn is_time_zoom(modifiers: Modifiers) -> bool {
    modifiers.ctrl || modifiers.command
}

/// Shift ×10, Alt ×0.1, the figure's (§G3).
pub fn multiplier(modifiers: Modifiers) -> f64 {
    if modifiers.shift {
        10.0
    } else if modifiers.alt {
        0.1
    } else {
        1.0
    }
}

/// The Sequence's Playhead lane on a time-axis chart: its name and standing. Dimmed with the reason beside it, never
/// removed.
pub fn sequence_lane(mode: Option<&TimeAxis>) -> (&'static str, Standing) {
    ("Playhead", playhead_standing(mode))
}

/// A keyframe's playhead policy on a time-axis chart: its standing (disabled with the reason), and the stored value
/// returned as it came, since the mode never writes it.
pub fn keyframe_playhead_policy<P: Copy>(mode: Option<&TimeAxis>, stored: P) -> (Standing, P) {
    (playhead_standing(mode), stored)
}

/// Draws the header strip's horizon item, "t 0.5–13 ▾", at the right of `strip`.
pub fn strip_item(ui: &mut eframe::egui::Ui, strip: eframe::egui::Rect, text: &str) {
    use eframe::egui::{Align, Layout, RichText, UiBuilder};
    let mut line = ui.new_child(
        UiBuilder::new()
            .max_rect(strip.shrink2(eframe::egui::vec2(6.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    line.label(RichText::new(format!("{text} ▾")).small().monospace());
}

/// A playhead control's state: whether it acts, and the reason shown beside it while it does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    /// Whether it acts.
    pub enabled: bool,
    /// Why not: beside the control, never over the figure.
    pub reason: Option<&'static str>,
}

/// The standing of every playhead control (play, step, scrubber, speed, their keys, the Sequence's Playhead lane and
/// a keyframe's playhead policy) with `mode` the held chart: dimmed, shown and never removed, each with the reason.
pub fn playhead_standing(mode: Option<&TimeAxis>) -> Standing {
    match mode {
        Some(m) => Standing {
            enabled: false,
            reason: Some(m.reason()),
        },
        None => Standing {
            enabled: true,
            reason: None,
        },
    }
}

/// The builder's offer of Time on screen axis `axis` while `mode` holds the chart's one time axis: offered on the time
/// axis, and on the other dimmed with "one time axis per chart".
pub fn builder_offer(mode: Option<&TimeAxis>, axis: Axis) -> Standing {
    match mode {
        Some(m) if m.time_on != axis => Standing {
            enabled: false,
            reason: Some(ONE_TIME_AXIS),
        },
        _ => Standing {
            enabled: true,
            reason: None,
        },
    }
}
