//! The initial-condition constructor on the Inspector's pane 2 sphere: the point dragged over both halves, what a drag
//! holds, the press that grabs the point, the binary-collision landmark, and the mirror twin shown, never enforced.
//!
//! Pass criteria, written before the runs:
//! - `constructor_sphere_reach`: a drag to each of an upper-half point, a lower-half point, both poles and an equator
//!   point sets the IC's signed point `n` to the one under the pointer within the shape-sphere round trip's bound
//!   (`shape_roundtrip_bound`, 10⁻¹³), and the point under the pointer is the target to 10⁻⁵ rad (an f32 pixel).
//!   Control: a drag clamped to the upper half misses the lower target.
//! - `constructor_sphere_reach_flips`: a drag from `(θ, φ)` to `(θ, π − φ)` changes the sign of the triangle's signed
//!   area, keeps the masses bit for bit, every velocity bit for bit, and the Jacobi momenta in the frame `ρ̃` on `+x`
//!   within 10⁻¹². Control: a drag that mirrors the held momenta.
//! - `constructor_sphere_reach_holds_the_gauge`: after Scale × 1.25, Rotate 15° and Boost →, a drag keeps `√I`, the
//!   angle of `ρ`, the centre of mass and its velocity within 10⁻¹² (relative to the IC's size or speed). Control: a
//!   drag that re-places the IC at `I = 1` in the canonical frame.
//! - `constructor_sphere_reach_press`: in the app, a press 4 points from the point and a drag to a target moves the
//!   point there (within 10⁻⁴ rad of the target's angles); a press 20 points away and the same drag leaves the IC bit
//!   for bit and pans the unwrap (its centre moves). Controls: a far press that moves the IC; a press on the point that
//!   pans.
//! - `constructor_sphere_reach_landmark`: a drag to the unwrap's `(π, π/2)` sets an IC with no NaN in it or in the
//!   state integrated, `V₀` and `E₀` `−∞` on their bits where that state's `r₀ = r₁` and finite otherwise, and its run
//!   labelled `collision` at `t = 0` with the closest pair within `r_coll`. Control: a drag that refuses the landmark.
//! - `constructor_sphere_reach_exact_landmark`: `n̂ = (−1, 0, 0)` set through the IC's setter gives `r₀ = r₁` and
//!   `V₀`, `E₀` `−∞` on their bits. Control: a finite sentinel for `V₀`.
//! - `constructor_sphere_reach_frame`: after Rotate 15°, the exact landmark set and a drag off it put `ρ` back along the
//!   rotated IC's angle within 10⁻¹² rad, `√I` within 10⁻¹² relative and every velocity bit for bit. Control: a drag off
//!   the landmark that puts `ρ` on `+x`.
//! - `constructor_sphere_reach_frame_dragged`: after Rotate 15°, a drag onto the unwrap's landmark (where `r₁ − r₀` is
//!   rounding alone) and a second drag off it put `ρ` back along the rotated IC's angle within 10⁻¹² rad, every
//!   velocity bit for bit; Rotate pressed there, or at the exact landmark, and a drag off put `ρ` 15° further within
//!   10⁻¹² rad; Scale, Boost or an edit of a velocity and a mass there, and a drag off, put `ρ` back along the held angle
//!   within 10⁻¹² rad; body 2 moved in pane 1 there keeps the held angle, and body 1 moved there gives `ρ` its own,
//!   each within 10⁻¹² rad after a drag off. Controls: a frame that reads the angle back from the dragged landmark; a drag off that puts `ρ`
//!   on `+x`; a Rotate there, or at the exact landmark, that leaves the frame; a Scale or a velocity edit there that
//!   drops it; a body-2 move that drops it; a body-1 move that keeps the held angle.
//! - `constructor_twin`: for a point on each half the marker is drawn at `(θ, π − φ)` (within 0.01 points of the map's
//!   place for it), faint, and the readout's note reads "mirror twin of the system at (θ, π − φ)" with the twin's
//!   angles; the twin is `Π·x`: its point at `(θ, π − φ)` within 10⁻¹², its `L_z` the IC's negated within 10⁻¹²
//!   relative. Controls: a configuration-only twin; a marker at the point off the equator.
//! - `constructor_twin_not_the_drag`: with held `p_y ≠ 0`, the IC set onto the marker's point has an `L_z` off the
//!   negated one by over 10⁻⁶ relative and the readout has no line calling it the twin; with held `p_y = 0`, the same
//!   reaches the twin and the readout says so. Control: a readout that calls a state the twin by its shape alone.
//! - `constructor_twin_no_snap`: a drag passing the marker within 6 points either side puts the point under the
//!   pointer each step (within 0.01 points), never on the marker. Control: a drag that stops at the marker.
//! - `constructor_twin_equator`: on the equator the marker is on the point (within 0.01 points).

use eframe::egui::{self, Event, Modifiers, Pos2};
use engine::contract::view_ui::Window;
use engine::inspector::canonical::{canonical, hopf, Hopf};
use engine::inspector::constructor::{
    self, integrated, n_at, reshape, rho_angle, start, twin, twin_point, HeldFrame, ROUND_TRIP,
};
use engine::inspector::ic_edit::PlainIc;

use super::support::{headless, mock_app, rejects, state};
use crate::app::App;
use crate::headless::Headless;
use crate::side::MockSide;
use crate::windows::inspector::pane_canonical::{
    self, dragged_to, draw_constructor, readout, twin_note, Constructor, SphereMap, TWIN_R,
};
use crate::windows::inspector::{self, pane_ic, State};

const PI: f64 = std::f64::consts::PI;

fn rect() -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(20.0, 30.0), egui::vec2(300.0, 300.0))
}

fn map() -> SphereMap {
    SphereMap::new(rect())
}

/// Masses not summing to 1, a generic triangle, velocities whose Jacobi momenta in the frame `ρ̃` on `+x` have `y`
/// components, the whole moved off the canonical gauge: translated, boosted, turned and scaled.
fn ic0() -> PlainIc {
    let mut ic = PlainIc {
        m: [1.0, 2.0, 3.0],
        r: [[-0.7, 0.1], [0.5, -0.2], [0.1, 0.8]],
        v: [[0.3, 0.25], [-0.1, 0.4], [0.05, -0.35]],
    };
    ic.translate([0.6, -0.4]);
    ic.boost([0.25, 0.15]);
    ic.rotate(0.7, [0.0, 0.0]);
    ic.scale(2.5, [0.0, 0.0]);
    ic
}

/// The Jacobi momenta of `ic` in the frame `ρ̃` on `+x` at `I = 1`: the representative's.
fn held(ic: &PlainIc) -> [f64; 4] {
    let c = canonical(ic).expect("a representative");
    [c.p_rho[0], c.p_rho[1], c.p_lambda[0], c.p_lambda[1]]
}

fn point(ic: &PlainIc) -> Hopf {
    hopf(ic.m, ic.r).expect("a point")
}

fn signed_area(ic: &PlainIc) -> f64 {
    let (a, b) = (
        [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]],
        [ic.r[2][0] - ic.r[0][0], ic.r[2][1] - ic.r[0][1]],
    );
    0.5 * (a[0] * b[1] - a[1] * b[0])
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

fn finite(ic: &PlainIc) -> bool {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.v.iter().flatten())
        .all(|x| x.is_finite())
}

// --- Reach ---------------------------------------------------------------------------------------------------

/// The drag to the map's place for `(θ, φ)` set the IC's point to the one under the pointer, which is the target.
fn check_reach(target: (f64, f64), after: &PlainIc) {
    let map = map();
    let under = map.angles(map.at_angles(target.0, target.1));
    let dt = (under.0 - target.0)
        .abs()
        .min(2.0 * PI - (under.0 - target.0).abs());
    // At a pole every θ is the point.
    let pole = target.1 == 0.0 || target.1 == PI;
    assert!(
        (pole || dt < 1e-5) && (under.1 - target.1).abs() < 1e-5,
        "the pointer's angles {under:?} are not the target {target:?}"
    );
    let miss = dist3(point(after).n, n_at(under.0, under.1));
    println!("reach {target:?}: |n − n_dragged| = {miss:e} (bound {ROUND_TRIP:e})");
    assert!(
        miss <= ROUND_TRIP,
        "the IC's point is {miss:e} from the point dragged to {under:?} (bound {ROUND_TRIP:e})"
    );
}

#[test]
fn constructor_sphere_reach() {
    let ic = ic0();
    let frame = HeldFrame::default();
    let targets = [
        (1.0, 0.6),
        (4.0, 2.5),
        (2.0, 0.0),
        (5.0, PI),
        (2.0, PI / 2.0),
    ];
    let drag = |t: (f64, f64)| {
        dragged_to(&map(), &ic, &frame, map().at_angles(t.0, t.1)).expect("a drag sets the IC")
    };
    for t in targets {
        check_reach(t, &drag(t));
    }
    assert!(
        point(&drag((4.0, 2.5))).n[2] < 0.0,
        "the lower target is in the lower half"
    );
    rejects("a drag clamped to the upper half", || {
        let mut clamped = drag((4.0, 2.5));
        let n = point(&clamped).n;
        clamped = reshape(&clamped, [n[0], n[1], n[2].abs()], &frame).unwrap();
        check_reach((4.0, 2.5), &clamped)
    });
}

/// The drag from `before` flipped the triangle and held the masses, the velocities and the Jacobi momenta.
fn check_flip(before: &PlainIc, after: &PlainIc) {
    assert!(
        signed_area(before) * signed_area(after) < 0.0,
        "the triangle's orientation did not flip: {} then {}",
        signed_area(before),
        signed_area(after)
    );
    assert_eq!(before.m, after.m, "the masses moved");
    let (a, b) = (held(before), held(after));
    let worst = (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
    println!(
        "flip: area {:+.4} then {:+.4}, held Jacobi momenta moved by {worst:e} (bound 1e-12)",
        signed_area(before),
        signed_area(after)
    );
    for k in 0..4 {
        assert!(
            (a[k] - b[k]).abs() <= 1e-12,
            "the held Jacobi momenta moved: {a:?} then {b:?}"
        );
    }
    assert_eq!(before.v, after.v, "a velocity moved");
}

#[test]
fn constructor_sphere_reach_flips() {
    let frame = HeldFrame::default();
    let start_at = reshape(&ic0(), n_at(2.2, 0.9), &frame).unwrap();
    let h = point(&start_at);
    let after = reshape(&start_at, n_at(h.theta, PI - h.phi), &frame).unwrap();
    check_flip(&start_at, &after);
    rejects("a drag that mirrors the held momentum", || {
        let mut mirrored = after;
        for v in &mut mirrored.v {
            v[1] = -v[1];
        }
        check_flip(&start_at, &mirrored)
    });
}

/// The drag from `before` kept `√I`, the angle of `ρ`, the centre of mass and its velocity.
fn check_gauge(before: &PlainIc, after: &PlainIc) {
    let size = before.inertia().sqrt();
    let speed = before.speed_unit();
    println!(
        "gauge: |Δ√I|/√I {:e}, |Δangle ρ| {:e}, |ΔCoM|/√I {:e}, |Δv_COM|/speed {:e} (bounds 1e-12)",
        (after.inertia().sqrt() - size).abs() / size,
        (rho_angle(before).unwrap_or(0.0) - rho_angle(after).unwrap_or(0.0)).abs(),
        dist3(
            [before.centre()[0], before.centre()[1], 0.0],
            [after.centre()[0], after.centre()[1], 0.0]
        ) / size,
        dist3(
            [before.v_com()[0], before.v_com()[1], 0.0],
            [after.v_com()[0], after.v_com()[1], 0.0]
        ) / speed
    );
    assert!(
        (after.inertia().sqrt() - size).abs() <= 1e-12 * size,
        "√I moved: {size} then {}",
        after.inertia().sqrt()
    );
    let (a, b) = (rho_angle(before).unwrap(), rho_angle(after).unwrap());
    assert!((a - b).abs() <= 1e-12, "ρ turned: {a} then {b}");
    let (c, d) = (before.centre(), after.centre());
    assert!(
        (0..2).all(|k| (c[k] - d[k]).abs() <= 1e-12 * size),
        "the centre of mass moved: {c:?} then {d:?}"
    );
    let (u, w) = (before.v_com(), after.v_com());
    assert!(
        (0..2).all(|k| (u[k] - w[k]).abs() <= 1e-12 * speed),
        "the centre of mass's velocity moved: {u:?} then {w:?}"
    );
}

#[test]
fn constructor_sphere_reach_holds_the_gauge() {
    let mut s = State {
        ic: Some(ic0()),
        ..State::default()
    };
    let (mut kept, mut edits) = Default::default();
    for id in ["in_scale", "in_rotate", "in_boost"] {
        inspector::activate(id, &mut s, &mut 0.0, &mut kept, &mut edits);
    }
    let before = s.ic.unwrap();
    let after = reshape(&before, n_at(3.5, 2.1), &s.constructor.frame).unwrap();
    check_gauge(&before, &after);
    rejects(
        "a drag that re-places the IC at I = 1 in the canonical frame",
        || check_gauge(&before, &canonical(&after).unwrap().ic),
    );
}

// --- The press that grabs the point ---------------------------------------------------------------------------

/// The app with the Inspector open on a sample, its pane 1 IC set to `ic`, pane 2 on the sphere.
fn open_on(ic: PlainIc) -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let (sim, _) = state(0.0);
    let sample = crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, sim.horizon.t);
    app.windows.inspector.seed(Some(&sample));
    app.windows.inspector.ic = Some(ic);
    app.windows.inspector.sphere = true;
    for _ in 0..8 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h)
}

fn pane_2(app: &App<MockSide>) -> egui::Rect {
    app.keyboard
        .place_of(inspector::PANE_IDS[1].0)
        .expect("pane 2 placed")
        .rect
}

/// A primary drag from `a` to `b` in steps, then the frames settle.
fn drag(h: &mut Headless, app: &mut App<MockSide>, a: Pos2, b: Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut frames = vec![vec![Event::PointerMoved(a)], vec![button(a, true)]];
    for k in 1..=4 {
        frames.push(vec![Event::PointerMoved(a + (b - a) * (k as f32 / 4.0))]);
    }
    frames.push(vec![button(b, false)]);
    for events in frames {
        let _ = h.frame(app, events);
    }
    for _ in 0..4 {
        let _ = h.frame(app, Vec::new());
    }
}

/// A press near the point moved it to the target; `before` and `after` the IC.
fn check_near(target: (f64, f64), after: &PlainIc) {
    let h = point(after);
    assert!(
        (h.theta - target.0).abs() < 1e-4 && (h.phi - target.1).abs() < 1e-4,
        "the point is at ({}, {}), not the target {target:?}",
        h.theta,
        h.phi
    );
}

/// A press far from the point left the IC as it was and panned the view.
fn check_far(before: &PlainIc, after: &PlainIc, panned: bool) {
    assert_eq!(before, after, "a far press moved the IC");
    assert!(panned, "a far press did not pan the unwrap");
}

#[test]
fn constructor_sphere_reach_press() {
    let ic = ic0();
    let target = (4.2, 2.3);
    let (mut app, mut h) = open_on(ic);
    let rect = pane_2(&app);
    let map = SphereMap::viewed(rect, app.windows.inspector.constructor.view);
    let at = map.at(&point(&ic));
    let orbit = app.windows.inspector.orbit.clone();
    drag(
        &mut h,
        &mut app,
        at + egui::vec2(4.0, 0.0),
        map.at_angles(target.0, target.1),
    );
    let near = app.windows.inspector.ic.unwrap();
    check_near(target, &near);
    assert_ne!(
        app.windows.inspector.orbit, orbit,
        "the engine did not integrate the dragged IC"
    );

    let (mut app, mut h) = open_on(ic);
    let view = app.windows.inspector.constructor.view;
    drag(
        &mut h,
        &mut app,
        at + egui::vec2(20.0, 0.0),
        map.at_angles(target.0, target.1),
    );
    let far = app.windows.inspector.ic.unwrap();
    let panned = app.windows.inspector.constructor.view != view;
    check_far(&ic, &far, panned);

    rejects("a far press that moves the IC", || {
        check_far(&ic, &near, true)
    });
    rejects("a press on the point that pans", || check_near(target, &ic));
}

/// The mock's sim key with a horizon of 10: a march needs one past the escape window.
fn sim() -> engine::contract::sim_config::SimConfig {
    let (mut sim, _) = state(0.0);
    sim.horizon.t = 10.0;
    sim
}

// --- The landmark ---------------------------------------------------------------------------------------------

/// The IC set at the landmark: finite, its integrated state finite, `V₀` and `E₀` `−∞` on their bits where `r₀ = r₁`
/// and finite otherwise, and the run labelled `collision` at `t = 0` within `r_coll`.
fn check_landmark(ic: &PlainIc) {
    assert!(finite(ic), "the IC has a NaN or an infinity: {ic:?}");
    let s = integrated(ic).expect("a state to integrate");
    assert!(
        s.m.iter()
            .chain(s.r.iter().flatten())
            .chain(s.p.iter().flatten())
            .all(|x| x.is_finite()),
        "the integrated state has a NaN: {s:?}"
    );
    let go = start(ic, &sim()).expect("a start");
    if s.r[0] == s.r[1] {
        assert_eq!(
            go.v0.to_bits(),
            f64::NEG_INFINITY.to_bits(),
            "V₀ at r₀ = r₁"
        );
        assert_eq!(
            go.e0.to_bits(),
            f64::NEG_INFINITY.to_bits(),
            "E₀ at r₀ = r₁"
        );
    } else {
        assert!(
            go.v0.is_finite() && go.e0.is_finite(),
            "V₀ {} E₀ {}",
            go.v0,
            go.e0
        );
    }
    assert!(!go.v0.is_nan() && !go.e0.is_nan(), "a NaN in V₀ or E₀");
    assert!(
        go.collision && go.d_min <= go.r_coll,
        "not a collision at t = 0: labelled {}, closest {:e}, r_coll {:e}",
        go.collision,
        go.d_min,
        go.r_coll
    );
}

#[test]
fn constructor_sphere_reach_landmark() {
    let ic = ic0();
    let map = map();
    let at = map.at_angles(PI, PI / 2.0);
    assert_eq!(
        map.angles(at),
        (PI, PI / 2.0),
        "the pointer is on the landmark"
    );
    let landed = dragged_to(&map, &ic, &HeldFrame::default(), at).unwrap();
    let s = integrated(&landed).unwrap();
    let rho = (s.r[1][0] - s.r[0][0]).hypot(s.r[1][1] - s.r[0][1]);
    println!(
        "dragged landmark: |r₁ − r₀| = {rho:e} in the integrated state, r₀ = r₁ {}, V₀ {}, E₀ {}, latent point {:?}",
        s.r[0] == s.r[1],
        pane_canonical::value(start(&landed, &sim()).unwrap().v0),
        pane_canonical::value(start(&landed, &sim()).unwrap().e0),
        landed.latent().is_some()
    );
    check_landmark(&landed);
    let rows = readout(&landed, None);
    assert!(
        rows.iter().any(|(n, _)| *n == "V₀ · E₀"),
        "the readout has no V₀ · E₀: {rows:?}"
    );
    rejects("a drag that refuses the landmark", || check_landmark(&ic));
}

/// The exact landmark's state: `r₀ = r₁`, `V₀` and `E₀` `−∞` on their bits.
fn check_exact((r, v0, e0): ([[f64; 2]; 3], f64, f64)) {
    assert_eq!(r[0], r[1], "r₀ ≠ r₁ at n̂ = (−1, 0, 0)");
    assert_eq!(v0.to_bits(), f64::NEG_INFINITY.to_bits(), "V₀ is {v0}");
    assert_eq!(e0.to_bits(), f64::NEG_INFINITY.to_bits(), "E₀ is {e0}");
}

#[test]
fn constructor_sphere_reach_exact_landmark() {
    let ic = reshape(&ic0(), [-1.0, 0.0, 0.0], &HeldFrame::default()).unwrap();
    let s = integrated(&ic).unwrap();
    let (v0, e0) = constructor::energies(&s);
    check_exact((s.r, v0, e0));
    check_landmark(&ic);
    let shown = readout(&ic, None);
    assert!(
        shown.iter().any(|(_, t)| t.contains("−∞ · −∞")),
        "the readout does not draw −∞: {shown:?}"
    );
    rejects("a finite sentinel for V₀", || {
        check_exact((s.r, -f64::MAX, e0))
    });
}

/// A drag off the landmark put `ρ` back along `angle`, with `√I` and the velocities as `before`.
fn check_frame(angle: f64, before: &PlainIc, off: &PlainIc) {
    let a = rho_angle(off).expect("ρ ≠ 0 off the landmark");
    let turn = (a - angle).rem_euclid(2.0 * PI);
    println!(
        "frame: ρ at {a} against the held {angle}, |Δ√I|/√I {:e}",
        (before.inertia().sqrt() - off.inertia().sqrt()).abs() / before.inertia().sqrt()
    );
    assert!(
        turn.min(2.0 * PI - turn) <= 1e-12,
        "ρ is at {a}, not the held {angle}"
    );
    let (i, j) = (before.inertia().sqrt(), off.inertia().sqrt());
    assert!((i - j).abs() <= 1e-12 * i, "√I jumped: {i} then {j}");
    assert_eq!(before.v, off.v, "the lab-frame momenta jumped");
}

#[test]
fn constructor_sphere_reach_frame() {
    let mut s = State {
        ic: Some(ic0()),
        ..State::default()
    };
    let (mut kept, mut edits) = Default::default();
    s.constructor.frame.observe(&s.ic.unwrap());
    inspector::activate("in_rotate", &mut s, &mut 0.0, &mut kept, &mut edits);
    let rotated = s.ic.unwrap();
    let angle = rho_angle(&rotated).unwrap();
    s.constructor.frame.observe(&rotated);
    let landed = reshape(&rotated, [-1.0, 0.0, 0.0], &s.constructor.frame).unwrap();
    assert_eq!(rho_angle(&landed), None, "ρ̃ = 0 at the exact landmark");
    s.constructor.frame.observe(&landed);
    let off = reshape(&landed, n_at(2.0, 1.2), &s.constructor.frame).unwrap();
    check_frame(angle, &landed, &off);
    check_frame(angle, &rotated, &off);
    rejects("a drag off the landmark that resets ρ to +x", || {
        let reset = reshape(&landed, n_at(2.0, 1.2), &HeldFrame::default()).unwrap();
        check_frame(angle, &landed, &reset)
    });
}

/// One drag of the point as `interact_sphere` runs it: the frame observes the IC, the press takes the IC and its
/// angle, and the motion to `at` is a step from the press.
fn drag_point(c: &mut Constructor, ic: &PlainIc, at: Pos2) -> PlainIc {
    c.frame.observe(ic);
    c.before = Some(*ic);
    c.along = c.frame.of(ic);
    let next = pane_canonical::drag_step(&map(), c, at).expect("a drag sets the IC");
    c.frame.observe(&next);
    next
}

/// The gauge button `id` pressed on `ic` in a state whose constructor is `c`: the IC after it and the constructor.
fn press(id: &str, ic: &PlainIc, c: Constructor) -> (PlainIc, Constructor) {
    let mut s = State {
        ic: Some(*ic),
        constructor: c,
        ..State::default()
    };
    let (mut kept, mut edits) = Default::default();
    inspector::activate(id, &mut s, &mut 0.0, &mut kept, &mut edits);
    (s.ic.unwrap(), s.constructor)
}

/// Rotate pressed on `ic` in a state whose constructor is `c`: the IC turned and the constructor after it.
fn rotate(ic: &PlainIc, c: Constructor) -> (PlainIc, Constructor) {
    press("in_rotate", ic, c)
}

#[test]
fn constructor_sphere_reach_frame_dragged() {
    let mut c = Constructor::default();
    c.frame.observe(&ic0());
    let (rotated, mut c) = rotate(&ic0(), c);
    let angle = rho_angle(&rotated).unwrap();
    let landed = drag_point(&mut c, &rotated, map().at_angles(PI, PI / 2.0));
    let rho = (landed.r[1][0] - landed.r[0][0]).hypot(landed.r[1][1] - landed.r[0][1]);
    println!(
        "dragged landmark: |r₁ − r₀| = {rho:e}, its atan2 {:?} against the held {angle}",
        rho_angle(&landed)
    );
    let at_landmark = c;
    let off_at = map().at_angles(2.0, 1.2);
    let off = drag_point(&mut c, &landed, off_at);
    check_frame(angle, &landed, &off);
    check_frame(angle, &rotated, &off);

    let (turned, mut t) = rotate(&landed, at_landmark);
    let quarter = angle + 15f64.to_radians();
    let off_turned = drag_point(&mut t, &turned, off_at);
    check_frame(quarter, &turned, &off_turned);

    let exact = reshape(&rotated, [-1.0, 0.0, 0.0], &HeldFrame::default()).unwrap();
    let mut e = Constructor::default();
    e.frame.observe(&rotated);
    let (exact_turned, mut e) = rotate(&exact, e);
    check_frame(
        quarter,
        &exact_turned,
        &drag_point(&mut e, &exact_turned, off_at),
    );

    // Scale, Boost and a pane-1 edit of a velocity and a mass at the dragged landmark keep the frame.
    let mut edited = landed;
    edited.v[0][1] += 0.5;
    edited.m[2] *= 1.5;
    let (scaled, sc) = press("in_scale", &landed, at_landmark);
    let (boosted, bc) = press("in_boost", &landed, at_landmark);
    for (name, ic, mut k) in [
        ("Scale", scaled, sc),
        ("Boost", boosted, bc),
        ("a velocity and mass edit", edited, at_landmark),
    ] {
        println!("{name} at the dragged landmark, then a drag off:");
        check_frame(angle, &ic, &drag_point(&mut k, &ic, off_at));
    }
    rejects(
        "a Scale at the dragged landmark that drops the frame",
        || {
            let mut k = sc;
            k.frame.placed = None;
            check_frame(angle, &scaled, &drag_point(&mut k, &scaled, off_at))
        },
    );
    rejects(
        "a velocity edit at the dragged landmark that drops the frame",
        || {
            let mut k = at_landmark;
            k.frame.placed = None;
            check_frame(angle, &edited, &drag_point(&mut k, &edited, off_at))
        },
    );
    // Body 2 moved in pane 1 at the dragged landmark leaves `ρ` rounding alone: the frame is kept. Body 1 moved gives `ρ`
    // a real direction: the frame reads it.
    let moved = |k: usize| {
        let mut ic = landed;
        let at = [ic.r[k][0] + 0.3, ic.r[k][1] - 0.2];
        assert!(pane_ic::apply(&mut ic, pane_ic::Change::Position(k, at)));
        ic
    };
    let (body2, body1) = (moved(2), moved(1));
    println!("body 2 moved at the dragged landmark, then a drag off:");
    check_frame(
        angle,
        &body2,
        &drag_point(&mut { at_landmark }, &body2, off_at),
    );
    let own = rho_angle(&body1).unwrap();
    println!("body 1 moved at the dragged landmark, then a drag off:");
    check_frame(
        own,
        &body1,
        &drag_point(&mut { at_landmark }, &body1, off_at),
    );
    rejects(
        "a body-2 move at the dragged landmark that drops the frame",
        || {
            let mut k = at_landmark;
            k.frame.placed = None;
            check_frame(angle, &body2, &drag_point(&mut k, &body2, off_at))
        },
    );
    rejects(
        "a body-1 move at the dragged landmark that keeps the held angle",
        || {
            check_frame(
                angle,
                &body1,
                &drag_point(&mut { at_landmark }, &body1, off_at),
            )
        },
    );
    rejects(
        "a Rotate at the exact landmark that leaves the angle",
        || {
            let mut k = Constructor::default();
            k.frame.observe(&rotated);
            let mut turned = exact;
            turned.rotate(15f64.to_radians(), exact.centre());
            check_frame(quarter, &turned, &drag_point(&mut k, &turned, off_at))
        },
    );

    rejects(
        "a frame that reads ρ's angle back from the dragged landmark",
        || {
            let mut c = Constructor {
                frame: HeldFrame {
                    angle,
                    placed: None,
                },
                ..Constructor::default()
            };
            check_frame(angle, &landed, &drag_point(&mut c, &landed, off_at))
        },
    );
    rejects(
        "a drag off the dragged landmark that resets ρ to +x",
        || {
            let reset = constructor::reshape_along(&landed, n_at(2.0, 1.2), 0.0).unwrap();
            check_frame(angle, &landed, &reset)
        },
    );
    rejects(
        "a Rotate at the dragged landmark that leaves the frame",
        || {
            let mut c = at_landmark;
            check_frame(quarter, &turned, &drag_point(&mut c, &turned, off_at))
        },
    );
}

// --- The twin -----------------------------------------------------------------------------------------------------

/// The marker drawn on the constructor's sphere: the faint ring of radius [`TWIN_R`].
fn marker(shapes: &[egui::Shape]) -> Option<(Pos2, egui::Color32)> {
    shapes.iter().find_map(|s| match s {
        egui::Shape::Circle(c) if (c.radius - TWIN_R).abs() < 1e-3 => {
            Some((c.center, c.stroke.color))
        }
        _ => None,
    })
}

fn check_marker(ic: &PlainIc, at: Pos2) {
    let h = point(ic);
    let want = map().at_angles(h.theta, PI - h.phi);
    assert!(
        at.distance(want) < 0.01,
        "the marker is at {at:?}, not (θ, π − φ) at {want:?}"
    );
}

/// `t` is `Π·x` of `ic`: its point at `(θ, π − φ)` and its `L_z` the negated one.
fn check_twin(ic: &PlainIc, t: &PlainIc) {
    let (h, g) = (point(ic), point(t));
    assert!(
        (g.theta - h.theta).abs() <= 1e-12 && (g.phi - (PI - h.phi)).abs() <= 1e-12,
        "the twin is at ({}, {}), not (θ, π − φ) of ({}, {})",
        g.theta,
        g.phi,
        h.theta,
        h.phi
    );
    let l = ic.l_z();
    assert!(
        (t.l_z() + l).abs() <= 1e-12 * l.abs(),
        "the twin's L_z is {}, not {}",
        t.l_z(),
        -l
    );
}

#[test]
fn constructor_twin() {
    let frame = HeldFrame::default();
    for phi in [0.8, 2.3] {
        let ic = reshape(&ic0(), n_at(2.0, phi), &frame).unwrap();
        let c = Constructor::default();
        let shapes = super::mock_windows_drawn::painted(|ui| draw_constructor(ui, rect(), &ic, &c));
        let (at, colour) = marker(&shapes).expect("a marker");
        check_marker(&ic, at);
        assert!(colour.a() <= 128, "the marker is not faint: {colour:?}");
        let h = point(&ic);
        let t = twin_point(&h);
        let note = twin_note(&h);
        assert_eq!(
            note,
            format!(
                "mirror twin of the system at ({:.1}°, {:.1}°)",
                h.theta.to_degrees(),
                (PI - h.phi).to_degrees()
            )
        );
        assert!((t.phi - (PI - h.phi)).abs() < 1e-12);
        let rows = readout(&ic, None);
        assert!(rows.iter().any(|(_, r)| *r == note), "no note in {rows:?}");
        assert!(
            rows.iter().any(|(n, _)| *n == "Π·x"),
            "no Π·x readout in {rows:?}"
        );
        check_twin(&ic, &twin(&ic));
        rejects("a configuration-only twin", || {
            let mut half = twin(&ic);
            half.v = ic.v;
            check_twin(&ic, &half)
        });
        rejects("a marker at the point off the equator", || {
            check_marker(&ic, map().at(&h))
        });
    }
}

/// The readout of `after`, set from `before`, does not call it `before`'s twin.
fn check_not_called_twin(rows: &[(&str, String)]) {
    assert!(
        !rows.iter().any(|(_, t)| t.contains("twin of the IC")),
        "the readout calls the dragged state the twin: {rows:?}"
    );
}

#[test]
fn constructor_twin_not_the_drag() {
    let frame = HeldFrame::default();
    let ic = reshape(&ic0(), n_at(2.0, 0.8), &frame).unwrap();
    let m = held(&ic);
    assert!(
        m[1].abs() > 1e-3 && m[3].abs() > 1e-3,
        "held p_y ≠ 0: {m:?}"
    );
    let onto = reshape(&ic, twin_point(&point(&ic)).n, &frame).unwrap();
    let l = ic.l_z();
    println!(
        "not the twin: L_z {} after the drag onto the marker, the negated {}; relative gap {:e} (must exceed 1e-6)",
        onto.l_z(),
        -l,
        (onto.l_z() + l).abs() / l.abs()
    );
    assert!(
        (onto.l_z() + l).abs() > 1e-6 * l.abs(),
        "with held p_y ≠ 0 the drag reached L_z = {}, the negated {}",
        onto.l_z(),
        -l
    );
    let rows = readout(&onto, Some(&ic));
    check_not_called_twin(&rows);
    // The equivariant case: Jacobi momenta along ρ̃, no y-component in that frame, and the same drag is the twin.
    let mut still = ic;
    let along = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let unit = [
        along[0] / along[0].hypot(along[1]),
        along[1] / along[0].hypot(along[1]),
    ];
    still.v = [-0.3, 0.2, 0.1].map(|s| [s * unit[0], s * unit[1]]);
    let q = held(&still);
    assert!(
        q[1].abs() < 1e-12 && q[3].abs() < 1e-12,
        "held p_y = 0: {q:?}"
    );
    let base = reshape(&still, n_at(1.0, 0.7), &frame).unwrap();
    let mirrored = reshape(&base, twin_point(&point(&base)).n, &frame).unwrap();
    let rows = readout(&mirrored, Some(&base));
    assert!(
        rows.iter().any(|(_, t)| t.contains("twin of the IC")),
        "with held p_y = 0 the readout does not call the twin the twin: {rows:?}"
    );
    rejects(
        "a readout that calls a state the twin by its shape alone",
        || {
            let mut rows = readout(&onto, Some(&ic));
            let by_shape = dist3(point(&onto).n, twin_point(&point(&ic)).n) < 1e-9;
            if by_shape {
                rows.push(("drag", "the mirror twin of the IC before it".to_owned()));
            }
            check_not_called_twin(&rows)
        },
    );
}

/// Each step of a drag past the marker put the point under the pointer.
fn check_passes(steps: &[(Pos2, PlainIc)]) {
    let map = map();
    for (at, ic) in steps {
        let drawn = map.at(&point(ic));
        assert!(
            drawn.distance(*at) < 0.01,
            "the point is drawn at {drawn:?}, not under the pointer at {at:?}"
        );
    }
}

#[test]
fn constructor_twin_no_snap() {
    let frame = HeldFrame::default();
    let ic = reshape(&ic0(), n_at(2.0, 0.8), &frame).unwrap();
    let map = map();
    let mark = map.at(&twin_point(&point(&ic)));
    let mut steps = Vec::new();
    let mut now = ic;
    for k in -6..=6 {
        let at = mark + egui::vec2(k as f32, 0.0);
        now = dragged_to(&map, &now, &frame, at).unwrap();
        steps.push((at, now));
    }
    check_passes(&steps);
    rejects("a drag that stops at the marker", || {
        let snapped: Vec<_> = steps
            .iter()
            .map(|(at, ic)| {
                let near = at.distance(mark) <= pane_canonical::HIT;
                let to = if near { mark } else { *at };
                (*at, dragged_to(&map, ic, &frame, to).unwrap())
            })
            .collect();
        check_passes(&snapped)
    });
}

/// The marker of `ic` is on its point.
fn check_on_point(ic: &PlainIc) {
    let h = point(ic);
    let (p, t) = (map().at(&h), map().at(&twin_point(&h)));
    assert!(
        p.distance(t) < 0.01,
        "the marker {t:?} is off the point {p:?}"
    );
}

#[test]
fn constructor_twin_equator() {
    let frame = HeldFrame::default();
    check_on_point(&reshape(&ic0(), n_at(2.0, PI / 2.0), &frame).unwrap());
    rejects("a point off the equator", || {
        check_on_point(&reshape(&ic0(), n_at(2.0, PI / 2.0 + 0.05), &frame).unwrap())
    });
}
