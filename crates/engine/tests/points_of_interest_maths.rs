//! Points of interest's maths (`engine::points_of_interest`): the mark `place` gives a saved point, and the near-match.
//!
//! **Criteria, written before the first run.** Three frames of 64 × 64 pixel centres: the latent chart to the shape
//! sphere's exponential map at `s = 0` and `s = 0.5`, and the `(L_z, E)` chart to the same sphere at `s = 0.25`. Six
//! fixed pixels per frame are saved as points (the state the pixel shows). The lock's tolerance is `128·ε` in the block
//! metric, `place`'s own.
//!
//! 1. *In the chart.* Every point's mark is `Filled`, its off-slice distance at most the tolerance, `at` within 1/1000
//!    of a pixel spacing of the pixel's centre, and `pixel_of(at)` the pixel. At `s = 0.5` this is the mid-morph claim
//!    under the lock's tolerance (not only "to pixel resolution"); the measured worst residual and position are reported.
//! 2. *Off the chart.* A point whose momentum is moved off the slice (block distance `d` from the pixel's state, at
//!    least 1000 tolerances) is `Hollow`, its off-slice distance above the tolerance and at most `d` (the pixel's own
//!    state is a seed, and a descent from it never ends farther).
//! 3. *Near-match, one property.* Rows `E`, `L_z` and `α`: the point's own pixel measures exactly 0 and matches; the
//!    match is a strict subset of the frame (under half its pixels); a second point's value as the match's value does
//!    not match the first point's pixel.
//! 4. *Two and three properties.* The match set of several properties is within the intersection of each one's.
//! 5. *Gauge.* The point saved at another scale (a similarity: `r → 2r`, `p → p/√2`, the masses kept) measures at most
//!    1e-9 at its pixel, the rows being read at its `I = 1` representative; read at the stored scale, `E` misses.
//! 6. *Off the keys.* Saving a point changes no byte of the `SimConfig`'s canonical record.
//! 8. *Across a morph.* On the latent→sphere pair at `s` = 0, 0.25, 0.5, 0.75, 1, and on the `(L_z, E)`→sphere pair at the
//!    same `s`, criterion 1 holds on every frame (the ends included, where the end chart's own coordinates answer), and
//!    the one-property match of `E` through each point's pixel contains that pixel. If an end's answer does not land on
//!    the pixel, `mark_blend` has to map it through the end's window.
//! 7. *The tolerance's calibration* (`points_of_interest_maths_tolerance`). Candidates 1/512, 1/256, 1/128, 1/64, 1/32
//!    of a property's range. Over the three frames' six points and the three properties: **(C1)** at least 90 % of the
//!    matched pixels of a one-property match have a matched neighbour among their eight (a line, not specks); **(C2)** the
//!    median matched share of the frame is at most 6 % (a line, not a blob); **(C3)** the median number of pixels matching
//!    all three properties is at most 4 (a near-match is a few places). The proposal is the smallest candidate meeting
//!    all three; the register's value must equal it. A tighter candidate must fail C1 or leave the point's own pixel
//!    alone; a looser one must fail C2 or C3. Reported, never asserted: each candidate's shares, and those of 1/1024 and 1/2048.

use engine::backwards_table::{state_blocks, Route, Table};
use engine::chart_authoring::registry::Registry;
use engine::contract::sim_config::Plane;
use engine::path::blend::{Blend, Blocks, ChartLeaves, Forward, LatentLeaves, Leaves, Pixel};
use engine::path::{BlendPath, View};
use engine::points_of_interest::{
    is_match, mark_blend, match_measure, pixel_of, properties, value_at, Mark, MatchError, Point,
    PointError, PointStore, NEAR_MATCH_TOLERANCE,
};
use kernel::canon;
use kernel::chart::lock_solve::{Damping, Spec};
use kernel::chart::{InvariantLE, Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::place::{blocks, Place, Reading, Settings};
use kernel::generated::links::{Defaults, LinkParams};
use validation::first_slice::{Preset, GRIDS};
use validation::negative_control;

use crate::path_shim;
use path_shim::sim_of;

const TOLERANCE: f64 = 128.0 * f64::EPSILON;
const STEP: f64 = 1e-6;
const SIDE: usize = 64;
const TABLE: usize = 61;
const POSITION: f64 = 1e-3;
/// The pixels saved as points on every frame.
const PIXELS: [[usize; 2]; 6] = [[8, 8], [20, 40], [32, 32], [44, 12], [52, 52], [12, 52]];
const PROPERTIES: [&str; 3] = ["E", "L_z", "α"];

fn settings() -> Settings {
    Settings {
        solve: Spec::new(
            200,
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

fn plane_of(chart: &Latent<f32>) -> Plane {
    Plane {
        z0: chart.z0.map(f64::from),
        q1: chart.q1.map(f64::from),
        q2: chart.q2.map(f64::from),
    }
}

/// A frame: its blend, its leaves, its two end charts.
struct Frame<L: Leaves, A: Place, B: Place> {
    name: &'static str,
    blend: Blend,
    leaves: L,
    ends: (A, B),
}

type Frame1 = Frame<
    (
        LatentLeaves<Defaults>,
        ChartLeaves<ShapeSphere<f32>, Defaults>,
    ),
    Latent<f64>,
    ShapeSphere<f32>,
>;
type Frame2 = Frame<
    (
        ChartLeaves<InvariantLE<f32>, Defaults>,
        ChartLeaves<ShapeSphere<f32>, Defaults>,
    ),
    InvariantLE<f32>,
    ShapeSphere<f32>,
>;

fn pair1(s: f64) -> Frame1 {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&latent.chart);
    let mut sim = sim_of(&plane);
    sim.chart.window = sphere.window;
    let to = View::kernel(&sphere.chart, sim).expect("the shape sphere is a registry chart");
    Frame {
        name: "latent to sphere",
        blend: Blend::new(View::latent(sim_of(&plane)), to, BlendPath::BlockLine, s)
            .expect("a blend"),
        leaves: (
            LatentLeaves::new(),
            ChartLeaves::new(sphere.chart).expect("a registry chart"),
        ),
        ends: (
            Latent {
                z0: plane.z0,
                q1: plane.q1,
                q2: plane.q2,
            },
            sphere.chart,
        ),
    }
}

fn pair2(s: f64) -> Frame2 {
    let invariant = <InvariantLE<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&<Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]).chart);
    let mut from = sim_of(&plane);
    from.chart.window = invariant.window;
    let mut to = sim_of(&plane);
    to.chart.window = sphere.window;
    let a = View::kernel(&invariant.chart, from).expect("a registry chart");
    let b = View::kernel(&sphere.chart, to).expect("a registry chart");
    Frame {
        name: "(L_z, E) to sphere",
        blend: Blend::new(a, b, BlendPath::BlockLine, s).expect("a blend"),
        leaves: (
            ChartLeaves::new(invariant.chart).expect("a registry chart"),
            ChartLeaves::new(sphere.chart).expect("a registry chart"),
        ),
        ends: (invariant.chart, sphere.chart),
    }
}

fn centre(pixel: [usize; 2]) -> [f64; 2] {
    [
        (pixel[0] as f64 + 0.5) / SIDE as f64,
        (pixel[1] as f64 + 0.5) / SIDE as f64,
    ]
}

fn state<L: Leaves>(blend: &Blend, leaves: &L, pixel: [usize; 2]) -> Option<Ic<f64>> {
    match blend.decode(leaves, centre(pixel)) {
        Ok(Pixel::State { decoded, .. }) if blocks(&decoded.ic).iter().all(|c| c.is_finite()) => {
            Some(decoded.ic)
        }
        _ => None,
    }
}

fn states<L: Leaves>(blend: &Blend, leaves: &L) -> Vec<Option<Ic<f64>>> {
    (0..SIDE * SIDE)
        .map(|k| state(blend, leaves, [k % SIDE, k / SIDE]))
        .collect()
}

fn table_of<L: Leaves>(blend: &Blend, leaves: &L) -> Table {
    Table::bake(TABLE, TABLE, |p| match blend.forward(leaves, p) {
        Ok(Forward::Point { blocks, .. }) => Some(Blocks::vector(&blocks)),
        _ => None,
    })
}

/// The seeds of a call: the table's answer, the pixel itself and the window's centre.
fn seeds(table: &Table, ic: &Ic<f64>, at: [f64; 2]) -> [[f64; 2]; 3] {
    let table_seed = table
        .find(&state_blocks(ic), Route::Scan(16))
        .map_or([0.5, 0.5], |f| table.point(f.node));
    [table_seed, at, [0.5, 0.5]]
}

fn marked<L: Leaves, A: Place, B: Place>(
    f: &Frame<L, A, B>,
    table: &Table,
    p: &Point,
    at: [f64; 2],
    tolerance: f64,
) -> Mark<3> {
    mark_blend::<Defaults, _, _, _, 3>(
        &f.blend,
        &f.leaves,
        (&f.ends.0, &f.ends.1),
        STEP,
        p,
        &seeds(table, &p.state, at),
        &Settings {
            tolerance,
            ..settings()
        },
    )
}

fn spacings(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt() * SIDE as f64
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The saved point is the neighbouring pixel's state.
    OnePixelOff,
    /// A hollow star's tolerance is made infinite, so it is filled.
    EverythingFilled,
}

fn in_chart<L: Leaves, A: Place, B: Place>(f: &Frame<L, A, B>, fault: Fault) {
    let table = table_of(&f.blend, &f.leaves);
    let mut worst_residual = 0.0_f64;
    let mut worst_position = 0.0_f64;
    for pixel in PIXELS {
        let Some(ic) = state(&f.blend, &f.leaves, pixel) else {
            panic!("{}: pixel {pixel:?} is blank", f.name);
        };
        let saved = if fault == Fault::OnePixelOff {
            state(&f.blend, &f.leaves, [pixel[0] + 1, pixel[1]]).expect("a neighbour")
        } else {
            ic
        };
        let point = Point {
            name: "p".into(),
            state: saved,
        };
        let Mark::Filled { at, off_slice, .. } =
            marked(f, &table, &point, centre(pixel), TOLERANCE)
        else {
            panic!(
                "{}: the point of pixel {pixel:?} is not marked filled",
                f.name
            );
        };
        worst_residual = worst_residual.max(off_slice);
        let off = spacings(at, centre(pixel));
        assert!(
            off <= POSITION,
            "{}: the star is {off:e} spacings from pixel {pixel:?}: one pixel off",
            f.name
        );
        assert_eq!(pixel_of(at, SIDE), Some(pixel), "{}: one pixel off", f.name);
        worst_position = worst_position.max(off);
    }
    assert!(worst_residual <= TOLERANCE);
    println!(
        "points_of_interest_maths {} s = {}: six points filled, worst off-slice {:.1} eps, worst position {:.2e} spacings",
        f.name,
        f.blend.s(),
        worst_residual / f64::EPSILON,
        worst_position
    );
}

fn run_in_chart(fault: Fault) {
    in_chart(&pair1(0.0), fault);
    in_chart(&pair1(0.5), fault);
    in_chart(&pair2(0.25), fault);
}

/// Criterion 8: every frame of both morphs, and the match through each pixel.
fn run_morph(fault: Fault) {
    let e = rows(&["E"]);
    for s in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let (a, b) = (pair1(s), pair2(s));
        in_chart(&a, fault);
        in_chart(&b, fault);
        matches_through(&a.blend, &a.leaves, &e, fault);
        matches_through(&b.blend, &b.leaves, &e, fault);
    }
}

fn matches_through<L: Leaves>(
    blend: &Blend,
    leaves: &L,
    e: &[engine::chart_authoring::registry::Row],
    fault: Fault,
) {
    let frame = states(blend, leaves);
    for pixel in PIXELS {
        let mut point = frame[pixel[1] * SIDE + pixel[0]].expect("a state");
        if fault == Fault::OnePixelOff {
            point = frame[pixel[1] * SIDE + pixel[0] + 1].expect("a state");
        }
        let set = match_set(&[&e[0]], &point, &frame, NEAR_MATCH_TOLERANCE);
        assert!(
            set[pixel[1] * SIDE + pixel[0]],
            "s = {}: the match does not pass through the point's pixel",
            blend.s()
        );
    }
}

#[test]
fn points_of_interest_maths_morph() {
    run_morph(Fault::None);
}

negative_control!(
    points_of_interest_maths_morph,
    "a point saved from the neighbouring pixel must not match at, or be found at, its own pixel",
    expected = "one pixel off",
    run_morph(Fault::OnePixelOff)
);

#[test]
fn points_of_interest_maths_filled() {
    run_in_chart(Fault::None);
}

negative_control!(
    points_of_interest_maths_filled,
    "a point saved from the neighbouring pixel must not be found at its own pixel",
    expected = "one pixel off",
    run_in_chart(Fault::OnePixelOff)
);

fn off_chart<L: Leaves, A: Place, B: Place>(f: &Frame<L, A, B>, fault: Fault) {
    let table = table_of(&f.blend, &f.leaves);
    let mut tolerance = TOLERANCE;
    if fault == Fault::EverythingFilled {
        tolerance = f64::INFINITY;
    }
    for pixel in PIXELS {
        let ic = state(&f.blend, &f.leaves, pixel).expect("a state");
        let mut moved = ic;
        moved.p[0][1] += 0.05;
        let d = distance(&ic, &moved);
        assert!(
            d >= 1000.0 * TOLERANCE,
            "the move is {d:e}, too small to leave the slice"
        );
        let point = Point {
            name: "q".into(),
            state: moved,
        };
        let mark = marked(f, &table, &point, centre(pixel), tolerance);
        let Mark::Hollow { off_slice, at, .. } = mark else {
            panic!(
                "{}: an off-slice point is not a hollow star: {mark:?}",
                f.name
            );
        };
        assert!(
            off_slice > TOLERANCE,
            "{}: the distance {off_slice:e} is within the tolerance",
            f.name
        );
        assert!(
            off_slice <= d * (1.0 + 1e-9),
            "{}: the nearest point {off_slice:e} is farther than the pixel's own {d:e}",
            f.name
        );
        assert!(at.iter().all(|c| c.is_finite()));
    }
}

/// The block distance of two states' canonical forms: `place`'s own metric.
fn distance(a: &Ic<f64>, b: &Ic<f64>) -> f64 {
    let (a, b) = (
        blocks(&canon::canonicalise(a).ic),
        blocks(&canon::canonicalise(b).ic),
    );
    (0..9).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

#[test]
fn points_of_interest_maths_hollow() {
    off_chart(&pair1(0.5), Fault::None);
    off_chart(&pair2(0.25), Fault::None);
}

negative_control!(
    points_of_interest_maths_hollow,
    "an off-slice point under an infinite tolerance is filled, and must fail the hollow check",
    expected = "is not a hollow star",
    off_chart(&pair1(0.5), Fault::EverythingFilled)
);

// ── The near-match ─────────────────────────────────────────────────────────────────────────────────────────────────

fn rows(names: &[&str]) -> Vec<engine::chart_authoring::registry::Row> {
    let registry = Registry::standard();
    properties(&registry, names)
        .expect("registered properties")
        .into_iter()
        .copied()
        .collect()
}

fn match_set(
    rows: &[&engine::chart_authoring::registry::Row],
    point: &Ic<f64>,
    frame: &[Option<Ic<f64>>],
    tolerance: f64,
) -> Vec<bool> {
    match_measure(rows, point, frame)
        .expect("a measure")
        .into_iter()
        .map(|m| is_match(m, tolerance))
        .collect()
}

fn near_match(fault: Fault) {
    let f = pair1(0.5);
    let frame = states(&f.blend, &f.leaves);
    let all = rows(&PROPERTIES);
    let refs: Vec<_> = all.iter().collect();
    let index = |p: [usize; 2]| p[1] * SIDE + p[0];
    let own_pixel = PIXELS[2];
    let own = frame[index(own_pixel)].expect("a state");
    let other = frame[index(PIXELS[0])].expect("a state");
    // 1. one property
    let mut sets = Vec::new();
    for (k, row) in refs.iter().enumerate() {
        let wanted = if fault == Fault::OnePixelOff {
            other
        } else {
            own
        };
        let measure = match_measure(&[*row], &wanted, &frame).expect("a measure");
        let set: Vec<bool> = measure
            .iter()
            .map(|&m| is_match(m, NEAR_MATCH_TOLERANCE))
            .collect();
        assert_eq!(
            measure[index(own_pixel)],
            Some(0.0),
            "{}: the match does not pass through the point's pixel",
            row.name
        );
        assert!(
            set[index(own_pixel)],
            "{}: the match does not pass through the point's pixel",
            PROPERTIES[k]
        );
        let count = set.iter().filter(|&&m| m).count();
        assert!(
            count * 2 < frame.iter().flatten().count(),
            "{}: the match is not a line",
            row.name
        );
        sets.push(set);
    }
    // 4. several properties lie within each one's set
    for k in 1..=3 {
        let several = match_set(&refs[..k], &own, &frame, NEAR_MATCH_TOLERANCE);
        for (i, &m) in several.iter().enumerate() {
            assert!(
                !m || sets[..k].iter().all(|s| s[i]),
                "a {k}-property match lies outside a single property's"
            );
        }
        assert!(
            several[index(own_pixel)],
            "the {k}-property match misses the point's pixel"
        );
    }
}

#[test]
fn points_of_interest_maths_near_match() {
    near_match(Fault::None);
}

negative_control!(
    points_of_interest_maths_near_match,
    "another point's property values must not pass through the point's pixel",
    expected = "does not pass through the point's pixel",
    near_match(Fault::OnePixelOff)
);

fn gauge(fault: Fault) {
    let f = pair1(0.5);
    let ic = state(&f.blend, &f.leaves, PIXELS[2]).expect("a state");
    let scaled = Ic {
        m: ic.m,
        r: ic.r.map(|r| [2.0 * r[0], 2.0 * r[1]]),
        p: ic.p.map(|p| [p[0] / 2f64.sqrt(), p[1] / 2f64.sqrt()]),
    };
    for row in rows(&PROPERTIES) {
        let read = |s: &Ic<f64>| {
            if fault == Fault::OnePixelOff {
                (row.forward.expect("a forward"))(s)
            } else {
                value_at(&row, s).expect("a value")
            }
        };
        let (a, b) = (read(&ic), read(&scaled));
        let miss = (a - b).abs() / a.abs().max(1.0);
        assert!(
            miss <= 1e-9,
            "{}: the saved point misses by {miss:e}: read at its own scale",
            row.name
        );
    }
}

#[test]
fn points_of_interest_maths_gauge() {
    gauge(Fault::None);
}

negative_control!(
    points_of_interest_maths_gauge,
    "a property read at the stored scale must differ for a rescaled point",
    expected = "read at its own scale",
    gauge(Fault::OnePixelOff)
);

fn refusals(fault: Fault) {
    let registry = Registry::standard();
    assert_eq!(
        properties(&registry, &[]).err(),
        Some(MatchError::NoProperties)
    );
    assert!(matches!(
        properties(&registry, &["no such row"]),
        Err(MatchError::Unknown(_))
    ));
    let mut store = PointStore::default();
    let f = pair1(0.5);
    let ic = state(&f.blend, &f.leaves, PIXELS[0]).expect("a state");
    assert_eq!(store.save("", ic), Err(PointError::EmptyName));
    assert_eq!(store.save("a", ic), Ok(()));
    if fault == Fault::OnePixelOff {
        store.remove("a");
    }
    assert_eq!(
        store.save("a", ic),
        Err(PointError::Duplicate("a".into())),
        "a name saved twice is not refused"
    );
    let mut bad = ic;
    bad.p[1][0] = f64::NAN;
    assert_eq!(store.save("b", bad), Err(PointError::NotFinite));
    assert!(store.remove("a") && !store.remove("a"));
}

#[test]
fn points_of_interest_maths_refusals() {
    refusals(Fault::None);
}

negative_control!(
    points_of_interest_maths_refusals,
    "a name saved twice after its first is removed is accepted, and must fail the duplicate check",
    expected = "a name saved twice is not refused",
    refusals(Fault::OnePixelOff)
);

// ── Off the keys ───────────────────────────────────────────────────────────────────────────────────────────────────

fn off_keys(fault: Fault) {
    let f = pair1(0.5);
    let plane = plane_of(&<Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]).chart);
    let mut sim = sim_of(&plane);
    let before = engine::contract::view_state::export(&sim).expect("a record");
    let mut store = PointStore::default();
    let ic = state(&f.blend, &f.leaves, PIXELS[0]).expect("a state");
    store.save("a", ic).expect("saved");
    if fault == Fault::OnePixelOff {
        // The fault: the point written into a field the key reads.
        sim.plane.z0[0] = ic.m[0];
    }
    let after = engine::contract::view_state::export(&sim).expect("a record");
    assert_eq!(before, after, "saving a point changed the sim key's record");
}

#[test]
fn points_of_interest_maths_off_keys() {
    off_keys(Fault::None);
}

negative_control!(
    points_of_interest_maths_off_keys,
    "a point written into the sim's record must change it",
    expected = "changed the sim key's record",
    off_keys(Fault::OnePixelOff)
);

// ── The tolerance's calibration ────────────────────────────────────────────────────────────────────────────────────

/// Tighter than the candidates, reported only: the proposal's lower bound.
const REPORTED_TIGHTER: [f64; 2] = [1.0 / 2048.0, 1.0 / 1024.0];

const CANDIDATES: [f64; 5] = [
    1.0 / 512.0,
    1.0 / 256.0,
    1.0 / 128.0,
    1.0 / 64.0,
    1.0 / 32.0,
];

#[derive(Default, Clone, Copy)]
struct Shares {
    connected: f64,
    median_share: f64,
    median_triple: f64,
}

fn neighbours(set: &[bool], k: usize) -> bool {
    let (x, y) = ((k % SIDE) as i64, (k / SIDE) as i64);
    (-1..=1).any(|dy| {
        (-1..=1).any(|dx| {
            (dx, dy) != (0, 0)
                && (0..SIDE as i64).contains(&(x + dx))
                && (0..SIDE as i64).contains(&(y + dy))
                && set[((y + dy) * SIDE as i64 + x + dx) as usize]
        })
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn shares(tolerance: f64) -> Shares {
    let all = rows(&PROPERTIES);
    let refs: Vec<_> = all.iter().collect();
    let (mut matched, mut with_neighbour) = (0usize, 0usize);
    let mut share = Vec::new();
    let mut triple = Vec::new();
    macro_rules! frame {
        ($f:expr) => {{
            let f = $f;
            let frame = states(&f.blend, &f.leaves);
            let live = frame.iter().flatten().count() as f64;
            for pixel in PIXELS {
                let point = frame[pixel[1] * SIDE + pixel[0]].expect("a state");
                for row in &refs {
                    let set = match_set(&[*row], &point, &frame, tolerance);
                    let n = set.iter().filter(|&&m| m).count();
                    matched += n;
                    with_neighbour += (0..set.len())
                        .filter(|&k| set[k] && neighbours(&set, k))
                        .count();
                    share.push(n as f64 / live);
                }
                let all3 = match_set(&refs, &point, &frame, tolerance);
                triple.push(all3.iter().filter(|&&m| m).count() as f64);
            }
        }};
    }
    frame!(pair1(0.0));
    frame!(pair1(0.5));
    frame!(pair2(0.25));
    Shares {
        connected: with_neighbour as f64 / matched as f64,
        median_share: median(share),
        median_triple: median(triple),
    }
}

fn meets(s: &Shares) -> bool {
    s.connected >= 0.9 && s.median_share <= 0.06 && s.median_triple <= 4.0
}

fn proposal(table: &[(f64, Shares)]) -> f64 {
    table
        .iter()
        .find(|(_, s)| meets(s))
        .map_or(f64::NAN, |(t, _)| *t)
}

fn calibration(registered: f64) {
    let table: Vec<(f64, Shares)> = CANDIDATES.iter().map(|&t| (t, shares(t))).collect();
    for (t, s) in &table {
        println!(
            "points_of_interest_maths_tolerance: {t:.6}: neighbour share {:.3}, median share of the frame {:.4}, median three-property count {} -> {}",
            s.connected,
            s.median_share,
            s.median_triple,
            if meets(s) { "meets" } else { "fails" }
        );
    }
    for t in REPORTED_TIGHTER {
        let s = shares(t);
        println!(
            "points_of_interest_maths_tolerance: {t:.6} (reported only): neighbour share {:.3}, median share of the frame {:.4}, median three-property count {} -> {}",
            s.connected,
            s.median_share,
            s.median_triple,
            if meets(&s) { "meets" } else { "fails" }
        );
    }
    let proposed = proposal(&table);
    assert!(
        (registered - proposed).abs() <= f64::EPSILON,
        "the register holds {registered}, the smallest candidate meeting the criteria is {proposed}: the register is not the measured value"
    );
}

#[test]
fn points_of_interest_maths_tolerance() {
    calibration(NEAR_MATCH_TOLERANCE);
}

negative_control!(
    points_of_interest_maths_tolerance,
    "a tighter value than the measured one must not be accepted",
    expected = "the register is not the measured value",
    calibration(NEAR_MATCH_TOLERANCE / 2.0)
);
