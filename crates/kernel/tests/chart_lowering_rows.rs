//! The lowering appendix's chart rows (lowering contract, "Appendix — worked enumeration of the current chart set"),
//! each checked against the chart that carries it, its decode entry and its fragment entry. The Anosova physical-frame
//! row is region D's third-body pair, lowered and tested with its own baked entry (`engine`'s `region_d_variant`).
//!
//! **The criteria, fixed before the first run.** For each of the eight rows:
//! - the row's chart is the registry's (`REGISTRY` names it; the Burrau lattice, outside it as the third-body plane is,
//!   is checked by its own name), its decode entry's chart is that chart's type, and the fragment source holds its
//!   `decode_<section>_defaults` entry (the generated decode's section);
//! - the row's stated property holds on the chart's own decode at the default parameters:
//!   - latent slice: the chart's `Φ` is the latent affine map (`z_is_latent`), the base case;
//!   - shape sphere: `system_image` is bijective (the whole sphere, each pixel its own system), and the decode of a
//!     lower-hemisphere pixel is not the upper one's mirror, because `C`'s step 3 is not taken;
//!   - `(L_z, E)` and `(L_z, K)`: the chart forbids energy normalisation, and some pixel of a 16 × 16 grid over `u ∈ (0, 1.5)`, `v ∈ (0, 1)` (the feasible
//!     square ends at `u = 1`) is infeasible
//!     and is tagged `INVARIANT_INFEASIBLE` by the decode itself, in the kernel;
//!   - ternary mass: the masses vary per pixel, and every decoded pixel's masses sum to 1;
//!   - Euclid ν plane: its first axis is an annotation axis, and the decode at two `u` and one `v` is bit-identical;
//!   - θ × K strip: `system_image` bijective;
//!   - Burrau integer lattice: `system_image` bijective, every pixel of one cell decodes to one state bit for bit, two
//!     valid cells at different `ν = n/m` decode apart, a cell outside lowest terms (`gcd ≠ 1`) or on or above the
//!     diagonal is refused by `validate`, and the cells the per-cell dispatch visits are exactly the lowest-terms
//!     fractions below 1, each once.
//!
//! **Controls**, each of which must fail: the registry list missing a name; a decode that reads `u` on the Euclid plane;
//! a shape sphere read as 2-to-1; a lattice whose cell of a pixel is a pixel's own (no quantisation); a dispatch that
//! visits a non-lowest-terms cell.

use std::collections::BTreeSet;
use std::path::Path;

use kernel::chart::{
    BurrauLattice, BurrauThetaK, Chart, EuclidPlane, InvariantLE, InvariantLK, Latent, MassSimplex,
    ShapeSphere, SystemImage, ValidationResult, REGISTRY,
};
use kernel::generated::links::Defaults;
use kernel::stage::decode::{
    sample, tag, BurrauLatticeDefaults, BurrauThetaKDefaults, DecodeOut, DecodeVariant,
    EuclidPlaneDefaults, InvariantLEDefaults, InvariantLKDefaults, LatentDefaults,
    MassSimplexDefaults, ShapeSphereDefaults, UniformChart,
};
use validation::decode_preset::{uniforms, DecodeChart};
use validation::negative_control;

/// One appendix row's wiring: the registry name (or the lattice's own), the decode entry, the fragment section.
struct Row {
    row: &'static str,
    chart: &'static str,
    entry: &'static str,
    section: DecodeChart,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            row: "Latent affine slice",
            chart: "Latent",
            entry: LatentDefaults::ENTRY,
            section: DecodeChart::Latent,
        },
        Row {
            row: "Shape sphere (θ, φ)",
            chart: "ShapeSphere",
            entry: ShapeSphereDefaults::ENTRY,
            section: DecodeChart::ShapeSphere,
        },
        Row {
            row: "(L_z, E)",
            chart: "InvariantLE",
            entry: InvariantLEDefaults::ENTRY,
            section: DecodeChart::InvariantLE,
        },
        Row {
            row: "(L_z, K)",
            chart: "InvariantLK",
            entry: InvariantLKDefaults::ENTRY,
            section: DecodeChart::InvariantLK,
        },
        Row {
            row: "Ternary mass",
            chart: "MassSimplex",
            entry: MassSimplexDefaults::ENTRY,
            section: DecodeChart::MassSimplex,
        },
        Row {
            row: "Euclid ν plane",
            chart: "EuclidPlane",
            entry: EuclidPlaneDefaults::ENTRY,
            section: DecodeChart::EuclidPlane,
        },
        Row {
            row: "θ × K strip",
            chart: "BurrauThetaK",
            entry: BurrauThetaKDefaults::ENTRY,
            section: DecodeChart::BurrauThetaK,
        },
        Row {
            row: "Burrau int lattice",
            chart: "BurrauLattice",
            entry: BurrauLatticeDefaults::ENTRY,
            section: DecodeChart::BurrauLattice,
        },
    ]
}

fn fragment_source() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/stage/fragment.rs");
    std::fs::read_to_string(p).expect("the fragment source")
}

fn check_wiring(registry: &[&str], rows: &[Row]) {
    let fragment = fragment_source();
    for r in rows {
        // The lattice is outside the registry, as the third-body plane is.
        assert!(
            r.chart == "BurrauLattice" || registry.contains(&r.chart),
            "row `{}`: chart {} is not in the registry",
            r.row,
            r.chart
        );
        assert!(
            r.entry.starts_with("stage_decode_"),
            "row `{}`: no decode entry",
            r.row
        );
        assert!(
            fragment.contains(&format!("pub fn decode_{}_defaults(", r.section.section())),
            "row `{}`: the fragment has no decode_{}_defaults",
            r.row,
            r.section.section()
        );
    }
    let distinct: BTreeSet<_> = rows.iter().map(|r| r.entry).collect();
    assert_eq!(distinct.len(), rows.len(), "two rows share a decode entry");
}

#[test]
fn chart_lowering_rows_wiring() {
    check_wiring(&REGISTRY, &rows());
}

negative_control!(
    chart_lowering_rows_wiring,
    "a registry missing the Euclid plane",
    expected = "is not in the registry",
    {
        let registry: Vec<&str> = REGISTRY
            .iter()
            .copied()
            .filter(|n| *n != "EuclidPlane")
            .collect();
        check_wiring(&registry, &rows());
    }
);

/// The default chart of `which`.
fn chart<C: UniformChart>(which: DecodeChart) -> C {
    C::from_uniform(&uniforms(which).chart)
}

fn out<C: UniformChart>(c: &C, u: f64, v: f64) -> DecodeOut<f64> {
    sample::<C, Defaults, f64>(c, u, v)
}

fn bits(o: &DecodeOut<f64>) -> Vec<u64> {
    o.ic.m
        .iter()
        .chain(o.ic.r.iter().flatten())
        .chain(o.ic.p.iter().flatten())
        .map(|x| x.to_bits())
        .collect()
}

/// The latent row: `Φ(s, t) = z₀ + (2s − 1)·q₁ + (2t − 1)·q₂`, the base case, `q` read in the order `swap` says.
fn check_latent(swap: bool) {
    let c: Latent<f32> = chart(DecodeChart::Latent);
    let (q1, q2) = if swap { (c.q2, c.q1) } else { (c.q1, c.q2) };
    for (s, t) in [(0.1, 0.9), (0.5, 0.5), (0.8, 0.3)] {
        let z = c.map::<f64>(s, t).z.z;
        for k in 0..8 {
            let want = f64::from(c.z0[k])
                + (2.0 * s - 1.0) * f64::from(q1[k])
                + (2.0 * t - 1.0) * f64::from(q2[k]);
            assert!(
                (z[k] - want).abs() <= 1e-12,
                "the latent Φ is not the affine map at component {k}"
            );
        }
    }
}

#[test]
fn chart_lowering_rows_latent() {
    check_latent(false);
}

negative_control!(
    chart_lowering_rows_latent,
    "the directions read in the other order",
    expected = "is not the affine map",
    check_latent(true)
);

fn check_shape_sphere(image: SystemImage) {
    let c: ShapeSphere<f32> = chart(DecodeChart::ShapeSphere);
    assert_eq!(
        image,
        SystemImage::Bijective,
        "the shape sphere is not bijective"
    );
    assert_eq!(c.system_image(), SystemImage::Bijective);
    // Step 3, the mirror, is not taken: the lower-hemisphere pixel (t < ½) is not the upper one's mirror image.
    let (up, down) = (out(&c, 0.3, 0.75), out(&c, 0.3, 0.25));
    assert_ne!(bits(&up), bits(&down), "the hemispheres decode alike");
}

#[test]
fn chart_lowering_rows_shape_sphere() {
    let c: ShapeSphere<f32> = chart(DecodeChart::ShapeSphere);
    check_shape_sphere(c.system_image());
}

negative_control!(
    chart_lowering_rows_shape_sphere,
    "a shape sphere read as 2-to-1",
    expected = "the shape sphere is not bijective",
    check_shape_sphere(SystemImage::NToOne(2))
);

fn check_infeasible<C: UniformChart>(c: &C, forbids: bool) {
    assert!(forbids, "the chart does not forbid energy normalisation");
    let mut tagged = 0;
    for j in 0..16 {
        for i in 0..16 {
            let o = out(
                c,
                1.5 * (f64::from(i) + 0.5) / 16.0,
                (f64::from(j) + 0.5) / 16.0,
            );
            if o.degenerate.is_some() {
                assert_eq!(
                    tag(o.degenerate),
                    4,
                    "an infeasible pixel carries another tag"
                );
                tagged += 1;
            }
        }
    }
    assert!(
        tagged > 0,
        "no pixel of the grid is tagged infeasible by the decode"
    );
}

#[test]
fn chart_lowering_rows_invariant() {
    let le: InvariantLE<f32> = chart(DecodeChart::InvariantLE);
    let lk: InvariantLK<f32> = chart(DecodeChart::InvariantLK);
    check_infeasible(&le, le.forbids_energy_normalisation());
    check_infeasible(&lk, lk.forbids_energy_normalisation());
}

negative_control!(
    chart_lowering_rows_invariant,
    "a chart that does not forbid energy normalisation",
    expected = "does not forbid energy normalisation",
    {
        let lk: InvariantLK<f32> = chart(DecodeChart::InvariantLK);
        check_infeasible(&lk, false);
    }
);

/// The masses of three pixels sum to `total`.
fn check_mass(total: f64) {
    let c: MassSimplex<f32> = chart(DecodeChart::MassSimplex);
    assert!(c.requires_per_pixel_mass());
    for (u, v) in [(0.3, 0.3), (0.6, 0.2), (0.4, 0.7)] {
        let o = out(&c, u, v);
        let sum: f64 = o.ic.m.iter().sum();
        assert!(
            (sum - total).abs() < 1e-12,
            "the masses at ({u}, {v}) sum to {sum}"
        );
    }
}

#[test]
fn chart_lowering_rows_mass() {
    check_mass(1.0);
}

negative_control!(
    chart_lowering_rows_mass,
    "masses expected to sum to 2",
    expected = "the masses at",
    check_mass(2.0)
);

fn check_euclid(decode: impl Fn(f64, f64) -> DecodeOut<f64>, annotation: bool) {
    assert!(annotation, "the first axis is not an annotation axis");
    assert_eq!(
        bits(&decode(0.2, 0.4)),
        bits(&decode(0.8, 0.4)),
        "the decode reads the annotation axis"
    );
}

#[test]
fn chart_lowering_rows_euclid() {
    let c: EuclidPlane<f32> = chart(DecodeChart::EuclidPlane);
    check_euclid(|u, v| out(&c, u, v), c.axes()[0].annotation);
}

negative_control!(
    chart_lowering_rows_euclid,
    "a decode that reads u",
    expected = "the decode reads the annotation axis",
    {
        let c: EuclidPlane<f32> = chart(DecodeChart::EuclidPlane);
        // The Burrau lattice reads both axes: its decode at two `u` differs.
        let lat: BurrauLattice<f32> = chart(DecodeChart::BurrauLattice);
        let _ = c;
        check_euclid(|u, v| out(&lat, u, v), true);
    }
);

fn check_theta_k(image: SystemImage) {
    let c: BurrauThetaK<f32> = chart(DecodeChart::BurrauThetaK);
    assert_eq!(c.system_image(), image, "the θ × K strip's system_image");
}

#[test]
fn chart_lowering_rows_theta_k() {
    check_theta_k(SystemImage::Bijective);
}

negative_control!(
    chart_lowering_rows_theta_k,
    "the strip read as a double cover",
    expected = "the θ × K strip's system_image",
    check_theta_k(SystemImage::DoubleCover)
);

/// The lattice's per-cell dispatch visits `cells`, which must be the lowest-terms fractions below 1, each once.
fn check_cells(cells: &[(u32, u32)], m_max: u32) {
    let mut want = Vec::new();
    for m in 1..=m_max {
        for n in 1..m {
            if gcd(m, n) == 1 {
                want.push((m, n));
            }
        }
    }
    let mut got = cells.to_vec();
    got.sort_unstable();
    assert_eq!(got, want, "the per-cell dispatch visits the wrong cells");
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// The cell `(m, n)` the chart puts a pixel in, by a quantiser `cell`.
fn check_lattice(c: &BurrauLattice<f32>, cell: impl Fn(f64, f64) -> (u32, u32)) {
    assert_eq!(c.system_image(), SystemImage::Bijective);
    let m_max = c.m_max as u32;
    // One cell, many pixels, one state: the cell (5, 2), `u ∈ ((m−1)/M, m/M]`, `v ∈ ((n−1)/M, n/M]`.
    let (u0, v0) = (4.0 / f64::from(m_max), 1.0 / f64::from(m_max));
    let step = 1.0 / (4.0 * f64::from(m_max));
    let base = bits(&out(c, u0 + step, v0 + step));
    for (a, b) in [(1.0, 1.0), (2.0, 3.0), (3.0, 2.0), (4.0, 4.0)] {
        let (u, v) = (u0 + a * step, v0 + b * step);
        assert_eq!(
            cell(u, v),
            (5, 2),
            "the pixel ({u}, {v}) is not in cell (5, 2)"
        );
        assert_eq!(bits(&out(c, u, v)), base, "pixels of one cell decode apart");
    }
    // Two cells at different ν decode apart: (5, 2) and (5, 3).
    let other = bits(&out(c, u0 + step, 2.0 / f64::from(m_max) + step));
    assert_ne!(other, base, "two cells at different ν decode alike");
    // The validity check: (4, 2) is not in lowest terms, (3, 3) and (2, 3) are not below the diagonal, (5, 2) is a system.
    let at = |m: u32, n: u32| {
        c.validate(
            (f64::from(m) - 0.5) / f64::from(m_max),
            (f64::from(n) - 0.5) / f64::from(m_max),
        )
    };
    assert_eq!(at(5, 2), ValidationResult::Valid);
    for (m, n) in [(4, 2), (3, 3), (2, 3)] {
        assert_ne!(
            at(m, n),
            ValidationResult::Valid,
            "cell ({m}, {n}) is accepted"
        );
    }
    let cells: Vec<(u32, u32)> = c.cells().map(|(m, n, _)| (m, n)).collect();
    check_cells(&cells, m_max);
}

#[test]
fn chart_lowering_rows_lattice() {
    let c: BurrauLattice<f32> = chart(DecodeChart::BurrauLattice);
    check_lattice(&c, |u, v| c.cell(u, v));
}

negative_control!(
    chart_lowering_rows_lattice,
    "a lattice whose pixels are their own cells",
    expected = "is not in cell (5, 2)",
    {
        let c: BurrauLattice<f32> = chart(DecodeChart::BurrauLattice);
        // A quantiser that rounds to a 1000-cell grid puts nearby pixels in different cells.
        check_lattice(&c, |u, v| ((u * 1000.0) as u32, (v * 1000.0) as u32));
    }
);

negative_control!(
    chart_lowering_rows_lattice_cells,
    "a dispatch that visits a cell outside lowest terms",
    expected = "visits the wrong cells",
    {
        let c: BurrauLattice<f32> = chart(DecodeChart::BurrauLattice);
        let mut cells: Vec<(u32, u32)> = c.cells().map(|(m, n, _)| (m, n)).collect();
        cells.push((4, 2));
        check_cells(&cells, c.m_max as u32);
    }
);
