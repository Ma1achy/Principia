//! The blend chart (TASK-M2-90; design § 17.2, § 17.4, § 17.11; R-926 item 3, R-936, R-943, R-944, R-975):
//!
//! - `blend_chart_ends_bitwise`: `s = 0` and `s = 1` are the ends' own pixels bit for bit, through the chart and
//!   through its segment. Control: the ends taken by the block line.
//! - `blend_chart_nests`: a blend's end may be a blend; the outer ends are the inner blend's pixel and the other end's,
//!   and its interior the block line between them; a nested frame's record reads back. Control: the nested end read at
//!   its own `s = 0`.
//! - `blend_chart_navigation_reaches_both_ends`: pan, zoom and turn of a blend are each end's, recursively. Control: a
//!   pan of end `A` alone.
//! - `blend_chart_exposed`: the f64 forward map and decode, as placement and `computeIC` call them. Control: the
//!   decode read against the forward map at another share.
//! - `blend_chart_collision_disc`: a path through the shape sphere's binary collision point gives a small disc of
//!   collisions at `t = 0`, pair and least separation recorded, never blank and never `decode_failed` (R-933).
//!   Control: the disc blanked.
//! - `blend_chart_m01_arm1`, `blend_chart_m01_arm2`: a path whose `M₀₁` dips below `ε_M01` between two valid ends
//!   holds the masses (R-975), with the controls the task names. Control: the blend without the hold.
//! - `blend_saturated_ends`: both ends the evaluator's saturated pixels of the mass simplex, over every pair of them: the hold
//!   applies exactly where the plain blend dips below `ε_M01`. Control: the blend without the hold.
//! - `blend_chart_fold_indicator`: § 17.11's signed fold indicator reads the fold of a blend toward its mirror image
//!   and none on an unfolded blend. Control: the unsigned indicator.
//! - `blend_chart_round_trip`: an end's state rebuilt from its blocks, non-zero momenta, and the blend just off `s = 0`
//!   at end A. Control: the momenta's inverse with the wrong mass ratio.
//! - `blend_chart_tagged_end`: an end tagged with a reason that carries no system blanks the pixel; one that carries
//!   one blends. Control: the tag dropped.
//! - `blend_cover_table`: a blend's coarse cover at 24 × 16 samples is its own decode at each sample's centre,
//!   narrowed and written as the forward table, bit for bit, on one thread and on three. Control: the cover built at
//!   another share.
//! - `blend_cover_blank`: a pixel an end has no state at is masked blank with a zeroed record, and every other pixel is
//!   not; here end A's decode is tagged `M01_TINY` in the left quarter of the addresses, so exactly the first six
//!   columns are blank. Control: a cover that masks nothing.
//! - `blend_chart_held_energy_miss`, `blend_chart_lifted_jump`: measurements, reported, not gates; each asserts only
//!   its fixture, with a control on that.

use engine::contract::sim_config::{Plane, SimConfig, Window};
use engine::path::blend::{
    block_line, fold_indicator, masses_of, state_of, Blend, Blocks, ChartLeaves, End, Flags,
    Forward, LatentLeaves, Leaves, Pixel,
};
use engine::path::flags::{gram, Gram};
use engine::path::{BlendPath, FrameRecord, Map, PathError, Segment, View};
use kernel::canon;
use kernel::chart::invariant::{Invariant, InvariantLK};
use kernel::chart::shape_sphere::{place, ShapeMap, ShapeSphere};
use kernel::chart::Chart as _;
use kernel::decode::degenerate::Degenerate;
use kernel::decode::descriptor;
use kernel::decode::mass::{self, Masses};
use kernel::decode::momentum::Momentum;
use kernel::decode::{energy_norm, Decoded, Ic};
use kernel::detect::collision::CollisionRadius;
use kernel::driver::march::march_detecting;
use kernel::driver::march::WrapperUniforms;
use kernel::driver::nsub_table::{thresholds, NsubConfig};
use kernel::generated::links::Defaults;
use kernel::occupant::kdk::Kdk;
use kernel::payload::{pa_d_min, sd_dmin_pair, sd_state, tm_t_end_step, STATE_COLLISION};
use kernel::physics::energy::energy;
use kernel::physics::pairs::PairGeom;
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

type Latent = LatentLeaves<Defaults>;

// ── Fixtures ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// The skewed latent plane of the path tests.
fn plane_a() -> Plane {
    Plane {
        z0: [0.3, -0.0, 0.1, -0.2, 0.05, 0.0, 0.4, -0.25],
        q1: [0.7, 0.2, -0.0, 0.1, 0.0, 0.0, 0.05, 0.0],
        q2: [0.037, 0.333, 0.111, -0.074, 0.0, 0.037, 0.0, -0.0],
    }
}

/// Another plane, every block moved.
fn plane_b() -> Plane {
    Plane {
        z0: [-0.6, 0.45, -0.3, 0.25, 0.4, -0.15, -0.8, 0.6],
        q1: [0.1, -0.9, 0.2, 0.0, -0.1, 0.05, 0.3, 0.0],
        q2: [0.8, 0.1, 0.0, 0.2, 0.15, 0.0, -0.1, 0.4],
    }
}

fn latent(plane: &Plane) -> View {
    View::latent(sim_of(plane))
}

/// The exponential shape sphere about the collision of bodies 0 and 1, `n₀ = (−1, 0, 0)`, at equal masses from rest.
fn sphere() -> ShapeSphere<f64> {
    ShapeSphere {
        map: ShapeMap::Exponential,
        n0: [-1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.0, 0.0],
        z_mom: [0.0; 4],
    }
}

/// A view of [`sphere`] through `window`.
fn sphere_view(window: Window) -> View {
    let mut sim: SimConfig = sim_of(&plane_a());
    sim.chart.window = window;
    View::kernel(&sphere(), sim).expect("the shape sphere is a registry chart")
}

/// The latent map's and the shape sphere's leaves.
fn leaves() -> (Latent, ChartLeaves<ShapeSphere<f64>, Defaults>) {
    (
        Latent::new(),
        ChartLeaves::new(sphere()).expect("a registry chart"),
    )
}

/// The `n × n` grid of pixel centres.
fn grid(n: usize) -> Vec<[f64; 2]> {
    let c = |i: usize| (i as f64 + 0.5) / n as f64;
    (0..n * n).map(|k| [c(k % n), c(k / n)]).collect()
}

/// A pixel's state; panics on a blank.
fn state(pixel: &Pixel) -> (&Decoded<f64>, Flags) {
    match pixel {
        Pixel::State { decoded, flags } => (decoded, *flags),
        Pixel::Blank(b) => panic!("a blank pixel: {b:?}"),
    }
}

/// A decode's words: `(m, r, p)` and the tag, by bits.
fn words(d: &Decoded<f64>) -> (Vec<u64>, Option<&'static str>) {
    let ic = &d.ic;
    let w =
        ic.m.iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .map(|x| x.to_bits())
            .collect();
    (w, d.degenerate.map(|t| t.name()))
}

// ── blend_chart_ends_bitwise ───────────────────────────────────────────────────────────────────────────────────────
//
// Pass: at every pixel of a 16² grid, the blend at `s = 0` is end A's decode and at `s = 1` end B's, every word and the
// tag; the segment's frames at 0 and 1 are the stored views, by bytes. Reported: how many pixels the block line at
// `s = 1` would have missed, the reason the end rule exists.

/// The pixel the blend shows at `s` at `p`, by the chart's own rule.
fn by_chart(blend: &Blend, s: f64, p: [f64; 2]) -> Pixel {
    blend.at(s).unwrap().decode(&leaves(), p).unwrap()
}

fn check_ends(at: fn(&Blend, f64, [f64; 2]) -> Pixel) {
    let (a, b) = (latent(&plane_a()), latent(&plane_b()));
    let blend = Blend::new(a.clone(), b.clone(), BlendPath::BlockLine, 0.5).unwrap();
    let l = leaves();
    for p in grid(16) {
        let own_a = l.decode(&a, p).unwrap();
        let own_b = l.decode(&b, p).unwrap();
        assert_eq!(
            words(state(&at(&blend, 0.0, p)).0),
            words(&own_a),
            "end A is not bit for bit at {p:?}"
        );
        assert_eq!(
            words(state(&at(&blend, 1.0, p)).0),
            words(&own_b),
            "end B is not bit for bit at {p:?}"
        );
    }
    let seg = Segment::blend(&a, &b, BlendPath::BlockLine);
    assert_eq!(
        seg.frame(0.0).unwrap().bytes(),
        a.bytes(),
        "the segment's frame at 0 is not A"
    );
    assert_eq!(
        seg.frame(1.0).unwrap().bytes(),
        b.bytes(),
        "the segment's frame at 1 is not B"
    );
    assert_eq!(
        seg.frame(-0.0).unwrap().bytes(),
        a.bytes(),
        "the segment's frame at −0 is not A"
    );
}

#[test]
fn blend_chart_ends_bitwise() {
    check_ends(by_chart);
    let (a, b) = (latent(&plane_a()), latent(&plane_b()));
    let l = leaves();
    let pixels = grid(16);
    let missed = pixels
        .iter()
        .filter(|p| {
            let (da, db) = (l.decode(&a, **p).unwrap(), l.decode(&b, **p).unwrap());
            let (line, _) = block_line(&Blocks::of(&da.ic), &Blocks::of(&db.ic), 1.0);
            words(&state_of(&line).0) != words(&db)
        })
        .count();
    println!(
        "blend_chart_ends_bitwise: the block line at s = 1 misses end B's bits on {missed} of {} pixels",
        pixels.len()
    );
}

/// The ends taken by the block line, as a blend with no end rule would.
#[cfg(feature = "controls")]
fn by_line(blend: &Blend, s: f64, p: [f64; 2]) -> Pixel {
    let l = leaves();
    let (da, db) = (
        l.decode(&blend.a, p).unwrap(),
        l.decode(&blend.b, p).unwrap(),
    );
    let (line, _) = block_line(&Blocks::of(&da.ic), &Blocks::of(&db.ic), s);
    Pixel::State {
        decoded: Box::new(state_of(&line).0),
        flags: Flags::default(),
    }
}

negative_control!(
    blend_chart_ends_bitwise,
    "the ends taken by the block line, not selected exactly",
    expected = "is not bit for bit",
    check_ends(by_line)
);

/// End A selected exactly, end B taken by the block line.
#[cfg(feature = "controls")]
fn by_line_at_b(blend: &Blend, s: f64, p: [f64; 2]) -> Pixel {
    match s {
        1.0 => by_line(blend, s, p),
        _ => by_chart(blend, s, p),
    }
}

mod end_b_control {
    use super::*;

    negative_control!(
        blend_chart_ends_bitwise,
        "end B taken by the block line",
        expected = "end B is not bit for bit",
        check_ends(by_line_at_b)
    );
}

// ── blend_chart_nests ──────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: with the inner blend (A, B) at 0.3 the end of an outer blend toward C (the shape sphere), at every pixel of a
// 12² grid the outer at 0 is the inner's pixel and at 1 C's, bit for bit; the outer at 0.5 is the block line between
// those two states, bit for bit; and the outer's frame record reads back to the same bytes.

fn inner() -> Blend {
    Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.3,
    )
    .unwrap()
}

fn sphere_square() -> View {
    sphere_view(Window {
        centre: [0.5, 0.5],
        half: [0.5, 0.5],
    })
}

/// The pixel the nested end shows, by the chart.
fn nested_end(inner: &Blend, p: [f64; 2]) -> Pixel {
    inner.decode(&leaves(), p).unwrap()
}

fn check_nest(end: fn(&Blend, [f64; 2]) -> Pixel) {
    let inner = inner();
    let c = sphere_square();
    let outer = Blend::new(
        View::blend(inner.clone()),
        c.clone(),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    let l = leaves();
    for p in grid(12) {
        let own = end(&inner, p);
        let (own, _) = state(&own);
        let at0 = outer.at(0.0).unwrap().decode(&l, p).unwrap();
        assert_eq!(
            words(state(&at0).0),
            words(own),
            "the nested end's pixel is not the inner blend's at {p:?}"
        );
        let own_c = l.decode(&c, p).unwrap();
        let at1 = outer.at(1.0).unwrap().decode(&l, p).unwrap();
        assert_eq!(
            words(state(&at1).0),
            words(&own_c),
            "end C is not bit for bit at {p:?}"
        );
        let (line, _) = block_line(&Blocks::of(&own.ic), &Blocks::of(&own_c.ic), 0.5);
        let mid = outer.decode(&l, p).unwrap();
        assert_eq!(
            words(state(&mid).0),
            words(&state_of(&line).0),
            "the outer interior is not the block line from the inner blend's state at {p:?}"
        );
    }
    let seg = Segment::blend(&View::blend(inner), &c, BlendPath::BlockLine);
    let record = seg.record(0.5).unwrap();
    let read = FrameRecord::read(&record.to_bytes()).unwrap();
    assert_eq!(
        read.to_bytes(),
        record.to_bytes(),
        "a nested record does not read back"
    );
    assert_eq!(
        read.frame().unwrap().bytes(),
        seg.frame(0.5).unwrap().bytes(),
        "a nested record's frame is not the segment's"
    );
}

#[test]
fn blend_chart_nests() {
    check_nest(nested_end);
}

/// The nested end read at its own `s = 0`, its share ignored.
#[cfg(feature = "controls")]
fn nested_at_zero(inner: &Blend, p: [f64; 2]) -> Pixel {
    inner.at(0.0).unwrap().decode(&leaves(), p).unwrap()
}

negative_control!(
    blend_chart_nests,
    "the nested end read at its own s = 0, its share ignored",
    expected = "the nested end's pixel is not the inner blend's",
    check_nest(nested_at_zero)
);

// ── blend_chart_navigation_reaches_both_ends ───────────────────────────────────────────────────────────────────────
//
// Pass: a pan, a zoom and a turn of a blend of the latent map and the shape sphere, and of a nested blend: each end
// of the edited blend is that edit of the end through the chart-path object, by bytes (a pan after a turn the pan
// turned); at `s = 0` and `s = 1` the edited blend's pixel is the edited end's own, bit for bit; at `s = ½` the panned
// blend's pixel `p` is the unpanned blend's pixel `p + d` to `1e-9` in every word (a pan of the screen, both ends
// moved together); at `s = ½` the turned blend's pixel `p` is the unturned blend's pixel at `R(θ)(p − ½) + ½`, the
// turn computed here, to `1e-9` in every word; the segment's pan of a blend view gives the same blend. Controls, one per
// edit: a pan of end A alone, a zoom of end A alone, a turn the wrong way.

const PAN: (f64, f64) = (0.1, -0.05);
const ZOOM: f64 = 0.75;
const TURN: f64 = 0.4;

/// The three edits under test: pan, zoom and turn.
struct Edits {
    pan: fn(&Blend, f64, f64) -> Blend,
    zoom: fn(&Blend, f64) -> Blend,
    turn: fn(&Blend, f64) -> Blend,
}

/// The blend's own edits.
const OWN: Edits = Edits {
    pan: |b, ds, dt| b.pan(ds, dt).unwrap(),
    zoom: |b, k| b.zoom(k).unwrap(),
    turn: |b, r| b.turned(r).unwrap(),
};

/// Two decodes' words equal to `1e-9` relative.
fn near(x: &Pixel, y: &Pixel, what: &str) {
    let (x, y) = (words(state(x).0).0, words(state(y).0).0);
    for (u, v) in x.iter().zip(&y) {
        let (u, v) = (f64::from_bits(*u), f64::from_bits(*v));
        assert!(
            (u - v).abs() <= 1e-9 * (1.0 + v.abs()),
            "{what}: {u} against {v}"
        );
    }
}

fn rotated([ds, dt]: [f64; 2], turn: f64) -> [f64; 2] {
    let (s, c) = (libm::sin(turn), libm::cos(turn));
    [c * ds - s * dt, s * ds + c * dt]
}

fn pan_view(v: &View, d: [f64; 2]) -> View {
    match &v.map {
        Map::Blend(b) => View::blend(b.pan(d[0], d[1]).unwrap()),
        _ => Segment::pan(v, d[0], d[1]).unwrap().b().clone(),
    }
}

fn check_navigation(edits: &Edits) {
    let pan = edits.pan;
    let l = leaves();
    let a = latent(&plane_a());
    let b = sphere_square();
    let flat = Blend::new(a.clone(), b.clone(), BlendPath::BlockLine, 0.5).unwrap();
    let nested = Blend::new(View::blend(inner()), b.clone(), BlendPath::BlockLine, 0.5).unwrap();
    for blend in [flat, nested] {
        let (ds, dt) = PAN;
        let panned = pan(&blend, ds, dt);
        for (end, view) in [(End::A, &blend.a), (End::B, &blend.b)] {
            assert_eq!(
                panned.end(end).bytes(),
                pan_view(view, [ds, dt]).bytes(),
                "end {end:?} was not panned"
            );
        }
        let zoomed = (edits.zoom)(&blend, ZOOM);
        for (end, view) in [(End::A, &blend.a), (End::B, &blend.b)] {
            let want = match &view.map {
                Map::Blend(inner) => View::blend(inner.zoom(ZOOM).unwrap()),
                _ => Segment::zoom_factor(view, ZOOM).unwrap().b().clone(),
            };
            assert_eq!(
                zoomed.end(end).bytes(),
                want.bytes(),
                "end {end:?} was not zoomed"
            );
        }
        let turned = (edits.turn)(&blend, TURN);
        for p in grid(8) {
            for (s, end) in [(0.0, End::A), (1.0, End::B)] {
                let own = |b: &Blend, q: [f64; 2]| match &b.end(end).map {
                    Map::Blend(inner) => inner.decode(&l, q).unwrap(),
                    _ => Pixel::State {
                        decoded: Box::new(l.decode(b.end(end), q).unwrap()),
                        flags: Flags::default(),
                    },
                };
                for edited in [&panned, &zoomed, &turned] {
                    let shown = edited.at(s).unwrap().decode(&l, p).unwrap();
                    let want = own(edited, edited.address(p));
                    assert_eq!(
                        words(state(&shown).0),
                        words(state(&want).0),
                        "the edited blend at s = {s} is not its edited end at {p:?}"
                    );
                }
            }
            let moved = [p[0] + ds, p[1] + dt];
            near(
                &panned.decode(&l, p).unwrap(),
                &blend.decode(&l, moved).unwrap(),
                &format!("the panned blend's pixel {p:?} is not the blend's pixel {moved:?}"),
            );
            let [x, y] = rotated([p[0] - 0.5, p[1] - 0.5], TURN);
            let under = [0.5 + x, 0.5 + y];
            near(
                &turned.decode(&l, p).unwrap(),
                &blend.decode(&l, under).unwrap(),
                &format!("the turned blend's pixel {p:?} is not the blend's pixel {under:?}"),
            );
        }
        let turned_panned = pan(&turned, ds, dt);
        for (end, view) in [(End::A, &blend.a), (End::B, &blend.b)] {
            assert_eq!(
                turned_panned.end(end).bytes(),
                pan_view(view, rotated([ds, dt], TURN)).bytes(),
                "end {end:?} was not panned along the turned screen"
            );
        }
        let seg = Segment::pan(&View::blend(blend.clone()), ds, dt).unwrap();
        assert_eq!(
            seg.b().bytes(),
            View::blend(blend.pan(ds, dt).unwrap()).bytes(),
            "the segment's pan of a blend view is not the blend's pan"
        );
        assert_eq!(
            seg.frame(0.5).unwrap().bytes(),
            View::blend(blend.pan(0.5 * ds, 0.5 * dt).unwrap()).bytes(),
            "the segment's mid frame is not the blend panned by half"
        );
        let turn = Segment::turn(&View::blend(blend.clone()), TURN).unwrap();
        assert_eq!(
            turn.b().bytes(),
            View::blend(blend.turned(TURN).unwrap()).bytes(),
            "the segment's turn is not the blend's"
        );
    }
    assert_eq!(
        Segment::turn(&a, TURN).unwrap_err(),
        PathError::WrongMap,
        "a turn of a view that is not a blend"
    );
}

#[test]
fn blend_chart_navigation_reaches_both_ends() {
    check_navigation(&OWN);
}

/// A pan of end A alone.
#[cfg(feature = "controls")]
fn pan_a_only(blend: &Blend, ds: f64, dt: f64) -> Blend {
    let a = pan_view(&blend.a, rotated([ds, dt], blend.turn()));
    let mut b = Blend::new(a, blend.b.clone(), blend.path, blend.s()).unwrap();
    if blend.turn() != 0.0 {
        b = b.turned(blend.turn()).unwrap();
    }
    b
}

negative_control!(
    blend_chart_navigation_reaches_both_ends,
    "a pan of end A alone",
    expected = "end B was not panned",
    check_navigation(&Edits {
        pan: pan_a_only,
        ..OWN
    })
);

/// A zoom of end A alone.
#[cfg(feature = "controls")]
fn zoom_a_only(blend: &Blend, k: f64) -> Blend {
    let a = match &blend.a.map {
        Map::Blend(inner) => View::blend(inner.zoom(k).unwrap()),
        _ => Segment::zoom_factor(&blend.a, k).unwrap().b().clone(),
    };
    Blend::new(a, blend.b.clone(), blend.path, blend.s()).unwrap()
}

mod zoom_control {
    use super::*;

    negative_control!(
        blend_chart_navigation_reaches_both_ends,
        "a zoom of end A alone",
        expected = "end B was not zoomed",
        check_navigation(&Edits {
            zoom: zoom_a_only,
            ..OWN
        })
    );
}

mod turn_control {
    use super::*;

    negative_control!(
        blend_chart_navigation_reaches_both_ends,
        "a turn the wrong way",
        expected = "the turned blend's pixel",
        check_navigation(&Edits {
            turn: |b, r| b.turned(-r).unwrap(),
            ..OWN
        })
    );
}

// ── blend_chart_exposed ────────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on a 12² grid at `s = 0.37`, `forward` gives the blocks and `decode` the state built from them, bit for bit;
// the state is canonical (CoM at the origin and at rest, `I = 1`, `ρ̃` on `+x`, each to `1e-12`) and integrates.

fn check_exposed(forward_at: f64) {
    let blend = Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.37,
    )
    .unwrap();
    let probe = blend.at(forward_at).unwrap();
    let l = leaves();
    for p in grid(12) {
        let Forward::Point { blocks, .. } = probe.forward(&l, p).unwrap() else {
            panic!("a blank pixel at {p:?}")
        };
        let pixel = blend.decode(&l, p).unwrap();
        let (decoded, _) = state(&pixel);
        assert_eq!(
            words(decoded),
            words(&state_of(&blocks).0),
            "the decode is not the forward map's state at {p:?}"
        );
        let ic = &decoded.ic;
        let com: Vec<f64> = (0..2)
            .map(|k| (0..3).map(|i| ic.m[i] * ic.r[i][k]).sum())
            .collect();
        let total: Vec<f64> = (0..2).map(|k| (0..3).map(|i| ic.p[i][k]).sum()).collect();
        let inertia: f64 = (0..3)
            .map(|i| ic.m[i] * (ic.r[i][0].powi(2) + ic.r[i][1].powi(2)))
            .sum();
        assert!(
            com.iter().chain(&total).all(|x| x.abs() < 1e-12) && (inertia - 1.0).abs() < 1e-12,
            "the decode is not canonical at {p:?}: {com:?} {total:?} {inertia}"
        );
        let rho_y = ic.r[1][1] - ic.r[0][1];
        assert!(
            rho_y.abs() < 1e-12 && ic.r[1][0] > ic.r[0][0],
            "ρ is not on +x at {p:?}"
        );
        let out = march_detecting::<Kdk, f64>(
            ic,
            &validation::drift::grid::<Kdk, _>(&uniforms()),
            CollisionRadius::from_r_coll(R_COLL),
            false,
            u32::MAX,
        );
        assert!(
            out.r.iter().flatten().all(|x| x.is_finite()),
            "the decode does not integrate"
        );
    }
}

#[test]
fn blend_chart_exposed() {
    check_exposed(0.37);
}

negative_control!(
    blend_chart_exposed,
    "the decode read against the forward map at another share",
    expected = "the decode is not the forward map's state",
    check_exposed(0.38)
);

// ── blend_chart_round_trip ──────────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on a 12² grid of both latent planes, whose momenta are not zero (at least one end word above 0.05 in size),
// every word of the state rebuilt from an end's blocks is the end's own to `1e-12·(1 + |x|)`; and the blend at
// `s = 10⁻¹²` is end A's state to `1e-9·(1 + |x|)` (continuous at the end). Control: the momenta's inverse taken with
// `m₀/M₀₁` in place of `m₁/M₀₁`.

/// An end's blocks with the momenta inverted with `m₀/M₀₁` in place of `m₁/M₀₁`.
#[cfg(feature = "controls")]
fn swapped_blocks(ic: &Ic<f64>) -> Blocks {
    let mut b = Blocks::of(ic);
    let w0 = ic.m[0] / mass::from_masses(ic.m).m01;
    let p2 = ic.p[2];
    b.p_rho = [ic.p[1][0] + w0 * p2[0], ic.p[1][1] + w0 * p2[1]];
    b
}

fn check_round_trip(blocks_of: fn(&Ic<f64>) -> Blocks) {
    let l = leaves();
    let (a, b) = (latent(&plane_a()), latent(&plane_b()));
    let blend = Blend::new(a.clone(), b.clone(), BlendPath::BlockLine, 1e-12).unwrap();
    let mut largest = 0.0_f64;
    for p in grid(12) {
        for end in [&a, &b] {
            let own = l.decode(end, p).unwrap();
            largest = own
                .ic
                .p
                .iter()
                .flatten()
                .fold(largest, |m, x| m.max(x.abs()));
            let back = state_of(&blocks_of(&own.ic)).0;
            for (u, v) in words(&back).0.iter().zip(&words(&own).0) {
                let (u, v) = (f64::from_bits(*u), f64::from_bits(*v));
                assert!(
                    (u - v).abs() <= 1e-12 * (1.0 + v.abs()),
                    "the round trip misses at {p:?}: {u} against {v}"
                );
            }
        }
        let own = Pixel::State {
            decoded: Box::new(l.decode(&a, p).unwrap()),
            flags: Flags::default(),
        };
        near(
            &blend.decode(&l, p).unwrap(),
            &own,
            &format!("the blend at s = 1e-12 is not end A at {p:?}"),
        );
    }
    assert!(
        largest > 0.05,
        "the fixture's momenta are too small: {largest}"
    );
}

#[test]
fn blend_chart_round_trip() {
    check_round_trip(Blocks::of);
}

negative_control!(
    blend_chart_round_trip,
    "the momenta's inverse taken with m₀/M₀₁ in place of m₁/M₀₁",
    expected = "the round trip misses",
    check_round_trip(swapped_blocks)
);

// ── blend_chart_tagged_end ─────────────────────────────────────────────────────────────────────────────────────────
//
// Pass (§ 17.11's table): with end A's decode tagged by each of the decoder's five reasons in turn, its momenta not 0,
// the pixel at `s = ½` is blank for `M01_TINY` and `NO_QUALIFYING_SEED` and a state for `ENERGY_INFEASIBLE`,
// `ENERGY_UNSCALABLE` and `INVARIANT_INFEASIBLE` (its rigid-rotation arm). On the invariant `(L_z, K)` chart itself:
// end A past the overflow edge, `t = 3·10²⁰⁵`, decodes `INVARIANT_INFEASIBLE` with every momentum 0 and the pixel is
// blank; end A past `L_max`, `s = 1.5`, decodes `INVARIANT_INFEASIBLE` with momenta and the pixel is a state. Control:
// the tag dropped on its way into the blend.

/// The latent map's leaves with end A's decode (its plane's `z₀[0]` is plane A's) tagged `tag`.
struct Tagged {
    tag: Degenerate,
    keep: bool,
}

impl Leaves for Tagged {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = Latent::new().decode(view, p)?;
        if self.keep && view.sim.plane.z0 == plane_a().z0 {
            d.degenerate = Some(self.tag);
        }
        Ok(d)
    }
}

fn check_tagged(keep: bool) {
    let blend = Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    for tag in kernel::decode::degenerate::ALL {
        let pixel = blend.decode(&Tagged { tag, keep }, [0.5, 0.5]).unwrap();
        let blank = matches!(tag, Degenerate::M01Tiny | Degenerate::NoQualifyingSeed);
        assert_eq!(
            matches!(pixel, Pixel::Blank(_)),
            blank,
            "an end tagged {} gives {pixel:?}",
            tag.name()
        );
    }
}

/// The invariant `(L_z, K)` chart at its defaults: the configuration and masses frozen at 0, `K_max = 1`, `γ_K = 3/2`.
fn invariant() -> InvariantLK<f64> {
    InvariantLK(Invariant {
        z_cfg: [0.0, 0.0],
        z_mass: [0.0, 0.0],
        k_max: 1.0,
        gamma_k: 1.5,
    })
}

/// The invariant chart's leaves, with its tag kept or dropped.
struct InvariantLeaves {
    chart: ChartLeaves<InvariantLK<f64>, Defaults>,
    keep: bool,
}

impl Leaves for InvariantLeaves {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = match self.chart.decode(view, p) {
            Err(PathError::WrongMap) => Latent::new().decode(view, p)?,
            other => other?,
        };
        if !self.keep {
            d.degenerate = None;
        }
        Ok(d)
    }
}

/// The pixel at `s = ½` of the blend from the invariant chart's view centred at the chart point `centre` to plane B.
fn invariant_mid(centre: [f64; 2], keep: bool) -> (Decoded<f64>, Pixel) {
    let mut sim = sim_of(&plane_a());
    sim.chart.window = Window {
        centre,
        half: [1e-3, 1e-3],
    };
    let a = View::kernel(&invariant(), sim).expect("a registry chart");
    let leaves = InvariantLeaves {
        chart: ChartLeaves::new(invariant()).unwrap(),
        keep: true,
    };
    let own = leaves.decode(&a, [0.5, 0.5]).unwrap();
    let blend = Blend::new(a, latent(&plane_b()), BlendPath::BlockLine, 0.5).unwrap();
    let pixel = blend
        .decode(&InvariantLeaves { keep, ..leaves }, [0.5, 0.5])
        .unwrap();
    (own, pixel)
}

fn check_invariant_arms(keep: bool) {
    let (own, pixel) = invariant_mid([0.5, 3e205], keep);
    assert_eq!(
        own.degenerate,
        Some(Degenerate::InvariantInfeasible),
        "the fixture is not tagged"
    );
    assert!(
        own.ic.p.iter().flatten().all(|x| *x == 0.0),
        "the overflow arm has momenta"
    );
    assert!(
        matches!(pixel, Pixel::Blank(_)),
        "the overflow arm blends: {pixel:?}"
    );
    let (own, pixel) = invariant_mid([1.5, 0.1], keep);
    assert_eq!(
        own.degenerate,
        Some(Degenerate::InvariantInfeasible),
        "the rotation fixture is not tagged"
    );
    assert!(
        own.ic.p.iter().flatten().any(|x| *x != 0.0),
        "the rotation arm has no momenta"
    );
    assert!(
        matches!(pixel, Pixel::State { .. }),
        "the rotation arm is blank"
    );
}

#[test]
fn blend_chart_tagged_end() {
    check_tagged(true);
    check_invariant_arms(true);
}

mod invariant_control {
    use super::*;

    negative_control!(
        blend_chart_tagged_end,
        "the invariant chart's tag dropped on its way into the blend",
        expected = "the overflow arm blends",
        check_invariant_arms(false)
    );
}

negative_control!(
    blend_chart_tagged_end,
    "the tag dropped on its way into the blend",
    expected = "an end tagged M01_TINY gives",
    check_tagged(false)
);

// ── path_retime ────────────────────────────────────────────────────────────────────────────────────────────────────
//
// The table `g` (design § 17.9) on the saturated fixture, arm 1's masses at `L = 60` (`Direct`: every probe the same
// system): the masses blend in `μ`, and where `M₀₁` dips below `ε_M01` the hold lifts the light pair, so the picture
// moves slower there and faster at the ends of the hold than elsewhere.
// Criteria, written before the run:
// - the table is pinned, `g(0) = 0` and `g(1) = 1` exactly, monotone, and the same bytes (hash) twice;
// - the fixture is saturated: without the table the speed spread, the largest chord over the median of the 32
//   chords between consecutive shares, is above 1.25;
// - with the table, read at `s = g(j/32)`, the spread is at most 1.25;
// - easing and `g` change no frame's content: the re-timed segment's frame at `x` is the plain segment's frame at
//   `g(x)`, bit for bit; its ends are the stored views;
// - the record of a re-timed frame holds the eased `x` and the table's hash; it reads back to the same bytes through the
//   decoder, a changed hash is refused, and without the decoder it is refused;
// - a segment that is not the blend's, carrying a table, refuses to be shown.

const SPREAD: f64 = 1.25;

fn saturated() -> (Direct, Segment) {
    let leaves = arm1(60.0);
    let (a, b) = direct_ends();
    (leaves, Segment::blend(&a, &b, BlendPath::BlockLine))
}

/// The speed spread of `seg`'s frames at its table's `g(j/32)`, or at `j/32` where it has none.
fn spread_of(seg: &Segment, leaves: &Direct) -> f64 {
    let steps = engine::path::KNOTS - 1;
    let s: Vec<f64> = (0..=steps)
        .map(|j| {
            let x = j as f64 / steps as f64;
            seg.timing().retime.as_ref().map_or(x, |t| t.g(x))
        })
        .collect();
    let chords =
        engine::path::chord_lengths(seg.a(), seg.b(), BlendPath::BlockLine, None, leaves, &s)
            .unwrap();
    engine::path::spread(&chords)
}

fn check_retime(on: bool) {
    let (leaves, plain) = saturated();
    let before = spread_of(&plain, &leaves);
    println!("path_retime: spread without the table {before:.4}");
    assert!(
        before > SPREAD,
        "the fixture is not saturated: spread {before}"
    );
    let seg = match on {
        true => plain.clone().retimed(&leaves).unwrap(),
        false => plain.clone(),
    };
    let after = spread_of(&seg, &leaves);
    println!("path_retime: spread with the table {after:.4}");
    assert!(
        after <= SPREAD,
        "the spread {after} exceeds {SPREAD}: the table is off or does not flatten the speed"
    );
    if let Some(table) = &seg.timing().retime {
        assert_eq!(table.g(0.0), 0.0);
        assert_eq!(table.g(1.0), 1.0);
        let mut last = 0.0;
        for k in 0..=1000 {
            let g = table.g(k as f64 / 1000.0);
            assert!(g >= last, "g is not monotone at {k}/1000");
            last = g;
        }
        let again = plain.clone().retimed(&leaves).unwrap();
        assert_eq!(
            again.timing().retime.as_ref().map(|t| t.hash()),
            Some(table.hash()),
            "the table is not a pure function of the ends"
        );
    }
}

#[test]
fn path_retime() {
    check_retime(true);
    let (leaves, plain) = saturated();
    let seg = plain.clone().retimed(&leaves).unwrap();
    let table = seg.timing().retime.clone().unwrap();
    for x in [0.0, 0.1, 0.37, 0.5, 0.9, 1.0] {
        assert_eq!(
            seg.at_eased(x).unwrap().bytes(),
            plain.frame(table.g(x)).unwrap().bytes(),
            "the table changed a frame's content at {x}"
        );
    }
    assert_eq!(seg.at(0.0).unwrap().bytes(), seg.a().bytes());
    assert_eq!(seg.at(1.0).unwrap().bytes(), seg.b().bytes());
    let record = seg.record(0.37).unwrap();
    assert_eq!(record.retime_hash, Some(table.hash()));
    let read = FrameRecord::read(&record.to_bytes()).unwrap();
    assert_eq!(
        read.frame_with(&leaves).unwrap().bytes(),
        seg.at_eased(0.37).unwrap().bytes(),
        "the record does not re-render the frame"
    );
    assert!(
        matches!(read.frame(), Err(PathError::Refused(_))),
        "a re-timed record is read without the decoder"
    );
    let mut tampered = read.clone();
    tampered.retime_hash = Some(table.hash() ^ 1);
    assert_eq!(tampered.frame_with(&leaves), Err(PathError::Rebuilt));
    let pan = Segment::pan(&latent(&plane_a()), 0.25, 0.0)
        .unwrap()
        .with_timing(engine::path::Timing {
            retime: Some(table),
            ..Default::default()
        });
    assert!(
        matches!(pan.at(0.5), Err(PathError::Refused(_))),
        "a table on a pan is shown"
    );
    assert!(matches!(
        Segment::pan(&latent(&plane_a()), 0.25, 0.0)
            .unwrap()
            .retimed(&leaves),
        Err(PathError::Refused(_))
    ));
}

negative_control!(
    path_retime,
    "the table off",
    expected = "exceeds 1.25",
    check_retime(false)
);

// ── path_gram_flags ────────────────────────────────────────────────────────────────────────────────────────────────
//
// § 17.11's Gram flag on the probe grid (`engine::path::flags`), `degenerate` where a probe's area is below 10⁻³ of the
// median or above 10³ of it, and `seam` where the share outside the band jumps between two knots. Criteria, written
// before the run:
// - a healthy frame, the block line between the two skewed planes at `s = ½`, is not `degenerate`;
// - the vortex, the shape sphere's windows `½` and `(1 + π)/2` in `u`, half-width 10⁻³, whose centre pixels are
//   antipodal, is `degenerate` at `s = ½` by its upper arm: some probe's area above 10³ of the median;
// - a frame whose map is constant over the window (both planes without a basis) is `degenerate` by its lower arm;
// - along the vortex path the end knots are not `degenerate`, every interior knot is, and a `seam` stands at the first
//   interior knot and at the last knot.
// The vortex's reach is a fixture's parameter, not the flag's: the largest area over the median is 8.0·10² at a
// half-width of 10⁻³ (inside the band, not flagged), 1.6·10⁴ at 10⁻⁴ and 1.8·10⁸ at 10⁻⁶ (the 16² grid's nearest probe
// is a fixed share of the window from the tie, so the ratio goes as the inverse half-width).
// The pair-map rows of § 17.14's line are the retired arms'; a linear pair-map blend and its bend are not built.

fn vortex_ends() -> (View, View) {
    let half = [1e-4, 1e-4];
    let a = sphere_view(Window {
        centre: [0.5, 0.5],
        half,
    });
    let b = sphere_view(Window {
        centre: [(1.0 + core::f64::consts::PI) / 2.0, 0.5],
        half,
    });
    (a, b)
}

fn check_gram(degenerate: fn(&Gram) -> bool) {
    let l = leaves();
    let healthy = Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    let g = gram(&healthy, &l).unwrap();
    println!(
        "path_gram_flags: healthy median {:.3e}, low {}, high {}",
        g.median, g.low, g.high
    );
    assert!(!degenerate(&g), "a healthy frame is flagged degenerate");
    let (a, b) = vortex_ends();
    let vortex = Blend::new(a.clone(), b.clone(), BlendPath::BlockLine, 0.5).unwrap();
    let g = gram(&vortex, &l).unwrap();
    println!(
        "path_gram_flags: vortex median {:.3e}, low {}, high {}, ties {}",
        g.median, g.low, g.high, g.ties
    );
    assert!(
        degenerate(&g) && g.high > 0,
        "the vortex frame is not flagged degenerate by its upper arm"
    );
    let flat = |plane: Plane| Plane {
        q1: [0.0; 8],
        q2: [0.0; 8],
        ..plane
    };
    let collapse = Blend::new(
        latent(&flat(plane_a())),
        latent(&flat(plane_b())),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    let g = gram(&collapse, &l).unwrap();
    assert!(
        degenerate(&g) && g.low > 0,
        "the collapsed frame is not flagged degenerate by its lower arm"
    );
    let along = engine::path::flags::along(&a, &b, BlendPath::BlockLine, None, &l).unwrap();
    println!(
        "path_gram_flags: along the vortex path, outside shares {:?}",
        along
            .iter()
            .map(|f| (f.outside * 1000.0).round() / 1000.0)
            .collect::<Vec<_>>()
    );
    let last = along.len() - 1;
    assert!(
        !along[0].degenerate && !along[last].degenerate,
        "an end is degenerate"
    );
    assert!(
        along[1..last].iter().all(|f| f.degenerate),
        "an interior knot of the vortex path is not degenerate"
    );
    assert!(
        along[1].seam && along[last].seam && !along[2].seam,
        "the seams are not at the first interior knot and the last"
    );
}

#[test]
fn path_gram_flags() {
    check_gram(Gram::degenerate);
}

negative_control!(
    path_gram_flags,
    "the flag removed",
    expected = "is not flagged degenerate",
    check_gram(|_| false)
);

negative_control!(
    path_gram_flags_healthy,
    "a flag that is always set",
    expected = "a healthy frame is flagged degenerate",
    check_gram(|_| true)
);

// ── path_hold_table ────────────────────────────────────────────────────────────────────────────────────────────────
//
// § 17.11's table of held quantities mid-morph, `engine::path::plan::mid_morph`, and the planner's row. The block line runs
// no hold on the blend, so on it a frame claims no held value except `I = 1`. Criteria, written before the run:
// - the same `E*` at both ends and different targets, both on, are `Unclaimed` on the block line (and `Held` and
//   `Eased` on a path that holds, the table's own rows); a value held by construction at both ends likewise;
// - on at one end only, and forbidden at either end, are `Off`, labelled `hold off mid-path`, on every path;
// - `I = 1` at every probe of frames `s = ¼, ½, ¾` to 10⁻¹²;
// - the planner's row of a block line carries the morph flag, and of a plane rotation and a per-field segment none, and
//   the hold label appears in the row exactly where the table gives it.

fn check_hold_table(path_holds: bool) {
    use engine::chart_authoring::registry::Hold;
    use engine::path::plan::{mid_morph, EndHold::*, MidMorph};
    let claimed = |m: MidMorph| matches!(m, MidMorph::Held | MidMorph::Eased { .. });
    let on = |x| On(Hold::E, x);
    for (a, b, what) in [
        (on(-0.1), on(-0.1), "the same E* at both ends"),
        (on(-0.1), on(-0.3), "different targets, both on"),
        (
            ByConstruction,
            ByConstruction,
            "held by construction at both",
        ),
    ] {
        assert!(
            !claimed(mid_morph(a, b, path_holds)),
            "{what}: the block line claims a held value"
        );
    }
    for (a, b, what) in [
        (on(-0.1), Off, "on at A only"),
        (Off, on(-0.1), "on at B only"),
        (Forbidden(Hold::E), on(-0.1), "forbidden at A"),
        (on(-0.1), Forbidden(Hold::E), "forbidden at B"),
        (on(-0.1), On(Hold::Lz, 0.2), "two different quantities"),
        (ByConstruction, Off, "held by construction at one end"),
    ] {
        let m = mid_morph(a, b, path_holds);
        assert_eq!(m, MidMorph::Off, "{what} is not Off");
        assert_eq!(m.label(), Some("hold off mid-path"), "{what} has no label");
    }
    assert_eq!(mid_morph(Off, Off, path_holds), MidMorph::Nothing);
}

fn check_inertia() {
    let l = leaves();
    let blend = Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    for s in [0.25, 0.5, 0.75] {
        for p in grid(16) {
            let pixel = blend.at(s).unwrap().decode(&l, p).unwrap();
            let ic = &state(&pixel).0.ic;
            let inertia = kernel::canon::inertia(ic.m, ic.r);
            assert!(
                (inertia - 1.0).abs() <= 1e-12,
                "I = {inertia} at s = {s}, {p:?}"
            );
        }
    }
}

#[test]
fn path_hold_table() {
    use engine::chart_authoring::registry::Hold;
    use engine::path::plan::{self, mid_morph, EndHold, MidMorph, Named};
    check_hold_table(false);
    check_inertia();
    // The table's own rows, on a path that holds.
    let on = |x| EndHold::On(Hold::E, x);
    assert_eq!(mid_morph(on(-0.1), on(-0.1), true), MidMorph::Held);
    assert_eq!(
        mid_morph(on(-0.1), on(-0.3), true),
        MidMorph::Eased {
            from: -0.1,
            to: -0.3
        }
    );
    assert_eq!(
        mid_morph(EndHold::ByConstruction, EndHold::ByConstruction, true),
        MidMorph::Held
    );
    // The planner's row.
    let (a, b) = (latent(&plane_a()), latent(&plane_b()));
    let moved = Segment::pan(&a, 0.1, 0.0).unwrap().b().clone();
    let other = sphere_view(Window::SQUARE);
    for (x, y, arm) in [
        (&a, &other, Named::BlockLine),
        (&a, &b, Named::PlaneRotation),
        (&a, &moved, Named::PlaneRotation),
    ] {
        let row = plan::row(x, y, EndHold::Off, EndHold::Off);
        assert_eq!(row.arm, arm);
        assert_eq!(
            row.flags.contains(&plan::MORPH_FLAG),
            arm == Named::BlockLine,
            "the morph flag of {arm:?}"
        );
        assert!(!row.flags.contains(&plan::HOLD_OFF_MID_PATH));
    }
    let row = plan::row(&a, &other, on(-0.1), EndHold::Off);
    assert!(row.flags.contains(&plan::HOLD_OFF_MID_PATH));
    let row = plan::row(&a, &other, on(-0.1), on(-0.1));
    assert!(!row.flags.contains(&plan::HOLD_OFF_MID_PATH));
}

negative_control!(
    path_hold_table,
    "the step before the blend: a held value claimed on the block line",
    expected = "the block line claims a held value",
    check_hold_table(true)
);

// ── path_blank_ends ────────────────────────────────────────────────────────────────────────────────────────────────
//
// § 17.11's "blank or forbidden at an end" and "tagged at an end", on the pixel `(½, ½)`. Criteria, written before the
// run, for every decoder tag on either end and for an end whose decode is not finite:
// - an end with no state (non-finite, `M01_TINY`, `NO_QUALIFYING_SEED`) leaves the pixel blank at `s = 10⁻⁹`, `½` and
//   `1 − 10⁻⁹`;
// - an end tagged `ENERGY_UNSCALABLE`, `ENERGY_INFEASIBLE` or `INVARIANT_INFEASIBLE` with momenta blends, and the frame
//   at `s → 0` converges on the frame at `s = 0` (and at `1 − s` on `s = 1` for end B): the blocks at `10⁻⁹` of the way
//   are within 10⁻⁶ of the end's own pixel's, the state the end chart draws.
// The control blends the tagged decode's raw output (momenta zeroed, as a tag would drop them) where the end chart
// draws the real state.

/// The latent leaves, with end `end`'s decode tagged `tag`; `raw` zeroes its momenta in the decode the blend reads, not
/// in the pixel the end draws (`draws`).
struct TaggedEnd {
    tag: Option<Degenerate>,
    end: End,
    raw: bool,
    draws: bool,
    nonfinite: bool,
}

impl TaggedEnd {
    fn is_end(&self, view: &View) -> bool {
        let z0 = match self.end {
            End::A => plane_a().z0,
            End::B => plane_b().z0,
        };
        view.sim.plane.z0 == z0
    }
}

impl Leaves for TaggedEnd {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = Latent::new().decode(view, p)?;
        if self.is_end(view) {
            d.degenerate = self.tag;
            if self.nonfinite {
                d.ic.r[0][0] = f64::NAN;
            }
            if self.raw && !self.draws {
                d.ic.p = [[0.0; 2]; 3];
            }
        }
        Ok(d)
    }
}

fn blocks_of(pixel: &Pixel) -> [f64; 9] {
    Blocks::of(&state(pixel).0.ic).vector()
}

fn check_blank_ends(raw: bool) {
    let p = [0.5, 0.5];
    let near = 1e-9;
    let honest = Latent::new();
    for end in [End::A, End::B] {
        let (blend, own_of) = (
            Blend::new(
                latent(&plane_a()),
                latent(&plane_b()),
                BlendPath::BlockLine,
                0.5,
            )
            .unwrap(),
            |e: End| honest.decode(blend_end(e), p).unwrap(),
        );
        let drawn = blocks_of(&Pixel::State {
            decoded: Box::new(own_of(end)),
            flags: Flags::default(),
        });
        let s_near = match end {
            End::A => near,
            End::B => 1.0 - near,
        };
        for tag in std::iter::once(None).chain(kernel::decode::degenerate::ALL.map(Some)) {
            let leaves = TaggedEnd {
                tag,
                end,
                raw,
                draws: false,
                nonfinite: false,
            };
            let blank = matches!(
                tag,
                Some(Degenerate::M01Tiny | Degenerate::NoQualifyingSeed)
            );
            let name = tag.map_or("untagged", |t| t.name());
            for s in [near, 0.5, 1.0 - near] {
                let pixel = blend.at(s).unwrap().decode(&leaves, p).unwrap();
                assert_eq!(
                    matches!(pixel, Pixel::Blank(_)),
                    blank,
                    "end {end:?} tagged {name} at s = {s}: {pixel:?}"
                );
            }
            if !blank {
                let pixel = blend.at(s_near).unwrap().decode(&leaves, p).unwrap();
                let y = blocks_of(&pixel);
                let miss = y
                    .iter()
                    .zip(&drawn)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max);
                assert!(
                    miss <= 1e-6,
                    "end {end:?} tagged {name}: the frame at s = {s_near} misses the end's own pixel by {miss:e}"
                );
            }
        }
        let leaves = TaggedEnd {
            tag: None,
            end,
            raw: false,
            draws: false,
            nonfinite: true,
        };
        for s in [near, 0.5, 1.0 - near] {
            let pixel = blend.at(s).unwrap().decode(&leaves, p).unwrap();
            assert!(
                matches!(pixel, Pixel::Blank(_)),
                "end {end:?} not finite at s = {s}: {pixel:?}"
            );
        }
    }
}

fn blend_end(e: End) -> &'static View {
    use std::sync::OnceLock;
    static ENDS: OnceLock<(View, View)> = OnceLock::new();
    let ends = ENDS.get_or_init(|| (latent(&plane_a()), latent(&plane_b())));
    match e {
        End::A => &ends.0,
        End::B => &ends.1,
    }
}

#[test]
fn path_blank_ends() {
    check_blank_ends(false);
}

negative_control!(
    path_blank_ends,
    "the tagged decode's raw output blended where the end chart draws another state",
    expected = "misses the end's own pixel",
    check_blank_ends(true)
);

// ── path_small_step ────────────────────────────────────────────────────────────────────────────────────────────────
//
// A small step in `s` is a small step in the picture (§ 17.14). The gauge-free `‖ΔY‖` of the decoded blocks between
// `s` and `s + ds`, `ds = 1/64`, at every probe of the 16² grid, is at most `L·ds`, `L = √(Δμ² + θ² + Δp²)` from the
// pixel's two ends (`θ = atan2(‖w‖, n̂_A·n̂_B)`, the arm's own speed, a chord never longer than its arc), to a relative
// 10⁻⁹, away from the declared seams: a probe flagged `antipodal_tie` or `m01_held` at either share. Fixtures,
// criteria written before the run:
// - the two skewed planes: no probe exceeds `L·ds`;
// - a rest end (momenta 0, tagged `ENERGY_UNSCALABLE`): the same, and at `s = 10⁻⁶` the frame is within `2·10⁻⁶·L` of
//   end A's own pixel (the rest end's momenta blend as `s·p_B`, continuous);
// - across an end's feasibility boundary, a pair of neighbouring probes whose end-A decodes differ in momenta (the
//   just-feasible one at `η ≈ 0`, the tagged one keeping them): the jump between the pair at `s` is within 5% of
//   `(1 − s)` of the end's own jump, for `s = ⅛, ½, ⅞`, a seam the tags declare (the pair's tags differ).
// The controls: a frame with an undeclared seam (a step in `μ₁` from `s = ½`), a rest end's frame at `10⁻⁶` read as end
// B's (the other end substituted), and the feasibility pair with its tags dropped so the seam is undeclared.

type Frame = fn(&Blend, &dyn Leaves, f64, [f64; 2]) -> (Pixel, [f64; 9]);

fn shown(blend: &Blend, leaves: &dyn Leaves, s: f64, p: [f64; 2]) -> (Pixel, [f64; 9]) {
    let pixel = blend.at(s).unwrap().decode(&DynLeaves(leaves), p).unwrap();
    let y = match &pixel {
        Pixel::State { decoded, .. } => Blocks::of(&decoded.ic).vector(),
        Pixel::Blank(b) => panic!("blank at {p:?}: {b:?}"),
    };
    (pixel, y)
}

/// A step in `μ₁` from `s = ½`: a frame with an undeclared seam.
#[cfg(feature = "controls")]
fn seamed(blend: &Blend, leaves: &dyn Leaves, s: f64, p: [f64; 2]) -> (Pixel, [f64; 9]) {
    let (pixel, mut y) = shown(blend, leaves, s, p);
    if s >= 0.5 {
        y[0] += 0.3;
    }
    (pixel, y)
}

/// A `&dyn Leaves` as a `Leaves`.
struct DynLeaves<'a>(&'a dyn Leaves);

impl Leaves for DynLeaves<'_> {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        self.0.decode(view, p)
    }
}

/// The arm's speed at a pixel from its two ends' blocks.
fn speed(a: &[f64; 9], b: &[f64; 9]) -> f64 {
    let dot = a[2] * b[2] + a[3] * b[3] + a[4] * b[4];
    let w: [f64; 3] = std::array::from_fn(|i| b[2 + i] - dot * a[2 + i]);
    let theta = libm::atan2(w.iter().map(|x| x * x).sum::<f64>().sqrt(), dot);
    let rest: f64 = [0, 1, 5, 6, 7, 8]
        .iter()
        .map(|k| (b[*k] - a[*k]).powi(2))
        .sum();
    (rest + theta * theta).sqrt()
}

fn check_steps(leaves: &dyn Leaves, frame: Frame) {
    let blend = Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    let ds = 1.0 / 64.0;
    let mut worst = 0.0_f64;
    let mut declared = 0;
    for p in grid(16) {
        let ya = blocks_of(
            &blend
                .at(0.0)
                .unwrap()
                .decode(&DynLeaves(leaves), p)
                .unwrap(),
        );
        let yb = blocks_of(
            &blend
                .at(1.0)
                .unwrap()
                .decode(&DynLeaves(leaves), p)
                .unwrap(),
        );
        let l = speed(&ya, &yb);
        for k in 1..63 {
            let s = k as f64 * ds;
            let ((p0, y0), (p1, y1)) = (
                frame(&blend, leaves, s, p),
                frame(&blend, leaves, s + ds, p),
            );
            let flagged = |x: &Pixel| matches!(x, Pixel::State { flags, .. } if flags.antipodal_tie || flags.m01_held);
            if flagged(&p0) || flagged(&p1) {
                declared += 1;
                continue;
            }
            let step = y0
                .iter()
                .zip(&y1)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            worst = worst.max(step / (l * ds + 1e-15));
            assert!(
                step <= l * ds * (1.0 + 1e-9) + 1e-15,
                "the step {step:e} at s = {s}, {p:?} exceeds L·ds = {:e}",
                l * ds
            );
        }
    }
    println!("path_small_step: worst step over L·ds {worst:.6}, {declared} steps declared");
}

#[test]
fn path_small_step() {
    check_steps(&Latent::new(), shown);
    // A rest end: A's momenta 0, tagged unscalable.
    let rest = RestEnd { substitute: false };
    check_steps(&rest, shown);
    let blend = Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    for p in grid(4) {
        let (_, y0) = shown(&blend, &rest, 0.0, p);
        let (_, y1) = shown(&blend, &rest, 1.0, p);
        let (_, y) = shown(&blend, &rest, 1e-6, p);
        let miss = y
            .iter()
            .zip(&y0)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!(
            miss <= 2e-6 * speed(&y0, &y1),
            "the rest end's frame at 10⁻⁶ is {miss:e} from the end"
        );
    }
    check_feasibility_seam(false);
}

/// The latent leaves with end A at rest: momenta 0 and tagged `ENERGY_UNSCALABLE`.
struct RestEnd {
    substitute: bool,
}

impl Leaves for RestEnd {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = Latent::new().decode(view, p)?;
        if view.sim.plane.z0 == plane_a().z0 {
            d.ic.p = [[0.0; 2]; 3];
            d.degenerate = Some(Degenerate::EnergyUnscalable);
            if self.substitute {
                return Latent::new().decode(&latent(&plane_b()), p);
            }
        }
        Ok(d)
    }
}

/// The latent leaves with end A across its feasibility boundary at `x = ½`: left of it the just-feasible pixel at
/// `η ≈ 0`, momenta 0, untagged; right of it the tagged one, keeping its momenta. `hide` drops the tag.
struct Boundary {
    hide: bool,
}

impl Leaves for Boundary {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = Latent::new().decode(view, p)?;
        if view.sim.plane.z0 == plane_a().z0 {
            if p[0] < 0.5 {
                d.ic.p = [[0.0; 2]; 3];
            } else if !self.hide {
                d.degenerate = Some(Degenerate::EnergyInfeasible);
            }
        }
        Ok(d)
    }
}

fn check_feasibility_seam(hide: bool) {
    let leaves = Boundary { hide };
    let blend = Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    let (left, right) = ([0.5 - 1e-9, 0.4], [0.5, 0.4]);
    let jump = |s: f64| -> f64 {
        let (_, yl) = shown(&blend, &leaves, s, left);
        let (_, yr) = shown(&blend, &leaves, s, right);
        yl.iter()
            .zip(&yr)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let end = jump(0.0);
    assert!(end > 1e-3, "the fixture has no seam at the end: {end:e}");
    let tag_of = |p: [f64; 2]| leaves.decode(&latent(&plane_a()), p).unwrap().degenerate;
    let declared = tag_of(left) != tag_of(right);
    for s in [0.125, 0.5, 0.875] {
        let jump = jump(s);
        let want = (1.0 - s) * end;
        println!("path_small_step: seam at s = {s}: jump {jump:.4e}, (1 − s)·end {want:.4e}");
        assert!(
            (jump - want).abs() <= 0.05 * want,
            "the jump {jump:e} at s = {s} is not (1 − s) of the end's {end:e}"
        );
        assert!(
            declared,
            "an undeclared seam at s = {s}: the jump {jump:e} has no tag boundary"
        );
    }
}

negative_control!(
    path_small_step,
    "a frame with an undeclared seam",
    expected = "exceeds L·ds",
    check_steps(&Latent::new(), seamed)
);

mod path_small_step_rest {
    use super::*;

    negative_control!(
        path_small_step,
        "the rest end's frame read as the other end's",
        expected = "the rest end's frame at 10⁻⁶",
        {
            let blend = Blend::new(
                latent(&plane_a()),
                latent(&plane_b()),
                BlendPath::BlockLine,
                0.5,
            )
            .unwrap();
            let rest = RestEnd { substitute: true };
            let p = [0.5, 0.5];
            let honest = RestEnd { substitute: false };
            let (_, y0) = shown(&blend, &honest, 0.0, p);
            let (_, y1) = shown(&blend, &honest, 1.0, p);
            let (_, y) = shown(&blend, &rest, 1e-6, p);
            let miss = y
                .iter()
                .zip(&y0)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!(
                miss <= 2e-6 * speed(&y0, &y1),
                "the rest end's frame at 10⁻⁶ is {miss:e} from the end"
            );
        }
    );
}

mod path_small_step_seam {
    use super::*;

    negative_control!(
        path_small_step,
        "the feasibility seam with its tags dropped",
        expected = "an undeclared seam",
        check_feasibility_seam(true)
    );
}

// ── path_lower_half_stays ──────────────────────────────────────────────────────────────────────────────────────────
//
// Two views wholly in the open lower hemisphere of the shape sphere (`n₂ < 0`, the signed state), whose ends differ at
// the chart layer: end A the exponential chart about `n₀ = (−1, 0, 0)` through a window with `u < ½`, end B another map
// of the registry, resolved here to the chart about `n₀ = (0, −1, 0)`, whose windows lie round its lower pole. Criteria,
// written before the run:
// - the arm function, `plan::named`, returns the block line for the pair, asserted first;
// - `n₂ < 0` at every probe of the 16² grid of every frame `s = k/16` and `s = 10⁻⁶`, `1 − 10⁻⁶`, the ends included,
//   on the decoded signed state;
// - the other arm, a per-field ease of one window to another of end A's chart, keeps `n₂ < 0` too, and draws the
//   chart's own decode at each frame's window (no mirror taken).
// The control is a literal `z` blend, which reaches `n₂ ≥ 0` only (`β = π·σ(z_β)`).

struct Lower {
    first: ChartLeaves<ShapeSphere<f64>, Defaults>,
    second: ShapeSphere<f64>,
}

fn lower_sphere() -> ShapeSphere<f64> {
    ShapeSphere {
        n0: [0.0, -1.0, 0.0],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        ..sphere()
    }
}

fn lower_leaves() -> (Lower, Latent) {
    (
        Lower {
            first: ChartLeaves::new(sphere()).unwrap(),
            second: lower_sphere(),
        },
        Latent::new(),
    )
}

impl Leaves for Lower {
    fn decode(&self, view: &View, [s, t]: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        match view.map {
            Map::Kernel(k) if k == engine::path::KernelMap::named("Burrau").unwrap() => {
                let [u, v] = view.sim.chart.window.at(s, t);
                Ok(self.second.decode::<Defaults, f64>(u, v))
            }
            _ => self.first.decode(view, [s, t]),
        }
    }
}

fn lower_ends() -> (View, View) {
    let a = sphere_view(Window {
        centre: [0.3, 0.5],
        half: [0.05, 0.1],
    });
    let mut sim = sim_of(&plane_a());
    sim.chart.window = Window {
        centre: [0.5, 0.5],
        half: [0.3, 0.3],
    };
    let b = View {
        map: Map::Kernel(engine::path::KernelMap::named("Burrau").unwrap()),
        sim,
        pin: None,
        tilt: None,
        pivot: None,
        anchor: None,
    };
    (a, b)
}

/// `n₂` of the shape at `p` of the frame at `s`.
type SecondAt = fn(&(Lower, Latent), &Segment, f64, [f64; 2]) -> f64;

fn blended_n2(l: &(Lower, Latent), seg: &Segment, s: f64, p: [f64; 2]) -> f64 {
    let view = seg.frame(s).unwrap();
    match &view.map {
        Map::Blend(blend) => match blend.decode(&l.0, p).unwrap() {
            Pixel::State { decoded, .. } => Blocks::of(&decoded.ic).n[1],
            Pixel::Blank(b) => panic!("blank: {b:?}"),
        },
        _ => {
            let own = l.0.decode(&view, p).unwrap();
            Blocks::of(&own.ic).n[1]
        }
    }
}

/// The literal `z` blend of the two ends' latent controls, decoded by the latent chart.
#[cfg(feature = "controls")]
fn literal_z_n2(l: &(Lower, Latent), seg: &Segment, s: f64, p: [f64; 2]) -> f64 {
    let (a, b) = (seg.a(), seg.b());
    let lerp = |x: &[f64; 8], y: &[f64; 8]| -> [f64; 8] {
        std::array::from_fn(|i| x[i] + s * (y[i] - x[i]))
    };
    let plane = Plane {
        z0: lerp(&a.sim.plane.z0, &b.sim.plane.z0),
        q1: lerp(&a.sim.plane.q1, &b.sim.plane.q1),
        q2: lerp(&a.sim.plane.q2, &b.sim.plane.q2),
    };
    let d = l.1.decode(&latent(&plane), p).unwrap();
    Blocks::of(&d.ic).n[1]
}

fn check_lower_half(n2: SecondAt) {
    let l = lower_leaves();
    let (a, b) = lower_ends();
    assert_eq!(
        engine::path::plan::named(&a, &b),
        engine::path::plan::Named::BlockLine,
        "the arm function does not return the block line"
    );
    let seg = engine::path::plan::between(&a, &b).unwrap();
    let mut shares: Vec<f64> = (0..=16).map(|k| k as f64 / 16.0).collect();
    shares.extend([1e-6, 1.0 - 1e-6]);
    let mut highest = f64::NEG_INFINITY;
    for s in shares {
        for p in grid(16) {
            let n = n2(&l, &seg, s, p);
            highest = highest.max(n);
            assert!(n < 0.0, "n₂ = {n:e} is not below 0 at s = {s}, {p:?}");
        }
    }
    println!("path_lower_half_stays: the highest n₂ over every frame is {highest:.4}");
    // The other arm: a per-field ease of end A's window.
    let mut far = a.clone();
    far.sim.chart.window = Window {
        centre: [0.2, 0.6],
        half: [0.02, 0.04],
    };
    let ease = engine::path::plan::between(&a, &far).unwrap();
    assert_eq!(
        engine::path::plan::named(&a, &far),
        engine::path::plan::Named::PerField
    );
    for k in 0..=8 {
        let s = k as f64 / 8.0;
        let view = ease.frame(s).unwrap();
        for p in grid(8) {
            let own = l.0.decode(&view, p).unwrap();
            let n = Blocks::of(&own.ic).n[1];
            assert!(n < 0.0, "the per-field frame's n₂ = {n:e} at s = {s}");
        }
    }
}

#[test]
fn path_lower_half_stays() {
    check_lower_half(blended_n2);
}

negative_control!(
    path_lower_half_stays,
    "a literal z blend",
    expected = "is not below 0",
    check_lower_half(literal_z_n2)
);

// ── path_align ─────────────────────────────────────────────────────────────────────────────────────────────────────
//
// `B` is `A` seen through a known rigid motion of the window (a turn of 0.2 and an offset of (0.03, −0.02)), so a fit
// exists. Criteria, written before the run: the root mean square over the probe grid of the blocks' distance between
// `A` and `B` read at the fitted `T p` is below 10⁻⁶; the aligned segment's frame at `s = 0` shows `A`'s blocks to
// within 10⁻⁶ at every probe, and its frame at `s = 1` is `B` bit for bit; a segment between locked views refuses an
// alignment; the alignment is in the record, and the record re-renders the frame. Control: no fit (the identity), whose
// residual is far above the criterion.

fn probe_blocks(v: &View, leaves: &Latent) -> Vec<[f64; 9]> {
    grid(16)
        .iter()
        .map(|p| Blocks::of(&leaves.decode(v, *p).unwrap().ic).vector())
        .collect()
}

fn rms_between(x: &[[f64; 9]], y: &[[f64; 9]]) -> f64 {
    let sum: f64 = x
        .iter()
        .zip(y)
        .map(|(x, y)| x.iter().zip(y).map(|(p, q)| (p - q) * (p - q)).sum::<f64>())
        .sum();
    (sum / x.len() as f64).sqrt()
}

/// The residual of `B` against `A` after the alignment `t` of `B`.
fn aligned_residual(t: &engine::path::Align) -> f64 {
    let leaves = Latent::new();
    let a = latent(&plane_a());
    let b = engine::path::align::moved(
        &a,
        &engine::path::Align {
            rotation: 0.2,
            offset: [0.03, -0.02],
        },
    )
    .unwrap();
    let moved = engine::path::align::moved(&b, t).unwrap();
    rms_between(&probe_blocks(&a, &leaves), &probe_blocks(&moved, &leaves))
}

fn fitted() -> engine::path::Align {
    let leaves = Latent::new();
    let a = latent(&plane_a());
    let b = engine::path::align::moved(
        &a,
        &engine::path::Align {
            rotation: 0.2,
            offset: [0.03, -0.02],
        },
    )
    .unwrap();
    engine::path::align::fit(&a, &b, &leaves).unwrap()
}

fn check_align(t: engine::path::Align) {
    let r = aligned_residual(&t);
    println!("path_align: rms residual {r:e} at {t:?}");
    assert!(r < 1e-6, "the aligned residual is {r:e}");
}

#[test]
fn path_align() {
    let t = fitted();
    check_align(t);
    let leaves = Latent::new();
    let a = latent(&plane_a());
    let b = engine::path::align::moved(
        &a,
        &engine::path::Align {
            rotation: 0.2,
            offset: [0.03, -0.02],
        },
    )
    .unwrap();
    let seg = Segment::blend(&a, &b, BlendPath::BlockLine)
        .aligned_fit(&leaves)
        .unwrap();
    assert_eq!(seg.align(), Some(&t), "the segment's fit is the fit");
    let first = seg.frame(0.0).unwrap();
    assert_eq!(first.bytes(), a.bytes(), "the end rule holds at s = 0");
    let near = seg.frame(1e-9).unwrap();
    let Map::Blend(blend) = &near.map else {
        panic!("a blend")
    };
    let shown: Vec<[f64; 9]> = grid(16)
        .iter()
        .map(|p| match blend.decode(&leaves, *p).unwrap() {
            Pixel::State { decoded, .. } => Blocks::of(&decoded.ic).vector(),
            Pixel::Blank(b) => panic!("blank {b:?}"),
        })
        .collect();
    let drift = rms_between(&shown, &probe_blocks(&a, &leaves));
    assert!(drift < 1e-6, "the frame at s → 0 is {drift:e} from A");
    assert_eq!(seg.frame(1.0).unwrap().bytes(), b.bytes(), "s = 1 is B");
    let record = seg.record(0.37).unwrap();
    assert_eq!(record.align, Some(t));
    let read = FrameRecord::read(&record.to_bytes()).unwrap();
    assert_eq!(
        read.frame_with(&leaves).unwrap().bytes(),
        seg.at_eased(0.37).unwrap().bytes(),
        "the record does not re-render the aligned frame"
    );
    let locked = Segment::lock(&a, 0.3, 0.8).unwrap().b().clone();
    assert!(
        matches!(
            Segment::blend(&locked, &b, BlendPath::BlockLine).aligned(t),
            Err(PathError::Refused(_))
        ),
        "an alignment under a lock is accepted"
    );
}

negative_control!(
    path_align,
    "no fit: the identity",
    expected = "the aligned residual is",
    check_align(engine::path::Align::identity())
);

// ── path_links_morph ───────────────────────────────────────────────────────────────────────────────────────────────
//
// Two latent views whose mass links differ (the default `softmax_tanh` against `stick_breaking`) blend: each end decodes
// under its own link, and every frame between is the blend of the two decoded states, not a decode under a link in
// between. Criteria, written before the run: the frames at `s = 0` and `s = 1` are the ends' bit for bit, and their
// pixels decode under the ends' own links; at `s = 10⁻⁶` and `1 − 10⁻⁶` the blocks are within 10⁻⁴ of the end's at
// every probe. Control: a frame that interpolates the link function itself, the `z` blend decoded under `A`'s link,
// whose frame at `s = 1` is not `B`'s.

type Sticks = kernel::generated::links::Select<
    kernel::generated::links::StickBreaking,
    kernel::generated::links::SigmoidAlpha,
    kernel::generated::links::PeriodicBeta,
    kernel::generated::links::SigmoidQ,
    kernel::generated::links::SigmoidQ,
    kernel::generated::links::SigmoidQ,
    kernel::generated::links::SigmoidQ,
>;

/// Each end decoded under its own mass link.
struct Linked {
    soft: engine::path::blend::LatentLeaves<Defaults>,
    stick: engine::path::blend::LatentLeaves<Sticks>,
}

impl Leaves for Linked {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        match view.sim.links.mass.id.as_str() {
            "stick_breaking" => self.stick.decode(view, p),
            _ => self.soft.decode(view, p),
        }
    }
}

fn linked_ends() -> (View, View) {
    let a = latent(&plane_a());
    let mut b = latent(&plane_b());
    b.sim.links = engine::contract::sim_config::Links::of::<Sticks>().unwrap();
    (a, b)
}

/// The frame at `s` decoded by the blend, or by the control's literal `z` blend.
type LinkFrame = fn(&Linked, &View, &View, f64, [f64; 2]) -> Vec<f64>;

fn blended(l: &Linked, a: &View, b: &View, s: f64, p: [f64; 2]) -> Vec<f64> {
    let seg = Segment::blend(a, b, BlendPath::BlockLine);
    let view = seg.frame(s).unwrap();
    match &view.map {
        Map::Blend(blend) => match blend.decode(l, p).unwrap() {
            Pixel::State { decoded, .. } => Blocks::of(&decoded.ic).vector().to_vec(),
            Pixel::Blank(x) => panic!("blank {x:?}"),
        },
        _ => Blocks::of(&l.decode(&view, p).unwrap().ic)
            .vector()
            .to_vec(),
    }
}

#[cfg(feature = "controls")]
fn interpolated_link(l: &Linked, a: &View, b: &View, s: f64, p: [f64; 2]) -> Vec<f64> {
    let lerp = |x: &[f64; 8], y: &[f64; 8]| -> [f64; 8] {
        std::array::from_fn(|i| x[i] + s * (y[i] - x[i]))
    };
    let plane = Plane {
        z0: lerp(&a.sim.plane.z0, &b.sim.plane.z0),
        q1: lerp(&a.sim.plane.q1, &b.sim.plane.q1),
        q2: lerp(&a.sim.plane.q2, &b.sim.plane.q2),
    };
    Blocks::of(&l.decode(&latent(&plane), p).unwrap().ic)
        .vector()
        .to_vec()
}

fn check_links(frame: LinkFrame) {
    let l = Linked {
        soft: engine::path::blend::LatentLeaves::new(),
        stick: engine::path::blend::LatentLeaves::new(),
    };
    let (a, b) = linked_ends();
    for (s, end) in [(0.0, &a), (1.0, &b), (1e-6, &a), (1.0 - 1e-6, &b)] {
        let mut worst = 0.0_f64;
        for p in grid(16) {
            let shown = frame(&l, &a, &b, s, p);
            let own = Blocks::of(&l.decode(end, p).unwrap().ic).vector();
            let d = shown
                .iter()
                .zip(own)
                .map(|(x, y)| (x - y) * (x - y))
                .sum::<f64>()
                .sqrt();
            worst = worst.max(d);
        }
        let allowed = if s == 0.0 || s == 1.0 { 0.0 } else { 1e-4 };
        println!("path_links_morph: s = {s}: worst distance from the end {worst:e}");
        assert!(
            worst <= allowed,
            "the frame at s = {s} is {worst:e} from its end"
        );
    }
}

#[test]
fn path_links_morph() {
    check_links(blended);
    let (a, b) = linked_ends();
    let seg = Segment::blend(&a, &b, BlendPath::BlockLine);
    assert_eq!(seg.frame(0.0).unwrap().bytes(), a.bytes());
    assert_eq!(seg.frame(1.0).unwrap().bytes(), b.bytes());
}

negative_control!(
    path_links_morph,
    "a frame that interpolates the link function itself",
    expected = "from its end",
    check_links(interpolated_link)
);

// ── blend_chart_collision_disc ─────────────────────────────────────────────────────────────────────────────────────
//
// Ends: the shape sphere about the collision of bodies 0 and 1, `n₀ = (−1, 0, 0)`, seen through two small windows either
// side of it, so the great circle between the ends' pixels passes through the collision point near the frame's centre
// at `s = ½`. Pass, on a 33² grid at `s = ½`: every pixel a state, finite and untagged (never blank, never
// `decode_failed`); every pixel whose least pair separation is below `0.9·r_coll` a collision at `t = 0` (no step taken),
// its `dmin_pair` the closest pair and its `d_min` that separation to f16's half-ulp (floored at f16's least subnormal); every pixel above `1.1·r_coll`
// not a collision at `t = 0`; the centre pixel inside, and at least 5 pixels and at most half the grid inside (a small
// disc). The band between is reported, not asserted: the detector reads `d²` quantised.

const R_COLL: f64 = 1e-3;

fn uniforms() -> WrapperUniforms<f64> {
    let law = NsubConfig::DEFAULT;
    WrapperUniforms {
        dt_macro: 0.01,
        horizon_steps: 4,
        n_max: law.n_max,
        thresholds: thresholds(&law).expect("the default substep law generates"),
    }
}

/// The disc's frame: the blend of the two windows at `s = ½`.
fn disc_blend() -> Blend {
    let window = |x: f64| Window {
        centre: [x, 0.5],
        half: [1.6e-3, 1.6e-3],
    };
    Blend::new(
        sphere_view(window(0.4)),
        sphere_view(window(0.6)),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap()
}

/// The pair separations `(d₀, d₁, d₂)`, pair `k` the one opposite body `k` (`PairGeom`'s order).
fn separations(ic: &Ic<f64>) -> [f64; 3] {
    let r = ic.r;
    let d = |i: usize, j: usize| ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt();
    [d(1, 2), d(2, 0), d(0, 1)]
}

/// The disc's pixels, by the chart.
fn disc_pixels() -> Vec<Pixel> {
    let blend = disc_blend();
    let l = leaves();
    grid(33)
        .into_iter()
        .map(|p| blend.decode(&l, p).unwrap())
        .collect()
}

fn check_disc(pixels: Vec<Pixel>) {
    let n = 33;
    let (mut inside, mut band) = (0, 0);
    for (k, pixel) in pixels.iter().enumerate() {
        let Pixel::State { decoded, .. } = pixel else {
            panic!("a pixel of the collision disc is blank: {k}")
        };
        let ic = decoded.ic;
        assert!(
            ic.m.iter()
                .chain(ic.r.iter().flatten())
                .chain(ic.p.iter().flatten())
                .all(|x| x.is_finite())
                && decoded.degenerate.is_none(),
            "pixel {k} is not a finite untagged state"
        );
        let d = separations(&ic);
        let (pair, least) = (0..3).fold(
            (0, f64::INFINITY),
            |b, i| if d[i] < b.1 { (i, d[i]) } else { b },
        );
        let out = march_detecting::<Kdk, f64>(
            &ic,
            &validation::drift::grid::<Kdk, _>(&uniforms()),
            CollisionRadius::from_r_coll(R_COLL),
            false,
            u32::MAX,
        );
        // At `t = 0`: labelled collision with no step taken (a collision in the first macro-step also ends at
        // `t_end_step = 0`, but after substeps).
        let at_t0 = sd_state(out.packed_a) == STATE_COLLISION
            && tm_t_end_step(out.times) == 0
            && out.total_substeps == 0;
        if least < 0.9 * R_COLL {
            inside += 1;
            assert!(
                at_t0,
                "pixel {k}, least separation {least:e}, is not a collision at t = 0"
            );
            assert_eq!(
                sd_dmin_pair(out.packed_a) as usize,
                pair,
                "pixel {k} records another pair"
            );
            let stored = pa_d_min(out.packed_a) as f64;
            // The latch floors a separation below f16's least subnormal, 2⁻²⁴, to it (the latch's oracle).
            let want = least.max(2f64.powi(-24));
            assert!(
                (stored - want).abs() <= want * 2f64.powi(-11) + 2f64.powi(-25),
                "pixel {k} records d_min {stored:e}, not its least separation {least:e}"
            );
        } else if least > 1.1 * R_COLL {
            assert!(
                !at_t0,
                "pixel {k}, least separation {least:e}, collides at t = 0"
            );
        } else {
            band += 1;
        }
    }
    let centre = (n / 2) * n + n / 2;
    let Pixel::State { decoded, .. } = &pixels[centre] else {
        unreachable!()
    };
    let least = separations(&decoded.ic)
        .into_iter()
        .fold(f64::INFINITY, f64::min);
    assert!(
        least < 0.9 * R_COLL,
        "the centre pixel is not in the disc: {least:e}"
    );
    assert!(
        (5..=n * n / 2).contains(&inside),
        "the disc is not small: {inside} of {}",
        n * n
    );
    println!(
        "blend_chart_collision_disc: {inside} of {} pixels inside 0.9·r_coll, each a collision at t = 0; {band} in the \
         band to 1.1·r_coll, not asserted; centre least separation {least:.3e}",
        n * n
    );
}

#[test]
fn blend_chart_collision_disc() {
    check_disc(disc_pixels());
}

/// The disc blanked, as a blend that refused the collision pole would leave it.
#[cfg(feature = "controls")]
fn blanked() -> Vec<Pixel> {
    disc_pixels()
        .into_iter()
        .map(|p| match &p {
            Pixel::State { decoded, .. }
                if separations(&decoded.ic)
                    .into_iter()
                    .fold(f64::INFINITY, f64::min)
                    < R_COLL =>
            {
                Pixel::Blank(engine::path::blend::Blank {
                    end: End::A,
                    why: engine::path::blend::NoState::NonFinite,
                })
            }
            _ => p,
        })
        .collect()
}

negative_control!(
    blend_chart_collision_disc,
    "the collision disc blanked",
    expected = "a pixel of the collision disc is blank",
    check_disc(blanked())
);

// ── blend_chart_m01_arm1, blend_chart_m01_arm2 ─────────────────────────────────────────────────────────────────────
//
// A map that sets its masses directly: each end one simplex point at every pixel, through the shared entry for a chart
// that sets masses (its `M01_TINY` test applies), a fixed shape, at rest. Pass, on each arm: both ends valid, their
// decodes untagged and the blend's ends the same; at the midpoint the plain blend's masses would raise `M01_TINY`, and
// the blend's pixel is a state, finite and untagged, flagged held, with `M₀₁ ≥ ε_M01` and within four ulps of it, the
// blended `m₁/m₀` kept to `1e-12`, and its shape and momenta the plain blend's to `1e-12`; along `s = k/64` the held
// `M₀₁` is `max(plain M₀₁, ε_M01)` to four ulps of `ε_M01` (continuous, equal to the plain blend where the dip begins
// and ends). Each control: no pixel along `s = k/64` held or tagged.

/// A shape for the direct map: off every collision.
const SHAPE: [f64; 3] = [0.3, -0.4, 0.866_025_403_784_438_6];

/// The direct map's decode of the simplex point `m` (normalised): mass, the shape [`SHAPE`] placed at `I = 1`, rest.
fn direct(m: [f64; 3]) -> Decoded<f64> {
    let sum = m[0] + m[1] + m[2];
    let masses = mass::from_masses(m.map(|x| x / sum));
    let norm = SHAPE.iter().map(|x| x * x).sum::<f64>().sqrt();
    let config = place(SHAPE.map(|x| x / norm), 1.0, 0.0, &masses);
    let zero = [[0.0; 2]; 3];
    let ic = canon::canonicalise(&Ic {
        m: masses.m,
        r: config.r,
        p: zero,
    })
    .ic;
    Decoded {
        ic,
        masses,
        config,
        momentum: Momentum {
            q: [0.0; 4],
            p_rho: [0.0; 2],
            p_lambda: [0.0; 2],
            p: zero,
        },
        descriptor: descriptor::describe_decoded(&ic, &config),
        degenerate: masses.degenerate,
    }
}

/// The direct map's leaves: the end whose plane's `z₀[0]` is 0 shows `a`, 1 shows `b`.
struct Direct {
    a: [f64; 3],
    b: [f64; 3],
}

impl Leaves for Direct {
    fn decode(&self, view: &View, _: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        match view.sim.plane.z0[0] {
            0.0 => Ok(direct(self.a)),
            1.0 => Ok(direct(self.b)),
            _ => Err(PathError::WrongMap),
        }
    }
}

fn direct_ends() -> (View, View) {
    let mut a = plane_a();
    a.z0[0] = 0.0;
    let mut b = plane_a();
    b.z0[0] = 1.0;
    (latent(&a), latent(&b))
}

/// The pixel at `s`, as the blend shows it.
fn held<L: Leaves>(blend: &Blend, leaves: &L, s: f64) -> Pixel {
    blend.at(s).unwrap().decode(leaves, [0.5, 0.5]).unwrap()
}

/// The plain blend's masses at `s`: no hold.
fn plain<L: Leaves>(blend: &Blend, leaves: &L, s: f64) -> (Blocks, Masses<f64>) {
    let Forward::Point { blocks, .. } = blend.at(s).unwrap().forward(leaves, [0.5, 0.5]).unwrap()
    else {
        panic!("a blank")
    };
    (blocks, masses_of(blocks.mu))
}

/// The pixel at `s` with the plain blend's masses, as a blend without the hold would show it.
#[cfg(feature = "controls")]
fn unheld<L: Leaves>(blend: &Blend, leaves: &L, s: f64) -> Pixel {
    let (blocks, masses) = plain(blend, leaves, s);
    let config = place(blocks.n, 1.0, 0.0, &masses);
    let p = kernel::decode::momentum::to_particles(&masses, blocks.p_rho, blocks.p_lambda);
    let ic = canon::canonicalise(&Ic {
        m: masses.m,
        r: config.r,
        p,
    })
    .ic;
    Pixel::State {
        decoded: Box::new(Decoded {
            ic,
            masses,
            config,
            momentum: Momentum {
                q: [0.0; 4],
                p_rho: blocks.p_rho,
                p_lambda: blocks.p_lambda,
                p,
            },
            descriptor: descriptor::describe_decoded(&ic, &config),
            degenerate: masses.degenerate,
        }),
        flags: Flags::default(),
    }
}

type Show<L = Direct> = fn(&Blend, &L, f64) -> Pixel;

fn check_ends_valid(blend: &Blend, leaves: &Direct) {
    for (s, m) in [(0.0, leaves.a), (1.0, leaves.b)] {
        let own = direct(m);
        assert!(
            own.degenerate.is_none(),
            "end at s = {s} is not valid: {:?}",
            own.masses
        );
        let shown = held(blend, leaves, s);
        assert_eq!(
            words(state(&shown).0),
            words(&own),
            "the blend's end at s = {s} is not the end's own"
        );
    }
}

/// The arm: the midpoint held, and the hold continuous along the path.
fn check_dip(leaves: &Direct, show: Show) {
    let (a, b) = direct_ends();
    let blend = Blend::new(a, b, BlendPath::BlockLine, 0.5).unwrap();
    check_ends_valid(&blend, leaves);
    let eps = mass::m01_epsilon::<f64>();
    let ulps = |x: f64| (x - eps).abs() / (eps.next_up() - eps);
    let (blocks, masses) = plain(&blend, leaves, 0.5);
    assert!(
        masses.degenerate.is_some(),
        "the fixture's midpoint does not dip: {masses:?}"
    );
    let mid = show(&blend, leaves, 0.5);
    let (decoded, flags) = state(&mid);
    assert!(
        decoded.degenerate.is_none() && decoded.masses.degenerate.is_none(),
        "the midpoint is tagged M01_TINY"
    );
    assert!(flags.m01_held, "the midpoint is not flagged held");
    let m = decoded.masses.m;
    let m01 = decoded.masses.m01;
    assert!(
        m01 >= eps && ulps(m01) <= 4.0,
        "the held M₀₁ {m01:e} is not at the guard"
    );
    let ratio = libm::exp(blocks.mu[0]);
    assert!(
        ((m[1] / m[0]) - ratio).abs() <= 1e-12 * ratio,
        "the held m₁/m₀ {} is not the blend's {ratio}",
        m[1] / m[0]
    );
    let got = Blocks::of(&decoded.ic);
    for (x, y) in got
        .n
        .iter()
        .chain(&got.p_rho)
        .chain(&got.p_lambda)
        .zip(blocks.n.iter().chain(&blocks.p_rho).chain(&blocks.p_lambda))
    {
        assert!(
            (x - y).abs() <= 1e-12,
            "the hold moved the shape or momenta: {x} against {y}"
        );
    }
    let mut lifted = 0;
    for k in 1..64 {
        let s = k as f64 / 64.0;
        let (_, plain_masses) = plain(&blend, leaves, s);
        let pixel = show(&blend, leaves, s);
        let (d, f) = state(&pixel);
        assert!(
            d.degenerate.is_none(),
            "the pixel at s = {s} is tagged M01_TINY"
        );
        let want = plain_masses.m01.max(eps);
        let off = (d.masses.m01 - want).abs() / (eps.next_up() - eps);
        assert!(
            off <= 4.0,
            "the held M₀₁ at s = {s} is {:e}, not max(plain, ε) = {want:e}",
            d.masses.m01
        );
        lifted += f.m01_held as usize;
    }
    println!(
        "the dip: plain midpoint M₀₁ {:e}, held {m01:e}; {lifted} of 63 shares held",
        masses.m01
    );
}

/// A control: no pixel along the path held or tagged.
fn check_no_dip(leaves: &Direct, show: Show) {
    let (a, b) = direct_ends();
    let blend = Blend::new(a, b, BlendPath::BlockLine, 0.5).unwrap();
    check_ends_valid(&blend, leaves);
    let mut least = f64::INFINITY;
    for k in 1..64 {
        let s = k as f64 / 64.0;
        let pixel = show(&blend, leaves, s);
        let (d, f) = state(&pixel);
        assert!(
            d.degenerate.is_none() && !f.m01_held,
            "the control's pixel at s = {s} is held or tagged"
        );
        least = least.min(d.masses.m01);
    }
    println!("the control: least M₀₁ along the path {least:e}");
}

/// Arm (1): end A `μ = (−L, 0)`, end B `μ = (L, L)`, `μ_k = ln(m_k/m₀)`, as masses.
fn arm1(l: f64) -> Direct {
    Direct {
        a: [1.0, libm::exp(-l), 1.0],
        b: [1.0, libm::exp(l), libm::exp(l)],
    }
}

fn arm1_checks(show: Show) {
    check_dip(&arm1(30.0), show);
    check_no_dip(&arm1(10.0), show);
}

#[test]
fn blend_chart_m01_arm1() {
    arm1_checks(held);
}

negative_control!(
    blend_chart_m01_arm1,
    "the blend without the hold",
    expected = "the midpoint is tagged M01_TINY",
    arm1_checks(unheld)
);

fn arm2_checks(show: Show) {
    check_dip(
        &Direct {
            a: [1.0, 0.01, 1e5],
            b: [0.01, 1.0, 1e5],
        },
        show,
    );
    // q = 1: g constant along the path in exact arithmetic.
    check_no_dip(
        &Direct {
            a: [0.505, 0.505, 1e5],
            b: [0.505, 0.505, 1e5],
        },
        show,
    );
    // The same path with the light pair lifted: M₀₁ = 1.01·10⁻⁴ at the ends, 2.0·10⁻⁵ at the midpoint.
    check_no_dip(
        &Direct {
            a: [1.0, 0.01, 1e4],
            b: [0.01, 1.0, 1e4],
        },
        show,
    );
}

#[test]
fn blend_chart_m01_arm2() {
    arm2_checks(held);
}

negative_control!(
    blend_chart_m01_arm2,
    "the blend without the hold",
    expected = "the midpoint is tagged M01_TINY",
    arm2_checks(unheld)
);

// ── blend_chart_fold_indicator ─────────────────────────────────────────────────────────────────────────────────────
//
// Pass: on a 24² probe grid at `s = ½`, the blend of a latent view and its mirror image (`q₁ → −q₁`, so pixel `(u, v)`
// of B is pixel `(1 − u, v)` of A, and the frame is folded along `u = ½`) reads a folded share of at least 0.25; the
// blend of the same view and its pan by 0.1 reads 0.

fn check_folds(read: fn(engine::path::blend::Folds) -> f64) {
    let a = latent(&plane_a());
    let mut mirror = plane_a();
    mirror.q1 = mirror.q1.map(|x| -x);
    let l = leaves();
    let folded = Blend::new(a.clone(), latent(&mirror), BlendPath::BlockLine, 0.5).unwrap();
    let folds = fold_indicator(&folded, &l, 24).unwrap();
    let share = read(folds.clone());
    println!(
        "blend_chart_fold_indicator: the mirror fixture's folded share {share:.3}, undefined {:.3}",
        folds.undefined
    );
    assert!(share >= 0.25, "the mirror fixture reads no fold: {share}");
    let panned = Segment::pan(&a, 0.1, 0.0).unwrap().b().clone();
    let flat = Blend::new(a, panned, BlendPath::BlockLine, 0.5).unwrap();
    let flat = read(fold_indicator(&flat, &l, 24).unwrap());
    assert_eq!(flat, 0.0, "the unfolded blend reads a fold");
}

#[test]
fn blend_chart_fold_indicator() {
    check_folds(|f| f.folded);
}

/// The unsigned indicator: `|σ|`, which sees no side.
#[cfg(feature = "controls")]
fn unsigned(f: engine::path::blend::Folds) -> f64 {
    let defined: Vec<i8> = f
        .sigma
        .iter()
        .filter(|s| **s != 0)
        .map(|s| s.abs())
        .collect();
    let r = f.sigma[f.reference].abs();
    defined.iter().filter(|s| **s != r).count() as f64 / defined.len().max(1) as f64
}

negative_control!(
    blend_chart_fold_indicator,
    "the unsigned indicator",
    expected = "the mirror fixture reads no fold",
    check_folds(unsigned)
);

// ── blend_chart_held_energy_miss (measurement, reported, not a gate) ───────────────────────────────────────────────
//
// Both ends hold `E* = −0.1` (the decoder's `η_E`), two latent planes at equal masses (their mass block 0, where most
// shapes have `U < E*`); the state blend at `s = ½` holds nothing, and its
// miss `|E − E*|` over the pixels feasible at both ends is reported, median and worst, against § 17.6's 0.054 median
// and 2.1 worst. Mid-morph frames never claim held values (R-850). Asserted only that the ends hold `E*` to `1e-9`, so
// the miss is the blend's own, and that some pixels are measured.

const E_STAR: f64 = -0.1;

/// The latent map's leaves with `η_E` toward the target, or with none (the control's ends, which hold nothing).
struct Held(Option<f64>);

impl Leaves for Held {
    fn decode(&self, view: &View, [s, t]: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let plane = &view.sim.plane;
        let chart = kernel::chart::Latent {
            z0: plane.z0,
            q1: plane.q1,
            q2: plane.q2,
        };
        Ok(energy_norm::decode_chart::<Defaults, f64, _>(&chart, s, t, self.0).0)
    }
}

fn energy_of(ic: &Ic<f64>) -> f64 {
    energy(&ic.m, &ic.p, &PairGeom::new(&ic.r))
}

/// `plane` at equal masses: its mass block 0 in `z₀`, `q₁` and `q₂`.
fn equal_masses(mut plane: Plane) -> Plane {
    for v in [&mut plane.z0, &mut plane.q1, &mut plane.q2] {
        v[6] = 0.0;
        v[7] = 0.0;
    }
    plane
}

#[test]
fn blend_chart_held_energy_miss() {
    measure_energy_miss(&Held(Some(E_STAR)));
}

negative_control!(
    blend_chart_held_energy_miss,
    "the ends decoded with no energy target, so they hold nothing",
    expected = "an end does not hold E*",
    measure_energy_miss(&Held(None))
);

fn measure_energy_miss(held: &Held) {
    let (a, b) = (
        latent(&equal_masses(plane_a())),
        latent(&equal_masses(plane_b())),
    );
    let blend = Blend::new(a.clone(), b.clone(), BlendPath::BlockLine, 0.5).unwrap();
    let mut miss = Vec::new();
    for p in grid(32) {
        let (da, db) = (held.decode(&a, p).unwrap(), held.decode(&b, p).unwrap());
        if da.degenerate.is_some() || db.degenerate.is_some() {
            continue;
        }
        for d in [&da, &db] {
            assert!(
                (energy_of(&d.ic) - E_STAR).abs() < 1e-9,
                "an end does not hold E*"
            );
        }
        let pixel = blend.decode(held, p).unwrap();
        miss.push((energy_of(&state(&pixel).0.ic) - E_STAR).abs());
    }
    assert!(!miss.is_empty(), "no pixel is feasible at both ends");
    miss.sort_by(f64::total_cmp);
    println!(
        "blend_chart_held_energy_miss (measurement, not a gate): |E − E*| at s = ½ over {} pixels feasible at both \
         ends: median {:.4}, worst {:.4} (design § 17.6: 0.054 median, 2.1 worst)",
        miss.len(),
        miss[miss.len() / 2],
        miss[miss.len() - 1]
    );
}

// ── blend_chart_lifted_jump (measurement, reported, not a gate) ────────────────────────────────────────────────────
//
// The lifted-blend check: the jump in `n̂` between neighbouring pixels at mid-morph on the per-pixel shortest arc,
// where end B's pixels are near the antipodes of end A's (the shape sphere's exponential map out to `π`, end B's
// window about the antipode). Reported: the largest and median neighbour jump at `s = ½` and the pixels on the tie, on
// the per-pixel shortest arc (the default path) and on the lifted blend, whose great circle at each pixel turns about
// the axis continued from its neighbour's (scan order, the left neighbour, else the one below): the same circle the
// other way round where the shortest arc's axis flips, angle `2π − θ`, and at the tie the neighbour's axis made normal
// to `n̂_A`. Both largest jumps are reported, beside the prototype's 3.14 rad and 0.002 rad. Asserted only that the
// fixture reaches the antipodal tie, so the measurement is of the case the check names.

#[test]
fn blend_chart_lifted_jump() {
    measure_lifted_jump(1.0);
}

negative_control!(
    blend_chart_lifted_jump,
    "end B's window moved off the antipode, onto end A's",
    expected = "the fixture reaches no antipodal tie",
    measure_lifted_jump(0.5)
);

/// The measurement with end B's window centred at `(b, ½)` of the chart (1 the antipode of end A's centre).
fn measure_lifted_jump(b: f64) {
    let mut chart = sphere();
    chart.scale = std::f64::consts::PI;
    let l = (
        Latent::new(),
        ChartLeaves::<_, Defaults>::new(chart).expect("a registry chart"),
    );
    let window = |x: f64| Window {
        centre: [x, 0.5],
        half: [0.02, 0.02],
    };
    let blend = Blend::new(
        sphere_view(window(0.5)),
        sphere_view(window(b)),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    let n = 33;
    let mut ties = 0;
    let shape = |blend: &Blend, p: [f64; 2]| match blend.forward(&l, p).unwrap() {
        Forward::Point {
            blocks,
            antipodal_tie,
        } => (blocks.n, antipodal_tie),
        Forward::Blank(b) => panic!("a blank: {b:?}"),
    };
    let (end_a, end_b) = (blend.at(0.0).unwrap(), blend.at(1.0).unwrap());
    let mut points = Vec::with_capacity(n * n);
    let mut lifted = Vec::with_capacity(n * n);
    let mut axes: Vec<[f64; 3]> = Vec::with_capacity(n * n);
    let mut shortest: Vec<[f64; 3]> = Vec::with_capacity(n * n);
    for (k, p) in grid(n).into_iter().enumerate() {
        let (mid, tie) = shape(&blend, p);
        ties += tie as usize;
        points.push(mid);
        let (a, b) = (shape(&end_a, p).0, shape(&end_b, p).0);
        let from = match (k % n, k / n) {
            (0, 0) => None,
            (0, _) => Some(axes[k - n]),
            _ => Some(axes[k - 1]),
        };
        let (mid, axis) = lifted_mid(a, b, from);
        lifted.push(mid);
        axes.push(axis);
        shortest.push(lifted_mid(a, b, None).1);
    }
    assert!(ties > 0, "the fixture reaches no antipodal tie");
    let (arc, lift) = (neighbour_jumps(n, &points), neighbour_jumps(n, &lifted));
    // The shortest arc's axis around the grid's boundary, its turns about `n̂_A`: a whole turn would leave no continuous
    // axis, so no seam-free lift, on the window inside.
    let ring: Vec<usize> = (0..n)
        .chain((1..n).map(|j| j * n + n - 1))
        .chain((0..n - 1).rev().map(|i| (n - 1) * n + i))
        .chain((1..n - 1).rev().map(|j| j * n))
        .collect();
    let mut turned = 0.0;
    for w in 0..ring.len() {
        let (k0, k1) = (shortest[ring[w]], shortest[ring[(w + 1) % ring.len()]]);
        let a = shape(&end_a, grid(n)[ring[w]]).0;
        turned += libm::atan2(dot3(cross3(k0, k1), a), dot3(k0, k1));
    }
    println!(
        "blend_chart_lifted_jump (measurement, not a gate): neighbour jump in n̂ at s = ½: per-pixel shortest arc \
         largest {:.4} rad, median {:.4} rad; lifted over the window (scan order) largest {:.4} rad, median {:.4} rad; \
         the shortest arc's axis turns {:.3} times around the window's boundary; {ties} pixels on the antipodal tie (the prototype: 3.14 rad against 0.002 lifted)",
        arc[arc.len() - 1],
        arc[arc.len() / 2],
        lift[lift.len() - 1],
        lift[lift.len() / 2],
        turned / (2.0 * std::f64::consts::PI)
    );
}

fn angle3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let x = cross3(a, b);
    libm::atan2(dot3(x, x).sqrt(), dot3(a, b))
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit3(a: [f64; 3]) -> [f64; 3] {
    let norm = dot3(a, a).sqrt();
    a.map(|x| x / norm)
}

/// The plan is unclear here (the re-plan that names the lifted-blend check is not in the repository); chose "lifted" as the great circle's
/// axis carried continuously from pixel to pixel, because that is what removes the shortest arc's flip at the antipode.
///
/// The lifted blend's `n̂` at `s = ½` from `a` to `b`, and the axis it turned about: the great circle about
/// `±(a × b)/‖a × b‖`, the sign whose axis agrees with `from` (angle `θ` or `2π − θ`); on the tie (`great_circle`'s),
/// `from` made normal to `a`, angle `π`. With no `from`, the shortest arc (the tie about the axis normal to `a` nearest `ẑ`).
fn lifted_mid(a: [f64; 3], b: [f64; 3], from: Option<[f64; 3]>) -> ([f64; 3], [f64; 3]) {
    let x = cross3(a, b);
    let sin = dot3(x, x).sqrt();
    // The production tie's threshold (`great_circle`): an axis below it, on the far side, is rounding.
    let tie = sin <= f64::EPSILON.sqrt() && dot3(a, b) < 0.0;
    let (axis, angle) = if sin > 0.0 && !tie {
        let k = x.map(|c| c / sin);
        let theta = libm::atan2(sin, dot3(a, b));
        match from.is_some_and(|r| dot3(r, k) < 0.0) {
            true => (k.map(|c| -c), 2.0 * std::f64::consts::PI - theta),
            false => (k, theta),
        }
    } else {
        // Don't take `from` as it is when it is parallel to `a`: its part normal to `a` is 0 and the axis NaN.
        let normal = |r: [f64; 3]| -> [f64; 3] {
            let along = dot3(r, a);
            std::array::from_fn(|i| r[i] - along * a[i])
        };
        let k = [
            from.unwrap_or([0.0, 0.0, 1.0]),
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
        ]
        .map(normal)
        .into_iter()
        .find(|k| dot3(*k, *k) > f64::EPSILON)
        .map(unit3)
        .expect("ẑ or x̂ is not parallel to a");
        let angle = if dot3(a, b) > 0.0 {
            0.0
        } else {
            std::f64::consts::PI
        };
        (k, angle)
    };
    let turn = cross3(axis, a);
    let (s, c) = (libm::sin(angle / 2.0), libm::cos(angle / 2.0));
    (std::array::from_fn(|i| c * a[i] + s * turn[i]), axis)
}

/// The angles between each pixel's `n̂` and its right and upper neighbours' on an `n × n` grid, sorted.
fn neighbour_jumps(n: usize, points: &[[f64; 3]]) -> Vec<f64> {
    let angle = angle3;
    let mut jumps = Vec::new();
    for j in 0..n {
        for i in 0..n {
            if i + 1 < n {
                jumps.push(angle(points[j * n + i], points[j * n + i + 1]));
            }
            if j + 1 < n {
                jumps.push(angle(points[j * n + i], points[(j + 1) * n + i]));
            }
        }
    }
    jumps.sort_by(f64::total_cmp);
    jumps
}

// ── blend_saturated_ends ───────────────────────────────────────────────────────────────────────────────────────────
//
// Arm (3): both ends are the evaluator's own saturated pixels of the mass simplex (the chart that sets its masses, its
// edge-reaching link), at every ordered pair of a set of them and at two buffers `ε_m` (10⁻⁴ and 10⁻⁵). Criteria:
// - each end is valid and untagged, counted `Saturated`, and the blend's ends are the ends' own decodes bit for bit;
// - along `s = k/64` every pixel is a state, untagged, finite; it is flagged held exactly where the plain blend's
//   `M₀₁` is below `ε_M01`; held, its `M₀₁` is `ε_M01` to four ulps, its `m₁/m₀` the blend's to `1e-12` and its shape
//   and momenta the plain blend's to `1e-12`; not held, its masses are the plain blend's;
// - `ln M₀₁` moves per step by at most `2·max|Δμ|/64`, the bound of its logistic form `(1 + e^μ₁)/(1 + e^μ₁ + e^μ₂)`
//   along the block line (so the hold is continuous and equals the plain blend where the dip begins and ends);
// - the dip is met (the arm is not vacuous): at least one pair is held at some `s`;
//   the widest range of `s` held (a saturated end sits inside the edge by a margin, so the dip must first pass it) and
//   the number of pairs that dip are reported;
// - at `s = 0` and `s = 1` only the end rule is checked (the bitwise end), the block line there missing the end by rounding.
// Controls, each must fail: the blend without the hold (a pair's interior pixel is tagged); the ends decoded past the
// square by the unmodified formula; the saturate arm swapped for blank.

#[derive(Clone, Copy)]
enum Ends {
    Saturate,
    #[cfg(feature = "controls")]
    Unmodified,
    #[cfg(feature = "controls")]
    Blank,
}

struct Sat {
    eps_m: f64,
    ends: Ends,
    a: [f64; 2],
    b: [f64; 2],
}

impl Leaves for Sat {
    fn decode(&self, view: &View, _: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        use engine::edge::resolve::{Control, EdgeResolve};
        #[cfg(feature = "controls")]
        use kernel::chart::Chart;
        use kernel::chart::MassSimplex;
        let c = MassSimplex {
            nu0: 0.5,
            eps_m: self.eps_m,
        };
        let at = match view.sim.plane.z0[0] {
            0.0 => self.a,
            1.0 => self.b,
            _ => return Err(PathError::WrongMap),
        };
        Ok(match self.ends {
            Ends::Saturate => c.resolve_decode(at, &Control::default()).0,
            #[cfg(feature = "controls")]
            Ends::Blank => {
                let control = Control {
                    over: [[Some(engine::edge::Kind::Blank); 2]; 2],
                    ..Control::default()
                };
                c.resolve_decode(at, &control).0
            }
            #[cfg(feature = "controls")]
            Ends::Unmodified => c.decode::<Defaults, f64>(at[0], at[1]),
        })
    }
}

/// The pixels on every edge and corner, well past the square, that the evaluator counts saturated (a corner whose held
/// coordinate is at the vertex shows the vertex system and is counted as itself, so it is not one).
fn saturated_points() -> Vec<[f64; 2]> {
    use engine::edge::resolve::{Control, EdgeResolve};
    let chart = |eps_m| kernel::chart::MassSimplex { nu0: 0.5, eps_m };
    let far = [-1e6, -50.0, -3.0, 3.0, 50.0, 1e6];
    let inside = [0.2, 0.8];
    let mut v = Vec::new();
    for &f in &far {
        for &o in &inside {
            v.push([f, o]);
            v.push([o, f]);
        }
        for &g in &far {
            v.push([f, g]);
        }
    }
    v.retain(|&at| {
        [1e-4, 1e-5].into_iter().all(|e| {
            chart(e).resolve_decode(at, &Control::default()).1.count
                == engine::edge::Count::Saturated
        })
    });
    v
}

/// One pair's checks; the number of the 65 shares held.
fn check_saturated_pair(leaves: &Sat, show: Show<Sat>) -> usize {
    use engine::edge::resolve::{Control, EdgeResolve};
    let (va, vb) = direct_ends();
    let blend = Blend::new(va.clone(), vb.clone(), BlendPath::BlockLine, 0.5).unwrap();
    let chart = kernel::chart::MassSimplex {
        nu0: 0.5,
        eps_m: leaves.eps_m,
    };
    let eps = mass::m01_epsilon::<f64>();
    for (at, view) in [(leaves.a, &va), (leaves.b, &vb)] {
        let own = leaves.decode(view, [0.5, 0.5]).unwrap();
        assert!(
            own.degenerate.is_none()
                && own.masses.m.iter().all(|x| x.is_finite() && *x > 0.0)
                && own.masses.m01 >= eps,
            "an end is not valid at {at:?}: {:?}",
            own.masses
        );
        let r = chart.resolve_decode(at, &Control::default()).1;
        assert_eq!(
            r.count,
            engine::edge::Count::Saturated,
            "an end is not a saturated pixel at {at:?}"
        );
    }
    for (s, view) in [(0.0, &va), (1.0, &vb)] {
        let shown = held(&blend, leaves, s);
        assert_eq!(
            words(state(&shown).0),
            words(&leaves.decode(view, [0.5, 0.5]).unwrap()),
            "the blend's end at s = {s} is not the end's own"
        );
    }
    let (mu0, mu1) = (
        plain(&blend, leaves, 0.0).0.mu,
        plain(&blend, leaves, 1.0).0.mu,
    );
    let bound = 2.0 * (mu1[0] - mu0[0]).abs().max((mu1[1] - mu0[1]).abs()) / 64.0 + 1e-9;
    let ulp = eps.next_up() - eps;
    let mut last: Option<f64> = None;
    let mut held_shares = 0;
    for k in 0..=64 {
        let s = f64::from(k) / 64.0;
        let (blocks, plain_masses) = plain(&blend, leaves, s);
        let pixel = show(&blend, leaves, s);
        let (d, f) = state(&pixel);
        let ctx = format!(
            "s = {s}, ends {:?} {:?}, buffer {:e}, plain M₀₁ {:e}",
            leaves.a, leaves.b, leaves.eps_m, plain_masses.m01
        );
        assert!(
            d.degenerate.is_none() && d.masses.degenerate.is_none(),
            "the pixel is tagged at {ctx}"
        );
        if k == 0 || k == 64 {
            // The end rule shows the end's own decode, checked bit for bit above; the block line misses it by rounding.
            continue;
        }
        assert_eq!(
            f.m01_held,
            plain_masses.m01 < eps,
            "the pixel is held where it should not be, or not held where it should, at {ctx}"
        );
        if f.m01_held {
            held_shares += 1;
            assert!(
                (d.masses.m01 - eps).abs() <= 4.0 * ulp,
                "the held M₀₁ {:e} is not at the guard at {ctx}",
                d.masses.m01
            );
            let ratio = libm::exp(blocks.mu[0]);
            assert!(
                ((d.masses.m[1] / d.masses.m[0]) - ratio).abs() <= 1e-12 * ratio,
                "the held m₁/m₀ {:e} is not the blend's {ratio:e} at {ctx}",
                d.masses.m[1] / d.masses.m[0]
            );
            let got = Blocks::of(&d.ic);
            for (x, y) in got
                .n
                .iter()
                .chain(&got.p_rho)
                .chain(&got.p_lambda)
                .zip(blocks.n.iter().chain(&blocks.p_rho).chain(&blocks.p_lambda))
            {
                assert!(
                    (x - y).abs() <= 1e-12,
                    "the hold moved the shape or momenta at {ctx}"
                );
            }
        } else {
            assert!(
                (d.masses.m01 - plain_masses.m01).abs() <= 4.0 * f64::EPSILON * plain_masses.m01,
                "the pixel is not the plain blend's at {ctx}"
            );
        }
        if let Some(l) = last {
            assert!(
                (libm::log(d.masses.m01) - libm::log(l)).abs() <= bound,
                "M₀₁ jumps from {l:e} to {:e}, bound {bound:e} in its logarithm, at {ctx}",
                d.masses.m01
            );
        }
        last = Some(d.masses.m01);
    }
    held_shares
}

fn check_saturated_ends(ends: Ends, show: Show<Sat>) {
    let points = saturated_points();
    let (mut pairs, mut dipping, mut widest) = (0, 0, (0, [0.0; 2], [0.0; 2], 0.0));
    for eps_m in [1e-4, 1e-5] {
        for &a in &points {
            for &b in &points {
                if a == b {
                    continue;
                }
                pairs += 1;
                let held = check_saturated_pair(&Sat { eps_m, ends, a, b }, show);
                dipping += usize::from(held > 0);
                if held > widest.0 {
                    widest = (held, a, b, eps_m);
                }
            }
        }
    }
    println!(
        "saturated ends: {} saturated pixels, {pairs} pairs, {dipping} dip below ε_M01 and are held; the widest hold is {} of 65 shares, ends {:?} {:?} at ε_m {:e}",
        points.len(),
        widest.0,
        widest.1,
        widest.2,
        widest.3
    );
    assert!(
        dipping > 0,
        "no pair of saturated ends dips: the arm is vacuous"
    );
}

#[test]
fn blend_saturated_ends() {
    check_saturated_ends(Ends::Saturate, held);
}

negative_control!(
    blend_saturated_ends,
    "the blend without the hold",
    expected = "the pixel is tagged",
    check_saturated_ends(Ends::Saturate, unheld)
);

/// One pair, for the controls on the ends: a pair that dips (so the hold applies) and one that does not.
fn one_pair(ends: Ends, dips: bool) {
    let (eps_m, a, b) = if dips {
        (1e-5, [-1e6, 0.2], [-50.0, 1e6])
    } else {
        (1e-4, [-3.0, 1.2], [-3.0, 50.0])
    };
    let held_shares = check_saturated_pair(&Sat { eps_m, ends, a, b }, held);
    assert_eq!(held_shares > 0, dips, "the pair's hold is not as expected");
}

#[test]
fn blend_saturated_ends_saturated() {
    one_pair(Ends::Saturate, false);
}

negative_control!(
    blend_saturated_ends_saturated,
    "the saturate arm swapped for blank",
    expected = "an end is not valid",
    one_pair(Ends::Blank, false)
);

#[test]
fn blend_saturated_ends_inside_simplex() {
    one_pair(Ends::Saturate, true);
}

negative_control!(
    blend_saturated_ends_inside_simplex,
    "the ends decoded past the square by the unmodified formula",
    expected = "an end is not valid",
    one_pair(Ends::Unmodified, true)
);

// ── blend_saturated_ends_ratio ─────────────────────────────────────────────────────────────────────────────────────
//
// Pass: the hold keeps `m₁/m₀` to `1e-12` relative where `m₁ ≪ m₀`, ratios `2·10⁻⁷` and `10⁻¹⁰`. Control: the light
// pair formed as `M₀₁ − m₀`, which cancels, misses it.

fn check_ratio(light: fn(f64, f64) -> f64) {
    for ratio in [2.2123470514788504e-7, 1e-10] {
        let eps = mass::m01_epsilon::<f64>();
        let m0 = eps / (1.0 + ratio);
        let m1 = light(eps, ratio);
        let got = m1 / m0;
        assert!(
            (got - ratio).abs() <= 1e-12 * ratio,
            "the kept ratio {got:e} is not {ratio:e}"
        );
    }
    // The shipped hold on a dipping state keeps it.
    let masses = masses_of([libm::log(2.2123470514788504e-7), 12.0]);
    assert!(masses.degenerate.is_some(), "the fixture does not dip");
    let (held, flag) = engine::path::blend::hold_m01(masses, 2.2123470514788504e-7);
    assert!(flag, "the hold did not hold");
    let want = 2.2123470514788504e-7;
    assert!(
        (held.m[1] / held.m[0] - want).abs() <= 1e-12 * want,
        "the held ratio {:e} is not {want:e}",
        held.m[1] / held.m[0]
    );
}

#[test]
fn blend_saturated_ends_ratio() {
    check_ratio(|pair, ratio| pair / (1.0 + 1.0 / ratio));
}

negative_control!(
    blend_saturated_ends_ratio,
    "the light pair formed as a difference",
    expected = "the kept ratio",
    check_ratio(|pair, ratio| pair - pair / (1.0 + ratio))
);

// ── blend_cover_table, blend_cover_blank ───────────────────────────────────────────────────────────────────────────

use engine::blend_cover::{address, cover, Bit};
use std::num::NonZeroUsize;

/// The latent map's leaves with end A tagged `M01_TINY` in the left quarter of the addresses.
struct LeftTiny;

impl Leaves for LeftTiny {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = Latent::new().decode(view, p)?;
        if view.sim.plane.z0 == plane_a().z0 && p[0] < 0.25 {
            d.degenerate = Some(Degenerate::M01Tiny);
        }
        Ok(d)
    }
}

const COVER: [usize; 2] = [24, 16];

fn cover_blend(s: f64) -> Blend {
    Blend::new(
        latent(&plane_a()),
        latent(&plane_b()),
        BlendPath::BlockLine,
        s,
    )
    .unwrap()
}

fn threads(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).expect("threads")
}

fn check_cover_table(built_at: f64) {
    let one = cover(&cover_blend(built_at), &LeftTiny, COVER, threads(1)).unwrap();
    let three = cover(&cover_blend(built_at), &LeftTiny, COVER, threads(3)).unwrap();
    assert_eq!(one, three, "the cover is the same on any thread count");
    let blend = cover_blend(0.37);
    let words = kernel::stage::decode::ic_words();
    for i in 0..COVER[0] * COVER[1] {
        let mut want = vec![0u32; words];
        if let Pixel::State { decoded, .. } = blend.decode(&LeftTiny, address(COVER, i)).unwrap() {
            let ic = &decoded.ic;
            let narrowed = Ic {
                m: ic.m.map(|x| x as f32),
                r: ic.r.map(|v| v.map(|x| x as f32)),
                p: ic.p.map(|v| v.map(|x| x as f32)),
            };
            kernel::stage::decode::write_ic(&mut want, 0, &narrowed);
        }
        assert_eq!(
            &one.words[i * words..(i + 1) * words],
            &want[..],
            "sample {i}: the cover is the blend's own decode"
        );
    }
}

#[test]
fn blend_cover_table() {
    check_cover_table(0.37);
}

negative_control!(
    blend_cover_table,
    "the cover built at another share",
    expected = "the cover is the blend's own decode",
    check_cover_table(0.5)
);

fn check_cover_blank(mask_blanks: bool) {
    let c = cover(&cover_blend(0.37), &LeftTiny, COVER, threads(2)).unwrap();
    for i in 0..COVER[0] * COVER[1] {
        let blank = i % COVER[0] < 6;
        let masked = mask_blanks && Bit::Blank.is_in(c.mask[i]);
        assert_eq!(
            masked, blank,
            "sample {i}: blank exactly in the first six columns"
        );
        if blank {
            let words = kernel::stage::decode::ic_words();
            assert!(c.words[i * words..(i + 1) * words].iter().all(|w| *w == 0));
        }
    }
}

#[test]
fn blend_cover_blank() {
    check_cover_blank(true);
}

negative_control!(
    blend_cover_blank,
    "a cover that masks nothing",
    expected = "blank exactly in the first six columns",
    check_cover_blank(false)
);

// ── blend_cover_flags ──────────────────────────────────────────────────────────────────────────────────────────────

/// The mask of a cover against the blend's own flags, sample by sample, and how many samples set each. `swapped` reads
/// each flag from the other's bit.
fn cover_flags<L: Leaves + Sync>(
    blend: &Blend,
    leaves: &L,
    size: [usize; 2],
    swapped: bool,
) -> (usize, usize) {
    let c = cover(blend, leaves, size, threads(2)).unwrap();
    let (mut ties, mut held) = (0, 0);
    for i in 0..size[0] * size[1] {
        let Pixel::State { flags, .. } = blend.decode(leaves, address(size, i)).unwrap() else {
            panic!("sample {i}: a blank");
        };
        let (tie_bit, held_bit) = if swapped {
            (Bit::M01Held, Bit::AntipodalTie)
        } else {
            (Bit::AntipodalTie, Bit::M01Held)
        };
        assert_eq!(
            tie_bit.is_in(c.mask[i]),
            flags.antipodal_tie,
            "sample {i}: the tie bit is the blend's tie flag"
        );
        assert_eq!(
            held_bit.is_in(c.mask[i]),
            flags.m01_held,
            "sample {i}: the held bit is the blend's held flag"
        );
        ties += usize::from(flags.antipodal_tie);
        held += usize::from(flags.m01_held);
    }
    (ties, held)
}

fn check_cover_flags(swapped: bool) {
    let (a, b) = direct_ends();
    let dip = Blend::new(a, b, BlendPath::BlockLine, 0.5).unwrap();
    let (ties, held) = cover_flags(&dip, &arm1(30.0), COVER, swapped);
    assert_eq!(
        (ties, held),
        (0, COVER[0] * COVER[1]),
        "the dip fixture holds every sample and ties none"
    );

    let mut chart = sphere();
    chart.scale = std::f64::consts::PI;
    let leaves = (
        Latent::new(),
        ChartLeaves::<_, Defaults>::new(chart).expect("a registry chart"),
    );
    let window = |x: f64| Window {
        centre: [x, 0.5],
        half: [0.02, 0.02],
    };
    let antipodes = Blend::new(
        sphere_view(window(0.5)),
        sphere_view(window(1.0)),
        BlendPath::BlockLine,
        0.5,
    )
    .unwrap();
    // The tie is the exact centre pixel, which only an odd size has.
    let (ties, held) = cover_flags(&antipodes, &leaves, [33, 33], swapped);
    assert!(
        ties > 0 && held == 0,
        "the antipodal fixture ties samples: {ties} ties, {held} held"
    );
}

#[test]
fn blend_cover_flags() {
    check_cover_flags(false);
}

negative_control!(
    blend_cover_flags,
    "each flag read from the other's bit",
    expected = "is the blend's",
    check_cover_flags(true)
);
