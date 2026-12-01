//! A pair with a numerical inverse on the CPU batch (design `principia_chart_composition.md` § 7.3, § 12): the
//! (area, perimeter) pair reports its rule, each pixel's branch and its seams; a pixel's answer is a function of the
//! pixel; `forward(inverse(x)) = x` on every written sample; a fixture of known solvable samples solves; and the
//! round-trip tolerance is measured at f64 and f32.
//!
//! The fixture: masses `μ₁ = 0.3`, `μ₂ = −0.4` (unequal, so no symmetry fixes a pixel but the mirror), the other
//! controls 0, the slice centre `(z_α, z_β) = (0, 0)`. The window is `area ∈ [1.5, 3.5]`, `perimeter ∈ [9.8, 11.2]`
//! (20 × 14 pixels), which the map of the whole image shows lies inside it with the sheet flip across it.
//!
//! **Criteria, written before the first run of each test.**
//! - `numerical_branch_seam_seams`: every window pixel solves (none tagged); both branches occur; the marked seams are
//!   exactly the solved pixels with a 4-neighbour on another branch, recomputed here; at least one is marked.
//!   Control: the seams left unmarked.
//! - `numerical_branch_seam_order`: the same 140 pixels solved ascending and descending: the sample's every word,
//!   branch and tag equal bit for bit. Control: each pixel's rule centre taken from the pixel before it, a rule
//!   that reads a neighbour.
//! - `numerical_branch_seam_round_trip`: 64 draws with `|z_β| < 1.2`, `|z_α| < 1.2` and a central-difference
//!   `|det J| ≥ 0.2` (a stated margin from the fold, so a root exists and is isolated) all solve, none tagged, and
//!   the written state's forward is the target to `round_trip_eps()`. Control: the solve's target moved by 5%.
//! - `numerical_branch_seam_registry`: every registered pair has a rule; a pair with none is refused. Control: a
//!   registry that checks nothing.
//! - `numerical_branch_seam_tolerance`: 1000 draws as above, the worst round-trip error over `max(1, |x|)` in
//!   `f64::EPSILON` at most 1024 at f64, and at most 256 in `f32::EPSILON` after each state word is narrowed to f32
//!   (the integrator's record). Control: the f32 error held to the f64 criterion.

use engine::chart_batch::*;
use kernel::decode::Ic;
use validation::negative_control;

const SLICE: [f64; 8] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, -0.4];
const WINDOW: Grid = Grid {
    width: 20,
    height: 14,
    lo: [1.5, 9.8],
    hi: [3.5, 11.2],
};

fn forward(ic: &Ic<f64>) -> Option<[f64; 2]> {
    (area_perimeter_pair().forward)(ic)
}

fn problem<'a>(f: &'a Forward<'a>) -> Problem<'a> {
    area_perimeter_pair()
        .problem(f, SLICE)
        .expect("the pair has a rule")
}

/// The sample's every word, for a bitwise comparison.
fn words(r: &Record) -> Vec<u64> {
    let mut w = vec![
        r.branch as u64,
        matches!(r.tag, Tag::Solved) as u64,
        r.iterations as u64,
        r.residual.to_bits(),
    ];
    w.extend(r.x.iter().flatten().map(|v| v.to_bits()));
    if let Some(ic) = &r.ic {
        w.extend(ic.m.iter().map(|v| v.to_bits()));
        w.extend(ic.r.iter().flatten().map(|v| v.to_bits()));
        w.extend(ic.p.iter().flatten().map(|v| v.to_bits()));
    }
    w
}

/// A fixed draw of `n` states in the right half, `|z| ≤ 1.2` each, away from the fold: `(target, z)`.
fn known(n: usize, margin: f64) -> Vec<([f64; 2], [f64; 2])> {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((s >> 11) as f64 / (1u64 << 53) as f64) * 2.4 - 1.2
    };
    let mut out = Vec::new();
    let f = |x: [f64; 2]| {
        let mut z = SLICE;
        z[0] = x[0];
        z[1] = x[1];
        forward(
            &kernel::decode::decode::<kernel::generated::links::Defaults, f64>(
                &kernel::decode::Latent::new(z),
            )
            .ic,
        )
        .expect("finite")
    };
    while out.len() < n {
        let x = [next(), next()];
        let h = 1e-6;
        let (a, b) = (
            [(f([x[0] + h, x[1]]), f([x[0] - h, x[1]]))],
            [(f([x[0], x[1] + h]), f([x[0], x[1] - h]))],
        );
        let col = |p: &[([f64; 2], [f64; 2])]| {
            [
                (p[0].0[0] - p[0].1[0]) / (2.0 * h),
                (p[0].0[1] - p[0].1[1]) / (2.0 * h),
            ]
        };
        let (u, v) = (col(&a), col(&b));
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() >= margin {
            out.push((f(x), x));
        }
    }
    out
}

// ── The seams ─────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_seams(mark: bool) {
    let f: &Forward = &forward;
    let p = problem(f);
    let mut records: Vec<Record> = (0..WINDOW.width * WINDOW.height)
        .map(|k| solve_pixel(&p, WINDOW.target(k)))
        .collect();
    if mark {
        mark_seams(&mut records, WINDOW.width);
    }
    assert!(
        records.iter().all(|r| r.tag == Tag::Solved),
        "every window pixel solves"
    );
    let on = |b: u32| records.iter().filter(|r| r.branch == b).count();
    assert!(
        on(0) > 0 && on(1) > 0,
        "both branches occur: {} and {}",
        on(0),
        on(1)
    );
    let w = WINDOW.width;
    let mut marked = 0;
    for k in 0..records.len() {
        let (i, j) = (k % w, k / w);
        let mut near = vec![];
        if i > 0 {
            near.push(k - 1);
        }
        if i + 1 < w {
            near.push(k + 1);
        }
        if j > 0 {
            near.push(k - w);
        }
        if k + w < records.len() {
            near.push(k + w);
        }
        let beside = near.iter().any(|&n| records[n].branch != records[k].branch);
        assert_eq!(
            records[k].seam, beside,
            "pixel {k}: a pixel beside another branch carries a seam mark, no other does"
        );
        marked += usize::from(records[k].seam);
    }
    assert!(marked > 0, "the seam is marked: {marked} pixels");
    println!("seams: {marked} of {} pixels marked", records.len());
}

#[test]
fn numerical_branch_seam_seams() {
    check_seams(true);
}

negative_control!(
    numerical_branch_seam_seams,
    "the seams left unmarked",
    expected = "carries a seam mark",
    check_seams(false)
);

// ── A pixel's answer is a function of the pixel ───────────────────────────────────────────────────────────────────

/// The window's 140 pixels solved in `order`, by `solver`, returned by pixel index.
fn in_order(order: &[usize], solver: &dyn Fn(usize, Option<&Record>) -> Record) -> Vec<Record> {
    let mut out: Vec<Option<Record>> = vec![None; order.len()];
    let mut prev: Option<Record> = None;
    for &k in order {
        let r = solver(k, prev.as_ref());
        prev = Some(r);
        out[k] = Some(r);
    }
    out.into_iter().map(|r| r.expect("every pixel")).collect()
}

fn check_order(solver: &dyn Fn(usize, Option<&Record>) -> Record) {
    let n = WINDOW.width * WINDOW.height;
    let up: Vec<usize> = (0..n).collect();
    let down: Vec<usize> = (0..n).rev().collect();
    let (a, b) = (in_order(&up, solver), in_order(&down, solver));
    for k in 0..n {
        assert_eq!(
            words(&a[k]),
            words(&b[k]),
            "pixel {k}: two orders, two bit patterns"
        );
    }
}

#[test]
fn numerical_branch_seam_order() {
    let f: &Forward = &forward;
    let p = problem(f);
    check_order(&|k, _| solve_pixel(&p, WINDOW.target(k)));
}

negative_control!(
    numerical_branch_seam_order,
    "each pixel's rule centre taken from the pixel before it",
    expected = "two orders, two bit patterns",
    {
        let f: &Forward = &forward;
        let base = problem(f);
        check_order(&|k, prev| {
            let mut p = problem(f);
            p.rule.centre = prev.and_then(|r| r.x).unwrap_or(base.rule.centre);
            solve_pixel(&p, WINDOW.target(k))
        })
    }
);

// ── Round trip, and a fixture of known solvable samples ───────────────────────────────────────────────────────────

/// The pair solved with `solve_forward`, and every written sample checked against the true forward.
fn check_round_trip(solve_forward: &Forward) {
    let fixture = known(64, 0.2);
    let p = problem(solve_forward);
    for (target, z) in &fixture {
        let r = solve_pixel(&p, *target);
        assert_eq!(
            r.tag,
            Tag::Solved,
            "known sample z = {z:?} solves with no failure"
        );
        let ic = r.ic.expect("a written sample");
        let back = forward(&ic).expect("finite");
        for i in 0..2 {
            let miss = (back[i] - target[i]).abs() / target[i].abs().max(1.0) / f64::EPSILON;
            assert!(
                miss <= round_trip_eps(),
                "forward(inverse(x)) ≠ x: {miss} eps over {} at {target:?}",
                round_trip_eps()
            );
        }
    }
}

#[test]
fn numerical_branch_seam_round_trip() {
    check_round_trip(&forward);
}

negative_control!(
    numerical_branch_seam_round_trip,
    "the solve's target moved by 5%: a wrong root is written",
    expected = "forward(inverse(x)) ≠ x",
    {
        // Solving F(z) − c = x writes a root of F = x + c: a sample is written, and it is the wrong one.
        let shifted = |ic: &Ic<f64>| forward(ic).map(|v| [v[0] - 0.05 * v[0], v[1] - 0.05 * v[1]]);
        let f: &Forward = &shifted;
        let p = problem(f);
        let (target, _) = known(1, 0.2)[0];
        let r = solve_pixel(&p, target);
        assert_eq!(r.tag, Tag::Solved, "a wrong root is written, not a failure");
        check_round_trip(&shifted)
    }
);

// ── The registry ──────────────────────────────────────────────────────────────────────────────────────────────────

fn check_registry(
    check: &dyn Fn(&NumericalPair) -> Result<(), engine::chart_authoring::registry::RowError>,
) {
    for pair in numerical_pairs() {
        assert!(
            check(&pair).is_ok(),
            "{}: registered with its rule",
            pair.name
        );
        assert_eq!(
            pair.rule.expect("a rule").text,
            AREA_PERIMETER_RULE,
            "the recorded rule is the implemented one"
        );
    }
    let ruleless = NumericalPair {
        rule: None,
        ..area_perimeter_pair()
    };
    assert!(
        check(&ruleless).is_err(),
        "the pair with no rule is refused by the registry"
    );
}

#[test]
fn numerical_branch_seam_registry() {
    check_registry(&check_pair);
}

negative_control!(
    numerical_branch_seam_registry,
    "a registry that checks nothing",
    expected = "refused by the registry",
    check_registry(&|_| Ok(()))
);

// ── The calibration ───────────────────────────────────────────────────────────────────────────────────────────────

/// The worst round-trip error over 1000 draws, `[f64, f32]`: in `f64::EPSILON` and `f32::EPSILON`.
fn worst() -> [f64; 2] {
    let f: &Forward = &forward;
    let p = problem(f);
    let mut worst = [0.0f64; 2];
    for (target, _) in known(1000, 0.2) {
        let r = solve_pixel(&p, target);
        assert_eq!(r.tag, Tag::Solved, "{target:?} solves");
        let ic = r.ic.expect("written");
        let narrow = |v: f64| f64::from(v as f32);
        let ic32 = Ic {
            m: ic.m.map(narrow),
            r: ic.r.map(|a| a.map(narrow)),
            p: ic.p.map(|a| a.map(narrow)),
        };
        let (b64, b32) = (
            forward(&ic).expect("finite"),
            forward(&ic32).expect("finite"),
        );
        for i in 0..2 {
            let scale = target[i].abs().max(1.0);
            worst[0] = worst[0].max((b64[i] - target[i]).abs() / scale / f64::EPSILON);
            worst[1] = worst[1].max((b32[i] - target[i]).abs() / scale / f64::from(f32::EPSILON));
        }
    }
    worst
}

fn check_tolerance(f32_limit: f64) {
    let [w64, w32] = worst();
    println!("worst round trip over 1000 draws: {w64:.3} f64 eps, {w32:.3} f32 eps");
    assert!(
        w64 <= round_trip_eps(),
        "f64: {w64} eps over {}",
        round_trip_eps()
    );
    assert!(w32 <= f32_limit, "f32: {w32} eps over {f32_limit}");
}

#[test]
fn numerical_branch_seam_tolerance() {
    check_tolerance(256.0);
}

negative_control!(
    numerical_branch_seam_tolerance,
    "the f32 error held to the f64 criterion",
    expected = "f32:",
    check_tolerance(round_trip_eps() * f64::EPSILON / f64::from(f32::EPSILON))
);
