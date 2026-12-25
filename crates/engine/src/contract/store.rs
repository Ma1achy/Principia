//! The real engine's implementation of the GUI-facing interface, as far as the conformance suite reaches (R-390;
//! RQ-254): the state store holds a `SimConfig` and a `RenderState`, the contract's one undo/redo history (R-52,
//! [`History`]) and the log entries since the last snapshot (RQ-245). The frame summary is `None` until TASK-M8-05 wires
//! the frame loop (RQ-243). The surfaces carry no default, so the constructor takes the initial state explicitly.

#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

use crate::contract::history::History;
use crate::contract::interface::EngineInterface;
use crate::contract::legend::Legend;
use crate::contract::log::{LogEntry, Severity, Source};
use crate::contract::render_state::{Occupant, Overlays, Playhead, RenderState, StainGraph};
use crate::contract::set_field::{Edit, HistoryKey, RenderField, SetField, SimField};
use crate::contract::sim_config::{Latent, SimConfig, SliceFrame, TiltMap};
use crate::contract::snapshot::{self, FrameSummary, Precision, Snapshot, Tier};

/// The real engine's state store (RQ-254).
#[derive(Debug)]
pub struct StateStore {
    sim: SimConfig,
    render: RenderState,
    history: History,
    log: Vec<LogEntry>,
    /// The time the next log entries carry, when a double fixes it; the wall clock when `None`.
    stamp: Option<u64>,
    /// The legend of the stain the figure draws, as the side that draws it last set it.
    legend: Legend,
}

impl StateStore {
    /// A store holding the initial state given; its history and log are empty.
    pub fn new(sim: SimConfig, render: RenderState) -> Self {
        Self {
            sim,
            render,
            history: History::new(),
            log: Vec::new(),
            stamp: None,
            legend: Legend::default(),
        }
    }

    /// Sets the legend the snapshots carry: the keys of the stain the figure draws, which only its drawer knows.
    pub fn set_legend(&mut self, legend: Legend) {
        self.legend = legend;
    }

    /// The sim key as it stands: what a quad's sim key is made from.
    pub fn sim(&self) -> &SimConfig {
        &self.sim
    }

    /// Stamps the entries logged from now on with `at` milliseconds, in place of the wall clock's, so a double with a
    /// deterministic clock gets deterministic logs; `None` returns to the wall clock.
    pub fn set_log_time(&mut self, at: Option<u64>) {
        self.stamp = at;
    }

    /// The render key as it stands, to read without taking the log ([`EngineInterface::snapshot`] hands it over).
    pub fn render(&self) -> &RenderState {
        &self.render
    }

    /// Logs `message` from `source`.
    pub fn log(&mut self, severity: Severity, source: Source, message: String) {
        self.log.push(LogEntry {
            severity,
            at: self.stamp.unwrap_or_else(now_ms),
            source,
            message,
        });
    }

    /// Writes `edit` into the state and returns the value it replaced, as an edit restoring it.
    fn write(&mut self, edit: Edit) -> Edit {
        write(&mut self.sim, &mut self.render, edit)
    }

    /// Applies `edit` and records it in the history under `key` ([`History::record`]), logging what that returns.
    fn apply(&mut self, edit: SetField, key: Option<HistoryKey>) {
        let ends = Ends::of(&self.sim, &self.render);
        let before = self.write(edit.edit.clone());
        let lines = self.history.record(before, &edit, key);
        self.log_lines(lines);
        if let Some(playhead) = ends.playhead_after(&self.sim, &self.render) {
            let follow = SetField {
                edit: Edit::Render(RenderField::Playhead(playhead)),
                ..edit
            };
            // In the edit's own history entry, so one undo restores both.
            let before = self.write(follow.edit.clone());
            let lines = self.history.carry(before, &follow);
            self.log_lines(lines);
        }
    }

    /// Brings a playhead an undo or a redo left past the horizon to it, in no history: play may have moved it, in none
    /// either, since the entry was made.
    fn hold_playhead(&mut self, ends: Ends) {
        if ends.playhead_after(&self.sim, &self.render).is_some() {
            self.render.playhead.t = self.render.playhead.t.min(self.sim.horizon.t);
        }
    }

    /// Logs each of `lines` as one `info` entry from `contract`.
    fn log_lines(&mut self, lines: Vec<String>) {
        for message in lines {
            self.log(Severity::Info, Source::Contract, message);
        }
    }
}

/// Writes the sim `field` into `sim` and returns the value it replaced, as a field restoring it: the one write of the sim
/// group, which the state store and a caller folding edits on a copy of the state both apply.
pub fn write_sim(sim: &mut SimConfig, field: SimField) -> SimField {
    use std::mem::replace;
    match field {
        SimField::Z0(z0) => SimField::Z0(replace(&mut sim.plane.z0, z0)),
        SimField::Basis { q1, q2 } => SimField::Basis {
            q1: replace(&mut sim.plane.q1, q1),
            q2: replace(&mut sim.plane.q2, q2),
        },
        SimField::Lock(lock) => SimField::Lock(replace(&mut sim.lock, lock)),
        SimField::Chart(chart) => SimField::Chart(replace(&mut sim.chart, chart)),
        SimField::Window(window) => SimField::Window(replace(&mut sim.chart.window, window)),
        SimField::Horizon(horizon) => SimField::Horizon(replace(&mut sim.horizon, horizon)),
        SimField::Collision(collision) => {
            SimField::Collision(replace(&mut sim.collision, collision))
        }
        SimField::Escape(escape) => SimField::Escape(replace(&mut sim.escape, escape)),
        SimField::Quality(quality) => SimField::Quality(replace(&mut sim.quality, quality)),
        SimField::Integrator(integrator) => {
            SimField::Integrator(replace(&mut sim.integrator, integrator))
        }
        SimField::Links(links) => SimField::Links(replace(&mut sim.links, links)),
        SimField::SliceFrame { frame, basis } => SimField::SliceFrame {
            frame: replace(&mut sim.slice.frame, frame),
            basis: basis.map(|(q1, q2)| {
                (
                    replace(&mut sim.plane.q1, q1),
                    replace(&mut sim.plane.q2, q2),
                )
            }),
        },
    }
}

/// Where the playhead may stand before an edit: up to the horizon, or held while the chart has a time axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ends {
    horizon: f64,
    held: bool,
}

impl Ends {
    /// The state's before the edit.
    pub fn of(sim: &SimConfig, render: &RenderState) -> Self {
        Self {
            horizon: sim.horizon.t,
            held: render.time_axis.is_some(),
        }
    }

    /// Where the edit that made the state `sim`, `render` takes the playhead, `None` where it stays: to the horizon
    /// where that now lies before it, and where the playhead stood at the horizon before, so a view shown at its end
    /// stays at its end when the horizon is raised. While the chart has a time axis the playhead is held; leaving it
    /// brings one past the horizon to it.
    ///
    /// The plan is unclear here; chose the state's write, not the time bar, because every reader of the playhead would
    /// otherwise have to know that it may lie past the end of the march.
    pub fn playhead_after(self, sim: &SimConfig, render: &RenderState) -> Option<Playhead> {
        let (t, now) = (render.playhead.t, Self::of(sim, render));
        let moves = now != self
            && !now.held
            && now.horizon.is_finite()
            && t != now.horizon
            && (t > now.horizon || (!self.held && t >= self.horizon));
        moves.then_some(Playhead { t: now.horizon })
    }
}

/// Writes `edit` into `sim` and `render` and returns the value it replaced, as an edit restoring it: the one write
/// both the state store and a double holding the same state apply.
pub fn write(sim: &mut SimConfig, render: &mut RenderState, edit: Edit) -> Edit {
    use std::mem::replace;
    match edit {
        Edit::Sim(field) => Edit::Sim(write_sim(sim, field)),
        Edit::Render(RenderField::Playhead(playhead)) => Edit::Render(RenderField::Playhead(
            replace(&mut render.playhead, playhead),
        )),
        Edit::Render(RenderField::Overlays(overlays)) => Edit::Render(RenderField::Overlays(
            replace(&mut render.overlays, overlays),
        )),
        Edit::Render(RenderField::Hover(hover)) => {
            Edit::Render(RenderField::Hover(replace(&mut render.hover, hover)))
        }
        Edit::Render(RenderField::StainGraph(graph)) => Edit::Render(RenderField::StainGraph(
            replace(&mut render.stain_graph, graph),
        )),
        Edit::Render(RenderField::DebugView(on)) => {
            Edit::Render(RenderField::DebugView(replace(&mut render.debug_view, on)))
        }
        Edit::Render(RenderField::TimeAxis(spec)) => {
            Edit::Render(RenderField::TimeAxis(replace(&mut render.time_axis, spec)))
        }
    }
}

/// A latent vector as the log writes it: `(z_α, …, z_μ2)`, each value as Rust displays an `f64`.
fn latent(z: &Latent) -> String {
    let parts: Vec<String> = z.iter().map(|v| v.to_string()).collect();
    format!("({})", parts.join(", "))
}

/// The slice frame as the log writes it: "(normal 5, tilt_x 5, tilt_y 6, tilt_map sheet, angles 150°, 150°)", each
/// index a latent one, the angles as set.
fn slice_frame(f: &SliceFrame) -> String {
    let map = match f.tilt_map {
        TiltMap::Sheet => "sheet",
        TiltMap::Lean => "lean",
    };
    format!(
        "(normal {}, tilt_x {}, tilt_y {}, tilt_map {map}, angles {}°, {}°)",
        f.normal, f.tilt_x, f.tilt_y, f.tau1, f.tau2
    )
}

/// The overlay set as the log writes it: the fields that are on, by name, in `[…]`.
fn overlays(o: &Overlays) -> String {
    let on: Vec<&str> = [
        (o.quad_lines, "quad_lines"),
        (o.texel_grid, "texel_grid"),
        (o.quad_labels, "quad_labels"),
        (o.queue_ranks, "queue_ranks"),
        (o.cancelled_quads, "cancelled_quads"),
        (o.cache_state, "cache_state"),
        (o.depth_colouring, "depth_colouring"),
        (o.priority_heatmap, "priority_heatmap"),
        (o.unresolved, "unresolved"),
        (o.split_merge_activity, "split_merge_activity"),
        (o.substep_density, "substep_density"),
        (o.substep_cap_hits, "substep_cap_hits"),
        (o.nan_invalid_pixels, "nan_invalid_pixels"),
        (o.energy_drift, "energy_drift"),
        (o.forbidden_region, "forbidden_region"),
        (o.grid, "grid"),
        (o.burrau_lattice, "burrau_lattice"),
        (o.clamped_saturated, "clamped_saturated"),
        (o.chart_outline, "chart_outline"),
        (o.class_edges, "class_edges"),
        (o.t_end_contours, "t_end_contours"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    format!("[{}]", on.join(", "))
}

/// The stain graph as the log writes it (gui_state_contract §2): its nodes in id order, each `id kind occupant`, the
/// occupant a built-in's id, a source's field, `custom` for custom WGSL or `none`, its params, if any, as
/// `{name=value, …}`, a value of several components in `(…)`, and a `colour` node's ramp, if any, as
/// `ramp[position=(L, a, b), …]`, then ` cyclic` where it is cyclic; then its wires, each `from→to.port`; then, where
/// it is laid out, each node's place, `id (x, y)`, `collapsed` after it where it is, and each comment's title and
/// rectangle, so an edit of the layout alone reads as one.
pub fn stain_graph(g: &StainGraph) -> String {
    let number = |v: &[f64]| match v {
        [one] => one.to_string(),
        many => {
            let parts: Vec<String> = many.iter().map(f64::to_string).collect();
            format!("({})", parts.join(", "))
        }
    };
    let nodes: Vec<String> = g
        .nodes()
        .map(|n| {
            let kind = render::assemble::Kind::from(n.kind).name();
            let occupant = match &n.occupant {
                Occupant::None => "none",
                Occupant::Field(f) => f.as_str(),
                Occupant::Named(id) => id.as_str(),
                Occupant::Custom(_) => "custom",
                Occupant::Pinned(p) => p.id.as_str(),
            };
            let mut text = format!("{} {kind} {occupant}", n.id.0);
            if !n.params.is_empty() {
                let params: Vec<String> = n
                    .params
                    .iter()
                    .map(|(name, v)| format!("{name}={}", number(v)))
                    .collect();
                text.push_str(&format!(" {{{}}}", params.join(", ")));
            }
            if let Some(ramp) = &n.ramp {
                let stops: Vec<String> = ramp
                    .stops()
                    .iter()
                    .map(|s| format!("{}={}", s.position, number(&s.oklab)))
                    .collect();
                text.push_str(&format!(" ramp[{}]", stops.join(", ")));
                if ramp.cyclic() {
                    text.push_str(" cyclic");
                }
            }
            text
        })
        .collect();
    let wires: Vec<String> = g
        .wires()
        .iter()
        .map(|w| format!("{}→{}.{}", w.from.0, w.to.0, w.port))
        .collect();
    let layout = g.layout();
    if layout.is_empty() {
        return format!("[{}; {}]", nodes.join(", "), wires.join(", "));
    }
    let laid = g.nodes().filter_map(|n| {
        let at = layout.places.get(&n.id).map(|p| number(p));
        let collapsed = layout.collapsed.contains(&n.id);
        let words = [at, collapsed.then(|| "collapsed".to_owned())];
        let words: Vec<String> = words.into_iter().flatten().collect();
        (!words.is_empty()).then(|| format!("{} {}", n.id.0, words.join(" ")))
    });
    let comments = layout.comments.iter().map(|c| {
        let [r, g, b] = c.colour;
        let (at, size) = (number(&c.at), number(&c.size));
        format!("comment {:?} #{r:02x}{g:02x}{b:02x} {at} {size}", c.title)
    });
    let laid: Vec<String> = laid.chain(comments).collect();
    format!(
        "[{}; {}; {}]",
        nodes.join(", "),
        wires.join(", "),
        laid.join(", ")
    )
}

/// The wall-clock time now, in milliseconds since the Unix epoch (the log entry's `at`, gui_state_contract §2).
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The links as the log writes them: each block's id and parameter values, "(mass softmax_tanh {mu_max: 5}, …)".
fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

fn links_text(links: &crate::contract::sim_config::Links) -> String {
    let parts: Vec<String> = links
        .blocks()
        .iter()
        .map(|(block, c)| {
            let params: Vec<String> = c.params.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            format!("{block} {} {{{}}}", c.id, params.join(", "))
        })
        .collect();
    format!("({})", parts.join(", "))
}

/// An edit's value as the log writes it (render_gui_spec §G12): a latent vector as `(z_α, …, z_μ2)`, the lock as "locked
/// at …" or "unlocked", the hover at four decimals, the overlay set and the stain graph as `overlays` and
/// [`stain_graph`] write them.
pub fn edit_value(edit: &Edit) -> String {
    match edit {
        Edit::Sim(SimField::Z0(z0)) => latent(z0),
        Edit::Sim(SimField::Basis { q1, q2 }) => format!("{} {}", latent(q1), latent(q2)),
        Edit::Sim(SimField::Lock(lock)) if lock.locked => {
            format!("locked at {}", latent(&lock.z_locked))
        }
        Edit::Sim(SimField::Lock(_)) => "unlocked".to_owned(),
        Edit::Sim(SimField::Chart(c)) => format!(
            "{}{}",
            serde_json::to_string(&c.id).unwrap_or_default(),
            c.lz_star
                .map_or(String::new(), |l| format!(", L_z held at {l}"))
        ),
        Edit::Sim(SimField::Window(w)) => format!(
            "centre ({}, {}) half ({}, {})",
            w.centre[0], w.centre[1], w.half[0], w.half[1]
        ),
        Edit::Sim(SimField::Horizon(h)) => h.t.to_string(),
        Edit::Sim(SimField::Collision(c)) => c.r_coll.to_string(),
        Edit::Sim(SimField::Escape(e)) => format!(
            "{}{}",
            e.rule.id(),
            if e.stop_on_escape { ", stopping" } else { "" }
        ),
        Edit::Sim(SimField::Integrator(i)) => {
            format!("{} × {}", i.regularisation.id(), i.stepper.id())
        }
        Edit::Sim(SimField::Quality(q)) => format!(
            "tau {}, spread copy {}, FTLE {}",
            q.tau,
            on_off(q.spread_copy),
            on_off(q.ftle)
        ),
        Edit::Sim(SimField::Links(links)) => links_text(links),
        Edit::Sim(SimField::SliceFrame { frame, basis }) => {
            let mut text = slice_frame(frame);
            if let Some((q1, q2)) = basis {
                text.push_str(&format!(" {} {}", latent(q1), latent(q2)));
            }
            text
        }
        Edit::Render(RenderField::Playhead(p)) => p.t.to_string(),
        Edit::Render(RenderField::Overlays(o)) => overlays(o),
        Edit::Render(RenderField::Hover(h)) => match h.at {
            // At four decimals: the pointer's f32, widened, would print its noise ("0.5700000524520874").
            Some([s, t]) => format!("({s:.4}, {t:.4})"),
            None => "none".to_owned(),
        },
        Edit::Render(RenderField::StainGraph(g)) => stain_graph(g),
        Edit::Render(RenderField::DebugView(on)) => on.to_string(),
        Edit::Render(RenderField::TimeAxis(None)) => "off".to_owned(),
        Edit::Render(RenderField::TimeAxis(Some(t))) => format!(
            "{} axis t {}–{} {} rows {}",
            if t.time_vertical {
                "vertical"
            } else {
                "horizontal"
            },
            t.t_lo,
            t.t_hi,
            if t.log { "log" } else { "linear" },
            t.rows
        ),
    }
}

/// An edit's field path as the log names it: "Plane.z0", "Plane.q1 Plane.q2", "Playhead.t", ….
pub fn edit_path(edit: &Edit) -> &'static str {
    match edit {
        Edit::Sim(SimField::Z0(_)) => "Plane.z0",
        Edit::Sim(SimField::Basis { .. }) => "Plane.q1 Plane.q2",
        Edit::Sim(SimField::Lock(_)) => "Lock",
        Edit::Sim(SimField::Chart(_)) => "Chart",
        Edit::Sim(SimField::Window(_)) => "Chart.window",
        Edit::Sim(SimField::Horizon(_)) => "Horizon.t",
        Edit::Sim(SimField::Collision(_)) => "Collision.r_coll",
        Edit::Sim(SimField::Escape(_)) => "Escape",
        Edit::Sim(SimField::Integrator(_)) => "Integrator",
        Edit::Sim(SimField::Quality(_)) => "Quality",
        Edit::Sim(SimField::Links(_)) => "Links",
        Edit::Sim(SimField::SliceFrame { basis: None, .. }) => "Slice.frame",
        Edit::Sim(SimField::SliceFrame { basis: Some(_), .. }) => "Slice.frame Plane.q1 Plane.q2",
        Edit::Render(RenderField::Playhead(_)) => "Playhead.t",
        Edit::Render(RenderField::Overlays(_)) => "Overlays",
        Edit::Render(RenderField::Hover(_)) => "Hover.at",
        Edit::Render(RenderField::StainGraph(_)) => "StainGraph",
        Edit::Render(RenderField::DebugView(_)) => "DebugView",
        Edit::Render(RenderField::TimeAxis(_)) => "TimeAxis",
    }
}

/// The `contract` log line of an applied edit: its path, the value before and after, and "(no history)" when so
/// marked (render_gui_spec §G12; 12_console.png's `SetField <path> <before> → <after>`).
pub fn set_field_message(before: &Edit, edit: &SetField) -> String {
    let marker = if edit.no_history { " (no history)" } else { "" };
    format!(
        "SetField {} {} → {}{marker}",
        edit_path(&edit.edit),
        edit_value(before),
        edit_value(&edit.edit)
    )
}

impl EngineInterface for StateStore {
    fn set_field(&mut self, edit: SetField) {
        self.apply(edit, None);
    }

    fn set_field_under(&mut self, edit: SetField, key: HistoryKey) {
        self.apply(edit, Some(key));
    }

    fn end_key(&mut self, key: HistoryKey) {
        let lines = self.history.end_key(key);
        self.log_lines(lines);
    }

    fn snapshot(&mut self) -> Snapshot {
        Snapshot {
            sim: self.sim.clone(),
            render: self.render.clone(),
            tier: Tier {},
            history: snapshot::History {
                undo_depth: self.history.undo_depth(),
                redo_depth: self.history.redo_depth(),
            },
            precision: Precision {
                decode_switchover: false,
                at_f32_floor: false,
            },
            frame: FrameSummary {
                frame_ms: None,
                fps: None,
                quad_count: None,
                live_memory: None,
            },
            log: std::mem::take(&mut self.log),
            legend: self.legend.clone(),
            sample: None,
        }
    }

    fn undo(&mut self) {
        let ends = Ends::of(&self.sim, &self.render);
        let (sim, render) = (&mut self.sim, &mut self.render);
        let lines = self.history.undo(|before| {
            write(sim, render, before);
        });
        self.log_lines(lines);
        self.hold_playhead(ends);
    }

    fn redo(&mut self) {
        let ends = Ends::of(&self.sim, &self.render);
        let (sim, render) = (&mut self.sim, &mut self.render);
        let lines = self.history.redo(|after| {
            write(sim, render, after);
        });
        self.log_lines(lines);
        self.hold_playhead(ends);
    }
}
