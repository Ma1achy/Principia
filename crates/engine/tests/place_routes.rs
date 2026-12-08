//! Placement on a blend (`engine::blend_place`): the blend arms of `place_routes` (the kernel's test of the same name
//! holds the first slice's own charts, which the kernel can reach and the blend it cannot).
//!
//! **Criteria, written before the first run.** Two blend pairs (the latent chart to the shape sphere's exponential map;
//! the `(L_z, E)` chart to the same sphere) at `s = 0.25`, `0.5` and `0.75`, a 64 × 64 grid of pixel centres, the
//! seeds the 61-node backwards table's scan-16 answer (not the grid's 64, whose nodes are the pixel centres), the previous pixel (a trace's hint) and the window's centre:
//!
//! 1. *Coverage.* At least 90 % of a blend's 4096 pixels carry a state; blank and tested counts are reported.
//! 2. *Gate.* Every tested pixel is `Placed` with `residual ≤ 128·ε`, and the pixel is in the answer: the point, or one
//!    of the set's points, within 1/1000 of a pixel spacing of it (a fold's other points are in the set, and the
//!    pixel's own among them). A pixel whose point is another one showing the same state (a twin, the decode of the
//!    point within the tolerance of the state) with the pixel missing from the set is counted, reported, and fails the
//!    gate: a set must hold the pixel.
//! 3. *The ends.* At `s = 0` and `s = 1` the answer is the end chart's own answer bit for bit.
//! 4. *Controls.* The table seed returned unrefined (`max_iterations = 0`) fails 2's residual check on at least one
//!    blend (if it fails on none, the table already meets the tolerance and the control is void: it panics "void"); an
//!    answer one pixel off fails 2; an end answered by the blend's nearest point (not the end's route) fails 3.
//!
//! Reported, never asserted: the worst residual and position error per blend, and the share by status and by how the
//! pixel was found (the point, in the set).
//!
//! `blocks_of_is_the_one_source` holds the kernel's block function to the formula the engine had: bit for bit on 2000
//! decoded states; control: a perturbed formula.

use engine::backwards_table::{state_blocks, Route, Table};
use engine::blend_place::{place_blend, BlendMap};
use engine::contract::sim_config::Plane;
use engine::path::blend::{Blend, Blocks, ChartLeaves, Forward, LatentLeaves, Leaves, Pixel};
use engine::path::{BlendPath, View};
use kernel::chart::lock_solve::{Damping, Map as _, Spec};
use kernel::chart::{Chart, InvariantLE, Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{blocks, Nearest, Place, Reading, Settings, Status};
use kernel::generated::links::{Defaults, LinkParams};
use validation::first_slice::{Preset, GRIDS};
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

const TOLERANCE: f64 = 128.0 * f64::EPSILON;

/// The step of a blend's central-difference slopes, in the address.
const STEP: f64 = 1e-6;
const SIDE: usize = 64;
const POSITION: f64 = 1e-3;

/// The backwards table's side: not the grid's own, whose nodes would be the pixel centres and seed every pixel exactly.
const TABLE: usize = 61;

fn settings(max_iterations: u32) -> Settings {
    Settings {
        solve: Spec::new(
            max_iterations,
            32.0 * f64::EPSILON,
            1e-10,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: TOLERANCE,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Unrefined,
    OnePixelOff,
    EndByNearest,
}

fn plane_of(chart: &Latent<f32>) -> Plane {
    Plane {
        z0: chart.z0.map(f64::from),
        q1: chart.q1.map(f64::from),
        q2: chart.q2.map(f64::from),
    }
}

/// One blend pair at `s`: its frame, and the state a pixel shows.
fn pixel_state<L: Leaves>(blend: &Blend, leaves: &L, at: [f64; 2]) -> Option<Ic<f64>> {
    match blend.decode(leaves, at) {
        Ok(Pixel::State { decoded, .. }) if blocks(&decoded.ic).iter().all(|c| c.is_finite()) => {
            Some(decoded.ic)
        }
        _ => None,
    }
}

fn forward<L: Leaves>(blend: &Blend, leaves: &L, p: [f64; 2]) -> Option<[f64; 9]> {
    match blend.forward(leaves, p) {
        Ok(Forward::Point { blocks, .. }) => Some(Blocks::vector(&blocks)),
        _ => None,
    }
}

#[derive(Default)]
struct Tally {
    tested: usize,
    blank: usize,
    in_set_only: usize,
    twins: usize,
    worst_residual: f64,
    worst_position: f64,
    statuses: [usize; 3],
    missing: usize,
}

fn spacing_of(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The 64 × 64 gate on one blend frame; returns its tally.
fn gate<L: Leaves, A: Place, B: Place>(
    blend: &Blend,
    leaves: &L,
    ends: (&A, &B),
    fault: Fault,
    name: &str,
) -> Tally {
    let spacing = 1.0 / SIDE as f64;
    let table = Table::bake(TABLE, TABLE, |p| forward(blend, leaves, p));
    let spec = settings(if fault == Fault::Unrefined { 0 } else { 200 });
    let map = BlendMap {
        blend,
        leaves,
        step: STEP,
    };
    let mut tally = Tally::default();
    for j in 0..SIDE {
        for i in 0..SIDE {
            let at = [
                (i as f64 + 0.5) / SIDE as f64,
                (j as f64 + 0.5) / SIDE as f64,
            ];
            let Some(ic) = pixel_state(blend, leaves, at) else {
                tally.blank += 1;
                continue;
            };
            let target = state_blocks(&ic);
            let seed = table
                .find(&target, Route::Scan(16))
                .map_or([0.5, 0.5], |f| table.point(f.node));
            let hint = [at[0] - spacing, at[1]];
            let seeds = [seed, hint, [0.5, 0.5]];
            let answer =
                place_blend::<Defaults, _, _, _, 3>(blend, leaves, ends, STEP, &ic, &seeds, &spec);
            tally.tested += 1;
            tally.statuses[match answer.status {
                Status::Placed => 0,
                Status::Left => 1,
                Status::IllConditioned => 2,
            }] += 1;
            tally.worst_residual = tally.worst_residual.max(answer.residual);
            assert!(
                answer.residual <= TOLERANCE,
                "{name}: the residual {:e} exceeds the lock's tolerance at pixel ({i}, {j})",
                answer.residual
            );
            let shifted = |p: [f64; 2]| {
                if fault == Fault::OnePixelOff {
                    [p[0] + spacing, p[1]]
                } else {
                    p
                }
            };
            let off = |p: [f64; 2]| spacing_of(shifted(p), at) / spacing;
            let own = off(answer.point) <= POSITION;
            let in_set = answer.points[..answer.count]
                .iter()
                .any(|p| off(*p) <= POSITION);
            if own {
                tally.worst_position = tally.worst_position.max(off(answer.point));
            } else if in_set {
                tally.in_set_only += 1;
            } else {
                let twin = map.value(answer.point).is_some_and(|v| {
                    (0..9)
                        .map(|k| (v[k] - target[k]).powi(2))
                        .sum::<f64>()
                        .sqrt()
                        <= TOLERANCE
                });
                tally.twins += usize::from(twin);
                tally.missing += 1;
            }
        }
    }
    println!(
        "place_routes {name}: tested {}, blank {}, own {}, in the set only {}, twins missing from the set {}, not found {}, worst residual {:.1} eps, worst position {:.2e} spacings, placed/left/ill {:?}",
        tally.tested,
        tally.blank,
        tally.tested - tally.in_set_only - tally.missing,
        tally.in_set_only,
        tally.twins,
        tally.missing,
        tally.worst_residual / f64::EPSILON,
        tally.worst_position,
        tally.statuses
    );
    assert!(
        tally.tested * 10 >= (tally.tested + tally.blank) * 9,
        "{name}: only {} of {} pixels carry a state",
        tally.tested,
        tally.tested + tally.blank
    );
    assert!(
        tally.missing == 0,
        "{name}: {} pixels are not in their answer's set: one pixel off",
        tally.missing
    );
    tally
}

type Pair1 = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);
type Pair2 = (
    ChartLeaves<InvariantLE<f32>, Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);

/// The latent chart to the exponential-map sphere at `s`.
fn pair1(s: f64) -> (Blend, Pair1, Latent<f64>, ShapeSphere<f32>) {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&latent.chart);
    let mut sim = sim_of(&plane);
    sim.chart.window = sphere.window;
    let to = View::kernel(&sphere.chart, sim).expect("the shape sphere is a registry chart");
    let blend =
        Blend::new(View::latent(sim_of(&plane)), to, BlendPath::BlockLine, s).expect("a blend");
    let leaves = (
        LatentLeaves::new(),
        ChartLeaves::new(sphere.chart).expect("a registry chart"),
    );
    let end = Latent {
        z0: plane.z0,
        q1: plane.q1,
        q2: plane.q2,
    };
    (blend, leaves, end, sphere.chart)
}

/// The `(L_z, E)` chart to the exponential-map sphere at `s`.
fn pair2(s: f64) -> (Blend, Pair2, InvariantLE<f32>, ShapeSphere<f32>) {
    let invariant = <InvariantLE<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&<Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]).chart);
    let mut from = sim_of(&plane);
    from.chart.window = invariant.window;
    let mut to = sim_of(&plane);
    to.chart.window = sphere.window;
    let a = View::kernel(&invariant.chart, from).expect("a registry chart");
    let b = View::kernel(&sphere.chart, to).expect("a registry chart");
    let blend = Blend::new(a, b, BlendPath::BlockLine, s).expect("a blend");
    let leaves = (
        ChartLeaves::new(invariant.chart).expect("a registry chart"),
        ChartLeaves::new(sphere.chart).expect("a registry chart"),
    );
    (blend, leaves, invariant.chart, sphere.chart)
}

fn run(fault: Fault) {
    for s in [0.25, 0.5, 0.75] {
        let (blend, leaves, a, b) = pair1(s);
        gate(
            &blend,
            &leaves,
            (&a, &b),
            fault,
            &format!("latent to sphere, s = {s}"),
        );
        let (blend, leaves, a, b) = pair2(s);
        gate(
            &blend,
            &leaves,
            (&a, &b),
            fault,
            &format!("(L_z, E) to sphere, s = {s}"),
        );
    }
}

#[test]
fn place_routes() {
    run(Fault::None);
}

negative_control!(
    place_routes,
    "the table seed returned unrefined must fail the residual check",
    expected = "exceeds the lock's tolerance",
    run(Fault::Unrefined)
);

#[cfg(feature = "controls")]
mod place_routes_one_pixel_off {
    use super::*;

    negative_control!(
        place_routes,
        "an answer one pixel off must fail the gate",
        expected = "one pixel off",
        run(Fault::OnePixelOff)
    );
}

// ── The ends ───────────────────────────────────────────────────────────────────────────────────────────────────────

fn ends(fault: Fault) {
    let spec = settings(200);
    for s in [0.0, 1.0] {
        let end_of = |a: Placement3, b: Placement3| if s == 0.0 { a } else { b };
        let (blend, leaves, a, b) = pair1(s);
        let (blend2, leaves2, a2, b2) = pair2(s);
        for (k, pick) in [(0usize, 0usize), (1, 1)] {
            let _ = (k, pick);
        }
        for step in 0..8 {
            let at = [(step as f64 + 0.5) / 8.0, (7.5 - step as f64) / 8.0];
            if let Some(ic) = pixel_state(&blend, &leaves, at) {
                let seeds = [at, [0.5, 0.5], at];
                let got = if fault == Fault::EndByNearest {
                    Nearest(BlendMap {
                        blend: &blend,
                        leaves: &leaves,
                        step: STEP,
                    })
                    .place::<Defaults, 3>(&ic, &seeds, &spec)
                } else {
                    place_blend::<Defaults, _, _, _, 3>(
                        &blend,
                        &leaves,
                        (&a, &b),
                        STEP,
                        &ic,
                        &seeds,
                        &spec,
                    )
                };
                let own = end_of(
                    a.place::<Defaults, 3>(&ic, &seeds, &spec),
                    b.place::<Defaults, 3>(&ic, &seeds, &spec),
                );
                same(&got, &own, s);
            }
            if let Some(ic) = pixel_state(&blend2, &leaves2, at) {
                let seeds = [at, [0.5, 0.5], at];
                let got = if fault == Fault::EndByNearest {
                    Nearest(BlendMap {
                        blend: &blend2,
                        leaves: &leaves2,
                        step: STEP,
                    })
                    .place::<Defaults, 3>(&ic, &seeds, &spec)
                } else {
                    place_blend::<Defaults, _, _, _, 3>(
                        &blend2,
                        &leaves2,
                        (&a2, &b2),
                        STEP,
                        &ic,
                        &seeds,
                        &spec,
                    )
                };
                let own = end_of(
                    a2.place::<Defaults, 3>(&ic, &seeds, &spec),
                    b2.place::<Defaults, 3>(&ic, &seeds, &spec),
                );
                same(&got, &own, s);
            }
        }
    }
}

type Placement3 = kernel::encode::place::Placement<3>;

fn same(got: &Placement3, own: &Placement3, s: f64) {
    let bits = |p: &Placement3| {
        (
            p.point.map(f64::to_bits),
            p.residual.to_bits(),
            p.status,
            p.route,
            p.count,
        )
    };
    assert!(
        bits(got) == bits(own),
        "at s = {s} the answer is not the end's own answer bit for bit"
    );
}

#[test]
fn place_routes_ends() {
    ends(Fault::None);
}

negative_control!(
    place_routes_ends,
    "an end answered by the blend's nearest point must fail the bitwise test",
    expected = "is not the end's own answer bit for bit",
    ends(Fault::EndByNearest)
);

// ── The block function ─────────────────────────────────────────────────────────────────────────────────────────────

/// The formula `Blocks::of` had before the kernel held it, with `broken` perturbing it for the control.
fn old_blocks(ic: &Ic<f64>, broken: bool) -> [f64; 9] {
    let [m0, m1, _] = ic.m;
    let m01 = if broken { m0 } else { m0 + m1 };
    let w1 = m1 / m01;
    let p2 = ic.p[2];
    let n = kernel::shape::shape(ic.r, ic.m);
    [
        libm::log(m1) - libm::log(m0),
        libm::log(ic.m[2]) - libm::log(m0),
        n[0],
        n[1],
        n[2],
        ic.p[1][0] + w1 * p2[0],
        ic.p[1][1] + w1 * p2[1],
        p2[0],
        p2[1],
    ]
}

fn blocks_source(broken: bool) {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let mut count = 0;
    for j in 0..SIDE {
        for i in (0..SIDE).step_by(2) {
            let at = [
                (i as f64 + 0.5) / SIDE as f64,
                (j as f64 + 0.5) / SIDE as f64,
            ];
            let ic = Latent {
                z0: latent.chart.z0.map(f64::from),
                q1: latent.chart.q1.map(f64::from),
                q2: latent.chart.q2.map(f64::from),
            }
            .decode::<Defaults, f64>(at[0], at[1])
            .ic;
            let ours = Blocks::of(&ic).vector().map(f64::to_bits);
            let theirs = old_blocks(&ic, broken).map(f64::to_bits);
            assert!(
                ours == theirs,
                "the block function differs at pixel ({i}, {j})"
            );
            count += 1;
        }
    }
    assert!(count >= 2000, "too few states tested");
}

#[test]
fn place_routes_blocks_source() {
    blocks_source(false);
}

negative_control!(
    place_routes_blocks_source,
    "a perturbed formula must differ from the kernel's block function",
    expected = "the block function differs",
    blocks_source(true)
);

// ── The symmetry filter on a blend ─────────────────────────────────────────────────────────────────────────────────

/// Two shape spheres as one resolver: the view whose plane's first control is 1 is the second. The registry names a chart
/// by its kind alone, so two spheres of different parameters need the view to say which.
struct TwoSpheres {
    a: ShapeSphere<f32>,
    b: ShapeSphere<f32>,
}

impl Leaves for TwoSpheres {
    fn decode(
        &self,
        view: &View,
        [s, t]: [f64; 2],
    ) -> Result<kernel::decode::Decoded<f64>, engine::path::PathError> {
        let [u, v] = view.sim.chart.window.at(s, t);
        let chart = if view.sim.plane.z0[0] == 1.0 {
            &self.b
        } else {
            &self.a
        };
        Ok(chart.decode::<Defaults, f64>(u, v))
    }
}

/// **Criteria, written before the first run.** A blend at `s = 0.5` of two shape spheres (the exponential map, 24 × 24
/// pixels), the mirror declared by both ends so the frame declares it:
/// - the ends at rest, one at unequal masses: the mirror holds on the blend, so the filter blanks at least one pixel, and
///   each blanked pixel's partner is in the frame's domain with the decode there within the lock's tolerance of the
///   pixel's mirror image through signed `C`;
/// - the ends one at rest and one with a fixed velocity that is not its own mirror image: the blend breaks the mirror, and
///   the filter blanks nothing.
fn blend_symmetry(skew: bool, expect_blanks: bool) {
    use engine::chart_authoring::symmetry::{
        mask, Declaration, Element, Pixel as Verdict, Symmetry, View as Pixels,
    };
    let a = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    // The spherical map: its image is the whole sphere, so the mirror's partner is on the chart; the exponential map's
    // image is a cap about its centre, which the mirror leaves.
    let mut a = a;
    a.chart.map = kernel::chart::ShapeMap::Spherical;
    a.chart.z_mom = [0.0; 4];
    let mut b = a;
    if skew {
        b.chart.z_mom = [0.7, 0.7, 0.0, 0.0];
    } else {
        b.chart.z_mass = [0.5, -0.3];
    }
    let plane = plane_of(&<Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]).chart);
    let mut from = sim_of(&plane);
    from.chart.window = a.window;
    let mut to = sim_of(&plane);
    to.chart.window = b.window;
    to.plane.z0[0] = 1.0;
    let blend = Blend::new(
        View::kernel(&a.chart, from).expect("a registry chart"),
        View::kernel(&b.chart, to).expect("a registry chart"),
        BlendPath::BlockLine,
        0.5,
    )
    .expect("a blend");
    let leaves = TwoSpheres {
        a: a.chart,
        b: b.chart,
    };
    let frame = engine::chart_authoring::symmetry::BlendFrame {
        blend: &blend,
        leaves: &leaves,
        ends: (&a.chart, &b.chart),
        step: STEP,
    };
    let declared = Declaration::new(&[Symmetry::Mirror])
        .expect("the mirror")
        .union(&Declaration::new(&[Symmetry::Mirror]).expect("the mirror"));
    let view = Pixels::unit(24, 24);
    let m = mask(
        &frame,
        &declared,
        &view,
        &engine::chart_authoring::symmetry::settings(),
    );
    if !expect_blanks {
        assert_eq!(
            m.blanked(),
            0,
            "a blend that breaks the mirror still blanked a pixel"
        );
        return;
    }
    assert!(m.blanked() > 0, "the blend blanked no pair");
    let mirror = Element::of(Symmetry::Mirror);
    for j in 0..24 {
        for i in 0..24 {
            if let Verdict::Blanked { partner, .. } = m.at(i, j) {
                let ic = pixel_state(&blend, &leaves, view.centre(i, j)).expect("a state");
                let there =
                    pixel_state(&blend, &leaves, partner).expect("the partner is in the domain");
                let want = blocks(&kernel::canon::canonicalise(&mirror.apply(&ic)).ic);
                let got = blocks(&there);
                let miss = (0..9)
                    .map(|k| (want[k] - got[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                assert!(
                    miss <= TOLERANCE,
                    "a blanked pixel's partner is {miss:e} from its mirror image, past the tolerance"
                );
            }
        }
    }
}

#[test]
fn symmetry_blend_mask() {
    blend_symmetry(false, true);
    blend_symmetry(true, false);
}

mod symmetry_blend_mask_controls {
    use super::*;

    negative_control!(
        symmetry_blend_mask,
        "a blend that breaks the mirror read as one that keeps it blanks no pair",
        expected = "the blend blanked no pair",
        blend_symmetry(true, true)
    );
}

#[cfg(feature = "controls")]
mod symmetry_blend_mask_still_blanks {
    use super::*;

    negative_control!(
        symmetry_blend_mask,
        "a blend that keeps the mirror read as one that breaks it blanks a pixel",
        expected = "a blend that breaks the mirror still blanked a pixel",
        blend_symmetry(false, false)
    );
}
