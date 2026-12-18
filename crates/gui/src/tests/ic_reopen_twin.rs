//! The twin on reopening (ic_save §3.3): a reopened IC sits in the hemisphere it was built in, its twin's marker
//! opposite, and on the seam there is no twin.
//!
//! Pass criteria, written before the run:
//! - An IC built in the lower hemisphere (`λ̃_y < 0`), saved through Save IC… and reopened through Open IC…: its
//!   record's `hemisphere` is −1 and `mirrored` true; the reopened IC's point on the constructor's sphere is in the lower
//!   hemisphere (`n_z < 0`) and its twin's marker in the upper (`n_z > 0`), the marker at `(θ, π − φ)` of the point.
//!   Control: an open that loads the canonical, folded form (the IC reflected through the x-axis where its record says
//!   `hemisphere = −1`).
//! - An IC built on the seam (its three bodies on one line, `hemisphere` 0) reopens with no twin marker. Control: a
//!   marker drawn whatever the hemisphere.

use engine::contract::view_ui::Window;
use engine::ic_record::{self, Outcome};
use engine::inspector::canonical::hopf;
use engine::inspector::constructor::twin;
use engine::inspector::ic_edit::PlainIc;

use super::support::{headless, rejects_with};
use crate::app::App;
use crate::capture::FORMAT;
use crate::headless::Headless;
use crate::mock::MockEngine;
use crate::side::MockSide;
use crate::windows::inspector::{ic_file, pane_canonical};

fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..6 {
        let _ = h.frame(app, Vec::new());
    }
}

/// The lower-hemisphere IC: the third body below the axis of the first two.
fn lower() -> PlainIc {
    PlainIc {
        m: [1.0, 1.5, 0.8],
        r: [[-0.5, 0.1], [0.6, 0.2], [0.1, -0.7]],
        v: [[0.1, 0.2], [-0.05, 0.1], [0.0, -0.3]],
    }
}

/// The seam IC: the three bodies on one line, dyadic coordinates so the line is exact.
fn seam() -> PlainIc {
    PlainIc {
        m: [1.0, 1.0, 1.0],
        r: [[-0.5, -0.25], [0.25, 0.125], [0.5, 0.25]],
        v: [[0.1, 0.2], [-0.05, 0.1], [0.0, -0.3]],
    }
}

/// `ic` saved by Save IC… into a scratch folder and reopened by Open IC… in a fresh app; the reopened IC, passed
/// through `load`, and its record.
fn reopened(ic: &PlainIc, load: fn(PlainIc, i8) -> PlainIc) -> (PlainIc, ic_record::IcRecord) {
    let dir = crate::tests::scratch_path::unique(None, "principia-gui-ic-twin");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(ic_record::file_name("twin"));
    let mut app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
    let mut h = headless();
    settle(&mut h, &mut app);
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let w = &mut app.windows.inspector;
    w.ic = Some(*ic);
    w.home = Some(*ic);
    w.ic_path = path.display().to_string();
    let mut actions = crate::app::Actions::default();
    crate::explore::top_bar::activate(crate::explore::top_bar::SAVE_IC.0, &mut actions);
    assert_eq!(actions.ic_file, Some(ic_file::Request::Save));
    let sim = app.snapshot().sim.clone();
    ic_file::save(&mut app.windows.inspector, &sim, "now", &path).unwrap();
    let mut again = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
    settle(&mut h, &mut again);
    again.open_window(&ctx, Window::Inspector, None);
    ic_file::open_path(&mut again.windows.inspector, &path);
    settle(&mut h, &mut again);
    let w = &again.windows.inspector;
    let opened = w.ic_record.as_ref().expect("the record opened");
    assert!(matches!(opened.outcome, Outcome::Recovered { .. }));
    let record = opened.record.clone().unwrap();
    (load(w.ic.unwrap(), record.canonical.hemisphere), record)
}

/// As built: the IC the window holds.
fn as_built(ic: PlainIc, _: i8) -> PlainIc {
    ic
}

/// The canonical, folded form: reflected where the record says it was built below.
fn folded(ic: PlainIc, hemisphere: i8) -> PlainIc {
    if hemisphere == -1 {
        twin(&ic)
    } else {
        ic
    }
}

fn check_lower(load: fn(PlainIc, i8) -> PlainIc) {
    let (ic, record) = reopened(&lower(), load);
    assert_eq!(
        (record.canonical.hemisphere, record.canonical.mirrored),
        (-1, true)
    );
    let point = hopf(ic.m, ic.r).expect("a point");
    let marker = pane_canonical::twin_marker(&ic).expect("a twin marker");
    assert!(
        point.n[2] < 0.0,
        "the reopened point is not in the lower hemisphere: n_z {}",
        point.n[2]
    );
    assert!(
        marker.n[2] > 0.0,
        "the twin marker is not in the upper hemisphere"
    );
    assert!((marker.theta - point.theta).abs() < 1e-12);
    assert!((marker.phi - (std::f64::consts::PI - point.phi)).abs() < 1e-12);
}

#[test]
fn ic_reopen_twin() {
    check_lower(as_built);
    rejects_with(
        "an open that loads the canonical, folded form",
        "not in the lower hemisphere",
        || check_lower(folded),
    );
}

fn check_seam(marker: fn(&PlainIc) -> Option<engine::inspector::canonical::Hopf>) {
    let (ic, record) = reopened(&seam(), as_built);
    assert_eq!(
        record.canonical.hemisphere, 0,
        "the seam IC is off the seam"
    );
    assert!(marker(&ic).is_none(), "a twin marker on the seam");
}

#[test]
fn ic_reopen_twin_seam() {
    check_seam(pane_canonical::twin_marker);
    rejects_with(
        "a marker whatever the hemisphere",
        "a twin marker on the seam",
        || {
            check_seam(|ic| {
                hopf(ic.m, ic.r).map(|h| engine::inspector::constructor::twin_point(&h))
            })
        },
    );
}
