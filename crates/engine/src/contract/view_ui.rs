//! `ViewUI`, pure UI (gui_state_contract §2): the GUI's own scratch state, never read by the engine; it is the
//! firewall line, and a polished GUI may define its own. Its edits are not undoable (R-69). Each field is one group
//! §2 lists; a group's fields come with the requirements that need them, and until then it is named and empty
//! (R-133).

/// Pure UI state (gui_state_contract §2) — never read by the engine.
pub struct ViewUI {
    /// The backdrop ref.
    pub backdrop: Backdrop,
    /// Debug category visibility.
    pub debug_categories: DebugCategories,
    /// The keyboard focus scope.
    pub focus: Focus,
    /// The selection.
    pub selection: Selection,
    /// The kept orbits.
    pub kept_orbits: KeptOrbits,
    /// The ICs marked in the figure.
    pub marks: FigureMarks,
    /// The inspector's `t_cursor`.
    pub inspector: Inspector,
    /// The open windows.
    pub windows: Windows,
    /// Linked views for side by side (v2, R-106).
    pub linked_views: LinkedViews,
    /// The playback transport: play/pause/speed/loop; not undoable, not on the sim key (R-96).
    pub transport: Transport,
    /// The mode the mode switch shows, Explore or Stain (render_gui_spec §G2; RQ-249).
    pub mode: Mode,
    /// How the figure fills the window with the egui layer hidden, Extend or Fit (R-468 E4): kept for the session, each
    /// launch starting at Extend; never undoable.
    pub f3_fill: F3Fill,
}

/// How the figure fills the window with the egui layer hidden, by F3 or in present mode (R-468; render_gui_spec §G1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum F3Fill {
    /// More of the field at the same scale (R-406).
    #[default]
    Extend,
    /// The view's square scaled to the window's shorter side, centred, the rest the canvas background.
    Fit,
}

/// Backdrop ref (gui_state_contract §2).
pub struct Backdrop {}

/// Debug category visibility (gui_state_contract §2).
pub struct DebugCategories {}

/// Keyboard focus scope (gui_state_contract §2): the path of the focused scope through the GUI's tree of scopes
/// (render_gui_spec §G3), each a scope id the GUI defines, from a big scope down; empty when no scope has focus. The
/// keyboard's mode is held with it (R-409 A5): never undoable, and never read by the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    /// The scope ids, outermost first.
    pub path: Vec<String>,
    /// The keyboard's mode on the focused scope.
    pub mode: KeyMode,
}

/// The keyboard's two modes (render_gui_spec §G3, "Two modes: navigation and interaction"; R-409).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyMode {
    /// The arrows move between siblings; the ring is orange. Every landing is in it.
    #[default]
    Navigation,
    /// The focused element takes the arrows, or, a text field, every key but Esc, Enter and Tab; the ring is blue.
    Interaction,
}

/// Selection (gui_state_contract §2).
pub struct Selection {}

/// Kept orbits (gui_state_contract §2): the samples the user kept, in the order kept, each a tab of the Trajectory
/// panel (render_gui_spec §G2, `#1`, `#2`, …). A kept orbit is the snapshot's sample under the cursor when it was kept,
/// GUI-sized plain data the snapshot carried, so the engine, which never reads `ViewUI`, needs no list of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptOrbits {
    /// The kept samples, oldest first.
    pub orbits: Vec<crate::contract::sample::Sample>,
}

/// The ICs the Inspector's Create & locate marked in the figure (ic_inspector_scratchpad § "Bridges to the main view"):
/// each a latent point, drawn as a crosshair at its projection on the slice as it stands, in the order marked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FigureMarks {
    /// The marked points.
    pub marks: Vec<crate::contract::sim_config::Latent>,
}

impl FigureMarks {
    /// Marks `z`, or takes its mark off where it is marked.
    pub fn toggle(&mut self, z: crate::contract::sim_config::Latent) {
        match self.marks.iter().position(|m| *m == z) {
            Some(i) => {
                self.marks.remove(i);
            }
            None => self.marks.push(z),
        }
    }
}

/// The Inspector's `t_cursor` (gui_state_contract §2; trajectory_viewing §4, "Linked brushing"): the one time its three
/// panes, its readouts and its plots are read at. It examines one frozen IC, so it is independent of the survey's
/// playhead: nothing that moves the playhead moves it, and it moves no playhead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inspector {
    /// The time, from 0 to the orbit's span.
    pub t_cursor: f64,
}

/// Open windows (gui_state_contract §2).
pub struct Windows {
    /// The windows open, in the order they were opened (gui_state_contract §2); the console's open state is the GUI's
    /// own, beside them.
    pub open: Vec<Window>,
}

/// A window of the dev GUI (render_gui_spec §G5, §G7, §G8, §G12), by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// Run, from the top bar (§G5).
    Run,
    /// The Chart builder, from the Manifold view's Chart (§G7).
    ChartBuilder,
    /// The Decoder: the link functions, chosen and tuned (§G7a).
    Decoder,
    /// Export & share (§G5).
    Export,
    /// Display, the last stages (§G5).
    Display,
    /// The Profiler (§G5).
    Profiler,
    /// The console, the footer opened (§G12).
    Console,
    /// The Inspector: one IC, its trajectory, one timeline (§G8); the lock badge's open in Inspector requests it (§G4).
    Inspector,
    /// Measure: the box-counting dimension of a region dragged on the figure (§G10).
    Measure,
}

/// Linked views for side by side (gui_state_contract §2; v2, R-106).
pub struct LinkedViews {}

/// Playback transport: play, pause, speed and loop. The GUI's clock reads it and advances the playhead through a
/// no-history `SetField` while playing ([`crate::frame::transport`]); it invalidates nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// Play (`true`) or pause (`false`).
    pub playing: bool,
    /// The playback speed, in landings per frame: every state shown is a whole landing at any speed.
    pub speed: f64,
    /// Whether playback starts again from 0 at its end: the horizon, or every visible sample latched.
    pub looping: bool,
}

/// The mode switch's mode (render_gui_spec §G2, "the mode switch **Explore / Stain**"; RQ-249).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The everyday view (§G2).
    Explore,
    /// The stain node-graph editor (Part II).
    Stain,
}
