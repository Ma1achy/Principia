//! The general numerical solve of a typed expression with no registered inverse (design
//! `principia_chart_composition.md` § 7.3, § 12 `combination_class`): the branch rule is taken at every pixel, the seam
//! is marked where the rule flips, each pixel carries its convergence, a pixel with no root is tagged and kept, and the
//! view is labelled as the general solve.
//!
//! The fixture: the horizontal axis is `z_α·exp(z_α)`, the vertical `z_β`, the slice centre `(z_α, z_β) = (−2, 0)`.
//! `a·eᵃ = x` has two real roots for `x ∈ (−1/e, 0)` (`a ∈ (−1, 0)` on the rising sheet, `a < −1` on the falling one),
//! one for `x ≥ 0` and none below `−1/e`. The rule takes the root nearest `−2`: the falling sheet near `x = −1/e`, the
//! rising one past `x ≈ −0.078`, where the choice flips. The oracle is a bisection on each sheet, written here.
//!
//! **Criteria, written before the first run.**
//! - `general_numerical_solve_branch`: the 25 × 6 window `x ∈ [−0.4, 0.3]`, `z_β ∈ [−0.3, 0.3]`: every pixel with a
//!   root carries the oracle's chosen root to 1e-8 and the oracle's sheet as its branch; every pixel below `−1/e`
//!   is tagged and present; the batch holds every pixel; every solved pixel's residual is at most `1e-13`, with its
//!   iterations recorded. Control: a failed pixel dropped from the batch.
//! - `general_numerical_solve_seam`: the marked seams are exactly the solved pixels beside another sheet by the
//!   oracle, and the flip is inside the window. Control: the seams left unmarked.
//! - `general_numerical_solve_label`: the chart lowers to the CPU table with the general solve's labels, its rule and
//!   its seams, and none of a registered numerical inverse's. Control: the labels of a registered numerical inverse.

use engine::chart_authoring::lowering::{resolve_spec, CpuSolve, Label, Lowering, Route};
use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Expr, Primitive, Registry};
use engine::chart_authoring::validate::{validate_spec, GENERAL_BRANCH};
use engine::chart_batch::*;
use validation::negative_control;

const SLICE: [f64; 8] = [-2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, -0.4];
const WINDOW: Grid = Grid {
    width: 25,
    height: 6,
    lo: [-0.4, -0.3],
    hi: [0.3, 0.3],
};

fn lambert() -> Expr {
    Expr::product(Expr::row("z_α"), Expr::exp(Expr::row("z_α")))
}

fn chart() -> ChartSpec {
    ChartSpec::new(
        AxisSpec::of(Primitive::Typed(lambert())),
        AxisSpec::pick("z_β"),
        SLICE,
    )
}

/// `a·eᵃ − x`, the oracle's own function (the pinned libm).
fn f(a: f64, x: f64) -> f64 {
    a * libm::exp(a) - x
}

/// The root of `a·eᵃ = x` on `[lo, hi]` by bisection, where `f` changes sign over it.
fn bisect(mut lo: f64, mut hi: f64, x: f64) -> Option<f64> {
    if f(lo, x) * f(hi, x) > 0.0 {
        return None;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if f(lo, x) * f(mid, x) <= 0.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some(0.5 * (lo + hi))
}

/// The oracle's chosen root and sheet at `x`: the rising root (branch 0) on `(−1, ∞)`, the falling (branch 1) on
/// `(−∞, −1)`, the nearer to `−2`, the rising on a tie; `None` where there is none.
fn oracle(x: f64) -> Option<(f64, u32)> {
    let rising = bisect(-1.0, 20.0, x).map(|a| (a, 0));
    let falling = bisect(-60.0, -1.0, x).map(|a| (a, 1));
    match (rising, falling) {
        (Some(r), Some(l)) => Some(if (r.0 + 2.0).abs() <= (l.0 + 2.0).abs() + 1e-9 {
            r
        } else {
            l
        }),
        (r, l) => r.or(l),
    }
}

/// The batch of the window, from the validated chart's own lowering.
fn batch() -> Vec<Record> {
    let registry = Registry::standard();
    let v = validate_spec(&registry, &chart()).expect("the typed chart validates");
    let forward = spec_forward(&registry, &v).expect("every axis has a forward");
    let coords = general_coords(&v).expect("a general solve");
    assert_eq!(coords, [0, 1], "the configuration sector's coordinates");
    let starts: Vec<[f64; 2]> = [-6.0, -4.0, -3.0, -2.0, -1.2, -0.5, 0.5, 1.5]
        .iter()
        .map(|&a| [a, 0.0])
        .collect();
    let p = Problem {
        forward: &forward,
        slice: SLICE,
        coords,
        starts: &starts,
        rule: general_rule(&SLICE, coords),
        round_trip_eps: round_trip_eps(),
        step: 1e-6,
    };
    let mut records: Vec<Record> = (0..WINDOW.width * WINDOW.height)
        .map(|k| solve_pixel(&p, WINDOW.target(k)))
        .collect();
    mark_seams(&mut records, WINDOW.width);
    records
}

fn check_branch(drop_failed: bool) {
    let mut records = batch();
    if drop_failed {
        records.retain(|r| r.tag == Tag::Solved);
    }
    assert_eq!(
        records.len(),
        WINDOW.width * WINDOW.height,
        "a failed pixel is present in the batch, tagged"
    );
    let mut failed = 0;
    for (k, r) in records.iter().enumerate() {
        let x = WINDOW.target(k)[0];
        match oracle(x) {
            Some((a, branch)) => {
                assert_eq!(
                    r.tag,
                    Tag::Solved,
                    "pixel {k}: x = {x} has a root and solves"
                );
                let got = r.x.expect("a root");
                assert!(
                    (got[0] - a).abs() < 1e-8,
                    "pixel {k}: root {} against the oracle's {a}",
                    got[0]
                );
                assert_eq!(
                    r.branch, branch,
                    "pixel {k}: the recorded branch is the oracle's sheet"
                );
                assert!(
                    r.residual <= 1e-13 && r.iterations > 0,
                    "pixel {k}: its convergence"
                );
            }
            None => {
                failed += 1;
                assert!(
                    matches!(r.tag, Tag::Failed(_)) && r.ic.is_none(),
                    "pixel {k}: x = {x} has no real root and is tagged"
                );
            }
        }
    }
    assert!(failed > 0, "the window holds pixels with no root");
    println!("{failed} of {} pixels tagged with no root", records.len());
}

#[test]
fn general_numerical_solve_branch() {
    check_branch(false);
}

negative_control!(
    general_numerical_solve_branch,
    "a failed pixel dropped from the batch",
    expected = "present in the batch",
    check_branch(true)
);

fn check_seam(mark: bool) {
    let mut records = batch();
    if !mark {
        for r in &mut records {
            r.seam = false;
        }
    }
    let w = WINDOW.width;
    let sheet = |k: usize| oracle(WINDOW.target(k)[0]).map(|(_, b)| b);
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
        let beside =
            sheet(k).is_some_and(|b| near.iter().any(|&n| sheet(n).is_some_and(|nb| nb != b)));
        assert_eq!(
            records[k].seam, beside,
            "pixel {k}: the seam is marked where the rule flips, and nowhere else"
        );
        marked += usize::from(records[k].seam);
    }
    assert!(marked > 0, "the rule flips inside the window");
    println!("seams: {marked} pixels marked");
}

#[test]
fn general_numerical_solve_seam() {
    check_seam(true);
}

negative_control!(
    general_numerical_solve_seam,
    "the seams left unmarked",
    expected = "marked where the rule flips",
    check_seam(false)
);

fn check_label(labels: &[Label], lowering: &Lowering) {
    assert!(
        matches!(
            lowering,
            Lowering::Cpu {
                route: Route::Table,
                solve: CpuSolve::General(_)
            }
        ),
        "lowers to the CPU table: {lowering:?}"
    );
    assert!(
        labels.contains(&Label::GeneralSolve),
        "labelled the general solve: {labels:?}"
    );
    assert!(
        !labels.contains(&Label::Numerical),
        "never a registered numerical inverse"
    );
    assert!(
        labels.contains(&Label::Branch(GENERAL_BRANCH)),
        "its rule is shown"
    );
    assert!(
        labels.iter().any(|l| matches!(l, Label::Seam(_))),
        "its seams are shown"
    );
}

#[test]
fn general_numerical_solve_label() {
    let v = validate_spec(&Registry::standard(), &chart()).expect("validates");
    let r = resolve_spec(&v);
    check_label(&r.labels, &r.lowering);
}

negative_control!(
    general_numerical_solve_label,
    "the labels of a registered numerical inverse",
    expected = "labelled the general solve",
    {
        let v = validate_spec(&Registry::standard(), &chart()).expect("validates");
        let r = resolve_spec(&v);
        let labels = [Label::Numerical, Label::Branch("a rule")];
        check_label(&labels, &r.lowering)
    }
);
