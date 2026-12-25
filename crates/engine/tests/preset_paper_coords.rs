//! Each paper's frame as a preset, against its own coordinates (composition design § 20; § 8.8's tolerance).
//!
//! Criteria, written before the first run and never moved:
//!
//! - Round trip: on every row (a point in the paper's coordinates, rows on both sides of `ξ = 0`),
//!   `|forward(inverse(x)) − x| ≤ k·ε·max(1, |x|, |y|)`, at f64 and at f32 with ε of that float and the row rounded
//!   once to it. `k = 4` for the identity, shift and scale maps and for the apex map; `k = 16` for Breen's Möbius map and
//!   Parischewsky's side ratios (a division and a square root more).
//! - Paper numbers, against the paper's own printed values: Breen's `(−0.3, 0.4) → (0.6081…, 0.6486…)` to the closed form
//!   written out by hand within `10⁻¹⁵`, and to the four printed digits within `5·10⁻⁵`; Valtonen's `(0.4, 0.6)` at
//!   book scale `(0.8, 1.2)`, and the book's apex `d = (0, √3)` onto D's corner `(0, √3/2)`, within `4 ε`; Parischewsky's
//!   `(0.1, 0.6) → (0.8498…, 0.7211…)` within `5·10⁻⁵`; Lehto's four images of every Table 1 row land inside the lens,
//!   one per quadrant, and fold back to the row.
//! - Masks: every Table 1 row is in D within `10⁻⁸` of the squared radius (the table prints 9 decimals); its mirror is
//!   not. Anosova 1969's rows are in the half-disc and a point at radius 10.5 is not. `D₁₂` takes `(0.5, 0.9)` and
//!   `(0.9, 0.4)` and refuses Tanikawa's TCP `(0.19208270, 0.30936018)`, which is `D₁₁`'s, and `y ≤ 0`. Lehto's lens takes
//!   the four images and refuses `(0.5, 0.9)`.
//! - Offsets: Table III's rows at the apex recover `Δy/2` within `4 ε` (absolute) at f64; the rows whose offset from the
//!   apex is below `ε·scale` at f32 are labelled `offset below float resolution` and are exactly `{(0, 10⁻⁸)}`, and that
//!   row collapses onto the apex at f32 while the next row does not.
//! - Every frame declares the symmetry filter on.
//! - Breen's pole is `(1, 0)`: the map is not finite there, and `(−0.5, 0)` maps to the finite `(0.5, 0)`.
//!
//! Controls: a sign flipped in the inverse on the `ξ < 0` side only; the mask opened; the label withheld; the filter off;
//! Breen's sign slipped.

use engine::chart_authoring::presets::{frames, Mask, PaperFrame};
use kernel::chart::Float;
use validation::import::table1;
use validation::negative_control;

#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    OneSide,
    MaskOpen,
    NoLabel,
    FilterOff,
    BreenSign,
}

const SQRT3_15: f64 = 1.732050807568877;

fn frame(id: &str) -> PaperFrame {
    *frames().iter().find(|f| f.id == id).unwrap()
}

fn read(p: &str) -> String {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("cannot read {p}: {e}"))
}

fn aa_rows() -> Vec<[f64; 2]> {
    table1(&read("fixtures/anosova/table1.csv"))
        .unwrap()
        .iter()
        .map(|r| [r.xi(), r.eta()])
        .collect()
}

/// The paper's own points for each frame, on both sides of `ξ = 0`.
fn rows(id: &str) -> Vec<[f64; 2]> {
    match id {
        "agekyan_anosova" => aa_rows()
            .into_iter()
            .flat_map(|[x, y]| [[x, y], [-x, y]])
            .collect(),
        "anosova_1969" => [(1.530844530, 0.281758510), (9.897502790, 0.351546184)]
            .into_iter()
            .flat_map(|(x, y)| [[x, y], [-x, y]])
            .collect(),
        "tanikawa_d12" => vec![[0.5, 0.9], [-0.5, 0.9], [0.9, 0.4], [-0.9, 0.4]],
        "lehto_lens" => aa_rows()
            .into_iter()
            .flat_map(|[x, y]| lehto_images(x, y))
            .collect(),
        "valtonen_book" => vec![
            [0.8, 1.2],
            [-0.8, 1.2],
            [0.0, 3f64.sqrt()],
            [-1.0, 0.0],
            [1.0, 0.0],
        ],
        "breen" => vec![
            [-0.3, 0.4],
            [-0.5, 0.0],
            [-0.9, 0.1],
            [0.0, 0.0],
            [-0.2, -0.5],
            [0.5, 0.5],
        ],
        "lagrange_apex" => [
            (0.0, 1e-4),
            (0.0, 1e-6),
            (0.0, 1e-8),
            (1e-4, 0.0),
            (1e-6, 0.0),
            (0.0, 0.0),
            (-1e-4, 0.0),
        ]
        .into_iter()
        .map(|(dx, dy)| [dx, SQRT3_15 + dy])
        .collect(),
        "parischewsky" => [[0.1, 0.6], [-0.1, 0.6], [0.3, 0.4], [-0.35, 0.2]]
            .into_iter()
            .map(|q| frame("parischewsky").forward(q))
            .collect(),
        _ => unreachable!("{id}"),
    }
}

/// Lehto's four copies of D's point `(ξ, η)`, one per quadrant about the lens's centre `(½, 0)`.
fn lehto_images(x: f64, y: f64) -> [[f64; 2]; 4] {
    [[0.5 + x, y], [0.5 - x, y], [0.5 + x, -y], [0.5 - x, -y]]
}

fn budget_ulps(f: &PaperFrame) -> f64 {
    match f.id {
        "breen" | "parischewsky" => 16.0,
        _ => 4.0,
    }
}

/// `|forward(inverse(x)) − x|` in units of its budget, at float `R`.
fn miss<R: Float + kernel::Real>(f: &PaperFrame, x: [f64; 2], fault: Fault) -> f64 {
    let xr = x.map(|v| R::from(v).unwrap());
    let mut q = f.inverse(xr);
    if fault == Fault::OneSide && q[0] < R::zero() {
        q[1] = -q[1];
    }
    let back = f.forward(q);
    let scale = R::one().max(xr[0].abs()).max(xr[1].abs());
    let d = (back[0] - xr[0]).abs().max((back[1] - xr[1]).abs());
    (d / (R::from(budget_ulps(f)).unwrap() * R::epsilon() * scale))
        .to_f64()
        .unwrap()
}

fn round_trip(fault: Fault) {
    for f in &frames() {
        let (mut w64, mut w32) = (0.0f64, 0.0f64);
        for x in rows(f.id) {
            let m64 = miss::<f64>(f, x, fault);
            w64 = w64.max(m64);
            assert!(
                m64 <= 1.0,
                "{}: the round trip at f64 misses by {m64} of its budget at {x:?}",
                f.id
            );
            let m32 = miss::<f32>(f, x, fault);
            w32 = w32.max(m32);
            assert!(
                m32 <= 1.0,
                "{}: the round trip at f32 misses by {m32} of its budget at {x:?}",
                f.id
            );
        }
        if fault == Fault::None {
            println!(
                "preset_paper_coords: {} worst round trip {w64:.2} (f64), {w32:.2} (f32) of the budget",
                f.id
            );
        }
    }
}

#[test]
fn preset_paper_coords() {
    round_trip(Fault::None);
}
negative_control!(
    preset_paper_coords,
    "a sign flipped in the inverse on the ξ < 0 side only",
    expected = "the round trip at f64 misses",
    round_trip(Fault::OneSide)
);

fn masks(fault: Fault) {
    let inside = |f: &PaperFrame, p: [f64; 2]| fault == Fault::MaskOpen || f.contains(p);
    let aa = frame("agekyan_anosova");
    let mut worst = 0.0f64;
    for [x, y] in aa_rows() {
        worst = worst.max((x + 0.5) * (x + 0.5) + y * y - 1.0);
        assert!(
            inside(&aa, [x, y]) || (x + 0.5) * (x + 0.5) + y * y - 1.0 <= 1e-8,
            "D: Table 1's row ({x}, {y}) is outside D"
        );
        assert!(
            !inside(&aa, [-x, y]),
            "D: the mirror of ({x}, {y}) is claimed inside D"
        );
    }
    println!("preset_paper_coords: worst Table 1 row's squared radius beyond 1: {worst:.3e} (budget 1e-8)");
    let an = frame("anosova_1969");
    for p in rows("anosova_1969") {
        assert!(inside(&an, p), "AN-1: {p:?} is outside the half-disc");
    }
    assert!(
        !inside(&an, [10.5, 0.1]),
        "AN-1: a point at radius 10.5 is claimed inside the half-disc"
    );
    let d12 = frame("tanikawa_d12");
    for p in [[0.5, 0.9], [0.9, 0.4]] {
        assert!(inside(&d12, p), "D12: {p:?} is outside D12");
    }
    for p in [[0.19208270, 0.30936018], [0.5, -0.9], [0.5, 0.0]] {
        assert!(!inside(&d12, p), "D12: {p:?} is claimed inside D12");
    }
    let lens = frame("lehto_lens");
    for [x, y] in aa_rows() {
        for p in lehto_images(x, y) {
            assert!(
                inside(&lens, p),
                "Lehto: the image {p:?} is outside the lens"
            );
        }
    }
    assert!(
        !inside(&lens, [0.5, 0.9]),
        "Lehto: (0.5, 0.9) is claimed inside the lens"
    );
    assert!(
        matches!(frame("breen").mask, Mask::None),
        "Breen's frame holds no mask"
    );
}

#[test]
fn preset_paper_coords_masks() {
    masks(Fault::None);
}
negative_control!(
    preset_paper_coords_masks,
    "the mask opened to the whole plane",
    expected = "is claimed inside",
    masks(Fault::MaskOpen)
);

fn paper_numbers(fault: Fault) {
    let near = |a: f64, b: f64, tol: f64, what: &str| {
        assert!(
            (a - b).abs() <= tol,
            "{what}: {a} against {b}, tolerance {tol}"
        );
    };
    // Breen BR-1, against the closed form written out by hand.
    let breen = frame("breen");
    let (a, b) = (-0.3f64, 0.4f64);
    let mut q = breen.inverse([a, b]);
    if fault == Fault::BreenSign {
        q[0] = -q[0];
    }
    let den = (a - 1.0) * (a - 1.0) + b * b;
    near(
        q[0],
        -1.5 * ((1.0 + a) * (a - 1.0) + b * b) / den,
        1e-15,
        "Breen xi, closed form",
    );
    near(
        q[1],
        -1.5 * (b * (a - 1.0) - (1.0 + a) * b) / den,
        1e-15,
        "Breen eta, closed form",
    );
    near(q[0], 0.6081, 5e-5, "Breen xi, printed");
    near(q[1], 0.6486, 5e-5, "Breen eta, printed");
    // Valtonen's book scale.
    let v = frame("valtonen_book");
    let e = 4.0 * f64::EPSILON;
    let q = v.inverse([0.8, 1.2]);
    near(q[0], 0.4, e, "Valtonen xi");
    near(q[1], 0.6, e, "Valtonen eta");
    let d = v.inverse([0.0, 3f64.sqrt()]);
    near(d[0], 0.0, e, "Valtonen apex xi");
    near(d[1], 3f64.sqrt() / 2.0, e, "Valtonen apex eta");
    // Parischewsky's PA-1.
    let p = frame("parischewsky").forward([0.1, 0.6]);
    near(p[0], 0.8498, 5e-5, "Parischewsky S1/S2");
    near(p[1], 0.7211, 5e-5, "Parischewsky S1/S3");
    // Lehto's four images fold back to the row, one per quadrant.
    let lens = frame("lehto_lens");
    for [x, y] in aa_rows() {
        let imgs = lehto_images(x, y);
        let mut quadrant = [false; 4];
        for p in imgs {
            let [xi, eta] = lens.inverse(p);
            quadrant[usize::from(xi < 0.0) + 2 * usize::from(eta < 0.0)] = true;
            near(xi.abs(), x, 4.0 * f64::EPSILON, "Lehto fold xi");
            near(eta.abs(), y, 4.0 * f64::EPSILON, "Lehto fold eta");
        }
        assert!(quadrant.iter().all(|&q| q), "Lehto: a quadrant is missing");
    }
}

#[test]
fn preset_paper_coords_paper_numbers() {
    paper_numbers(Fault::None);
}
negative_control!(
    preset_paper_coords_paper_numbers,
    "Breen's sign slipped",
    expected = "Breen xi, closed form",
    paper_numbers(Fault::BreenSign)
);

fn offsets(fault: Fault) {
    let f = frame("lagrange_apex");
    let table = [
        (0.0, 1e-4),
        (0.0, 1e-6),
        (0.0, 1e-8),
        (1e-4, 0.0),
        (1e-6, 0.0),
        (0.0, 0.0),
    ];
    let apex = SQRT3_15 / 2.0;
    let mut labelled = Vec::new();
    for (dx, dy) in table {
        let q = f.inverse([dx, SQRT3_15 + dy]);
        let tol = 4.0 * f64::EPSILON;
        assert!(
            (q[1] - apex - dy / 2.0).abs() <= tol && (q[0] - dx / 2.0).abs() <= tol,
            "offsets: ({dx}, {dy}) recovers ({}, {}) from the apex",
            q[0],
            q[1] - apex
        );
        let offset = (dx / 2.0).abs().max((dy / 2.0).abs());
        if fault != Fault::NoLabel
            && PaperFrame::offset_below_resolution(offset, apex, f32::EPSILON as f64)
        {
            labelled.push((dx, dy));
        }
    }
    assert_eq!(
        labelled,
        vec![(0.0, 1e-8)],
        "offsets: the labelled rows are not exactly the row below f32's resolution"
    );
    let at = |dy: f64| f.inverse([0.0f32, (SQRT3_15 as f32) + (dy as f32)]);
    assert_eq!(
        at(1e-8),
        at(0.0),
        "the labelled row does not collapse at f32"
    );
    assert_ne!(at(1e-6), at(0.0), "the next row collapses at f32");
}

#[test]
fn preset_paper_coords_offsets() {
    offsets(Fault::None);
}
negative_control!(
    preset_paper_coords_offsets,
    "the label withheld",
    expected = "the labelled rows are not exactly",
    offsets(Fault::NoLabel)
);

fn filter_and_pole(fault: Fault) {
    for f in &frames() {
        assert!(
            f.filter && fault != Fault::FilterOff,
            "{}: the symmetry filter is not declared on",
            f.id
        );
    }
    let b = frame("breen");
    let pole = b.pole.expect("Breen's pole is declared");
    assert_eq!(pole, [1.0, 0.0], "Breen's pole is where x2 = x1");
    assert!(
        !b.inverse(pole).iter().all(|v| v.is_finite()),
        "Breen's map is finite at its pole"
    );
    let q = b.inverse([-0.5, 0.0]);
    assert!(
        (q[0] - 0.5).abs() <= 4.0 * f64::EPSILON && q[1].abs() <= 4.0 * f64::EPSILON,
        "Breen: x2 = x3 at (-0.5, 0) reads {q:?}, not the finite (0.5, 0)"
    );
}

#[test]
fn preset_paper_coords_filter_and_pole() {
    filter_and_pole(Fault::None);
}
negative_control!(
    preset_paper_coords_filter_and_pole,
    "one frame's filter declared off",
    expected = "the symmetry filter is not declared on",
    filter_and_pole(Fault::FilterOff)
);
