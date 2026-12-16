//! The 1D chart (design `principia_chart_composition.md` § 10.1; `engine::chart_authoring::one_d`): one swept axis, one
//! annotation axis. Every test is named `one_d_chart_…`, so `cargo test -p engine one_d_chart` runs them all, and each
//! has its control.
//!
//! **The criteria, written before the first run.**
//! - *1 + 7.* Each twin the Chart builder builds (two latent directions, the registered `(z_μ1, α)`, the registered
//!   `(L_z, E)`), with either axis annotation-only, is counted by the validator as **exactly 1 swept + 7 frozen**,
//!   labelled `1-swept family rendered in 2D`, and its labels carry `1-swept family`. The Euclid plane, a 1-swept chart
//!   of its own, carries the label too; made 1D on its `ν` axis it has no swept axis and is refused. Control: the 2D
//!   twin, counted 2 + 6.
//! - *A density claim refused.* The 1D chart refuses a 2D density (`DensityAcrossAnnotation`) and a per-value statistic
//!   along its annotation axis (`AlongAnnotation`), and admits one per value along its swept axis. Control: the 2D twin,
//!   which admits the density.
//! - *The annotation coordinate unread.* At 33 values along the swept axis and 7 across the annotation axis (both ends,
//!   the centre and four between), the decode and the validation are **bit-identical** to the decode and validation at
//!   the annotation axis's centre, and the decode takes at least 2 distinct values along the swept axis, so the family
//!   is not constant. Control: the twin, whose decode reads the annotation coordinate.
//! - *The twin's centre line.* At each of the 33 values along the swept axis, the 1D chart's decode and validation are
//!   **bit-identical** to its 2D twin's at the annotation axis's centre, `½`: the family is the twin's line through the
//!   slice centre, not some other line. Control: the twin read at `0.3` across.

use engine::chart_preview::{
    build, explain, Axis, ChartAxis, Composition, Draft, Statistic, StatisticRefused,
};
use engine::contract::sim_config::Latent as Z;
use validation::negative_control;

const FROZEN: Z = [0.4, -0.3, 0.2, -0.1, 0.3, 0.15, 0.0, -0.4];
/// The swept axis's samples.
const ALONG: usize = 33;
/// The annotation axis's samples: both ends, the centre and four between.
const ACROSS: [f64; 7] = [0.0, 0.1, 0.25, 0.5, 0.63, 0.9, 1.0];

fn unit(k: usize) -> Z {
    let mut q = [0.0; 8];
    q[k] = 1.0;
    q
}

fn physical(name: &str, range: [f64; 2]) -> Axis {
    Axis::Physical {
        quantity: name.into(),
        range,
    }
}

/// The twins the builder builds, each named.
fn twins() -> Vec<(&'static str, [Axis; 2])> {
    vec![
        (
            "latent (z₀, z₁)",
            [Axis::Latent(unit(0)), Axis::Latent(unit(1))],
        ),
        (
            "(z_μ1, α)",
            [Axis::Latent(unit(6)), physical("α", [0.25, 1.25])],
        ),
        (
            "(L_z, E)",
            [physical("L_z", [-0.4, 0.4]), physical("E", [-2.0, -0.5])],
        ),
    ]
}

fn draft(axes: [Axis; 2], annotation: Option<ChartAxis>) -> Draft {
    Draft {
        axes,
        composition: Composition {
            annotation,
            ..Composition::default()
        },
        z0: FROZEN,
    }
}

fn swept_of(annotation: ChartAxis) -> ChartAxis {
    match annotation {
        ChartAxis::Horizontal => ChartAxis::Vertical,
        ChartAxis::Vertical => ChartAxis::Horizontal,
    }
}

/// Every twin with each axis annotation-only, as the builder would draft it; `one_d` false drafts the 2D twin instead,
/// the control.
fn cases(one_d: bool) -> Vec<(String, Draft, ChartAxis)> {
    let mut out = Vec::new();
    for (name, axes) in twins() {
        for a in [ChartAxis::Horizontal, ChartAxis::Vertical] {
            let label = format!("{name}, {a:?} annotation-only");
            out.push((label, draft(axes.clone(), one_d.then_some(a)), a));
        }
    }
    out
}

fn check_one_plus_seven(one_d: bool) {
    for (name, d, _) in cases(one_d) {
        let built = build(&d, false).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let family = built
            .family()
            .unwrap_or_else(|e| panic!("{name}: the validator refuses: {e}"));
        assert_eq!(
            (family.swept, family.frozen),
            (1, 7),
            "{name}: a 1D chart is 1 + 7"
        );
        assert_eq!(family.label, "1-swept family rendered in 2D", "{name}");
        let labels = explain(&d).unwrap_or_else(|r| panic!("{name}: refused: {}", r.text));
        assert!(
            labels.iter().any(|l| l == "1-swept family"),
            "{name}: labelled {labels:?}"
        );
    }
}

#[test]
fn one_d_chart_is_one_plus_seven() {
    check_one_plus_seven(true);
}

negative_control!(
    one_d_chart_is_one_plus_seven,
    "the 2D twin in place of the 1D chart",
    expected = "a 1D chart is 1 + 7",
    check_one_plus_seven(false)
);

/// The Burrau draft lowers to the Euclid plane, whose `m` is annotation-only already: 1 + 7 and labelled, 2D or made
/// 1D on `m`; made 1D on `ν` it sweeps nothing and is refused. `axes` are the Burrau pair; the control passes a latent
/// pair, a 2D chart.
fn check_euclid(axes: [Axis; 2]) {
    for annotation in [None, Some(ChartAxis::Horizontal)] {
        let d = draft(axes.clone(), annotation);
        let family = build(&d, false)
            .expect("the Euclid plane")
            .family()
            .expect("well-posed");
        if annotation.is_none() {
            assert_eq!(
                (family.swept, family.frozen),
                (1, 7),
                "the Euclid plane is 1 + 7"
            );
        }
        let labels = explain(&d).expect("not refused");
        assert!(labels.iter().any(|l| l == "1-swept family"), "{labels:?}");
    }
    let none = build(&draft(axes, Some(ChartAxis::Vertical)), false).map(|b| b.annotation());
    assert!(
        none.as_ref().is_err_and(|e| e.contains("swept")),
        "ν annotation-only sweeps nothing, and is refused: {none:?}"
    );
}

#[test]
fn one_d_chart_euclid_plane_is_one_swept() {
    check_euclid([Axis::Burrau { m: 3, n: 2 }, Axis::Burrau { m: 3, n: 2 }]);
}

negative_control!(
    one_d_chart_euclid_plane_is_one_swept,
    "a latent pair, a 2D chart, in place of the Burrau pair",
    expected = "the Euclid plane is 1 + 7",
    check_euclid([Axis::Latent(unit(0)), Axis::Latent(unit(1))])
);

fn check_density_refused(one_d: bool) {
    for (name, d, annotation) in cases(one_d) {
        let family = build(&d, false)
            .and_then(|b| b.family())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            family.admit(Statistic::Density2D),
            Err(StatisticRefused::DensityAcrossAnnotation),
            "{name}: a density claim not refused"
        );
        assert_eq!(
            family.admit(Statistic::PerValue(annotation)),
            Err(StatisticRefused::AlongAnnotation),
            "{name}: along the annotation axis"
        );
        assert_eq!(
            family.admit(Statistic::PerValue(swept_of(annotation))),
            Ok(()),
            "{name}: per value along the swept axis"
        );
    }
}

#[test]
fn one_d_chart_refuses_a_density_claim() {
    check_density_refused(true);
}

negative_control!(
    one_d_chart_refuses_a_density_claim,
    "the 2D twin, which admits a density",
    expected = "a density claim not refused",
    check_density_refused(false)
);

/// The chart point at `along` on the swept axis and `across` on the annotation one.
fn at(annotation: ChartAxis, along: f64, across: f64) -> (f64, f64) {
    match annotation {
        ChartAxis::Horizontal => (across, along),
        ChartAxis::Vertical => (along, across),
    }
}

/// `one_d` false decodes the 2D twin with the same axes: the control, whose decode reads the annotation coordinate.
fn check_annotation_unread(one_d: bool) {
    for (name, d, annotation) in cases(true) {
        let chart = build(&d, false).unwrap_or_else(|e| panic!("{name}: {e}"));
        let read = if one_d {
            chart
        } else {
            build(&draft(d.axes.clone(), None), false).expect("the twin")
        };
        let mut along = Vec::new();
        for i in 0..ALONG {
            let s = (i as f64 + 0.5) / ALONG as f64;
            let (u0, v0) = at(annotation, s, 0.5);
            let centre = format!("{:?}", read.decode(u0, v0).ic);
            let valid = read.validate(u0, v0);
            for t in ACROSS {
                let (u, v) = at(annotation, s, t);
                assert_eq!(
                    format!("{:?}", read.decode(u, v).ic),
                    centre,
                    "{name}: the annotation coordinate read at ({u}, {v})"
                );
                assert_eq!(
                    read.validate(u, v),
                    valid,
                    "{name}: validation at ({u}, {v})"
                );
            }
            along.push(centre);
        }
        along.sort();
        along.dedup();
        assert!(
            along.len() >= 2,
            "{name}: the decode is constant along the swept axis"
        );
    }
}

#[test]
fn one_d_chart_reads_no_annotation_coordinate() {
    check_annotation_unread(true);
}

negative_control!(
    one_d_chart_reads_no_annotation_coordinate,
    "the 2D twin, which reads the annotation coordinate",
    expected = "the annotation coordinate read",
    check_annotation_unread(false)
);

/// `across` is where the twin is read across its annotation axis: the centre for the test, off it for the control.
fn check_twin_line(across: f64) {
    for (name, d, annotation) in cases(true) {
        let chart = build(&d, false).unwrap_or_else(|e| panic!("{name}: {e}"));
        let twin = build(&draft(d.axes.clone(), None), false).expect("the twin");
        for i in 0..ALONG {
            let s = (i as f64 + 0.5) / ALONG as f64;
            let (u, v) = at(annotation, s, 0.9);
            let (tu, tv) = at(annotation, s, across);
            assert_eq!(
                format!("{:?}", chart.decode(u, v).ic),
                format!("{:?}", twin.decode(tu, tv).ic),
                "{name}: the 1D chart is not its twin's centre line at {s}"
            );
            assert_eq!(
                chart.validate(u, v),
                twin.validate(tu, tv),
                "{name}: at {s}"
            );
        }
    }
}

#[test]
fn one_d_chart_is_its_twins_centre_line() {
    check_twin_line(0.5);
}

negative_control!(
    one_d_chart_is_its_twins_centre_line,
    "the twin read off its centre",
    expected = "the 1D chart is not its twin's centre line",
    check_twin_line(0.3)
);
