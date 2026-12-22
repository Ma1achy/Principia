//! The conformance suite against the real engine's state store (REQ-GUI-166; R-390, RQ-254), and the store's own
//! log entries and frame summary (REQ-GUI-176, REQ-GUI-177; gui_state_contract §2). A non-conforming double must fail
//! the suite, named by the case it breaks.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::contract::conformance::{self, CASES};
use crate::contract::interface::EngineInterface;
use crate::contract::log::{Severity, Source};
use crate::contract::render_state::{
    Hover, NodeId, NodeKind, Occupant, Overlays, Palette, Playhead, RenderState, StainGraph,
};
use crate::contract::set_field::{Edit, HistoryKey, RenderField, SetField, SimField};
use crate::contract::sim_config::{
    Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality, SimConfig,
    Slice, SliceFrame, Window, Z_Q3,
};
use crate::contract::snapshot::{FrameSummary, Snapshot};
use crate::contract::store::{set_field_message, StateStore};

/// A store over the explicit initial state: the skeleton's groups, the physics kernel and the playhead at `t`.
fn store(t: f64) -> StateStore {
    StateStore::new(
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
            slice: Slice {
                frame: SliceFrame::along(Z_Q3),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(0.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        },
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            palette: Palette {},
            playhead: Playhead { t },
            hover: Hover::default(),
            debug_view: false,
            time_axis: None,
        },
    )
}

fn playhead(t: f64, no_history: bool) -> SetField {
    SetField {
        edit: Edit::Render(RenderField::Playhead(Playhead { t })),
        no_history,
    }
}

/// The suite passes on `make`'s engines, running every case, none skipped.
fn check_conforms<E: EngineInterface>(make: impl FnMut() -> E) {
    let ran = conformance::run(make).unwrap_or_else(|e| panic!("{e}"));
    let all: Vec<_> = CASES.iter().map(|c| c.name).collect();
    assert_eq!(ran, all, "the suite skipped a case");
}

#[test]
fn conformance_real_engine_passes_every_case() {
    assert_eq!(
        CASES.len(),
        12,
        "the suite's four state-semantics cases (RQ-254), the navigation paths', the overlay set's and hover's, the \
         horizon's, the links', the stain graph's (R-390), the slice frame's (R-457) and the history key's two (R-458)"
    );
    check_conforms(|| store(0.0));
    // The cases read the state they start from, so they hold from any playhead.
    check_conforms(|| store(-7.25));
    // The horizon's case picks another value from a horizon at its own first pick.
    check_conforms(|| {
        let mut s = store(0.0);
        s.set_field(SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(120.0))),
            no_history: true,
        });
        // Its log line read, as the GUI's next snapshot reads it.
        let _ = s.snapshot();
        s
    });
}

/// A double breaking one rule of the contract, wrapping the real store.
struct Broken {
    store: StateStore,
    rule: Rule,
}

#[derive(Clone, Copy)]
enum Rule {
    /// Undo does nothing.
    Undo,
    /// Redo does nothing.
    Redo,
    /// A no-history edit enters the history.
    NoHistory,
    /// A SetField is dropped: it never shows.
    Drop,
    /// Each SetField's entry is dropped from the snapshot.
    NoLog,
    /// The log is never drained, so an entry is in every later snapshot.
    Repeat,
    /// A SetField on `z₀` is dropped.
    DropZ0,
    /// A SetField on the basis is dropped.
    DropBasis,
    /// A SetField on the lock keeps the lock off, writing its anchor alone.
    LockStaysOff,
    /// A SetField on the overlay set is dropped.
    DropOverlays,
    /// A SetField on the overlay set enters the history but writes every overlay off, whatever it asked for.
    OverlaysOff,
    /// A hover off the figure is dropped, so the last cursor stays.
    HoverStays,
    /// A SetField on the horizon is dropped.
    DropHorizon,
    /// A SetField on the stain graph is dropped.
    DropStainGraph,
    /// A SetField on the slice frame is dropped.
    DropSliceFrame,
    /// A SetField on the slice frame with the basis writes the frame alone.
    FrameWithoutBasis,
    /// A SetField on the slice frame with the basis is applied as two edits, the basis then the frame: two history
    /// entries.
    SplitFrame,
    /// An edit under a history key is applied as one under none: an entry, and a line, per edit.
    IgnoresKey,
    /// A key's end is dropped, so a drag's entry is logged only when something else closes it.
    NeverEnds,
}

impl EngineInterface for Broken {
    fn set_field_under(&mut self, edit: SetField, key: HistoryKey) {
        if matches!(self.rule, Rule::IgnoresKey) {
            self.set_field(edit);
        } else {
            self.store.set_field_under(edit, key);
        }
    }
    fn end_key(&mut self, key: HistoryKey) {
        if !matches!(self.rule, Rule::NeverEnds) {
            self.store.end_key(key);
        }
    }
    fn set_field(&mut self, mut edit: SetField) {
        if matches!(self.rule, Rule::NoHistory) {
            edit.no_history = false;
        }
        if let (Rule::LockStaysOff, Edit::Sim(SimField::Lock(lock))) = (self.rule, &mut edit.edit) {
            lock.locked = false;
        }
        if let (Rule::OverlaysOff, Edit::Render(RenderField::Overlays(o))) =
            (self.rule, &mut edit.edit)
        {
            *o = Overlays::default();
        }
        if let (Rule::FrameWithoutBasis, Edit::Sim(SimField::SliceFrame { basis, .. })) =
            (self.rule, &mut edit.edit)
        {
            *basis = None;
        }
        if let (Rule::SplitFrame, Edit::Sim(SimField::SliceFrame { frame, basis })) =
            (self.rule, &mut edit.edit)
        {
            if let Some((q1, q2)) = basis.take() {
                self.store.set_field(SetField {
                    edit: Edit::Sim(SimField::Basis { q1, q2 }),
                    no_history: edit.no_history,
                });
                self.store.set_field(SetField {
                    edit: Edit::Sim(SimField::SliceFrame {
                        frame: *frame,
                        basis: None,
                    }),
                    no_history: edit.no_history,
                });
                return;
            }
        }
        let dropped = matches!(
            (self.rule, &edit.edit),
            (Rule::Drop, _)
                | (Rule::DropZ0, Edit::Sim(SimField::Z0(_)))
                | (Rule::DropBasis, Edit::Sim(SimField::Basis { .. }))
                | (Rule::DropOverlays, Edit::Render(RenderField::Overlays(_)))
                | (Rule::DropHorizon, Edit::Sim(SimField::Horizon(_)))
                | (Rule::DropSliceFrame, Edit::Sim(SimField::SliceFrame { .. }))
                | (
                    Rule::DropStainGraph,
                    Edit::Render(RenderField::StainGraph(_))
                )
                | (
                    Rule::HoverStays,
                    Edit::Render(RenderField::Hover(Hover { at: None }))
                )
        );
        if !dropped {
            self.store.set_field(edit);
        }
    }
    fn snapshot(&mut self) -> Snapshot {
        let mut s = self.store.snapshot();
        match self.rule {
            Rule::NoLog => s.log.clear(),
            Rule::Repeat => {
                s.log.push(crate::contract::log::LogEntry {
                    severity: Severity::Info,
                    at: 0,
                    source: Source::Contract,
                    message: "again".into(),
                });
            }
            _ => {}
        }
        s
    }
    fn undo(&mut self) {
        if !matches!(self.rule, Rule::Undo) {
            self.store.undo();
        }
    }
    fn redo(&mut self) {
        if !matches!(self.rule, Rule::Redo) {
            self.store.redo();
        }
    }
}

/// The suite run on a double breaking `rule` fails, naming `case`.
fn check_names(rule: Rule, case: &str) {
    check_names_with(
        || Broken {
            store: store(0.0),
            rule,
        },
        case,
    );
}

/// The suite run on `make`'s engines fails, naming `case`.
fn check_names_with<E: EngineInterface>(make: impl FnMut() -> E, case: &str) {
    let err = conformance::run(make).expect_err("a non-conforming double passed the suite");
    assert!(
        err.contains(&format!("conformance case `{case}` failed")),
        "the failure does not name `{case}`: {err}"
    );
}

#[test]
fn conformance_non_conforming_double_fails_naming_the_case() {
    check_names(Rule::Undo, "undo_and_redo_restore_and_reapply");
    check_names(Rule::Redo, "undo_and_redo_restore_and_reapply");
    // Redo past a no-history edit reapplies the undone edit, so a redo that does nothing fails that case too.
    check_names(Rule::Redo, "no_history_edit_leaves_history_unchanged");
    check_names(Rule::NoHistory, "no_history_edit_leaves_history_unchanged");
    check_names(Rule::Drop, "set_field_shows_in_next_snapshot");
    check_names(Rule::NoLog, "each_applied_set_field_logs_one_contract_info");
    check_names(
        Rule::Repeat,
        "each_applied_set_field_logs_one_contract_info",
    );
    for rule in [Rule::DropZ0, Rule::DropBasis, Rule::LockStaysOff] {
        check_names(rule, NAVIGATION);
    }
    for rule in [
        Rule::DropOverlays,
        Rule::OverlaysOff,
        Rule::HoverStays,
        Rule::NoHistory,
    ] {
        check_names(rule, OVERLAY_AND_HOVER);
    }
    for rule in [Rule::DropHorizon, Rule::NoLog, Rule::Undo] {
        check_names(rule, "horizon_edit_shows_and_undoes");
    }
    for rule in [Rule::DropStainGraph, Rule::NoLog, Rule::Undo] {
        check_names(rule, STAIN_GRAPH);
    }
    for rule in [
        Rule::DropSliceFrame,
        Rule::FrameWithoutBasis,
        Rule::SplitFrame,
        Rule::NoLog,
        Rule::Undo,
    ] {
        check_names(rule, SLICE_FRAME);
    }
    check_names(Rule::IgnoresKey, KEY_ENTRY);
    for rule in [Rule::IgnoresKey, Rule::NeverEnds] {
        check_names(rule, KEY_LOG);
    }
}

/// The history key's cases.
const KEY_ENTRY: &str = "edits_under_one_key_are_one_entry";
/// See [`KEY_ENTRY`].
const KEY_LOG: &str = "edits_under_one_key_log_one_line_when_it_ends";

/// The key cases hold from any state: a moved playhead, a navigated plane and a history already deep, with redo to
/// clear; a double that ignores the key fails both, and one that drops the key's end fails the log's.
fn check_key_cases(rule: Option<Rule>) {
    let deep = || {
        let mut s = navigated_store();
        s.set_field(playhead(-3.5, false));
        s.set_field(playhead(2.25, false));
        s.undo();
        let _ = s.snapshot();
        s
    };
    match rule {
        None => check_conforms(deep),
        Some(rule) => {
            let case = if matches!(rule, Rule::NeverEnds) {
                KEY_LOG
            } else {
                KEY_ENTRY
            };
            check_names_with(
                || Broken {
                    store: deep(),
                    rule,
                },
                case,
            );
        }
    }
}

#[test]
fn conformance_key_cases_hold_from_any_state() {
    check_key_cases(None);
    check_key_cases(Some(Rule::IgnoresKey));
    check_key_cases(Some(Rule::NeverEnds));
}

validation::negative_control!(
    conformance_key_cases_hold_from_any_state,
    "a double that applies each keyed edit as an entry of its own must fail the key case",
    expected = "conformance case `edits_under_one_key_are_one_entry` failed",
    check_conforms(|| Broken {
        store: navigated_store(),
        rule: Rule::IgnoresKey,
    })
);

/// The slice frame's case.
const SLICE_FRAME: &str = "slice_frame_edit_shows_and_undoes";

/// A store whose slice frame is not the default and whose basis is not zero: the slice frame case holds from any
/// frame, every index moved round from it.
fn framed_store() -> StateStore {
    let mut store = navigated_store();
    store.set_field(SetField {
        edit: Edit::Sim(SimField::SliceFrame {
            frame: SliceFrame {
                normal: 7,
                tilt_x: 0,
                tilt_y: 6,
                ..SliceFrame::along(0)
            },
            basis: None,
        }),
        no_history: true,
    });
    let _ = store.snapshot();
    store
}

#[test]
fn conformance_slice_frame_case_holds_from_any_frame() {
    check_conforms(framed_store);
    for rule in [
        Rule::DropSliceFrame,
        Rule::FrameWithoutBasis,
        Rule::SplitFrame,
    ] {
        check_names_with(
            || Broken {
                store: framed_store(),
                rule,
            },
            SLICE_FRAME,
        );
    }
}

validation::negative_control!(
    conformance_slice_frame_case_holds_from_any_frame,
    "a double applying a frame-and-basis pick as two history entries must fail the slice frame case",
    expected = "conformance case `slice_frame_edit_shows_and_undoes` failed",
    check_conforms(|| Broken {
        store: framed_store(),
        rule: Rule::SplitFrame,
    })
);

/// Asserts the slice frame case reads `message` as naming the edit from `(5, 5, 5)` to `(0, 4, 6)`.
fn check_frame_line(message: &str) {
    let (before, after) = (
        SliceFrame::along(Z_Q3),
        SliceFrame {
            normal: 0,
            tilt_x: 4,
            tilt_y: 6,
            ..SliceFrame::along(0)
        },
    );
    assert!(
        crate::contract::conformance::names_frames(message, before, after),
        "the line {message:?} does not name Slice.frame from (5, 5, 5) to (0, 4, 6)"
    );
}

/// The case checks a slice frame line for its path and both frames' values, in any wording (gui_state_contract §2
/// gives none): the store's own line, and another engine's.
#[test]
fn conformance_slice_frame_line_any_wording() {
    check_frame_line(
        "SetField Slice.frame (normal 5, tilt_x 5, tilt_y 5) → (normal 0, tilt_x 4, tilt_y 6)",
    );
    check_frame_line("SetField Slice.frame: was [5 5 5], now [0 4 6]");
    check_frame_line("SetField Slice.frame Plane.q1 Plane.q2 5,5,5 -> 0,4,6 and the basis 1, 2");
    for wrong in [
        "SetField Slice.frame (normal 0, tilt_x 4, tilt_y 6)",
        "SetField Plane.q1 5 5 5 0 4 6",
        "SetField Slice.frame (normal 0, tilt_x 4, tilt_y 6) → (normal 5, tilt_x 5, tilt_y 5)",
    ] {
        assert!(
            !crate::contract::conformance::names_frames(
                wrong,
                SliceFrame::along(Z_Q3),
                SliceFrame {
                    normal: 0,
                    tilt_x: 4,
                    tilt_y: 6,
                    ..SliceFrame::along(0)
                }
            ),
            "{wrong:?} read as the edit"
        );
    }
}

validation::negative_control!(
    conformance_slice_frame_line_any_wording,
    "a line with the after frame alone must fail",
    expected = "does not name Slice.frame",
    check_frame_line("SetField Slice.frame (normal 0, tilt_x 4, tilt_y 6)")
);

/// Asserts `turned(f, by)`, for every frame `f` of indices in the eight latent dimensions, keeps each index a latent
/// dimension and changes it.
fn check_turned(by: u32) {
    let dims = crate::contract::sim_config::LATENT_DIM as u32;
    for normal in 0..dims {
        for tilt_x in 0..dims {
            for tilt_y in 0..dims {
                let f = SliceFrame {
                    normal,
                    tilt_x,
                    tilt_y,
                    ..SliceFrame::along(0)
                };
                let t = conformance::turned(f, by);
                for (i, was) in [(t.normal, normal), (t.tilt_x, tilt_x), (t.tilt_y, tilt_y)] {
                    assert!(
                        i < dims && i != was,
                        "turned({f:?}, {by}) = {t:?}: an index is not a changed latent dimension"
                    );
                }
            }
        }
    }
}

/// The slice frame case edits to `turned(frame, 1)` and then `turned(frame, 2)`: from any frame, each is a frame of
/// latent dimensions differing from it in every index, so each edit is a real change (R-457 E3).
#[test]
fn conformance_turned_changes_every_index() {
    check_turned(1);
    check_turned(2);
}

validation::negative_control!(
    conformance_turned_changes_every_index,
    "a turn by the eight dimensions changes no index and must fail",
    expected = "an index is not a changed latent dimension",
    check_turned(8)
);

/// The store logs a slice frame edit with the frame before and after, and the basis when the edit carries it
/// (gui_state_contract §2), and one undo restores the frame and the basis together.
#[test]
fn store_logs_and_undoes_a_slice_frame_edit() {
    let mut store = store(0.0);
    let frame = SliceFrame {
        normal: 0,
        tilt_x: 4,
        tilt_y: 6,
        ..SliceFrame::along(0)
    };
    let (q1, q2) = ([1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [0.0; 8]);
    store.set_field(SetField {
        edit: Edit::Sim(SimField::SliceFrame { frame, basis: None }),
        no_history: false,
    });
    store.set_field(SetField {
        edit: Edit::Sim(SimField::SliceFrame {
            frame: SliceFrame::along(Z_Q3),
            basis: Some((q1, q2)),
        }),
        no_history: false,
    });
    let snapshot = store.snapshot();
    let messages: Vec<&str> = snapshot.log.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "SetField Slice.frame (normal 5, tilt_x 5, tilt_y 5, tilt_map sheet, angles 0°, 0°) → (normal 0, tilt_x 4, tilt_y 6, tilt_map sheet, angles 0°, 0°)",
            "SetField Slice.frame Plane.q1 Plane.q2 (normal 0, tilt_x 4, tilt_y 6, tilt_map sheet, angles 0°, 0°) (0, 0, 0, 0, 0, 0, 0, 0) \
             (0, 0, 0, 0, 0, 0, 0, 0) → (normal 5, tilt_x 5, tilt_y 5, tilt_map sheet, angles 0°, 0°) (1, 0, 0, 0, 0, 0, 0, 0) \
             (0, 0, 0, 0, 0, 0, 0, 0)",
        ]
    );
    assert_eq!(snapshot.history.undo_depth, 2);
    store.undo();
    let undone = store.snapshot().sim;
    assert_eq!(
        (undone.slice.frame, undone.plane.q1, undone.plane.q2),
        (frame, [0.0; 8], [0.0; 8]),
        "one undo restores the frame and the basis"
    );
}

validation::negative_control!(
    store_logs_and_undoes_a_slice_frame_edit,
    "a frame logged with another index must be rejected",
    expected = "assertion `left == right` failed",
    assert_eq!(
        crate::contract::store::set_field_message(
            &Edit::Sim(SimField::SliceFrame {
                frame: SliceFrame::along(Z_Q3),
                basis: None,
            }),
            &SetField {
                edit: Edit::Sim(SimField::SliceFrame {
                    frame: SliceFrame::along(0),
                    basis: None,
                }),
                no_history: false,
            },
        ),
        "SetField Slice.frame (normal 5, tilt_x 5, tilt_y 5, tilt_map sheet, angles 0°, 0°) → (normal 0, tilt_x 0, tilt_y 6)"
    )
);

/// The stain graph's case.
const STAIN_GRAPH: &str = "stain_graph_edit_shows_and_undoes";

/// A store whose graph is more than `OUT` alone: a source and a colour map wired into it.
fn stained_store() -> StateStore {
    let mut store = store(0.0);
    let mut g = StainGraph::new();
    let source = g
        .add(NodeKind::Source, Occupant::Field("ftle".into()))
        .expect("a source");
    let colour = g
        .add(NodeKind::Map, Occupant::Named("outcome_state".into()))
        .expect("a colour");
    g.connect(source, colour, 0).expect("source → colour");
    g.connect(colour, NodeId(0), 0).expect("colour → OUT");
    store.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: true,
    });
    let _ = store.snapshot();
    store
}

/// The stain graph case holds from a graph past `OUT` alone, and a double dropping graph edits fails it there too.
#[test]
fn conformance_stain_graph_case_holds_from_any_graph() {
    check_conforms(stained_store);
    check_names_with(
        || Broken {
            store: stained_store(),
            rule: Rule::DropStainGraph,
        },
        STAIN_GRAPH,
    );
}

validation::negative_control!(
    conformance_stain_graph_case_holds_from_any_graph,
    "a double dropping stain graph edits must fail the stain graph case",
    expected = "conformance case `stain_graph_edit_shows_and_undoes` failed",
    check_conforms(|| Broken {
        store: stained_store(),
        rule: Rule::DropStainGraph,
    })
);

/// The store logs a stain graph edit with the graph before and after (gui_state_contract §2).
#[test]
fn store_logs_a_stain_graph_edit() {
    let mut store = store(0.0);
    let mut g = StainGraph::new();
    g.add(NodeKind::Source, Occupant::Field("ftle".into()))
        .expect("a source");
    store.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    let log = store.snapshot().log;
    assert_eq!(
        log[0].message,
        "SetField StainGraph [0 out none; ] → [0 out none, 1 source ftle; ]"
    );
}

validation::negative_control!(
    store_logs_a_stain_graph_edit,
    "a graph logged without its new node must be rejected",
    expected = "assertion `left == right` failed",
    assert_eq!(
        crate::contract::store::stain_graph(&StainGraph::new()),
        "[0 out none, 1 source ftle; ]"
    )
);

/// The overlay set's and the hover's case.
const OVERLAY_AND_HOVER: &str = "overlay_and_hover_edits_show";

/// The overlay and hover case holds from a set with quad lines on and a cursor on the figure, and a double that drops
/// overlay edits fails it there too.
#[test]
fn conformance_overlay_and_hover_case_holds_from_any_state() {
    let make = || {
        let mut store = store(0.0);
        store.set_field(SetField {
            edit: Edit::Render(RenderField::Overlays(Overlays {
                quad_lines: true,
                grid: true,
                ..Overlays::default()
            })),
            no_history: true,
        });
        store.set_field(SetField {
            edit: Edit::Render(RenderField::Hover(Hover {
                at: Some([0.5, 0.5]),
            })),
            no_history: true,
        });
        let _ = store.snapshot();
        store
    };
    check_conforms(make);
    check_names_with(
        || Broken {
            store: make(),
            rule: Rule::DropOverlays,
        },
        OVERLAY_AND_HOVER,
    );
}

validation::negative_control!(
    conformance_overlay_and_hover_case_holds_from_any_state,
    "a double dropping overlay edits must fail the overlay and hover case",
    expected = "conformance case `overlay_and_hover_edits_show` failed",
    check_conforms(|| Broken {
        store: store(0.0),
        rule: Rule::DropOverlays,
    })
);

/// The navigation paths' case.
const NAVIGATION: &str = "navigation_edits_show_and_undo";

/// A store whose plane and lock are not zero: the navigation case holds from any state.
fn navigated_store() -> StateStore {
    let mut store = store(0.0);
    let sim = |field| SetField {
        edit: Edit::Sim(field),
        no_history: true,
    };
    store.set_field(sim(SimField::Z0([
        0.1, -0.2, 0.3, 0.0, 0.5, -0.6, 0.7, 0.8,
    ])));
    store.set_field(sim(SimField::Basis {
        q1: [1.0, 0.0, 0.0, 0.0, 0.0, 0.25, 0.0, 0.0],
        q2: [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.5],
    }));
    store.set_field(sim(SimField::Lock(Lock {
        locked: true,
        z_locked: [0.5; 8],
    })));
    let _ = store.snapshot();
    store
}

#[test]
fn conformance_navigation_case_holds_from_any_state() {
    check_conforms(navigated_store);
    for rule in [Rule::DropZ0, Rule::DropBasis] {
        check_names_with(
            || Broken {
                store: navigated_store(),
                rule,
            },
            NAVIGATION,
        );
    }
}

validation::negative_control!(
    conformance_navigation_case_holds_from_any_state,
    "a double dropping the basis edits must fail the navigation case",
    expected = "conformance case `navigation_edits_show_and_undo` failed",
    check_conforms(|| Broken {
        store: navigated_store(),
        rule: Rule::DropBasis,
    })
);

validation::negative_control!(
    conformance_real_engine_passes_every_case,
    "a double whose undo does nothing must fail the suite",
    expected = "conformance case `undo_and_redo_restore_and_reapply` failed",
    check_conforms(|| Broken {
        store: store(0.0),
        rule: Rule::Undo,
    })
);

validation::negative_control!(
    conformance_non_conforming_double_fails_naming_the_case,
    "a conforming engine passes, so it names no case",
    expected = "a non-conforming double passed the suite",
    check_names_with(|| store(0.0), "undo_and_redo_restore_and_reapply")
);

/// The store's snapshot carries its contract entries, each stamped with the time it was logged and naming the edit;
/// its frame summary is all `None` until a frame loop fills it (RQ-243).
fn check_store_entries(store: &mut StateStore) {
    let start = now_ms();
    store.set_field(playhead(1.5, false));
    store.set_field(playhead(2.0, true));
    let end = now_ms();
    let s = store.snapshot();
    assert_eq!(
        s.log.len(),
        2,
        "one entry per applied SetField: {:?}",
        s.log
    );
    for entry in &s.log {
        assert_eq!(
            (entry.severity, entry.source),
            (Severity::Info, Source::Contract)
        );
        assert!(
            (start..=end).contains(&entry.at),
            "the entry's time {} is not when it was logged ({start}..={end})",
            entry.at
        );
    }
    assert_eq!(s.log[0].message, "SetField Playhead.t 0 → 1.5");
    assert_eq!(s.log[1].message, "SetField Playhead.t 1.5 → 2 (no history)");
    assert_eq!(
        s.frame,
        FrameSummary {
            frame_ms: None,
            fps: None,
            quad_count: None,
            live_memory: None
        }
    );
    assert!(!s.precision.decode_switchover && !s.precision.at_f32_floor);
}

fn now_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

#[test]
fn store_logs_each_set_field_with_its_time_and_edit() {
    check_store_entries(&mut store(0.0));
}

validation::negative_control!(
    store_logs_each_set_field_with_its_time_and_edit,
    "a store starting elsewhere logs another before-value, which the check must reject",
    expected = "left: \"SetField Playhead.t 3 → 1.5\"",
    check_store_entries(&mut store(3.0))
);

/// Undo and redo past the ends of the history do nothing; a new edit clears the redo history.
fn check_history_ends(store: &mut StateStore) {
    store.undo();
    store.redo();
    let s = store.snapshot();
    assert_eq!(
        s.render.playhead.t, 0.0,
        "undo or redo on an empty history moved the playhead"
    );
    store.set_field(playhead(1.0, false));
    store.set_field(playhead(2.0, false));
    store.undo();
    store.set_field(playhead(5.0, false));
    let s = store.snapshot();
    assert_eq!(
        (s.history.undo_depth, s.history.redo_depth),
        (2, 0),
        "a new edit must clear the redo history"
    );
    store.redo();
    assert_eq!(
        store.snapshot().render.playhead.t,
        5.0,
        "redo after the redo history was cleared"
    );
}

#[test]
fn store_history_ends_and_a_new_edit_clears_redo() {
    check_history_ends(&mut store(0.0));
}

validation::negative_control!(
    store_history_ends_and_a_new_edit_clears_redo,
    "a store starting elsewhere does not sit at 0, which the check must reject",
    expected = "undo or redo on an empty history moved the playhead",
    check_history_ends(&mut store(4.0))
);

#[test]
fn store_message_names_path_values_and_marker() {
    let before = Edit::Render(RenderField::Playhead(Playhead { t: 0.25 }));
    assert_eq!(
        set_field_message(&before, &playhead(12.4, false)),
        "SetField Playhead.t 0.25 → 12.4"
    );
    assert_eq!(
        set_field_message(&before, &playhead(-1.0, true)),
        "SetField Playhead.t 0.25 → -1 (no history)"
    );
}

#[test]
fn store_message_names_the_navigation_paths() {
    let sim = |field| SetField {
        edit: Edit::Sim(field),
        no_history: false,
    };
    let z = [0.5, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.25];
    let zero = [0.0; 8];
    assert_eq!(
        set_field_message(&Edit::Sim(SimField::Z0(zero)), &sim(SimField::Z0(z))),
        "SetField Plane.z0 (0, 0, 0, 0, 0, 0, 0, 0) → (0.5, -1, 0, 0, 0, 0, 0, 0.25)"
    );
    assert_eq!(
        set_field_message(
            &Edit::Sim(SimField::Basis { q1: zero, q2: zero }),
            &sim(SimField::Basis { q1: z, q2: zero })
        ),
        "SetField Plane.q1 Plane.q2 (0, 0, 0, 0, 0, 0, 0, 0) (0, 0, 0, 0, 0, 0, 0, 0) → \
         (0.5, -1, 0, 0, 0, 0, 0, 0.25) (0, 0, 0, 0, 0, 0, 0, 0)"
    );
    let off = Lock {
        locked: false,
        z_locked: z,
    };
    let on = Lock {
        locked: true,
        z_locked: z,
    };
    assert_eq!(
        set_field_message(&Edit::Sim(SimField::Lock(off)), &sim(SimField::Lock(on))),
        "SetField Lock unlocked → locked at (0.5, -1, 0, 0, 0, 0, 0, 0.25)"
    );
    let moved = Window {
        centre: [0.25, -1.5],
        half: [0.125, 2.0],
    };
    assert_eq!(
        set_field_message(
            &Edit::Sim(SimField::Window(Window::SQUARE)),
            &sim(SimField::Window(moved))
        ),
        "SetField Chart.window centre (0.5, 0.5) half (0.5, 0.5) → centre (0.25, -1.5) half (0.125, 2)"
    );
}

validation::negative_control!(
    store_message_names_the_navigation_paths,
    "an unlocked lock must not read as locked",
    expected = "SetField Lock",
    assert_eq!(
        set_field_message(
            &Edit::Sim(SimField::Lock(Lock {
                locked: false,
                z_locked: [0.0; 8]
            })),
            &SetField {
                edit: Edit::Sim(SimField::Lock(Lock {
                    locked: false,
                    z_locked: [0.0; 8]
                })),
                no_history: false
            }
        ),
        "SetField Lock locked at (0, 0, 0, 0, 0, 0, 0, 0) → unlocked",
        "SetField Lock reads locked while unlocked"
    )
);

validation::negative_control!(
    store_message_names_path_values_and_marker,
    "a no-history edit's message must carry the marker",
    expected = "(no history)",
    assert_eq!(
        set_field_message(
            &Edit::Render(RenderField::Playhead(Playhead { t: 0.0 })),
            &playhead(1.0, false)
        ),
        "SetField Playhead.t 0 → 1 (no history)",
        "message lacks (no history)"
    )
);

/// The names the console shows for each severity and source (render_gui_spec §G12; gui_state_contract §2).
fn check_names_shown(severity: fn(Severity) -> &'static str, source: fn(Source) -> &'static str) {
    assert_eq!(
        [Severity::Error, Severity::Warn, Severity::Info].map(severity),
        ["error", "warn", "info"],
        "the severities' console names"
    );
    assert_eq!(
        [
            Source::Stain,
            Source::Integrator,
            Source::Quadtree,
            Source::Contract,
            Source::App
        ]
        .map(source),
        ["stain", "integrator", "quadtree", "contract", "app"],
        "the sources' console names"
    );
}

#[test]
fn log_names_are_the_consoles() {
    check_names_shown(Severity::name, Source::name);
}

validation::negative_control!(
    log_names_are_the_consoles,
    "a severity named by its source's name must be rejected",
    expected = "the severities' console names",
    check_names_shown(|_| "contract", Source::name)
);

/// The `contract` messages of `edits`, applied in turn to a fresh store.
fn messages(edits: Vec<SetField>) -> Vec<String> {
    let mut store = store(0.0);
    for edit in edits {
        store.set_field(edit);
    }
    store
        .snapshot()
        .log
        .into_iter()
        .map(|e| e.message)
        .collect()
}

/// The store logs an overlay edit by the overlays on, in the set's order, and a hover by its cursor or "none", marked
/// "(no history)" (render_gui_spec §G12).
fn check_overlay_and_hover_messages(all: Overlays, at: [f64; 2]) {
    let render = |field, no_history| SetField {
        edit: Edit::Render(field),
        no_history,
    };
    let got = messages(vec![
        render(RenderField::Overlays(all), false),
        render(RenderField::Hover(Hover { at: Some(at) }), true),
        render(RenderField::Hover(Hover { at: None }), true),
    ]);
    let names = "quad_lines, texel_grid, quad_labels, queue_ranks, cancelled_quads, cache_state, depth_colouring, priority_heatmap, unresolved, split_merge_activity, \
                 substep_density, substep_cap_hits, nan_invalid_pixels, energy_drift, forbidden_region, grid, \
                 burrau_lattice, clamped_saturated, chart_outline, class_edges, t_end_contours";
    assert_eq!(
        got,
        [
            format!("SetField Overlays [chart_outline] → [{names}]"),
            "SetField Hover.at none → (0.2500, 0.5000) (no history)".to_owned(),
            "SetField Hover.at (0.2500, 0.5000) → none (no history)".to_owned(),
        ]
    );
}

/// Every overlay on.
fn all_on() -> Overlays {
    Overlays {
        quad_lines: true,
        texel_grid: true,
        quad_labels: true,
        queue_ranks: true,
        cancelled_quads: true,
        cache_state: true,
        depth_colouring: true,
        priority_heatmap: true,
        unresolved: true,
        split_merge_activity: true,
        substep_density: true,
        substep_cap_hits: true,
        nan_invalid_pixels: true,
        energy_drift: true,
        forbidden_region: true,
        grid: true,
        burrau_lattice: true,
        clamped_saturated: true,
        chart_outline: true,
        class_edges: true,
        t_end_contours: true,
    }
}

#[test]
fn store_logs_overlay_and_hover_edits() {
    check_overlay_and_hover_messages(all_on(), [0.25, 0.5]);
    // One overlay left off: its name is missing from the line.
    for i in 0..21 {
        let mut one_off = all_on();
        let flags = [
            &mut one_off.quad_lines,
            &mut one_off.texel_grid,
            &mut one_off.quad_labels,
            &mut one_off.queue_ranks,
            &mut one_off.cancelled_quads,
            &mut one_off.cache_state,
            &mut one_off.depth_colouring,
            &mut one_off.priority_heatmap,
            &mut one_off.unresolved,
            &mut one_off.split_merge_activity,
            &mut one_off.substep_density,
            &mut one_off.substep_cap_hits,
            &mut one_off.nan_invalid_pixels,
            &mut one_off.energy_drift,
            &mut one_off.forbidden_region,
            &mut one_off.grid,
            &mut one_off.burrau_lattice,
            &mut one_off.clamped_saturated,
            &mut one_off.chart_outline,
            &mut one_off.class_edges,
            &mut one_off.t_end_contours,
        ];
        *flags.into_iter().nth(i).expect("twenty-one") = false;
        let failed =
            std::panic::catch_unwind(|| check_overlay_and_hover_messages(one_off, [0.25, 0.5]))
                .is_err();
        assert!(failed, "overlay {i} off still logged as on");
    }
}

validation::negative_control!(
    store_logs_overlay_and_hover_edits,
    "a cursor elsewhere must not log as (0.25, 0.5)",
    expected = "assertion",
    check_overlay_and_hover_messages(all_on(), [0.5, 0.25])
);

/// The hover's log line for a cursor at `at`.
fn hover_message(at: [f64; 2]) -> String {
    messages(vec![SetField {
        edit: Edit::Render(RenderField::Hover(Hover { at: Some(at) })),
        no_history: true,
    }])
    .remove(0)
}

/// The hover's line for a pointer's f32 cursor, widened, reads four decimals, never the widening's noise.
fn check_hover_at_four_decimals(at: [f32; 2]) {
    assert_eq!(
        hover_message([f64::from(at[0]), f64::from(at[1])]),
        "SetField Hover.at none → (0.5700, 0.5500) (no history)"
    );
}

#[test]
fn store_logs_the_hover_at_four_decimals() {
    check_hover_at_four_decimals([0.57, 0.55]);
    // Rounded, not cut: 0.12346 reads 0.1235 and 0.99996 reads 1.0000.
    assert_eq!(
        hover_message([0.123_46, 0.999_96]),
        "SetField Hover.at none → (0.1235, 1.0000) (no history)"
    );
}

validation::negative_control!(
    store_logs_the_hover_at_four_decimals,
    "another cursor must not log as (0.5700, 0.5500)",
    expected = "assertion",
    check_hover_at_four_decimals([0.57, 0.56])
);

// ----- History keys (gui_state_contract §2, "A drag coalesces into one history entry", "A command of several edits is
// one history entry"; R-96, R-466) -----

/// A `z₀` edit with the first control at `x`, undoable.
fn z0_at(x: f64) -> SetField {
    let mut z = [0.0; 8];
    z[0] = x;
    SetField {
        edit: Edit::Sim(SimField::Z0(z)),
        no_history: false,
    }
}

/// The window centred at `(u, 0.5)`, undoable.
fn window_at(u: f64) -> SetField {
    SetField {
        edit: Edit::Sim(SimField::Window(Window {
            centre: [u, 0.5],
            half: [0.5, 0.5],
        })),
        no_history: false,
    }
}

/// `z₀`'s first control and the window's `u` in `store`.
fn state_of(store: &mut StateStore) -> (f64, f64, u32) {
    let snap = store.snapshot();
    (
        snap.sim.plane.z0[0],
        snap.sim.chart.window.centre[0],
        snap.history.undo_depth,
    )
}

/// Each history rule, sending each edit with `send` (`None`, no key): edits under one key are one entry, its before each
/// field's value at the first and its after the last; another key, none, an undo or a redo closes it; a no-history edit
/// leaves it open; a new entry clears redo.
fn check_keys(send: fn(&mut StateStore, SetField, Option<HistoryKey>)) {
    let (k1, k2) = (Some(HistoryKey(1)), Some(HistoryKey(2)));
    // A drag of z₀ and a window edit under one key: one entry; one undo restores both to before the first.
    let mut st = store(0.0);
    send(&mut st, z0_at(1.0), k1);
    send(&mut st, z0_at(2.0), k1);
    send(&mut st, window_at(0.25), k1);
    send(&mut st, playhead(0.5, true), None);
    send(&mut st, z0_at(3.0), k1);
    assert_eq!(
        state_of(&mut st),
        (3.0, 0.25, 1),
        "one key is not one entry"
    );
    st.undo();
    assert_eq!(
        state_of(&mut st),
        (0.0, 0.5, 0),
        "one undo did not restore the entry"
    );
    st.redo();
    assert_eq!(
        state_of(&mut st),
        (3.0, 0.25, 1),
        "one redo did not set the entry's last values"
    );
    // After a redo the key no longer joins: a new entry, which clears nothing left to redo.
    send(&mut st, z0_at(4.0), k1);
    assert_eq!(
        state_of(&mut st),
        (4.0, 0.25, 2),
        "a redo did not close the entry"
    );
    // Another key, and no key, each close the entry.
    send(&mut st, z0_at(5.0), k2);
    send(&mut st, z0_at(6.0), None);
    send(&mut st, z0_at(7.0), k2);
    assert_eq!(
        state_of(&mut st).2,
        5,
        "another key or none did not close the entry"
    );
    // An undo closes it too, and the new entry clears redo.
    st.undo();
    send(&mut st, z0_at(8.0), k2);
    assert_eq!(
        state_of(&mut st),
        (8.0, 0.25, 5),
        "an undo did not close the entry"
    );
    st.redo();
    assert_eq!(
        state_of(&mut st),
        (8.0, 0.25, 5),
        "a new entry did not clear redo"
    );
}

/// Sends `edit` under `key`, or with `set_field` when there is none.
fn keyed(st: &mut StateStore, edit: SetField, key: Option<HistoryKey>) {
    match key {
        Some(key) => st.set_field_under(edit, key),
        None => st.set_field(edit),
    }
}

#[test]
fn store_history_key_is_one_entry() {
    check_keys(keyed);
}

validation::negative_control!(
    store_history_key_is_one_entry,
    "a store that ignores the key makes an entry per edit",
    expected = "one key is not one entry",
    check_keys(|st, edit, _| st.set_field(edit))
);

/// View › Debug view's edit (R-467 D5; gui_state_contract §2): the store writes `debug_view`, logs it as
/// "SetField DebugView before → after", one undo entry per toggle, and undo restores it, the sim key untouched.
fn check_debug_view_edit(mut store: StateStore) {
    let sim = store.snapshot().sim;
    store.set_field(SetField {
        edit: Edit::Render(RenderField::DebugView(true)),
        no_history: false,
    });
    let snap = store.snapshot();
    assert!(snap.render.debug_view, "not written");
    assert_eq!(snap.log[0].message, "SetField DebugView false → true");
    assert_eq!(snap.history.undo_depth, 1, "one undo entry");
    assert_eq!(snap.sim, sim, "the sim key changed");
    store.undo();
    assert!(
        !store.snapshot().render.debug_view,
        "undo did not restore it"
    );
}

#[test]
fn store_writes_logs_and_undoes_the_debug_view() {
    check_debug_view_edit(store(0.0));
    let before = Edit::Render(RenderField::DebugView(true));
    let edit = SetField {
        edit: Edit::Render(RenderField::DebugView(false)),
        no_history: true,
    };
    assert_eq!(
        set_field_message(&before, &edit),
        "SetField DebugView true → false (no history)"
    );
}

validation::negative_control!(
    store_writes_logs_and_undoes_the_debug_view,
    "a store already in the debug view must fail: its toggle logs true → true",
    expected = "assertion `left == right` failed",
    check_debug_view_edit({
        let mut s = store(0.0);
        s.set_field(SetField {
            edit: Edit::Render(RenderField::DebugView(true)),
            no_history: true,
        });
        let _ = s.snapshot();
        s
    })
);

/// A drag's lines (gui_state_contract §2; R-458 F1): edits of `z₀` and the basis under one key, sent with `send`, log
/// nothing until the key ends, then one line per field, in the order first set, each from the field's value before the
/// first edit of it to the last value sent; an undo after it logs nothing more.
fn check_drag_lines(send: fn(&mut StateStore, SetField, HistoryKey)) {
    let mut st = navigated_store();
    let start = st.snapshot().sim.plane;
    let key = HistoryKey(5);
    let basis = |k: f64| SetField {
        edit: Edit::Sim(SimField::Basis {
            q1: start.q1.map(|x| x * k),
            q2: start.q2.map(|x| x * k),
        }),
        no_history: false,
    };
    send(&mut st, z0_at(0.5), key);
    send(&mut st, basis(2.0), key);
    send(&mut st, z0_at(0.75), key);
    send(&mut st, basis(4.0), key);
    let during: Vec<String> = st.snapshot().log.into_iter().map(|e| e.message).collect();
    assert_eq!(
        during,
        Vec::<String>::new(),
        "a drag logged before it ended"
    );
    st.end_key(key);
    let end = st.snapshot();
    let lines: Vec<String> = end.log.iter().map(|e| e.message.clone()).collect();
    let mut moved = [0.0; 8];
    moved[0] = 0.75;
    let want = vec![
        set_field_message(
            &Edit::Sim(SimField::Z0(start.z0)),
            &SetField {
                edit: Edit::Sim(SimField::Z0(moved)),
                no_history: false,
            },
        ),
        set_field_message(
            &Edit::Sim(SimField::Basis {
                q1: start.q1,
                q2: start.q2,
            }),
            &basis(4.0),
        ),
    ];
    assert_eq!(
        lines, want,
        "a drag of two fields is not one line per field"
    );
    assert_eq!(end.history.undo_depth, 1, "the drag's entry");
    st.undo();
    assert_eq!(
        st.snapshot().log.len(),
        0,
        "an undo after the end logged again"
    );
}

#[test]
fn store_logs_a_drag_once_per_field() {
    check_drag_lines(|st, e, k| st.set_field_under(e, k));
}

validation::negative_control!(
    store_logs_a_drag_once_per_field,
    "a store logging each frame of a drag",
    expected = "a drag logged before it ended",
    check_drag_lines(|st, e, _| st.set_field(e))
);

/// A double that keeps no history keys: it implements the interface's four required methods alone, so the keyed ones
/// are the trait's defaults.
struct Keyless(StateStore);

impl EngineInterface for Keyless {
    fn set_field(&mut self, edit: SetField) {
        self.0.set_field(edit);
    }
    fn snapshot(&mut self) -> Snapshot {
        self.0.snapshot()
    }
    fn undo(&mut self) {
        self.0.undo();
    }
    fn redo(&mut self) {
        self.0.redo();
    }
}

/// The trait's default `set_field_under`, sent by `send`, applies each edit as `set_field` does, an entry of its own;
/// the default `end_key` changes nothing.
fn check_default_keys(send: impl Fn(&mut Keyless, SetField, HistoryKey)) {
    let mut double = Keyless(store(0.0));
    let key = HistoryKey(7);
    for t in [1.0, 2.0, 3.0] {
        send(&mut double, playhead(t, false), key);
    }
    let sent = double.snapshot();
    assert_eq!(
        sent.render.playhead.t, 3.0,
        "the playhead after three edits under a default key"
    );
    assert_eq!(sent.history.undo_depth, 3, "an entry per edit");
    double.end_key(key);
    assert_eq!(
        double.snapshot().history.undo_depth,
        3,
        "the default end_key changed the history"
    );
}

#[test]
fn interface_default_keyed_methods_apply_each_edit_alone() {
    check_default_keys(|d, e, k| d.set_field_under(e, k));
}

validation::negative_control!(
    interface_default_keyed_methods_apply_each_edit_alone,
    "a default set_field_under that drops the edit",
    expected = "the playhead after three edits under a default key",
    check_default_keys(|_, _, _| {})
);

/// The five surfaces are declared in the contract and carry no default.
mod surfaces_have_no_default {
    use std::marker::PhantomData;

    use crate::contract::render_state::RenderState;
    use crate::contract::set_field::SetField;
    use crate::contract::sim_config::SimConfig;
    use crate::contract::snapshot::Snapshot;
    use crate::contract::view_ui::ViewUI;

    struct Probe<T>(PhantomData<T>);

    /// Chosen first, by `&Probe<T>`, when `T: Default`.
    trait HasDefault {
        fn has_default(&self) -> bool {
            true
        }
    }
    impl<T: Default> HasDefault for Probe<T> {}

    /// Chosen by auto-ref when `T` has no default.
    trait NoDefault {
        fn has_default(&self) -> bool {
            false
        }
    }
    impl<T> NoDefault for &Probe<T> {}

    macro_rules! has_default {
        ($t:ty) => {
            (&Probe::<$t>(PhantomData)).has_default()
        };
    }

    fn check_no_default(surfaces: &[(&str, bool)]) {
        for (name, has) in surfaces {
            assert!(!has, "the surface `{name}` has a default");
        }
    }

    fn surfaces() -> [(&'static str, bool); 5] {
        [
            ("SimConfig", has_default!(SimConfig)),
            ("RenderState", has_default!(RenderState)),
            ("ViewUI", has_default!(ViewUI)),
            ("SetField", has_default!(SetField)),
            ("Snapshot", has_default!(Snapshot)),
        ]
    }

    #[derive(Default)]
    struct Defaulted;

    #[test]
    fn the_five_surfaces_have_no_default() {
        // The probe must see a default where there is one, or its "no default" says nothing.
        assert!(
            has_default!(Defaulted),
            "the probe does not see a type's default"
        );
        check_no_default(&surfaces());
    }

    validation::negative_control!(
        the_five_surfaces_have_no_default,
        "a type with a default must trip the check",
        expected = "has a default",
        check_no_default(&[("Defaulted", has_default!(Defaulted))])
    );
}

/// The conformance suite's cases and the log entry.
/// - "One contract conformance suite, defined once beside the contract in the engine crate, must run every
///   one of its cases against both the mock engine and the real engine's implementation of the contract, none skipped
///   for either, and both must pass it"; verify: "a deliberately non-conforming double fails it, naming the case".
///   The task's four cases: a `SetField` shows in the next snapshot; undo and redo restore and reapply it; a
///   no-history edit leaves the history unchanged; each applied `SetField` logs one `info` entry from `contract`, seen
///   in the next snapshot.
/// - the log entry `{ severity: error | warn | info, at, source: stain | integrator | quadtree | contract |
///   app, message }`, carried in the snapshot as the entries accumulated since the previous snapshot; "each applied
///   SetField logged by both engines as an info entry from contract". gui_state_contract §2 gives the message's form,
///   "SetField Playhead.t 0 → 1.5", with "(no history)" added for an edit so marked, and `at` as milliseconds since
///   the Unix epoch.
/// - the real engine's frame summary is absent until wires its frame loop.
/// - one undo history; an edit marked "no history" never enters it.
///
/// The suite's strength is tested by breaking one rule at a time in a double around the real engine's store: each
/// broken rule must fail the suite, and the failure must name exactly the cases that fail. Each test's control
/// feeds the same check an input differing in the one respect the requirement turns on.
mod conformance_cases {
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::contract::conformance::{self, CASES};
    use crate::contract::interface::EngineInterface;
    use crate::contract::legend::Legend;
    use crate::contract::log::{LogEntry, Severity, Source};
    use crate::contract::render_state::{
        Hover, NodeKind, Occupant, Overlays, Palette, Playhead, RenderState, StainGraph,
    };
    use crate::contract::set_field::{Edit, HistoryKey, RenderField, SetField, SimField};
    use crate::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
        SimConfig, Slice,
    };
    use crate::contract::snapshot::{FrameSummary, History, Precision, Snapshot, Tier};
    use crate::contract::store::StateStore;
    use validation::negative_control;

    fn sim() -> SimConfig {
        SimConfig {
            chart: Chart {
                window: crate::contract::sim_config::Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
            slice: Slice {
                // The slice frame, at its defaults: the normal and both targets z_q3.
                frame: crate::contract::sim_config::SliceFrame::along(
                    crate::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(0.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn render(t: f64) -> RenderState {
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            hover: Hover::default(),
            palette: Palette {},
            playhead: Playhead { t },
            debug_view: false,
            time_axis: None,
        }
    }

    fn store(t: f64) -> StateStore {
        StateStore::new(sim(), render(t))
    }

    fn edit(t: f64, no_history: bool) -> SetField {
        SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t })),
            no_history,
        }
    }

    fn t_of(s: &Snapshot) -> f64 {
        s.render.playhead.t
    }

    fn depths(s: &Snapshot) -> (u32, u32) {
        (s.history.undo_depth, s.history.redo_depth)
    }

    // --- the real engine passes every case, none skipped -------------------------------------------------

    /// The suite, run on the real engine's store from initial playhead `t0`, passes, and reports every case of the one
    /// case list as run.
    fn check_real_engine_passes<E: EngineInterface>(make: impl FnMut() -> E) {
        let ran = conformance::run(make)
            .unwrap_or_else(|e| panic!("the real engine fails the suite: {e}"));
        let listed: Vec<&str> = CASES.iter().map(|c| c.name).collect();
        assert_eq!(
            ran, listed,
            "the run skipped or reordered a case of the suite's list"
        );
        assert!(
            CASES.len() >= 4,
            "the suite lists {} cases; the contract names four state-semantics cases",
            CASES.len()
        );
        let mut names = listed.clone();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            listed.len(),
            "two cases share a name, so a failure cannot name its case"
        );
    }

    #[test]
    fn conformance_real_engine_passes_every_case_from_each_start() {
        // From several initial states: the cases hold whatever state the engine starts from.
        for t0 in [0.0, 7.25, -3.5] {
            check_real_engine_passes(move || store(t0));
        }
    }

    negative_control!(
        conformance_real_engine_passes_every_case_from_each_start,
        "a store whose history takes no-history edits must fail the suite",
        expected = "the real engine fails the suite",
        check_real_engine_passes(|| Broken::new(Rule::NoHistoryEntersHistory))
    );

    // --- a non-conforming double fails, naming the case ----------------------------------------------------

    /// The one rule a double breaks.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Rule {
        /// None: the double conforms.
        None,
        /// A `SetField` is dropped.
        DropsSetField,
        /// Undo does nothing.
        UndoIgnored,
        /// Redo does nothing.
        RedoIgnored,
        /// An edit marked "no history" enters the history.
        NoHistoryEntersHistory,
        /// An edit marked "no history" clears the redo history.
        NoHistoryClearsRedo,
        /// The snapshot carries no log entries.
        NoLog,
        /// The snapshot carries every entry again, not only those since the previous snapshot.
        LogRepeated,
        /// Each applied edit logs a `warn`, not an `info`.
        LogWarnNotInfo,
        /// Each applied edit logs from `app`, not `contract`.
        LogFromApp,
        /// Only an edit with history is logged.
        LogsOnlyHistoryEdits,
        /// Each applied edit is logged twice.
        LogsTwice,
    }

    /// A double of the interface, written here from the rules, breaking `rule`.
    /// It holds the playhead and, since the navigation paths, the plane and the lock, and, since its overlay set and
    /// hover, those two, and, since its Run window's horizon, the horizon, and, since its Stain editor
    /// , the stain graph, and, since `SimConfig`'s chart group holds a nonlinear chart's window, the
    /// window, and, since the Tilt section's targets, the slice frame; each history entry is the edit
    /// restoring the value before and the edit itself, and, since a drag coalesces into one entry (gui_state_contract §2,
    /// ), the edits sent under one history key one after another, its before each field's value
    /// at the first and its after the last, logged once, one line per field, when the entry closes (the key's end, an edit
    /// under another key or none, an undo or a redo).
    struct Broken {
        rule: Rule,
        t: f64,
        plane: Plane,
        lock: Lock,
        overlays: Overlays,
        hover: Hover,
        horizon: Horizon,
        links: Links,
        collision: Collision,
        escape: crate::contract::sim_config::Escape,
        quality: crate::contract::sim_config::Quality,
        integrator: Integrator,
        stain_graph: StainGraph,
        debug_view: bool,
        chart: Chart,
        time_axis: Option<crate::contract::render_state::TimeAxisSpec>,
        frame: crate::contract::sim_config::SliceFrame,
        undo: Vec<Vec<(Edit, Edit)>>,
        redo: Vec<Vec<(Edit, Edit)>>,
        /// The key of the latest entry while it is still open to edits under it.
        open: Option<HistoryKey>,
        log: Vec<LogEntry>,
        /// Every entry ever logged, for [`Rule::LogRepeated`].
        all: Vec<LogEntry>,
    }

    impl Broken {
        fn new(rule: Rule) -> Self {
            Self {
                rule,
                t: 0.0,
                plane: sim().plane,
                lock: sim().lock,
                overlays: Overlays::default(),
                hover: Hover::default(),
                horizon: sim().horizon,
                links: sim().links,
                collision: sim().collision,
                escape: sim().escape,
                quality: sim().quality,
                integrator: sim().integrator,
                stain_graph: StainGraph::new(),
                debug_view: false,
                chart: sim().chart,
                time_axis: None,
                frame: sim().slice.frame,
                undo: Vec::new(),
                redo: Vec::new(),
                open: None,
                log: Vec::new(),
                all: Vec::new(),
            }
        }

        /// Writes `edit` and returns the edit restoring the value it replaced.
        fn apply(&mut self, edit: &Edit) -> Edit {
            match edit {
                Edit::Render(RenderField::Playhead(p)) => {
                    let before = std::mem::replace(&mut self.t, p.t);
                    Edit::Render(RenderField::Playhead(Playhead { t: before }))
                }
                Edit::Sim(SimField::Z0(z0)) => {
                    Edit::Sim(SimField::Z0(std::mem::replace(&mut self.plane.z0, *z0)))
                }
                Edit::Sim(SimField::Basis { q1, q2 }) => Edit::Sim(SimField::Basis {
                    q1: std::mem::replace(&mut self.plane.q1, *q1),
                    q2: std::mem::replace(&mut self.plane.q2, *q2),
                }),
                Edit::Sim(SimField::Lock(lock)) => Edit::Sim(SimField::Lock(std::mem::replace(
                    &mut self.lock,
                    lock.clone(),
                ))),
                Edit::Sim(SimField::Window(w)) => Edit::Sim(SimField::Window(std::mem::replace(
                    &mut self.chart.window,
                    *w,
                ))),
                Edit::Sim(SimField::Chart(c)) => Edit::Sim(SimField::Chart(std::mem::replace(
                    &mut self.chart,
                    c.clone(),
                ))),
                Edit::Render(RenderField::Overlays(o)) => Edit::Render(RenderField::Overlays(
                    std::mem::replace(&mut self.overlays, o.clone()),
                )),
                Edit::Render(RenderField::Hover(h)) => Edit::Render(RenderField::Hover(
                    std::mem::replace(&mut self.hover, h.clone()),
                )),
                Edit::Sim(SimField::Horizon(h)) => Edit::Sim(SimField::Horizon(std::mem::replace(
                    &mut self.horizon,
                    h.clone(),
                ))),
                Edit::Sim(SimField::Collision(c)) => Edit::Sim(SimField::Collision(
                    std::mem::replace(&mut self.collision, c.clone()),
                )),
                Edit::Sim(SimField::Escape(e)) => Edit::Sim(SimField::Escape(std::mem::replace(
                    &mut self.escape,
                    e.clone(),
                ))),
                Edit::Sim(SimField::Quality(q)) => Edit::Sim(SimField::Quality(std::mem::replace(
                    &mut self.quality,
                    q.clone(),
                ))),
                Edit::Sim(SimField::Integrator(i)) => Edit::Sim(SimField::Integrator(
                    std::mem::replace(&mut self.integrator, *i),
                )),
                Edit::Sim(SimField::Links(l)) => Edit::Sim(SimField::Links(std::mem::replace(
                    &mut self.links,
                    l.clone(),
                ))),
                Edit::Render(RenderField::StainGraph(g)) => Edit::Render(RenderField::StainGraph(
                    std::mem::replace(&mut self.stain_graph, g.clone()),
                )),
                Edit::Render(RenderField::DebugView(on)) => Edit::Render(RenderField::DebugView(
                    std::mem::replace(&mut self.debug_view, *on),
                )),
                Edit::Render(RenderField::TimeAxis(t)) => Edit::Render(RenderField::TimeAxis(
                    std::mem::replace(&mut self.time_axis, t.clone()),
                )),
                // gui_state_contract §2: the slice frame, with the basis where the same pick changes it, one edit.
                Edit::Sim(SimField::SliceFrame { frame, basis }) => {
                    Edit::Sim(SimField::SliceFrame {
                        frame: std::mem::replace(&mut self.frame, *frame),
                        basis: basis.map(|(q1, q2)| {
                            (
                                std::mem::replace(&mut self.plane.q1, q1),
                                std::mem::replace(&mut self.plane.q2, q2),
                            )
                        }),
                    })
                }
            }
        }

        fn entry(&self, before: &Edit, after: &Edit, no_history: bool) -> LogEntry {
            let marker = if no_history { " (no history)" } else { "" };
            LogEntry {
                severity: if self.rule == Rule::LogWarnNotInfo {
                    Severity::Warn
                } else {
                    Severity::Info
                },
                at: now_ms(),
                source: if self.rule == Rule::LogFromApp {
                    Source::App
                } else {
                    Source::Contract
                },
                message: match (before, after) {
                    (
                        Edit::Render(RenderField::Playhead(b)),
                        Edit::Render(RenderField::Playhead(a)),
                    ) => format!("SetField Playhead.t {} → {}{marker}", b.t, a.t),
                    // gui_state_contract §2: "logged as \"SetField Horizon.t before → after\"".
                    (Edit::Sim(SimField::Horizon(b)), Edit::Sim(SimField::Horizon(a))) => {
                        format!("SetField Horizon.t {} → {}{marker}", b.t, a.t)
                    }
                    // gui_state_contract §2 gives the links' line its path and each block's id and values, not a wording;
                    // the double words it unlike the store.
                    (Edit::Sim(SimField::Links(b)), Edit::Sim(SimField::Links(a))) => format!(
                        "SetField Links: was {} {}, now {} {}{marker}",
                        b.mass.id, b.momenta.id, a.mass.id, a.momenta.id
                    ),
                    // gui_state_contract §2: "logged as \"SetField StainGraph [before] → [after]\"".
                    (
                        Edit::Render(RenderField::StainGraph(b)),
                        Edit::Render(RenderField::StainGraph(a)),
                    ) => format!(
                        "SetField StainGraph {} → {}{marker}",
                        graph_text(b),
                        graph_text(a)
                    ),
                    // The slice frame's line. gui_state_contract §2 says only that the line names the path and the values
                    // before and after, and gives no wording; the double words it unlike the store, so the suite's case
                    // must accept any wording that names Slice.frame and both frames' indices.
                    (
                        Edit::Sim(SimField::SliceFrame {
                            frame: b,
                            basis: None,
                        }),
                        Edit::Sim(SimField::SliceFrame {
                            frame: a,
                            basis: None,
                        }),
                    ) => {
                        let text = |f: &crate::contract::sim_config::SliceFrame| {
                            format!("[{} {} {}]", f.normal, f.tilt_x, f.tilt_y)
                        };
                        format!(
                            "SetField Slice.frame: was {}, now {}{marker}",
                            text(b),
                            text(a)
                        )
                    }
                    (b, a) => format!("SetField {b:?} → {a:?}{marker}"),
                },
            }
        }
    }

    impl Broken {
        /// Logs the line of one field's change, `before` → `after`, as many times as the rule logs an applied edit.
        fn log_line(&mut self, before: &Edit, after: &Edit, no_history: bool) {
            let logged = match self.rule {
                Rule::NoLog => 0,
                Rule::LogsOnlyHistoryEdits if no_history => 0,
                Rule::LogsTwice => 2,
                _ => 1,
            };
            for _ in 0..logged {
                let entry = self.entry(before, after, no_history);
                self.log.push(entry);
            }
        }

        /// Closes the open entry, if any, logging one line per field it set, the field's value before its first edit and
        /// after its last, in the order first set (gui_state_contract §2: the console logs a drag once, when it ends).
        fn close_open(&mut self) {
            if self.open.take().is_none() {
                return;
            }
            let Some(entry) = self.undo.last().cloned() else {
                return;
            };
            let mut fields: Vec<(Edit, Edit)> = Vec::new();
            for (before, after) in entry {
                match fields.iter_mut().find(|(_, a)| same_field(a, &after)) {
                    Some(field) => field.1 = after,
                    None => fields.push((before, after)),
                }
            }
            for (before, after) in fields {
                self.log_line(&before, &after, false);
            }
        }

        /// Applies `e` under `key`: no history, logged at once; under no key, an entry of its own, logged at once, after
        /// closing the open entry; under the open entry's key, joining it; under another, closing it and opening its own.
        fn record(&mut self, e: SetField, key: Option<HistoryKey>) {
            if self.rule == Rule::DropsSetField {
                return;
            }
            let after = e.edit.clone();
            let before = self.apply(&after);
            if e.no_history && self.rule != Rule::NoHistoryEntersHistory {
                self.log_line(&before, &after, true);
                if self.rule == Rule::NoHistoryClearsRedo {
                    self.redo.clear();
                }
                return;
            }
            self.redo.clear();
            let joins = key.is_some() && key == self.open;
            if !joins {
                self.close_open();
            }
            if key.is_none() {
                self.log_line(&before, &after, e.no_history);
            }
            match self.undo.last_mut() {
                Some(entry) if joins => entry.push((before, after)),
                _ => self.undo.push(vec![(before, after)]),
            }
            self.open = key;
        }
    }

    /// Whether two edits set the same field.
    fn same_field(a: &Edit, b: &Edit) -> bool {
        match (a, b) {
            (Edit::Sim(a), Edit::Sim(b)) => std::mem::discriminant(a) == std::mem::discriminant(b),
            (Edit::Render(a), Edit::Render(b)) => {
                std::mem::discriminant(a) == std::mem::discriminant(b)
            }
            _ => false,
        }
    }

    impl EngineInterface for Broken {
        fn set_field(&mut self, e: SetField) {
            self.record(e, None);
        }

        fn set_field_under(&mut self, e: SetField, key: HistoryKey) {
            self.record(e, Some(key));
        }

        fn end_key(&mut self, key: HistoryKey) {
            if self.open == Some(key) {
                self.close_open();
            }
        }

        fn snapshot(&mut self) -> Snapshot {
            let log = if self.rule == Rule::LogRepeated {
                self.all.append(&mut self.log);
                self.all.clone()
            } else {
                std::mem::take(&mut self.log)
            };
            Snapshot {
                sim: SimConfig {
                    plane: self.plane.clone(),
                    lock: self.lock.clone(),
                    horizon: self.horizon.clone(),
                    links: self.links.clone(),
                    collision: self.collision.clone(),
                    escape: self.escape.clone(),
                    quality: self.quality.clone(),
                    integrator: self.integrator,
                    chart: self.chart.clone(),
                    slice: Slice { frame: self.frame },
                    ..sim()
                },
                render: RenderState {
                    overlays: self.overlays.clone(),
                    hover: self.hover.clone(),
                    stain_graph: self.stain_graph.clone(),
                    debug_view: self.debug_view,
                    time_axis: self.time_axis.clone(),
                    ..render(self.t)
                },
                tier: Tier {},
                history: History {
                    undo_depth: self.undo.len() as u32,
                    redo_depth: self.redo.len() as u32,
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
                log,
                legend: Legend::default(),
                sample: None,
            }
        }

        fn undo(&mut self) {
            if self.rule == Rule::UndoIgnored {
                return;
            }
            self.close_open();
            if let Some(entry) = self.undo.pop() {
                for (before, _) in entry.iter().rev() {
                    self.apply(before);
                }
                self.redo.push(entry);
            }
        }

        fn redo(&mut self) {
            if self.rule == Rule::RedoIgnored {
                return;
            }
            self.close_open();
            if let Some(entry) = self.redo.pop() {
                for (_, after) in &entry {
                    self.apply(after);
                }
                self.undo.push(entry);
            }
        }
    }

    /// A stain graph as gui_state_contract §2 has the log write it, written here from its words: "each graph as its nodes
    /// in id order, `id kind occupant` (a custom occupant written `custom`) with its params, if any, as `{name=value, …}`,
    /// then its wires, each `from→to.port`", in brackets. The suite's own graphs carry no params of several components,
    /// which §2 does not spell, so each value here is one number.
    fn graph_text(g: &StainGraph) -> String {
        let nodes: Vec<String> = g
            .nodes()
            .map(|n| {
                let kind = match n.kind {
                    NodeKind::Source => "source",
                    NodeKind::Map => "map",
                    NodeKind::Combiner => "combiner",
                    NodeKind::Constant => "constant",
                    NodeKind::Math => "math",
                    NodeKind::Reroute => "reroute",
                    NodeKind::Out => "out",
                };
                let occupant = match &n.occupant {
                    Occupant::None => "none".to_owned(),
                    Occupant::Field(f) => f.clone(),
                    Occupant::Named(id) => id.clone(),
                    Occupant::Custom(_) => "custom".to_owned(),
                    Occupant::Pinned(p) => p.id.clone(),
                };
                let mut text = format!("{} {kind} {occupant}", n.id.0);
                if !n.params.is_empty() {
                    let ps: Vec<String> = n
                        .params
                        .iter()
                        .map(|(k, v)| format!("{k}={}", v[0]))
                        .collect();
                    text += &format!(" {{{}}}", ps.join(", "));
                }
                text
            })
            .collect();
        let wires: Vec<String> = g
            .wires()
            .iter()
            .map(|w| format!("{}→{}.{}", w.from.0, w.to.0, w.port))
            .collect();
        format!("[{}; {}]", nodes.join(", "), wires.join(", "))
    }

    /// The cases that fail on a fresh double breaking `rule`, each run alone.
    fn failing_cases(rule: Rule) -> Vec<&'static str> {
        CASES
            .iter()
            .filter(|case| (case.check)(&mut Broken::new(rule)).is_err())
            .map(|case| case.name)
            .collect()
    }

    /// The suite fails on a double breaking `rule`, and its message names exactly the cases that fail.
    fn check_fails_naming(rule: Rule) {
        let failing = failing_cases(rule);
        assert!(
            !failing.is_empty(),
            "no case of the suite catches a double that breaks {rule:?}"
        );
        let err = match conformance::run(|| Broken::new(rule)) {
            Ok(ran) => panic!("the suite passed a double that breaks {rule:?}: {ran:?}"),
            Err(e) => e,
        };
        for case in CASES {
            let named = err.contains(case.name);
            assert_eq!(
                named,
                failing.contains(&case.name),
                "breaking {rule:?}: the failure {} case `{}`: {err}",
                if named {
                    "names the passing"
                } else {
                    "does not name the failing"
                },
                case.name
            );
        }
    }

    const BROKEN: [Rule; 11] = [
        Rule::DropsSetField,
        Rule::UndoIgnored,
        Rule::RedoIgnored,
        Rule::NoHistoryEntersHistory,
        Rule::NoHistoryClearsRedo,
        Rule::NoLog,
        Rule::LogRepeated,
        Rule::LogWarnNotInfo,
        Rule::LogFromApp,
        Rule::LogsOnlyHistoryEdits,
        Rule::LogsTwice,
    ];

    #[test]
    fn conformance_each_broken_rule_fails_naming_its_cases() {
        // The double breaking nothing, written from the rules alone, passes: the suite asks nothing the rules don't.
        if let Err(e) = conformance::run(|| Broken::new(Rule::None)) {
            panic!("a double keeping every rule fails the suite: {e}");
        }
        for rule in BROKEN {
            check_fails_naming(rule);
        }
    }

    negative_control!(
        conformance_each_broken_rule_fails_naming_its_cases,
        "a double that breaks nothing must not be reported as failing",
        expected = "no case of the suite catches a double that breaks None",
        check_fails_naming(Rule::None)
    );

    // --- the real engine's history -------------------------------------------------------------------

    /// Two edits, two undos, two redos; undo and redo past the ends do nothing; a new undoable edit clears redo; a
    /// no-history edit leaves both depths as they were.
    fn check_history(engine: &mut dyn EngineInterface) {
        let t0 = t_of(&engine.snapshot());
        engine.set_field(edit(1.0, false));
        engine.set_field(edit(2.0, false));
        let s = engine.snapshot();
        assert_eq!((t_of(&s), depths(&s)), (2.0, (2, 0)), "after two edits");
        engine.undo();
        let s = engine.snapshot();
        assert_eq!((t_of(&s), depths(&s)), (1.0, (1, 1)), "after one undo");
        engine.undo();
        engine.undo(); // past the end: nothing
        let s = engine.snapshot();
        assert_eq!(
            (t_of(&s), depths(&s)),
            (t0, (0, 2)),
            "after undoing past the start"
        );
        engine.redo();
        engine.redo();
        engine.redo(); // past the end: nothing
        let s = engine.snapshot();
        assert_eq!(
            (t_of(&s), depths(&s)),
            (2.0, (2, 0)),
            "after redoing past the end"
        );
        engine.undo();
        engine.set_field(edit(5.0, true));
        let s = engine.snapshot();
        assert_eq!(
            (t_of(&s), depths(&s)),
            (5.0, (1, 1)),
            "after a no-history edit"
        );
        engine.set_field(edit(9.0, false));
        let s = engine.snapshot();
        assert_eq!(
            (t_of(&s), depths(&s)),
            (9.0, (2, 0)),
            "a new undoable edit did not clear redo"
        );
        engine.undo();
        assert_eq!(
            t_of(&engine.snapshot()),
            5.0,
            "undo did not return to the no-history edit's value"
        );
    }

    #[test]
    fn store_history() {
        check_history(&mut store(0.0));
        check_history(&mut store(-4.0));
    }

    negative_control!(
        store_history,
        "a store whose history takes no-history edits must fail the history check",
        expected = "after a no-history edit",
        check_history(&mut Broken::new(Rule::NoHistoryEntersHistory))
    );

    // --- the real engine's frame summary is absent ------------------------------------------------

    fn check_frame_absent(s: &Snapshot) {
        let f = &s.frame;
        assert!(
            f.frame_ms.is_none()
                && f.fps.is_none()
                && f.quad_count.is_none()
                && f.live_memory.is_none(),
            "the real engine serves a frame summary before it has a frame loop: {f:?}"
        );
    }

    #[test]
    fn store_frame_summary_absent() {
        let mut s = store(0.0);
        check_frame_absent(&s.snapshot());
        s.set_field(edit(3.0, false));
        check_frame_absent(&s.snapshot());
    }

    negative_control!(
        store_frame_summary_absent,
        "a snapshot carrying a frame time must fail",
        expected = "serves a frame summary before it has a frame loop",
        {
            let mut snap = store(0.0).snapshot();
            snap.frame.frame_ms = Some(4.1);
            check_frame_absent(&snap)
        }
    );

    // --- the log entry -------------------------------------------------------------------------------------

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("after the epoch")
            .as_millis() as u64
    }

    /// Each applied `SetField`, with history or not, logs one `info` entry from `contract`, oldest first, in the next
    /// snapshot only; its message names the path and the values before and after, "(no history)" added when so marked;
    /// its `at` is the wall-clock time it was applied.
    fn check_log(engine: &mut dyn EngineInterface) {
        let _ = engine.snapshot();
        let start = now_ms();
        engine.set_field(edit(1.5, false));
        engine.set_field(edit(2.5, true));
        let end = now_ms();
        let s = engine.snapshot();
        let contract: Vec<&LogEntry> = s
            .log
            .iter()
            .filter(|e| e.source == Source::Contract)
            .collect();
        assert_eq!(
            contract.len(),
            2,
            "two applied SetFields gave {} contract entries: {:?}",
            contract.len(),
            s.log
        );
        for e in &contract {
            assert_eq!(
                e.severity,
                Severity::Info,
                "a SetField's entry is not info: {e:?}"
            );
            assert!(
            (start..=end).contains(&e.at),
            "a SetField's entry is at {}, outside the wall-clock interval [{start}, {end}] ms it was applied in",
            e.at
        );
        }
        assert_eq!(
            contract[0].message, "SetField Playhead.t 0 → 1.5",
            "the first entry's message"
        );
        assert_eq!(
            contract[1].message, "SetField Playhead.t 1.5 → 2.5 (no history)",
            "the second entry's message"
        );
        assert!(
            engine.snapshot().log.is_empty(),
            "an entry rode in a second snapshot"
        );
    }

    #[test]
    fn store_logs_each_set_field() {
        check_log(&mut store(0.0));
    }

    negative_control!(
        store_logs_each_set_field,
        "a store that logs only edits with history must fail",
        expected = "two applied SetFields gave 1 contract entries",
        check_log(&mut Broken::new(Rule::LogsOnlyHistoryEdits))
    );

    /// The console's names: gui_state_contract §2's lists, in their lowercase spelling.
    fn check_names(severity: fn(Severity) -> &'static str, source: fn(Source) -> &'static str) {
        let severities = [Severity::Error, Severity::Warn, Severity::Info].map(severity);
        assert_eq!(
            severities,
            ["error", "warn", "info"],
            "the severities' names"
        );
        let sources = [
            Source::Stain,
            Source::Integrator,
            Source::Quadtree,
            Source::Contract,
            Source::App,
        ]
        .map(source);
        assert_eq!(
            sources,
            ["stain", "integrator", "quadtree", "contract", "app"],
            "the sources' names"
        );
    }

    #[test]
    fn log_names() {
        check_names(Severity::name, Source::name);
    }

    negative_control!(
        log_names,
        "a severity named `warning`, not `warn`, must fail",
        expected = "the severities' names",
        check_names(
            |s| match s {
                Severity::Warn => "warning",
                other => other.name(),
            },
            Source::name
        )
    );
}

/// The horizon field's path and its log entry.
/// - gui_state_contract §2, "Time, the overlay set, the hover…": `SimConfig`'s horizon is `Horizon { t: f64, .. }`; "Its
///   `SetField` path is `SimField::Horizon`, the whole `Horizon` in one edit, a sim key and undoable … logged
///   as \"SetField Horizon.t before → after\"; the Run window's `T_horizon` sends it (\"Contract fields\")".
/// - gui_state_contract §2, "The log entry": every engine logs each `SetField` it applies as one `info` entry from
///   `contract`, "(no history)" added for an edit so marked; one undo history, and an edit marked
///   "no history" never enters it.
/// - the conformance suite, defined once beside the contract, holds a case for each path (
///   "Contract fields"), and a double that drops the horizon's edits fails it, naming that case.
///
/// Each check is run on the real engine's `StateStore`, and its control runs the same check on a store that
/// drops the horizon's edits, or on an input that differs in the one respect the contract turns on.
mod horizon_conformance {
    use crate::contract::conformance;
    use crate::contract::interface::EngineInterface;
    use crate::contract::log::{Severity, Source};
    use crate::contract::render_state::{
        Hover, Overlays, Palette, Playhead, RenderState, StainGraph,
    };
    use crate::contract::set_field::{Edit, HistoryKey, SetField, SimField};
    use crate::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
        SimConfig, Slice,
    };
    use crate::contract::snapshot::Snapshot;
    use crate::contract::store::StateStore;
    use validation::negative_control;

    /// A `SimConfig` at the default horizon, `T = 50` (render_gui_spec §G5), with every other field set off its
    /// zero so an edit that touches another field shows.
    fn sim() -> SimConfig {
        SimConfig {
            chart: Chart {
                window: crate::contract::sim_config::Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.25; 8],
                q1: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                q2: [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
            slice: Slice {
                // The slice frame, at its defaults: the normal and both targets z_q3.
                frame: crate::contract::sim_config::SliceFrame::along(
                    crate::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: true,
                z_locked: [0.5; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(50.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn render() -> RenderState {
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            hover: Hover::default(),
            palette: Palette {},
            playhead: Playhead { t: 3.5 },
            debug_view: false,
            time_axis: None,
        }
    }

    fn store() -> StateStore {
        StateStore::new(sim(), render())
    }

    fn horizon(t: f64, no_history: bool) -> SetField {
        SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(t))),
            no_history,
        }
    }

    /// The real store, dropping every horizon edit: the controls' engine.
    struct DropsHorizon(StateStore);

    impl EngineInterface for DropsHorizon {
        fn set_field(&mut self, edit: SetField) {
            if !matches!(edit.edit, Edit::Sim(SimField::Horizon(_))) {
                self.0.set_field(edit);
            }
        }
        // The history key's methods, forwarded as `set_field` is, so the suite's key cases run on the store.
        fn set_field_under(&mut self, edit: SetField, key: HistoryKey) {
            if !matches!(edit.edit, Edit::Sim(SimField::Horizon(_))) {
                self.0.set_field_under(edit, key);
            }
        }
        fn end_key(&mut self, key: HistoryKey) {
            self.0.end_key(key);
        }
        fn snapshot(&mut self) -> Snapshot {
            self.0.snapshot()
        }
        fn undo(&mut self) {
            self.0.undo();
        }
        fn redo(&mut self) {
            self.0.redo();
        }
    }

    /// The contract messages of `s`'s log: `info` from `contract`, each checked to be so.
    fn contract_messages(s: &Snapshot) -> Vec<String> {
        s.log
            .iter()
            .filter(|e| e.source == Source::Contract)
            .inspect(|e| assert_eq!(e.severity, Severity::Info, "a SetField's entry: {e:?}"))
            .map(|e| e.message.clone())
            .collect()
    }

    /// The horizon's path on `engine`, starting at `sim`'s `T = 50`: an edit to 120 shows in the next snapshot,
    /// touching nothing else of `SimConfig` or `RenderState`; it enters the history and is logged with its before and
    /// after; undo restores 50 and redo reapplies 120.
    fn check_horizon_path(engine: &mut dyn EngineInterface) {
        let first = engine.snapshot();
        assert_eq!(first.sim.horizon, Horizon::at(50.0), "the start");
        let depth = first.history.undo_depth;
        engine.set_field(horizon(120.0, false));
        let s = engine.snapshot();
        assert_eq!(
            s.sim.horizon,
            Horizon::at(120.0),
            "the horizon after its SetField"
        );
        assert_eq!(
            (&s.sim.plane, &s.sim.lock, s.sim.kernel_variant),
            (&first.sim.plane, &first.sim.lock, first.sim.kernel_variant),
            "a horizon SetField moved another SimConfig field"
        );
        assert_eq!(
            s.render.playhead, first.render.playhead,
            "a horizon SetField moved the playhead"
        );
        assert_eq!(
            (s.history.undo_depth, s.history.redo_depth),
            (depth + 1, 0),
            "a horizon SetField is undoable"
        );
        assert_eq!(
            contract_messages(&s),
            ["SetField Horizon.t 50 → 120"],
            "the horizon SetField's log line"
        );
        engine.undo();
        let s = engine.snapshot();
        assert_eq!(s.sim.horizon, Horizon::at(50.0), "the horizon after undo");
        engine.redo();
        assert_eq!(
            engine.snapshot().sim.horizon,
            Horizon::at(120.0),
            "the horizon after redo"
        );
    }

    #[test]
    fn horizon_set_field_shows_logs_and_undoes() {
        check_horizon_path(&mut store());
    }

    negative_control!(
        horizon_set_field_shows_logs_and_undoes,
        "a store that drops the horizon's SetField must fail",
        expected = "the horizon after its SetField",
        check_horizon_path(&mut DropsHorizon(store()))
    );

    /// A horizon edit marked "no history" is applied and logged with "(no history)", and leaves both depths as they were;
    /// undo then goes past it to the edit before.
    fn check_no_history(engine: &mut dyn EngineInterface) {
        engine.set_field(horizon(80.0, false));
        let _ = engine.snapshot();
        engine.set_field(horizon(150.0, true));
        let s = engine.snapshot();
        assert_eq!(s.sim.horizon.t, 150.0, "the no-history horizon edit");
        assert_eq!(
            (s.history.undo_depth, s.history.redo_depth),
            (1, 0),
            "a no-history horizon edit entered the history"
        );
        assert_eq!(
            contract_messages(&s),
            ["SetField Horizon.t 80 → 150 (no history)"],
            "the no-history horizon edit's log line"
        );
        engine.undo();
        assert_eq!(
            engine.snapshot().sim.horizon.t,
            50.0,
            "undo after a no-history horizon edit"
        );
    }

    #[test]
    fn horizon_no_history_edit_stays_out_of_the_history() {
        check_no_history(&mut store());
    }

    negative_control!(
        horizon_no_history_edit_stays_out_of_the_history,
        "a store that drops the horizon's SetField must fail",
        expected = "the no-history horizon edit",
        check_no_history(&mut DropsHorizon(store()))
    );

    /// The conformance suite, run on `make`, fails, and its failure names the horizon's case and no other.
    fn check_suite_names_the_horizon<E: EngineInterface>(make: impl FnMut() -> E) {
        let err = match conformance::run(make) {
            Ok(ran) => panic!("the suite passed: {ran:?}"),
            Err(e) => e,
        };
        let horizon_cases: Vec<&str> = conformance::CASES
            .iter()
            .map(|c| c.name)
            .filter(|n| n.contains("horizon"))
            .collect();
        assert_eq!(
            horizon_cases.len(),
            1,
            "the suite holds one horizon case: {horizon_cases:?}"
        );
        for case in conformance::CASES {
            assert_eq!(
                err.contains(case.name),
                case.name == horizon_cases[0],
                "case `{}` named or not named wrongly: {err}",
                case.name
            );
        }
    }

    #[test]
    fn conformance_a_store_dropping_the_horizon_fails_the_horizon_case_alone() {
        // The real store passes it, from the mock's horizon or another (the case must move the horizon from any start).
        for t in [50.0, 120.0, 150.0, 200.0] {
            let r = conformance::run(|| {
                let mut s = store();
                s.set_field(horizon(t, true));
                let _ = s.snapshot();
                s
            });
            assert!(
                r.is_ok(),
                "the real store fails the suite from T = {t}: {r:?}"
            );
        }
        for t in [50.0, 120.0, 150.0] {
            check_suite_names_the_horizon(move || {
                let mut s = store();
                s.set_field(horizon(t, true));
                let _ = s.snapshot();
                DropsHorizon(s)
            });
        }
    }

    negative_control!(
        conformance_a_store_dropping_the_horizon_fails_the_horizon_case_alone,
        "the real store, which keeps the horizon's edits, must pass the suite",
        expected = "the suite passed",
        check_suite_names_the_horizon(store)
    );
}

/// The stain graph as a render field, its log entry and its history.
/// - gui_state_contract §2, "The stain graph": `RenderState`'s stain graph is §5's graph object, its nodes each
///   `{ id, kind, occupant, params }` and its wires each `{ from, to, port }`, `port` a u32; "It serialises
///   with `RenderState` as `{ nodes, wires }`, in id order"; the default here is `OUT` alone. "Its `SetField` path is `RenderField::StainGraph`, the whole graph in one edit, undoable", "logged
///   as \"SetField StainGraph [before] → [after]\", each graph as its nodes in id order, `id kind occupant` (a custom
///   occupant written `custom`) with its params, if any, as `{name=value, …}`, then its wires, each `from→to.port`".
///   "A node's place on the editor's canvas, the canvas's pan and zoom, and which nodes are selected are the editor's
///   own, not the graph's": the serialised graph carries none of them.
/// - gui_state_contract §5: node ids, wires and per-node params are the stain's data, and they serialise with
///   `RenderState`.
/// - re-run: the one conformance suite has a case for the new path ("Contract fields"), and a
///   double that drops the stain graph's edits fails it, naming that case.
///
/// Each check runs on the real engine's `StateStore`; its control runs the same check on an input that differs
/// in the one respect the contract turns on.
mod stain_graph_conformance {
    use crate::contract::conformance;
    use crate::contract::interface::EngineInterface;
    use crate::contract::log::{Severity, Source};
    use crate::contract::render_state::{
        Hover, NodeId, NodeKind, Occupant, Overlays, Palette, Playhead, RenderState, StainGraph,
        Wire,
    };
    use crate::contract::set_field::{Edit, HistoryKey, RenderField, SetField};
    use crate::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Latent, Links, Lock, Plane, Quality,
        SimConfig, Slice,
    };
    use crate::contract::snapshot::Snapshot;
    use crate::contract::store::StateStore;
    use serde_json::Value;
    use validation::negative_control;

    const ZERO: Latent = [0.0; 8];

    fn sim() -> SimConfig {
        SimConfig {
            chart: Chart {
                window: crate::contract::sim_config::Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: ZERO,
                q1: ZERO,
                q2: ZERO,
            },
            slice: Slice {
                // The slice frame, at its defaults: the normal and both targets z_q3.
                frame: crate::contract::sim_config::SliceFrame::along(
                    crate::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: ZERO,
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(0.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn render(graph: StainGraph) -> RenderState {
        RenderState {
            stain_graph: graph,
            overlays: Overlays::default(),
            hover: Hover::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            debug_view: false,
            time_axis: None,
        }
    }

    fn store() -> StateStore {
        StateStore::new(sim(), render(StainGraph::new()))
    }

    /// A custom value occupant declaring one scalar uniform, `fade`, in `[0, 1]` (the lowering contract's
    /// `@uniform` line).
    const FADE_WGSL: &str = "// @input t [0, 50]
// @uniform fade: f32 = 0.25 [0, 1]
fn value(ctx: Ctx) -> f32 {
    return mix(1.0, fade, clamp(ctx.inputs[0].x / 50.0, 0.0, 1.0));
}
";

    /// A graph past `OUT` alone: a source feeding a built-in colour map into a combiner's first port, and a second
    /// source feeding a custom value map, its `fade` set, into the combiner's second, the combiner into `OUT`.
    fn stained() -> (StainGraph, [NodeId; 5]) {
        let mut g = StainGraph::new();
        let out = NodeId(0);
        let s1 = g
            .add(NodeKind::Source, Occupant::Field("ftle".into()))
            .unwrap();
        let colour = g
            .add(NodeKind::Map, Occupant::Named("outcome_state".into()))
            .unwrap();
        let s2 = g
            .add(NodeKind::Source, Occupant::Field("t_end_step".into()))
            .unwrap();
        let fade = g
            .add(NodeKind::Map, Occupant::Custom(FADE_WGSL.into()))
            .unwrap();
        let combiner = g.add(NodeKind::Combiner, Occupant::None).unwrap();
        g.connect(s1, colour, 0).unwrap();
        g.connect(colour, combiner, 0).unwrap();
        g.connect(s2, fade, 0).unwrap();
        g.connect(fade, combiner, 1).unwrap();
        g.connect(combiner, out, 0).unwrap();
        g.set_param(fade, "fade", vec![0.5]).unwrap();
        (g, [s1, colour, s2, fade, combiner])
    }

    // --- §2: the graph's serialised shape -------------------------------------------------------------------------------

    /// The graph's JSON, as it serialises inside `RenderState`.
    fn graph_json(r: &RenderState) -> Value {
        let v = serde_json::to_value(r).expect("RenderState serialises");
        v.get("stain_graph")
            .cloned()
            .expect("RenderState carries `stain_graph`")
    }

    fn keys(v: &Value) -> Vec<String> {
        let mut k: Vec<String> = v.as_object().expect("an object").keys().cloned().collect();
        k.sort();
        k
    }

    /// §2's shape: `{ nodes, wires }`; each node exactly `{ id, kind, occupant, params }` (no place on the canvas, no
    /// selection), in id order; each wire exactly `{ from, to, port }`, `port` a non-negative integer within u32.
    fn check_shape(g: &Value) {
        assert_eq!(
            keys(g),
            ["nodes", "wires"],
            "the graph is not {{ nodes, wires }}: {g}"
        );
        let nodes = g["nodes"].as_array().expect("nodes is a list");
        let ids: Vec<u64> = nodes
            .iter()
            .map(|n| {
                // `fields` is a field source's field, by name, beside its params.
                let own: Vec<String> = keys(n).into_iter().filter(|k| k != "fields").collect();
                assert_eq!(
                    own,
                    ["id", "kind", "occupant", "params"],
                    "a node is not {{ id, kind, occupant, params }}: {n}"
                );
                n["id"].as_u64().expect("a node id is a number")
            })
            .collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "the nodes are not in id order: {ids:?}");
        for w in g["wires"].as_array().expect("wires is a list") {
            assert_eq!(
                keys(w),
                ["from", "port", "to"],
                "a wire is not {{ from, to, port }}: {w}"
            );
            let port = w["port"]
                .as_u64()
                .expect("a wire's port is a non-negative integer");
            assert!(
                port <= u64::from(u32::MAX),
                "a wire's port is past u32: {w}"
            );
        }
    }

    #[test]
    fn stain_graph_serialises_as_nodes_and_wires_in_id_order() {
        let (g, _) = stained();
        let v = graph_json(&render(g.clone()));
        check_shape(&v);
        let kinds: Vec<&str> = v["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["kind"].as_str().expect("a kind is a name"))
            .collect();
        assert_eq!(
            kinds,
            ["out", "source", "map", "source", "map", "combiner"],
            "the nodes' kinds by id"
        );
        // The per-node params serialise with the graph (§5): the fade's value, one number per component.
        assert_eq!(v["nodes"][4]["params"]["fade"], serde_json::json!([0.5]));
        // It reads back as the same graph, with RenderState.
        let text = serde_json::to_string(&render(g.clone())).unwrap();
        let back: RenderState = serde_json::from_str(&text).expect("RenderState reads back");
        assert_eq!(back.stain_graph, g, "the graph did not round-trip");
        // the in-port's position is a u32 in the type itself.
        let w: Wire = g.wires()[0];
        let _: u32 = w.port;
    }

    negative_control!(
        stain_graph_serialises_as_nodes_and_wires_in_id_order,
        "a node carrying its canvas place must fail the graph's shape",
        expected = "a node is not",
        {
            let mut v = graph_json(&render(StainGraph::new()));
            v["nodes"][0]["pos"] = serde_json::json!([24.0, 64.0]);
            check_shape(&v)
        }
    );

    /// The default graph is `OUT` alone, nothing wired.
    fn check_out_alone(v: &Value) {
        check_shape(v);
        let nodes = v["nodes"].as_array().unwrap();
        let kinds: Vec<&str> = nodes.iter().map(|n| n["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["out"], "the default graph is not OUT alone");
        let wires = v["wires"].as_array().unwrap();
        assert!(wires.is_empty(), "OUT alone has no wire: {v}");
    }

    #[test]
    fn stain_graph_default_is_out_alone() {
        check_out_alone(&graph_json(&render(StainGraph::new())));
        let mut s = store();
        check_out_alone(&graph_json(&s.snapshot().render));
    }

    negative_control!(
        stain_graph_default_is_out_alone,
        "a graph past OUT alone must not pass as the default",
        expected = "the default graph is not OUT alone",
        check_out_alone(&graph_json(&render(stained().0)))
    );

    // --- §2: the SetField path, undoable, and its log line ----------------------------------------------------------------

    fn graph_edit(g: StainGraph, no_history: bool) -> SetField {
        SetField {
            edit: Edit::Render(RenderField::StainGraph(g)),
            no_history,
        }
    }

    /// A graph as §2 has the log write it, from its words: in brackets, its nodes in id order, `id kind occupant`, a
    /// custom occupant `custom`, its params, if any, `{name=value, …}`; then `; ` and its wires, each `from→to.port`. The
    /// graphs here carry only one-number params, whose writing §2 spells.
    fn logged(g: &StainGraph) -> String {
        let nodes: Vec<String> = g
            .nodes()
            .map(|n| {
                let kind = serde_json::to_value(n.kind).unwrap();
                let occupant = match &n.occupant {
                    Occupant::None => "none".to_owned(),
                    Occupant::Field(f) => f.clone(),
                    Occupant::Named(b) => b.clone(),
                    Occupant::Custom(_) => "custom".to_owned(),
                    Occupant::Pinned(p) => p.id.clone(),
                };
                let mut s = format!("{} {} {occupant}", n.id.0, kind.as_str().unwrap());
                if !n.params.is_empty() {
                    let ps: Vec<String> = n
                        .params
                        .iter()
                        .map(|(k, v)| format!("{k}={}", v[0]))
                        .collect();
                    s += &format!(" {{{}}}", ps.join(", "));
                }
                s
            })
            .collect();
        let wires: Vec<String> = g
            .wires()
            .iter()
            .map(|w| format!("{}→{}.{}", w.from.0, w.to.0, w.port))
            .collect();
        format!("[{}; {}]", nodes.join(", "), wires.join(", "))
    }

    fn graph_of(s: &Snapshot) -> &StainGraph {
        &s.render.stain_graph
    }

    /// The edit shows in the next snapshot, is one undo step, undo restores the graph before and redo the edit; the
    /// entry logged is one `info` from `contract` reading §2's line; nothing else of `RenderState` moves.
    fn check_path(engine: &mut dyn EngineInterface) {
        let first = engine.snapshot();
        let before = graph_of(&first).clone();
        let depth = first.history.undo_depth;
        let (after, _) = stained();
        assert_ne!(before, after, "the test's edit must change the graph");
        engine.set_field(graph_edit(after.clone(), false));
        let s = engine.snapshot();
        assert_eq!(graph_of(&s), &after, "the graph after its SetField");
        assert_eq!(
            s.render.overlays, first.render.overlays,
            "the overlays moved"
        );
        assert_eq!(
            s.render.playhead, first.render.playhead,
            "the playhead moved"
        );
        assert_eq!(
            s.history.undo_depth,
            depth + 1,
            "the edit is not one undo step"
        );
        let line = format!(
            "SetField StainGraph {} → {}",
            logged(&before),
            logged(&after)
        );
        let entries: Vec<_> = s
            .log
            .iter()
            .filter(|e| e.message.starts_with("SetField StainGraph"))
            .collect();
        assert_eq!(entries.len(), 1, "one entry per edit: {:?}", s.log);
        assert_eq!(entries[0].message, line, "the log line is not §2's");
        assert_eq!(
            (entries[0].severity, entries[0].source),
            (Severity::Info, Source::Contract),
            "the entry is not an info from contract"
        );
        engine.undo();
        assert_eq!(
            graph_of(&engine.snapshot()),
            &before,
            "undo did not restore the graph"
        );
        engine.redo();
        assert_eq!(
            graph_of(&engine.snapshot()),
            &after,
            "redo did not reapply the graph"
        );
    }

    #[test]
    fn stain_graph_set_field_shows_undoes_and_logs() {
        check_path(&mut store());
        // After an earlier graph edit too.
        let mut s = store();
        s.set_field(graph_edit(StainGraph::new(), false));
        let _ = s.snapshot();
        check_path(&mut s);
    }

    /// The store, but each stain graph edit is dropped.
    struct DropsGraph(StateStore);

    impl EngineInterface for DropsGraph {
        fn set_field(&mut self, e: SetField) {
            if !matches!(e.edit, Edit::Render(RenderField::StainGraph(_))) {
                self.0.set_field(e);
            }
        }
        // The history key's methods, forwarded as `set_field` is, so the suite's key cases run on the store.
        fn set_field_under(&mut self, e: SetField, key: HistoryKey) {
            if !matches!(e.edit, Edit::Render(RenderField::StainGraph(_))) {
                self.0.set_field_under(e, key);
            }
        }
        fn end_key(&mut self, key: HistoryKey) {
            self.0.end_key(key);
        }
        fn snapshot(&mut self) -> Snapshot {
            self.0.snapshot()
        }
        fn undo(&mut self) {
            self.0.undo()
        }
        fn redo(&mut self) {
            self.0.redo()
        }
    }

    negative_control!(
        stain_graph_set_field_shows_undoes_and_logs,
        "a store dropping the graph's edits must fail the path's check",
        expected = "the graph after its SetField",
        check_path(&mut DropsGraph(store()))
    );

    /// The log writes a custom occupant `custom`, never its WGSL, and a param as `{name=value}`.
    fn check_custom_written(message: &str) {
        assert!(
            message.contains("4 map custom {fade=0.5}"),
            "the custom value map is not written `4 map custom {{fade=0.5}}`: {message}"
        );
        assert!(
            !message.contains("fn value"),
            "the log carries the custom occupant's WGSL: {message}"
        );
        assert!(
            message.contains("4→5.1") && message.contains("2→5.0"),
            "the wires into the combiner: {message}"
        );
    }

    #[test]
    fn stain_graph_log_writes_custom_and_params() {
        let mut s = store();
        s.set_field(graph_edit(stained().0, false));
        let snap = s.snapshot();
        let entry = snap
            .log
            .iter()
            .find(|e| e.message.starts_with("SetField StainGraph"))
            .expect("the edit is logged");
        check_custom_written(&entry.message);
    }

    negative_control!(
        stain_graph_log_writes_custom_and_params,
        "a line carrying the WGSL must fail",
        expected = "the custom value map is not written",
        check_custom_written(&format!("SetField StainGraph [4 map {FADE_WGSL}]"))
    );

    // --- the suite's case for the path ---------------------------------------------------------------------

    fn check_suite_catches<E: EngineInterface>(make: impl FnMut() -> E) {
        let err = match conformance::run(make) {
            Ok(ran) => {
                panic!("the suite passed a double that drops the stain graph's edits: {ran:?}")
            }
            Err(e) => e,
        };
        let named: Vec<&str> = conformance::CASES
            .iter()
            .map(|c| c.name)
            .filter(|n| err.contains(n))
            .collect();
        assert!(!named.is_empty(), "the failure names no case: {err}");
        assert!(
            named.iter().all(|n| n.contains("stain")),
            "dropping only the graph's edits fails cases not about the graph: {named:?}"
        );
    }

    #[test]
    fn conformance_has_a_stain_graph_case() {
        conformance::run(store).unwrap_or_else(|e| panic!("the real engine fails the suite: {e}"));
        check_suite_catches(|| DropsGraph(store()));
    }

    negative_control!(
        conformance_has_a_stain_graph_case,
        "the conforming store, run through the same check, must be reported as passing",
        expected = "the suite passed a double that drops",
        check_suite_catches(store)
    );
}

/// A drag's one history entry and one log line.
/// - gui_state_contract §2, "A drag coalesces into one history entry, its edits applied live": a drag
///   "sends its edit every frame the value changes, at most one per frame, each marked with the drag's key; the history
///   keeps one entry per key, its before the value at the drag's start and its after the last value sent, and the
///   console logs it once, when the drag ends. An edit with a new key, or none, closes the entry."
/// - "The console logs a drag once, at its end, as one \"SetField … before → after\" line, not a line per
///   frame"; playback's "no history" edits never enter the history.
/// - re-run: the one conformance suite holds the key's cases, so an engine that keeps no history keys (the
///   interface's default, each keyed edit an entry of its own) fails it, naming those cases and no other.
///
/// Each check runs on the real engine's `StateStore`; its control runs the same check on a store that ignores
/// the keys, or on the trace such a store would leave.
mod drag_conformance {
    use crate::contract::conformance;
    use crate::contract::interface::EngineInterface;
    use crate::contract::log::{Severity, Source};
    use crate::contract::render_state::{
        Hover, Overlays, Palette, Playhead, RenderState, StainGraph,
    };
    use crate::contract::set_field::{Edit, HistoryKey, RenderField, SetField, SimField};
    use crate::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
        SimConfig, Slice,
    };
    use crate::contract::snapshot::Snapshot;
    use crate::contract::store::StateStore;
    use validation::negative_control;

    fn sim() -> SimConfig {
        SimConfig {
            chart: Chart {
                window: crate::contract::sim_config::Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.0; 8],
                q1: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                q2: [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            },
            slice: Slice {
                frame: crate::contract::sim_config::SliceFrame::along(
                    crate::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(50.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn render() -> RenderState {
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            hover: Hover::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            debug_view: false,
            time_axis: None,
        }
    }

    fn store() -> StateStore {
        StateStore::new(sim(), render())
    }

    fn playhead(t: f64, no_history: bool) -> SetField {
        SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t })),
            no_history,
        }
    }

    fn horizon(t: f64) -> SetField {
        SetField {
            edit: Edit::Sim(SimField::Horizon(Horizon::at(t))),
            no_history: false,
        }
    }

    /// The contract's lines in a snapshot's log, each checked to be an `info` entry (gui_state_contract §2).
    fn lines(s: &Snapshot) -> Vec<String> {
        s.log
            .iter()
            .filter(|e| e.source == Source::Contract)
            .inspect(|e| assert_eq!(e.severity, Severity::Info, "a SetField's entry: {e:?}"))
            .map(|e| e.message.clone())
            .collect()
    }

    /// The real store, ignoring every history key: each keyed edit an entry of its own, logged at once, as the
    /// interface's default does. The controls' engine.
    struct IgnoresKeys(StateStore);

    impl EngineInterface for IgnoresKeys {
        fn set_field(&mut self, edit: SetField) {
            self.0.set_field(edit);
        }
        fn snapshot(&mut self) -> Snapshot {
            self.0.snapshot()
        }
        fn undo(&mut self) {
            self.0.undo();
        }
        fn redo(&mut self) {
            self.0.redo();
        }
    }

    /// What a ten-frame drag of the playhead under one key left: the lines and the depth after each frame, the lines and
    /// the depth at its end, the playhead after one undo and after one redo.
    #[derive(Debug, Clone)]
    struct Drag {
        during: Vec<(Vec<String>, u32)>,
        end_lines: Vec<String>,
        end_depth: u32,
        undone: f64,
        redone: f64,
    }

    /// The drag `0 → 1 → … → 10` of the playhead under `key`, one edit a frame, a no-history clock tick at frame 5.
    fn drag(engine: &mut dyn EngineInterface, key: HistoryKey) -> Drag {
        let _ = engine.snapshot();
        let mut during = Vec::new();
        for k in 1..=10 {
            engine.set_field_under(playhead(f64::from(k), false), key);
            let s = engine.snapshot();
            let mut l = lines(&s);
            if k == 5 {
                // The clock's advance during the drag: logged at once, marked, and out of the history.
                engine.set_field(playhead(5.5, true));
                let s = engine.snapshot();
                l.extend(lines(&s));
                engine.set_field_under(playhead(5.0, false), key);
                l.extend(lines(&engine.snapshot()));
            }
            during.push((l, s.history.undo_depth));
        }
        engine.end_key(key);
        let end = engine.snapshot();
        engine.undo();
        let undone = engine.snapshot().render.playhead.t;
        engine.redo();
        let redone = engine.snapshot().render.playhead.t;
        Drag {
            during,
            end_lines: lines(&end),
            end_depth: end.history.undo_depth,
            undone,
            redone,
        }
    }

    /// One entry from the drag's first frame; no line while it runs but the clock's own, marked; one line at its end, the
    /// value at its start to the last sent; one undo restores the start, one redo the last value.
    fn check_drag(d: &Drag) {
        for (k, (l, depth)) in d.during.iter().enumerate() {
            assert_eq!(*depth, 1, "frame {}: the drag is one entry", k + 1);
            let want: Vec<String> = if k == 4 {
                vec!["SetField Playhead.t 5 → 5.5 (no history)".to_owned()]
            } else {
                Vec::new()
            };
            assert_eq!(
                l,
                &want,
                "frame {}: the lines logged during the drag",
                k + 1
            );
        }
        assert_eq!(
            d.end_lines,
            vec!["SetField Playhead.t 0 → 10".to_owned()],
            "the drag's one line, at its end"
        );
        assert_eq!(d.end_depth, 1, "the drag is one undo entry");
        assert_eq!(
            d.undone, 0.0,
            "one undo restores the value at the drag's start"
        );
        assert_eq!(d.redone, 10.0, "one redo reapplies the last value sent");
    }

    #[test]
    fn history_key_a_drag_is_one_entry_and_one_line_at_its_end() {
        check_drag(&drag(&mut store(), HistoryKey(7)));
    }

    negative_control!(
        history_key_a_drag_is_one_entry_and_one_line_at_its_end,
        "a store ignoring history keys pushes an entry and logs a line each frame",
        expected = "frame 1: the lines logged during the drag",
        check_drag(&drag(&mut IgnoresKeys(store()), HistoryKey(7)))
    );

    /// A command of two fields under one key, the horizon then the playhead: one entry; when the next key's edit closes
    /// it, one line for each field it set; one undo restores both.
    fn check_command(engine: &mut dyn EngineInterface) {
        let _ = engine.snapshot();
        let (cmd, next) = (HistoryKey(1), HistoryKey(2));
        engine.set_field_under(horizon(80.0), cmd);
        engine.set_field_under(playhead(1.0, false), cmd);
        engine.set_field_under(horizon(90.0), cmd);
        let s = engine.snapshot();
        assert_eq!(s.history.undo_depth, 1, "the command is one entry");
        assert!(lines(&s).is_empty(), "the command logged before it closed");
        engine.set_field_under(playhead(2.0, false), next);
        let s = engine.snapshot();
        let mut got = lines(&s);
        got.sort();
        assert_eq!(
            got,
            vec![
                "SetField Horizon.t 50 → 90".to_owned(),
                "SetField Playhead.t 0 → 1".to_owned()
            ],
            "the command's lines when the next key closes it"
        );
        assert_eq!(s.history.undo_depth, 2, "the next key opened its own entry");
        engine.end_key(cmd); // not the open key: nothing
        assert!(
            lines(&engine.snapshot()).is_empty(),
            "an end of a closed key logged"
        );
        engine.end_key(next);
        assert_eq!(
            lines(&engine.snapshot()),
            vec!["SetField Playhead.t 1 → 2".to_owned()]
        );
        engine.undo();
        engine.undo();
        let s = engine.snapshot();
        assert_eq!(
            (s.sim.horizon.t, s.render.playhead.t, s.history.undo_depth),
            (50.0, 0.0, 0),
            "two undos restore both fields of the command and the next drag"
        );
    }

    #[test]
    fn history_key_a_command_of_two_fields_is_one_entry() {
        check_command(&mut store());
    }

    negative_control!(
        history_key_a_command_of_two_fields_is_one_entry,
        "a store ignoring history keys makes the command three entries",
        expected = "the command is one entry",
        check_command(&mut IgnoresKeys(store()))
    );

    /// An edit under no key closes an open drag: the drag's line first, then the edit's own, each its own entry.
    fn check_closed_by_unkeyed(engine: &mut dyn EngineInterface) {
        let _ = engine.snapshot();
        let key = HistoryKey(3);
        engine.set_field_under(playhead(1.0, false), key);
        engine.set_field_under(playhead(2.0, false), key);
        engine.set_field(playhead(3.0, false));
        let s = engine.snapshot();
        assert_eq!(
            lines(&s),
            vec![
                "SetField Playhead.t 0 → 2".to_owned(),
                "SetField Playhead.t 2 → 3".to_owned()
            ],
            "an unkeyed edit closing a drag"
        );
        assert_eq!(s.history.undo_depth, 2);
        // The same key again after the close starts a new entry; it does not reopen the closed one.
        engine.set_field_under(playhead(4.0, false), key);
        engine.end_key(key);
        let s = engine.snapshot();
        assert_eq!(s.history.undo_depth, 3, "a closed key reopened");
        assert_eq!(lines(&s), vec!["SetField Playhead.t 3 → 4".to_owned()]);
    }

    #[test]
    fn history_key_an_unkeyed_edit_closes_the_drag() {
        check_closed_by_unkeyed(&mut store());
    }

    negative_control!(
        history_key_an_unkeyed_edit_closes_the_drag,
        "a store ignoring history keys logs each frame of the drag",
        expected = "an unkeyed edit closing a drag",
        check_closed_by_unkeyed(&mut IgnoresKeys(store()))
    );

    /// The conformance suite fails on `make`, naming every key case and no other.
    fn check_suite_names_the_key_cases<E: EngineInterface>(make: impl FnMut() -> E) {
        let err = match conformance::run(make) {
            Ok(ran) => panic!("the suite passed an engine that keeps no history keys: {ran:?}"),
            Err(e) => e,
        };
        let key_cases: Vec<&str> = conformance::CASES
            .iter()
            .map(|c| c.name)
            .filter(|n| n.contains("key"))
            .collect();
        assert!(!key_cases.is_empty(), "the suite holds no history key case");
        for case in conformance::CASES {
            assert_eq!(
                err.contains(case.name),
                key_cases.contains(&case.name),
                "case `{}` named or not named wrongly: {err}",
                case.name
            );
        }
    }

    #[test]
    fn conformance_an_engine_keeping_no_keys_fails_the_key_cases_alone() {
        conformance::run(store).unwrap_or_else(|e| panic!("the real engine fails the suite: {e}"));
        check_suite_names_the_key_cases(|| IgnoresKeys(store()));
    }

    negative_control!(
        conformance_an_engine_keeping_no_keys_fails_the_key_cases_alone,
        "the real engine, which keeps the keys, must not be reported as failing the suite",
        expected = "the suite passed an engine that keeps no history keys",
        check_suite_names_the_key_cases(store)
    );
}
