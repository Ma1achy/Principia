//! The playhead where the horizon is edited.
//!
//! Pass criterion, equalities all, by `horizon_moves_the_playhead`: a horizon lowered below the playhead brings it to the
//! horizon; a playhead at the horizon follows it up; any other stays; one undo restores both, and a redo makes both again.
//! A playhead play has moved since is brought to the horizon an undo restores. While the chart has a time axis the
//! playhead is held, and leaving it brings one past the horizon to it. An edit of anything else moves no playhead.

use engine::contract::interface::EngineInterface;
use engine::contract::render_state::{Playhead, TimeAxisSpec};
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::contract::store::StateStore;
use validation::negative_control;

use crate::keys::{look, view};

fn set(edit: Edit) -> SetField {
    SetField {
        edit,
        no_history: false,
    }
}

fn horizon(t: f64) -> SetField {
    set(Edit::Sim(SimField::Horizon(Horizon::at(t))))
}

fn playhead(t: f64) -> SetField {
    SetField {
        no_history: true,
        ..set(Edit::Render(RenderField::Playhead(Playhead { t })))
    }
}

fn axis(on: bool) -> SetField {
    set(Edit::Render(RenderField::TimeAxis(on.then(|| {
        TimeAxisSpec {
            time_vertical: true,
            ic_axis: "alpha".into(),
            t_lo: 0.0,
            t_hi: 1.0,
            log: false,
            rows: 8,
        }
    }))))
}

/// The horizon and the playhead.
fn at(store: &StateStore) -> [f64; 2] {
    [store.sim().horizon.t, store.render().playhead.t]
}

fn started(t: f64, head: f64) -> StateStore {
    let (mut sim, mut render) = (view(), look());
    sim.horizon.t = t;
    render.playhead.t = head;
    StateStore::new(sim, render)
}

fn check(send: fn(&mut StateStore, SetField)) {
    // From, to, and where the playhead goes from where.
    for (from, to, head, want, what) in [
        (50.0, 2.0, 50.0, 2.0, "lowered below it"),
        (50.0, 2.0, 30.0, 2.0, "lowered below it, not at the end"),
        (50.0, 80.0, 50.0, 80.0, "raised from under it"),
        (50.0, 80.0, 30.0, 30.0, "raised above it"),
        (50.0, 40.0, 30.0, 30.0, "lowered above it"),
    ] {
        let mut store = started(from, head);
        send(&mut store, horizon(to));
        assert_eq!(at(&store), [to, want], "the horizon {what}");
        assert_eq!(store.snapshot().history.undo_depth, 1, "{what}: one entry");
        store.undo();
        assert_eq!(at(&store), [from, head], "the horizon {what}, undone");
        store.redo();
        assert_eq!(at(&store), [to, want], "the horizon {what}, redone");
    }

    let mut store = started(50.0, 30.0);
    send(&mut store, horizon(80.0));
    store.set_field(playhead(70.0));
    store.undo();
    assert_eq!(
        at(&store),
        [50.0, 50.0],
        "played past the horizon undone to"
    );

    let mut store = started(50.0, 30.0);
    send(&mut store, axis(true));
    send(&mut store, horizon(2.0));
    assert_eq!(at(&store), [2.0, 30.0], "held on a time axis");
    send(&mut store, axis(false));
    assert_eq!(at(&store), [2.0, 2.0], "a time axis left");

    let mut store = started(2.0, 50.0);
    send(&mut store, set(Edit::Render(RenderField::DebugView(true))));
    assert_eq!(at(&store), [2.0, 50.0], "an edit of neither");
}

#[test]
fn horizon_moves_the_playhead() {
    check(|store, edit| store.set_field(edit));
}

negative_control!(
    horizon_moves_the_playhead,
    "the horizon written alone",
    expected = "the horizon lowered below it",
    check(|store, edit| {
        let head = store.render().playhead.t;
        store.set_field(edit);
        store.set_field(playhead(head));
    })
);
