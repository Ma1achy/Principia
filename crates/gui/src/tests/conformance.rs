//! `conformance` in gui (REQ-GUI-166; R-390, RQ-254): the one suite, `engine::contract::conformance`, from its one
//! definition, runs against the mock and passes with no case skipped; a non-conforming double of the mock fails it,
//! naming the case.

use engine::contract::conformance::{self, CASES};
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{HistoryKey, SetField};
use engine::contract::snapshot::Snapshot;

use super::support::rejects;
use crate::mock::MockEngine;

/// The suite passes on `make`'s engines, every case run.
fn check_conforms<E: EngineInterface>(make: impl FnMut() -> E) {
    let ran = conformance::run(make).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        ran,
        CASES.iter().map(|c| c.name).collect::<Vec<_>>(),
        "a case was skipped"
    );
}

/// The mock with its redo turned off.
struct NoRedo(MockEngine);

impl EngineInterface for NoRedo {
    fn set_field(&mut self, edit: SetField) {
        self.0.set_field(edit);
    }
    fn set_field_under(&mut self, edit: SetField, key: HistoryKey) {
        self.0.set_field_under(edit, key);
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
    fn redo(&mut self) {}
}

#[test]
fn conformance_mock_passes_every_case() {
    assert_eq!(
        CASES.len(),
        12,
        "the four state-semantics cases (RQ-254), the navigation paths' (R-390), the overlay and hover edits', the \
         horizon's, the links', the stain graph's, the slice frame's (R-457 E3) and the history key's two (R-458 F1)"
    );
    check_conforms(MockEngine::new);
    check_conforms(MockEngine::frozen);
    rejects("a mock whose redo does nothing", || {
        check_conforms(|| NoRedo(MockEngine::new()))
    });
}

#[test]
fn conformance_non_conforming_mock_fails_naming_the_case() {
    let err = conformance::run(|| NoRedo(MockEngine::new())).expect_err("NoRedo passed");
    assert_eq!(
        err,
        "conformance case `undo_and_redo_restore_and_reapply` failed: the playhead after redo: got 0.0, expected 1.0; \
         conformance case `no_history_edit_leaves_history_unchanged` failed: the playhead after redo past a \
         no-history edit: got 2.0, expected 1.0; \
         conformance case `edits_under_one_key_are_one_entry` failed: the playhead after one redo of the drag, its last \
         value: got 0.0, expected 3.0"
    );
}

/// The mock with its history keys dropped: each keyed edit applied as one under none, and a key's end ignored, as the
/// interface's defaults do.
struct NoKeys(MockEngine);

impl EngineInterface for NoKeys {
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

/// The mock keeps the history keys (gui_state_contract §2; R-458 F1): a mock without them fails the two key cases and
/// no other.
#[test]
fn conformance_a_mock_without_keys_fails_the_key_cases() {
    check_conforms(MockEngine::new);
    let err = conformance::run(|| NoKeys(MockEngine::new())).expect_err("NoKeys passed");
    assert!(
        err.starts_with(
            "conformance case `edits_under_one_key_are_one_entry` failed: the history after a drag of three edits"
        ),
        "{err}"
    );
    assert!(
        err.contains("conformance case `edits_under_one_key_log_one_line_when_it_ends` failed"),
        "{err}"
    );
    assert_eq!(err.matches("conformance case").count(), 2, "{err}");
    rejects("the mock itself", || {
        let _ = conformance::run(MockEngine::new).expect_err("the mock passed");
    });
}

/// The mock, dropping every horizon edit.
struct NoHorizon(MockEngine);

impl EngineInterface for NoHorizon {
    fn set_field(&mut self, edit: SetField) {
        use engine::contract::set_field::{Edit, SimField};
        if !matches!(edit.edit, Edit::Sim(SimField::Horizon(_))) {
            self.0.set_field(edit);
        }
    }
    fn set_field_under(&mut self, edit: SetField, key: HistoryKey) {
        use engine::contract::set_field::{Edit, SimField};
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

/// A mock that drops the horizon's SetField fails the horizon's case alone (R-390, "Contract fields").
#[test]
fn conformance_a_mock_dropping_the_horizon_fails_its_case() {
    let err = conformance::run(|| NoHorizon(MockEngine::new())).expect_err("NoHorizon passed");
    assert!(
        err.starts_with("conformance case `horizon_edit_shows_and_undoes` failed: a horizon SetField that moves the horizon"),
        "{err}"
    );
    assert_eq!(err.matches("conformance case").count(), 1, "{err}");
}

/// The edits the mock and the real store both take, as one history: an edit, then its undo.
fn edit_and_undo<E: EngineInterface>(engine: &mut E) -> Vec<(u64, String)> {
    use engine::contract::render_state::Playhead;
    use engine::contract::set_field::{Edit, RenderField};
    engine.set_field(SetField {
        edit: Edit::Render(RenderField::Playhead(Playhead { t: 1.0 })),
        no_history: false,
    });
    engine.undo();
    engine
        .snapshot()
        .log
        .into_iter()
        .map(|entry| (entry.at, entry.message))
        .collect()
}

/// The mock logs what the real store logs for the same edits, as it applies them through the store, and stamps them with
/// its own clock, so a capture's log is the same on every run.
#[test]
fn conformance_mock_logs_what_the_store_logs_at_its_own_clock() {
    use engine::contract::store::StateStore;
    let (sim, render) = crate::mock::state(0.0);
    let from_store = edit_and_undo(&mut StateStore::new(sim, render));
    let from_mock = edit_and_undo(&mut MockEngine::frozen());
    assert!(
        !from_mock.is_empty(),
        "the edit and its undo logged nothing"
    );
    let words = |log: &[(u64, String)]| log.iter().map(|(_, m)| m.clone()).collect::<Vec<_>>();
    assert_eq!(words(&from_mock), words(&from_store));
    assert!(
        from_mock
            .iter()
            .all(|(at, _)| *at == crate::mock::MOCK_START_MS),
        "{from_mock:?}"
    );
    rejects("the store's wall-clock stamps", || {
        assert!(
            from_store
                .iter()
                .all(|(at, _)| *at == crate::mock::MOCK_START_MS),
            "the store stamps with the wall clock"
        )
    });
}
