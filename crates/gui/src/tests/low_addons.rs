//! The Potato and Low add-ons in the Run window: spread copy and FTLE, toggles that keep the tier. Pass criteria,
//! written before the runs:
//!
//! - Low with spread copy clicked: the selector still on Low, the side told `E = 1`, the snapshot's quality group
//!   holding the add-on. Control: the old way to `E = 1` from Low, typing it into `E`, which moves the selector to
//!   Custom.
//! - Low with FTLE clicked: the selector still on Low, the shown settings with the shadow on, and the survey's
//!   selection under an unregularised pair the shadow's variant, two trajectories per pixel. Controls: Low without the
//!   add-on, whose selection has no shadow; the old FTLE switch, which moves the selector to Custom.
//! - Medium, and every tier from Medium up, draws neither add-on and draws the Custom frame's FTLE; Potato and Low draw
//!   both add-ons and not the Custom frame's FTLE; each scope is in the keys' tree exactly when it is drawn. Control:
//!   the Medium check run on Low.
//! - Each add-on clicked changes the snapshot's sim key, and one undo gives back the key and the shown `E` and FTLE,
//!   the selector on Low throughout. Control: a toggle clicked twice, which leaves the key as it was.
//! - A real side marched to the end, then given each add-on's edit, keeps its anchor: no quad is marched again.
//!   Control: a horizon edit, which the march reads, makes a new anchor.

use engine::contract::interface::EngineInterface;
use engine::contract::sim_config::SimConfig;
use engine::field::ensemble::Tier;

use super::support::{click_scope, headless, mock_app, names, real_app, rejects_with};
use crate::app::App;
use crate::headless::Headless;
use crate::side::{EngineSide, MockSide};
use crate::windows::quality::{Knob, Mode};
use crate::windows::run::{self, Integrator, Regularisation, Stepper};
use engine::contract::view_ui::Window;

/// The app with the Run window open on its Refinement section and `mode` selected, settled.
fn opened<S: EngineSide>(mut app: App<S>, mode: Mode) -> (App<S>, Headless) {
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, None);
    app.windows.run.quality.select(mode);
    app.view.focus.path = vec![
        run::WINDOW.to_owned(),
        run::REFINEMENT.to_owned(),
        run::QUALITY_CUSTOM.to_owned(),
    ];
    settle(&mut h, &mut app);
    (app, h)
}

fn settle<S: EngineSide>(h: &mut Headless, app: &mut App<S>) {
    for _ in 0..8 {
        let _ = h.frame(app, Vec::new());
    }
}

/// Clicks add-on `id` with the window scrolled to it and the keys' focus off it, so the click reaches it: the Refinement
/// section runs past the window's height.
fn click_addon<S: EngineSide>(h: &mut Headless, app: &mut App<S>, id: &str) {
    app.view.focus.path = vec![
        run::WINDOW.to_owned(),
        run::REFINEMENT.to_owned(),
        id.to_owned(),
    ];
    settle(h, app);
    app.view.focus.path.clear();
    settle(h, app);
    click_scope(h, app, id);
}

/// The selector is on Low.
fn check_on_low<S: EngineSide>(app: &App<S>) {
    assert_eq!(
        app.windows.run.quality.mode,
        Mode::Tier(Tier::Low),
        "the selector left Low"
    );
}

/// Low, then `step` (the way to `E = 1`), on the real side: the side is told `E = 1` and the selector stays on Low.
fn check_spread_copy(step: impl FnOnce(&mut Headless, &mut App<crate::side::RealSide>)) {
    let (mut app, mut h) = opened(real_app(), Mode::Tier(Tier::Low));
    assert_eq!(app.side().copies(), 0, "Low alone marches a copy");
    step(&mut h, &mut app);
    settle(&mut h, &mut app);
    assert_eq!(app.side().copies(), 1, "the side's E is not 1");
    check_on_low(&app);
    assert!(
        app.side().engine().snapshot().sim.quality.spread_copy,
        "the sim key does not hold the spread copy"
    );
}

#[test]
fn low_addons_spread_copy_marches_one_copy_on_low() {
    check_spread_copy(|h, app| click_addon(h, app, run::SPREAD_COPY));
    rejects_with("E typed into the field", "the selector left Low", || {
        check_spread_copy(|_, app| app.windows.run.quality.touch(Knob::E, "1"))
    });
}

/// An unregularised pair, whose shadow variant is compiled.
const PLAIN: Integrator = Integrator {
    regularisation: Regularisation::None,
    stepper: Stepper::Rk4,
};

/// Low, then `step`: the selector stays on Low and the survey's selection marches the shadow.
fn check_ftle(step: impl FnOnce(&mut Headless, &mut App<MockSide>)) {
    let (mut app, mut h) = opened(mock_app(), Mode::Tier(Tier::Low));
    step(&mut h, &mut app);
    settle(&mut h, &mut app);
    check_on_low(&app);
    let q = &app.windows.run.quality;
    let selection = q.selection(PLAIN);
    assert!(selection.ftle, "the shadow is not selected");
    let variant = selection.variant().expect("the plain pair's variant");
    assert!(variant.ftle, "the variant dispatched marches no shadow");
    assert_eq!(selection.trajectories(), 2, "a pixel's trajectories");
    assert_eq!(q.shown().e, 0, "the FTLE add-on moved E");
}

#[test]
fn low_addons_ftle_selects_the_shadow_on_low() {
    check_ftle(|h, app| click_addon(h, app, run::FTLE_ADDON));
    rejects_with(
        "Low without the add-on",
        "the shadow is not selected",
        || check_ftle(|_, _| {}),
    );
    rejects_with("the Custom frame's FTLE", "the selector left Low", || {
        check_ftle(|_, app| app.windows.run.quality.toggle_ftle())
    });
}

/// The scopes drawn and the keys reach under `mode` (each placed and in the keys' tree), and the add-on's label drawn:
/// the add-ons, the Custom frame's FTLE, and the label.
fn drawn(mode: Mode) -> (bool, bool, bool, bool) {
    let (mut app, mut h) = opened(mock_app(), mode);
    let labels = names(&mut h, &mut app);
    let tree = app.keyboard.tree(engine::contract::view_ui::Mode::Explore);
    let placed = |id| {
        let (drawn, reached) = (app.keyboard.place_of(id).is_some(), tree.get(id).is_some());
        assert_eq!(
            drawn, reached,
            "{id}: drawn {drawn}, in the keys' tree {reached}"
        );
        drawn
    };
    (
        placed(run::SPREAD_COPY),
        placed(run::FTLE_ADDON),
        placed(run::FTLE),
        labels.iter().any(|n| n.name == "spread copy"),
    )
}

fn check_no_addons(tier: Tier) {
    let (spread, ftle, custom_ftle, label) = drawn(Mode::Tier(tier));
    assert!(
        !spread && !ftle && !label,
        "{tier:?} draws an add-on: spread copy {spread}, FTLE {ftle}, label {label}"
    );
    assert!(
        custom_ftle,
        "{tier:?} does not draw the Custom frame's FTLE"
    );
}

#[test]
fn low_addons_medium_and_up_show_none() {
    for tier in [Tier::Medium, Tier::High, Tier::Ultra, Tier::Extreme] {
        check_no_addons(tier);
    }
    for tier in [Tier::Potato, Tier::Low] {
        let (spread, ftle, custom_ftle, label) = drawn(Mode::Tier(tier));
        assert!(spread && ftle && label, "{tier:?} lacks an add-on");
        assert!(!custom_ftle, "{tier:?} draws the Custom frame's FTLE too");
    }
    rejects_with("Low", "Low draws an add-on", || check_no_addons(Tier::Low));
}

fn sim_of(app: &mut App<MockSide>) -> SimConfig {
    app.side().engine().snapshot().sim
}

/// Each add-on clicked `clicks` times changes the sim key, and one undo restores it with the shown `E` and FTLE.
fn check_key_changes(clicks: usize) {
    for id in [run::SPREAD_COPY, run::FTLE_ADDON] {
        let (mut app, mut h) = opened(mock_app(), Mode::Tier(Tier::Low));
        let before = sim_of(&mut app);
        let shown = app.windows.run.quality.shown();
        for _ in 0..clicks {
            click_addon(&mut h, &mut app, id);
            settle(&mut h, &mut app);
        }
        let after = sim_of(&mut app);
        assert_ne!(after, before, "{id}: the sim key did not change");
        assert_ne!(
            app.windows.run.quality.shown(),
            shown,
            "{id}: the shown settings did not change"
        );
        check_on_low(&app);
        app.undo();
        settle(&mut h, &mut app);
        assert_eq!(sim_of(&mut app), before, "{id}: undo kept the add-on");
        assert_eq!(
            app.windows.run.quality.shown(),
            shown,
            "{id}: undo kept the shown add-on"
        );
        check_on_low(&app);
    }
}

#[test]
fn low_addons_each_changes_the_sim_key() {
    check_key_changes(1);
    rejects_with(
        "a toggle clicked twice",
        "the sim key did not change",
        || check_key_changes(2),
    );
}

/// A real side over a canvas following the paced march at 8 texels, its march run to the end.
fn marched() -> crate::side::RealSide {
    use crate::layout::Placement;
    use crate::real::paced::Paced;
    use crate::real::{start, RealCanvas};
    use crate::side::{FigureView, RealSide};
    let (mut sim, render) = start();
    sim.horizon.t = 4.0;
    let canvas = std::sync::Arc::new(
        RealCanvas::open(&engine::field::Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas).following(Paced::new());
    side.set_quad_resolution(8);
    side.figure_view(FigureView {
        size: [16, 12],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 16, 12],
        background: [0, 0, 0],
    });
    march(&mut side);
    side
}

fn march(side: &mut crate::side::RealSide) {
    for _ in 0..1_000_000 {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if !side.computing() {
            return;
        }
    }
    panic!("the march never finished");
}

/// A marched side given the edit `edit` makes of its sim key keeps its anchor: nothing is marched again.
fn check_anchor_kept(edit: impl Fn(&SimConfig) -> engine::contract::set_field::SetField) {
    let mut side = marched();
    let before = side.anchors();
    assert!(before > 0, "the side never anchored");
    let sim = side.engine().snapshot().sim;
    side.engine().set_field(edit(&sim));
    march(&mut side);
    assert_eq!(side.anchors(), before, "the side re-anchored");
}

#[test]
fn low_addons_keep_the_anchor() {
    use engine::contract::set_field::{Edit, SetField, SimField};
    let quality = |spread_copy, ftle| {
        move |_: &SimConfig| SetField {
            edit: Edit::Sim(SimField::Quality(engine::contract::sim_config::Quality {
                spread_copy,
                ftle,
                ..Default::default()
            })),
            no_history: false,
        }
    };
    check_anchor_kept(quality(true, false));
    check_anchor_kept(quality(false, true));
    rejects_with("a horizon edit", "the side re-anchored", || {
        check_anchor_kept(|sim| {
            let mut horizon = sim.horizon.clone();
            horizon.t += 1.0;
            SetField {
                edit: Edit::Sim(SimField::Horizon(horizon)),
                no_history: false,
            }
        })
    });
}

/// Criterion, written before the run: a slice normal picked and a lock set, neither of which any march reads, keep the
/// side's anchor, so the picture's quads are not marched again. Control: a tilt of the plane re-anchors.
#[test]
fn a_slice_normal_and_a_lock_keep_the_anchor() {
    use engine::contract::set_field::{Edit, SetField, SimField};
    let send = |edit| SetField {
        edit: Edit::Sim(edit),
        no_history: false,
    };
    check_anchor_kept(|sim| {
        let mut frame = sim.slice.frame;
        frame.normal -= 1;
        send(SimField::SliceFrame { frame, basis: None })
    });
    check_anchor_kept(|sim| {
        send(SimField::Lock(engine::contract::sim_config::Lock {
            locked: true,
            z_locked: sim.plane.z0,
        }))
    });
    rejects_with("a tilt", "the side re-anchored", || {
        check_anchor_kept(|sim| {
            let (mut q1, q2) = (sim.plane.q1, sim.plane.q2);
            q1[3] += 0.5;
            send(SimField::Basis { q1, q2 })
        })
    });
}
