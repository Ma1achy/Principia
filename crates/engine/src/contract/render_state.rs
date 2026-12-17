//! `RenderState`, the render key (gui_state_contract §2): a change to it recolours, live. Each field is one group §2
//! lists; each group's fields come from the contract that owns them, added by the requirements that need them
//! (R-133). At M0 a group is named and empty.
//!
//! `RenderState` and its groups serialise in the one canonical serialisation, [`canonical`](super::canonical)
//! (gui_state_contract §2, R-309), JCS (R-318): an object keyed by its field names, an empty group as `{}`.

use serde::{Deserialize, Serialize};

/// The render key (gui_state_contract §2): every render-side knob, as a typed field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderState {
    /// The stain graph: nodes, wires and per-node params (§5).
    pub stain_graph: StainGraph,
    /// The overlay set.
    pub overlays: Overlays,
    /// The palette and compaction params.
    pub palette: Palette,
    /// The playhead `t`; the GUI's clock advances it each frame through a `SetField` marked "no history" (R-101).
    pub playhead: Playhead,
    /// The cursor over the figure, which the hover trace is drawn from (render_gui_spec §G2; trajectory_viewing §3):
    /// written through a `SetField` marked "no history", as the playhead's advance is (R-101).
    pub hover: Hover,
    /// View › Debug view (gui_state_contract §2; render_gui_spec §G2; R-467 D5): on, the figure draws its pixels that
    /// are not a system, its failures and its non-finite values in the debug styles, and the legend counts them under
    /// its "Debug" key. Its `SetField` path is
    /// [`RenderField::DebugView`](crate::contract::set_field::RenderField::DebugView), undoable as an Overlays ▾ toggle
    /// is (R-69), a render key that re-integrates nothing; off at launch.
    pub debug_view: bool,
    /// The chart's time axis while it has one (chart_composition §19): a view with one screen axis tilted 90° toward
    /// time, held here and not on the sim key, since the window along time is a view. Its `SetField` path is
    /// [`RenderField::TimeAxis`](crate::contract::set_field::RenderField::TimeAxis): entering and leaving are undoable,
    /// as a chart change is. Absent from the canonical form while `None`, so no chart without one changes its bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_axis: Option<TimeAxisSpec>,
}

/// A time-axis chart's own parameters: which screen axis is time, the IC axis's name, the window `[t_lo, t_hi]` of
/// `[0, T]`, the warp and the rows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeAxisSpec {
    /// Whether time is the vertical screen axis (the horizontal otherwise).
    pub time_vertical: bool,
    /// The IC axis's short name, as the export block writes it.
    pub ic_axis: String,
    /// The window's start.
    pub t_lo: f64,
    /// The window's end, at most the horizon.
    pub t_hi: f64,
    /// Whether rows are spaced evenly in `ln t` (log) rather than in `t`.
    pub log: bool,
    /// The rows.
    pub rows: u32,
}

/// The stain graph: nodes, wires, per-node params (gui_state_contract §2, §5): the free, typed node graph of
/// render_gui_spec Part II (R-64), its edits checked ([`crate::stain`]). Its `SetField` path is
/// [`RenderField::StainGraph`](crate::contract::set_field::RenderField::StainGraph): one edit of the whole graph,
/// undoable (R-69). Added for the dev GUI's Stain editor (R-390, "Contract fields"); TASK-M7-11 keeps REQ-GUI-016.
pub use crate::stain::{
    GraphError, Node, NodeId, NodeKind, Occupant, PortType, StainGraph, Uniform, UniformType, Wire,
};

/// The overlay set (gui_state_contract §2): render_gui_spec §G2's twenty-one toggles of Overlays ▾, each on or off, by
/// group. Its `SetField` path is [`RenderField::Overlays`](crate::contract::set_field::RenderField::Overlays): one
/// toggle, or "all off", is one edit of the whole set, undoable (R-69). Added for the dev GUI's Overlays menu (R-390,
/// "Contract fields"); each overlay's drawing is its own requirement's (Part II §12.1's tiers; TASK-M8-08).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overlays {
    /// Quadtree: quad lines: each quad's border, coloured by where the quad is (computing is the quad in flight).
    pub quad_lines: bool,
    /// Quadtree: the texel grid inside each quad where the texels are large enough to see.
    pub texel_grid: bool,
    /// Quadtree: each quad's address and level.
    pub quad_labels: bool,
    /// Quadtree: the queue's rank of each quad still to compute.
    pub queue_ranks: bool,
    /// Quadtree: the border of each quad whose job the last plan cancelled.
    pub cancelled_quads: bool,
    /// Quadtree: each quad's cache state: held, from the cache, drawn stale from an ancestor, or not held.
    pub cache_state: bool,
    /// Quadtree: depth colouring.
    pub depth_colouring: bool,
    /// Quadtree: priority heatmap.
    pub priority_heatmap: bool,
    /// Quadtree: the unresolved footprints of each resolved quad, and the ensemble-spread readout.
    pub unresolved: bool,
    /// Quadtree: split / merge activity.
    pub split_merge_activity: bool,
    /// Integration: substep density.
    pub substep_density: bool,
    /// Integration: substep-cap hits.
    pub substep_cap_hits: bool,
    /// Integration: NaN / invalid pixels.
    pub nan_invalid_pixels: bool,
    /// Integration: energy drift.
    pub energy_drift: bool,
    /// Chart: the forbidden region, the chart's domain function (R-26).
    pub forbidden_region: bool,
    /// Chart: the grid.
    pub grid: bool,
    /// Chart: the Burrau lattice (primitive triples).
    pub burrau_lattice: bool,
    /// Chart: marks the pixels an edge kind class clamped or saturated.
    pub clamped_saturated: bool,
    /// Chart: the outline of the chart's primary square `[0,1]²`, in the chart's own parameters, wherever its edge is in
    /// view. On by default, the one toggle that is.
    pub chart_outline: bool,
    /// Stain: class edges.
    pub class_edges: bool,
    /// Stain: `t_end` contours.
    pub t_end_contours: bool,
}

impl Overlays {
    /// Every toggle off, the chart's outline too.
    pub fn off() -> Self {
        Self {
            quad_lines: false,
            texel_grid: false,
            quad_labels: false,
            queue_ranks: false,
            cancelled_quads: false,
            cache_state: false,
            depth_colouring: false,
            priority_heatmap: false,
            unresolved: false,
            split_merge_activity: false,
            substep_density: false,
            substep_cap_hits: false,
            nan_invalid_pixels: false,
            energy_drift: false,
            forbidden_region: false,
            grid: false,
            burrau_lattice: false,
            clamped_saturated: false,
            chart_outline: false,
            class_edges: false,
            t_end_contours: false,
        }
    }
}

impl Default for Overlays {
    /// Every toggle off but the chart's outline.
    fn default() -> Self {
        Self {
            chart_outline: true,
            ..Self::off()
        }
    }
}

/// Palette and compaction params (gui_state_contract §2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {}

/// The playhead `t` (gui_state_contract §2): its `SetField` path is
/// [`RenderField::Playhead`](crate::contract::set_field::RenderField::Playhead) (RQ-243).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Playhead {
    /// The playhead's simulation time `t`: f64, as the f64 inspector and the playhead's fixed-`dt` sum need (RQ-243).
    pub t: f64,
}

/// The cursor over the figure (gui_state_contract §2): where the pointer is on the figure, in the chart's `(s, t)`,
/// each in `[0, 1]` and `t` Y-up (chart_decoder_contract Part 3), or none when the pointer is off the figure. The engine
/// reads it to integrate the cursor's IC and draw its hover trace (trajectory_viewing §3), and the snapshot carries
/// that IC's sample ([`Sample`](crate::contract::sample::Sample)). Its `SetField` path is
/// [`RenderField::Hover`](crate::contract::set_field::RenderField::Hover), always marked "no history": a hover is
/// never undoable, as playback is not (R-101). Added for the dev GUI's hover label and Trajectory panel (R-390,
/// "Contract fields"); TASK-M8-10 keeps REQ-GUI-085 and REQ-GUI-086.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hover {
    /// The cursor's `(s, t)` on the figure; `None` off it.
    pub at: Option<[f64; 2]>,
}
