//! `saved_tilted_chart_tilt` (render_gui_spec §G2; chart_reference §1.1): a latent view saved as a chart at a tilt tilts
//! again in the orthonormal frame of its stored pair, which it keeps, so the saved chart reopens bit for bit.
//!
//! **The criteria**, written before the first run. `Q` is the chart saved at `τ = (30°, 20°)` into one target, whose pair is
//! skewed under Lean each axis (`q₁·q₂ ≠ 0`):
//! - **Targets.** `Q` offers the six dimensions off its first parent's axes, the one it was tilted into marked projected,
//!   the others not (already orthogonal); a pair holding a dimension to within `|t|² ≤ 10⁻¹²` drops it.
//! - **The frame.** At both angles 0 the pair is the stored one, bit for bit. At a tilt under Tip as sheet the carried pair
//!   keeps the stored Gram matrix to `1e-12`. At `τ₁ = 90°` alone, under Lean, the first axis is `|q₁|` along the
//!   projected target: orthogonal to the plane to `1e-12`. At `τ = 10⁻⁹°` under Lean the pair is the stored one to `1e-8`,
//!   the stored `q₂` carried.
//! - **In the app.** `Q`'s Tilt section is live but for `γ`: 8 controls live, 2 dimmed. A tilt sent by the section's slider,
//!   its arrows, a target pick, a map pick and the compass's drag and arrows each send one `SetField` and leave `Q`
//!   active, the plane the pair at the frame's angles bit for bit. A zoom before it is kept by it: the plane is the zoom
//!   times the tilted pair to `1e-12`. Undo gives back the stored pair bit for bit. The reset of Tilt returns it.
//! - **Reopened**, after a tilt and an undo, `Q` is the stored pair bit for bit; saved again at a tilt, the new chart
//!   reopens bit for bit.
//!
//! **Controls** (through `rejects`): a pair re-orthonormalised; a Gram matrix under Lean (not rigid); a `q₂` not carried (the
//! length `|q₂|` given to `M q̂₂⊥`); a target not projected; a dimension in the plane offered; a Tilt section dimmed; a compass
//! drag sending nothing; a zoom dropped by the tilt.

use eframe::egui::{vec2, Key, Modifiers};
use engine::contract::sim_config::{Latent, Plane, SliceFrame, TiltMap, LATENT_DIM};

use super::mock_layout_splitters::drag;
use super::save_view_as_chart::{bits, click_lowest, frames, gui, label, listed, save, tilt_view};
use super::saved_latent_chart::tilt_inputs;
use super::support::{click_scope, headless, keys_on, press, rejects};
use crate::app::App;
use crate::capture::PIXELS_PER_POINT;
use crate::explore::compass;
use crate::explore::manifold_view::saved::{own_angles, SavedChart};
use crate::explore::manifold_view::saved_tilt::{self, offers, pair, Offer};
use crate::explore::manifold_view::tilt::Angles;
use crate::explore::manifold_view::{
    self as mv, add, basis_edit, dot, norm, Target, View, GAMMA, PRESET, TAU1, TILT_MAP_LEAN,
};
use crate::layout::Layout;
use crate::settings::Store;
use crate::side::{EngineSide, MockSide};

const NONE: Modifiers = Modifiers::NONE;

/// The pair of the view at `(τ₁, τ₂)` into dimension 3 under `map`, on the axes 0 and 1: what a tilted view saves as.
fn tilted(map: TiltMap, tau1: f64, tau2: f64) -> SavedChart {
    let view = View {
        preset: None,
        a: 0,
        b: 1,
        d: 3,
        x: 3,
        y: 3,
        scale: 1.0,
        tau1: tau1.to_radians(),
        tau2: tau2.to_radians(),
        gamma: 0.0,
        map,
    };
    let (q1, q2) = view.basis();
    let plane = Plane {
        z0: [0.0; LATENT_DIM],
        q1,
        q2,
    };
    SavedChart {
        name: "Saved 1".to_owned(),
        plane,
        frame: view.frame(),
        parent: "z_q0 × z_q1".to_owned(),
        angles: Angles {
            tau1: 0.0,
            tau2: 0.0,
            gamma: 0.0,
        },
        pin: None,
    }
}

/// `chart`'s frame at `(τ₁, τ₂)` under `map`, the targets as it saved them.
fn at(chart: &SavedChart, map: TiltMap, tau1: f64, tau2: f64) -> SliceFrame {
    SliceFrame {
        tilt_map: map,
        tau1,
        tau2,
        ..saved_tilt::own_frame(chart, chart.frame)
    }
}

fn gram(q1: &Latent, q2: &Latent) -> [f64; 3] {
    [dot(q1, q1), dot(q1, q2), dot(q2, q2)]
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn saved_tilted_chart_tilt_offers_the_projected_dimensions() {
    let chart = tilted(TiltMap::Lean, 30.0, 20.0);
    assert_eq!((chart.view().a, chart.view().b), (0, 1), "the first parent");
    let want: Vec<Offer> = (2..LATENT_DIM)
        .map(|dim| Offer {
            dim,
            projected: dim == 3,
        })
        .collect();
    let check = |offered: &[Offer]| assert_eq!(offered, want);
    check(&offers(&chart));
    // A dimension at the threshold: |t|² of 4·10⁻¹² is offered, one of 2.5·10⁻¹³ is dropped.
    let skew = |eps: f64| {
        let mut c = chart.clone();
        c.plane.q1 = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        c.plane.q2 = [0.0, eps, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        c
    };
    let has = |c: &SavedChart| offers(c).iter().any(|o| o.dim == 3);
    assert!(has(&skew(2e-6)), "|t|² above the threshold");
    let dropped = skew(5e-7);
    assert!(!has(&dropped), "|t|² under the threshold");
    rejects("a dimension in the plane offered", || {
        assert!(has(&dropped))
    });
}

#[test]
fn saved_tilted_chart_tilt_acts_in_the_frame_and_keeps_the_pair() {
    let chart = tilted(TiltMap::Lean, 30.0, 20.0);
    let stored = (chart.plane.q1, chart.plane.q2);
    assert!(
        dot(&stored.0, &stored.1).abs() > 0.1,
        "the pair is skewed under Lean"
    );
    // At 0 it is the stored pair.
    let zero = pair(&chart, &at(&chart, TiltMap::Lean, 0.0, 0.0)).expect("a pair");
    let check = |p: &(Latent, Latent)| {
        assert_eq!(p.0.map(f64::to_bits), stored.0.map(f64::to_bits));
        assert_eq!(p.1.map(f64::to_bits), stored.1.map(f64::to_bits));
    };
    check(&zero);
    let renormalised = {
        let n1 = norm(&stored.0);
        let h = stored.0.map(|v| v / n1);
        let off = add(&stored.1, -dot(&stored.1, &h), &h);
        (stored.0, off)
    };
    rejects("a re-orthonormalised pair", || check(&renormalised));
    // Tip as sheet is rigid: the Gram matrix of the carried pair is the stored one.
    let rigid = |map: TiltMap, chart: &SavedChart| {
        let (q1, q2) = pair(chart, &at(chart, map, 40.0, -25.0)).expect("a pair");
        let (then, now) = (gram(&chart.plane.q1, &chart.plane.q2), gram(&q1, &q2));
        for i in 0..3 {
            assert!(close(then[i], now[i], 1e-12), "{then:?} {now:?}");
        }
    };
    rigid(TiltMap::Sheet, &chart);
    rejects("Lean each axis, which is not rigid", || {
        rigid(TiltMap::Lean, &chart)
    });
    // The first axis at 90° into the target is |q₁| along the projected target, off the plane.
    let (q1, _) = pair(&chart, &at(&chart, TiltMap::Lean, 90.0, 0.0)).expect("a pair");
    let off = |q: &Latent| {
        dot(q, &chart.plane.q1)
            .abs()
            .max(dot(q, &chart.plane.q2).abs())
    };
    assert!(close(norm(&q1), norm(&stored.0), 1e-12));
    assert!(off(&q1) <= 1e-12, "{}", off(&q1));
    let unprojected = stored.0.map(|_| 0.0);
    let unprojected = add(&unprojected, norm(&stored.0), &mv::axis(3, 1.0));
    rejects("a target not projected", || {
        assert!(off(&unprojected) <= 1e-12)
    });
    // Continuity at 0: the stored q₂ is carried.
    let tiny = 1e-9;
    let (a, b) = pair(&chart, &at(&chart, TiltMap::Lean, tiny, tiny)).expect("a pair");
    let gap = |p: &(Latent, Latent)| {
        add(&p.1, -1.0, &stored.1)
            .iter()
            .chain(add(&p.0, -1.0, &stored.0).iter())
            .fold(0.0_f64, |m, v| m.max(v.abs()))
    };
    assert!(gap(&(a, b)) <= 1e-8, "{}", gap(&(a, b)));
    // Control: giving the second axis the stored length alone, the `q₂·q̂₁` part dropped, is off by that part.
    let o1 = stored.0.map(|v| v / norm(&stored.0));
    let c1 = dot(&stored.1, &o1);
    let dropped = (a, add(&b, -c1, &a.map(|v| v / norm(&stored.0))));
    rejects("a q₂ not carried", || {
        assert!(gap(&dropped) <= 1e-8, "{}", gap(&dropped))
    });
}

#[test]
fn saved_tilted_chart_tilt_a_vanishing_second_target_is_the_one_target_case() {
    let chart = tilted(TiltMap::Sheet, 30.0, 20.0);
    let one = at(&chart, TiltMap::Sheet, 25.0, 15.0);
    let both = SliceFrame {
        tilt_y: one.tilt_x,
        ..one
    };
    assert_eq!(pair(&chart, &one), pair(&chart, &both));
    let two = SliceFrame { tilt_y: 5, ..one };
    rejects("two targets read as one", || {
        assert_eq!(pair(&chart, &two), pair(&chart, &both))
    });
}

/// The app's saved chart `Saved 1`, saved at `(30°, 20°)` under `map`.
fn saved_at_a_tilt(map: TiltMap) -> (App<MockSide>, crate::headless::Headless, SavedChart) {
    let (mut app, mut h) = gui(Store::default());
    tilt_view(&mut h, &mut app, map);
    save(&mut h, &mut app);
    let chart = app.manifold.charts.list().next().expect("saved").clone();
    (app, h, chart)
}

fn plane(app: &App<MockSide>) -> Plane {
    app.snapshot().sim.plane.clone()
}

/// How many edits the app's engine has applied.
fn sent(app: &mut App<MockSide>) -> u64 {
    app.side().engine().edits_applied()
}

#[test]
fn saved_tilted_chart_tilt_enables_the_section() {
    for map in [TiltMap::Lean, TiltMap::Sheet] {
        let (mut app, mut h, chart) = saved_at_a_tilt(map);
        assert_eq!(label(&app).as_deref(), Some("Saved 1"));
        // The chart's own tilt is none, and its frame says so.
        let sim = app.snapshot().sim.clone();
        let own = own_angles(&app.manifold.charts, &sim);
        assert_eq!((own.tau1, own.tau2, own.gamma), (0.0, 0.0, 0.0));
        assert_eq!(bits(&sim.plane)[1], chart.plane.q1.map(f64::to_bits));
        let (dim, live) = tilt_inputs(&mut h, &mut app);
        assert_eq!((dim, live), (2, 8), "only γ is off");
        rejects("a Tilt section dimmed", || assert_eq!(live, 0));
        // The slider's route: one edit, the chart kept, the plane the pair at the frame.
        let chart_ref = app.manifold.charts.tilting(&sim).expect("tilting").clone();
        let before = sent(&mut app);
        let edit = saved_tilt::turn(&chart_ref, &sim, 12.0, -7.0).expect("an edit");
        app.set_field(edit);
        frames(&mut h, &mut app, 2);
        assert_eq!(sent(&mut app), before + 1);
        assert_eq!(label(&app).as_deref(), Some("Saved 1"), "still active");
        let now = app.snapshot().sim.clone();
        assert_eq!((now.slice.frame.tau1, now.slice.frame.tau2), (12.0, -7.0));
        let want = pair(&chart_ref, &now.slice.frame).expect("a pair");
        assert_eq!(now.plane.q1.map(f64::to_bits), want.0.map(f64::to_bits));
        assert_eq!(now.plane.q2.map(f64::to_bits), want.1.map(f64::to_bits));
        assert!(now.plane.q1 != chart.plane.q1, "the plane moved");
        // Undo gives the stored pair back, bit for bit.
        app.undo();
        frames(&mut h, &mut app, 2);
        assert_eq!(bits(&plane(&app)), bits(&sim.plane));
        assert_eq!(label(&app).as_deref(), Some("Saved 1"));
        // A zoom before the tilt is kept by it.
        app.set_field(basis_edit((
            sim.plane.q1.map(|v| v * 0.7),
            sim.plane.q2.map(|v| v * 0.7),
        )));
        frames(&mut h, &mut app, 2);
        assert_eq!(
            label(&app).as_deref(),
            Some("Saved 1"),
            "a zoom stays on it"
        );
        let zoomed = app.snapshot().sim.clone();
        let edit = saved_tilt::turn(&chart_ref, &zoomed, 12.0, -7.0).expect("an edit");
        app.set_field(edit);
        frames(&mut h, &mut app, 2);
        let now = app.snapshot().sim.clone();
        let tilted = pair(&chart_ref, &now.slice.frame).expect("a pair");
        let worst = |k: f64| {
            let d1 = add(&now.plane.q1, -k, &tilted.0);
            let d2 = add(&now.plane.q2, -k, &tilted.1);
            norm(&d1).max(norm(&d2))
        };
        assert!(worst(0.7) <= 1e-12, "{}", worst(0.7));
        rejects("a zoom dropped by the tilt", || {
            assert!(worst(1.0) <= 1e-12)
        });
        assert_eq!(label(&app).as_deref(), Some("Saved 1"));
    }
}

#[test]
fn saved_tilted_chart_tilt_picks_a_target_and_a_map() {
    let (mut app, mut h, _) = saved_at_a_tilt(TiltMap::Lean);
    let sim = app.snapshot().sim.clone();
    let chart = app.manifold.charts.tilting(&sim).expect("tilting").clone();
    let at_tilt = saved_tilt::turn(&chart, &sim, 30.0, 0.0).expect("an edit");
    app.set_field(at_tilt);
    frames(&mut h, &mut app, 2);
    let sim = app.snapshot().sim.clone();
    let before = (sent(&mut app), plane(&app));
    // A target a chart offers, the other one: one edit, the pair re-tilted into its projected dimension.
    let edit = saved_tilt::pick(&chart, &sim, Target::X, 3).expect("offered");
    app.set_field(edit);
    frames(&mut h, &mut app, 2);
    assert_eq!(sent(&mut app), before.0 + 1);
    let now = app.snapshot().sim.clone();
    assert_eq!(now.slice.frame.tilt_x, 3);
    assert!(plane(&app).q1 != before.1.q1);
    assert!(
        dot(&now.plane.q1, &chart.plane.q1).abs() < norm(&chart.plane.q1) * norm(&now.plane.q1),
        "moved off the first axis"
    );
    // A dimension of the first parent's, and the one it already is, pick nothing.
    assert!(saved_tilt::pick(&chart, &sim, Target::X, 0).is_none());
    assert!(saved_tilt::pick(&chart, &now, Target::X, 3).is_none());
    // The map: Sheet at those angles is another pair, and the stored one comes back at 0.
    let sheet = saved_tilt::map(&chart, &now, TiltMap::Sheet).expect("another map");
    app.set_field(sheet);
    frames(&mut h, &mut app, 2);
    assert_eq!(app.snapshot().sim.slice.frame.tilt_map, TiltMap::Sheet);
    assert!(saved_tilt::map(&chart, &app.snapshot().sim, TiltMap::Sheet).is_none());
}

/// A tilt drag over the cube, then the compass's tilt arrows: how many edits they sent.
fn compass_tilts(h: &mut crate::headless::Headless, app: &mut App<MockSide>) -> u64 {
    app.manifold.compass.mode = mv::Touch::Tilt;
    let before = sent(app);
    let square = compass::square(Layout::new(h.screen(), PIXELS_PER_POINT).compass);
    drag(h, app, square.center(), square.center() + vec2(30.0, 12.0));
    frames(h, app, 2);
    app.view.focus.path = app
        .keyboard
        .tree(app.view.mode)
        .path_to(crate::explore::COMPASS_VIEW);
    app.view.focus.mode = engine::contract::view_ui::KeyMode::Navigation;
    keys_on(h, app);
    press(h, app, Key::Enter, NONE);
    press(h, app, Key::ArrowRight, NONE);
    press(h, app, Key::ArrowUp, NONE);
    press(h, app, Key::Escape, NONE);
    frames(h, app, 2);
    sent(app) - before
}

#[test]
fn saved_tilted_chart_tilt_enables_the_compass() {
    let (mut app, mut h, chart) = saved_at_a_tilt(TiltMap::Sheet);
    let stored = plane(&app);
    let edits = compass_tilts(&mut h, &mut app);
    assert!(edits >= 3, "a drag and two arrows sent {edits}");
    rejects("a compass that sends nothing", || assert_eq!(edits, 0));
    assert_eq!(label(&app).as_deref(), Some("Saved 1"), "still active");
    let sim = app.snapshot().sim.clone();
    assert!(sim.slice.frame.tau1 != 0.0 || sim.slice.frame.tau2 != 0.0);
    let want = pair(&chart, &sim.slice.frame).expect("a pair");
    assert_eq!(sim.plane.q1.map(f64::to_bits), want.0.map(f64::to_bits));
    assert_eq!(sim.plane.q2.map(f64::to_bits), want.1.map(f64::to_bits));
    // The reset of Tilt returns the stored pair, bit for bit.
    click_scope(&mut h, &mut app, crate::explore::manifold_view::RESET_TILT);
    frames(&mut h, &mut app, 2);
    assert_eq!(bits(&plane(&app)), bits(&stored));
    // The γ row has no tilt to send.
    assert_eq!(
        own_angles(&app.manifold.charts, &app.snapshot().sim).gamma,
        0.0
    );
    let _ = (GAMMA, TAU1, TILT_MAP_LEAN);
}

#[test]
fn saved_tilted_chart_tilt_reopens_and_saves_again() {
    let (mut app, mut h, chart) = saved_at_a_tilt(TiltMap::Lean);
    let sim = app.snapshot().sim.clone();
    let stored = bits(&sim.plane);
    let edit = saved_tilt::turn(&chart, &sim, 25.0, 10.0).expect("an edit");
    app.set_field(edit);
    frames(&mut h, &mut app, 2);
    // Saved again at that tilt: the new chart is the pair, reopened bit for bit.
    let was = bits(&plane(&app));
    save(&mut h, &mut app);
    assert_eq!(listed(&app), ["Saved 1", "Saved 2"]);
    click_scope(&mut h, &mut app, PRESET);
    frames(&mut h, &mut app, 2);
    click_lowest(&mut h, &mut app, "z_q0 × z_q1");
    assert_eq!(label(&app), None);
    click_scope(&mut h, &mut app, PRESET);
    frames(&mut h, &mut app, 2);
    click_lowest(&mut h, &mut app, "Saved 2");
    assert_eq!(bits(&plane(&app)), was);
    rejects("the stored pair of the first chart", || {
        assert_eq!(bits(&plane(&app)), stored)
    });
    // And the first reopens as it was saved.
    click_scope(&mut h, &mut app, PRESET);
    frames(&mut h, &mut app, 2);
    click_lowest(&mut h, &mut app, "Saved 1");
    assert_eq!(bits(&plane(&app)), stored);
    let _ = headless;
}
