//! The `Chart` trait and the latent chart (`kernel::chart`; chart_reference §1.1, §5.1, §5.2), each check at the f64
//! and the f32 instantiation of `map` natively: a chart held at f64 mapped at f64, as on the CPU, and
//! one held at f32 mapped at f32, as in the kernel.
//! - `latent_affine_centre_and_corners`: `z(½, ½) = z₀` and the corners are `z₀ ± q₁ ± q₂`, each component exactly,
//!   over fixed and fuzzed `z₀, q₁, q₂`. The chart is built by a struct literal of `z0`, `q1` and `q2` alone, which
//!   compiles only while those are its only fields: it has no `s_u`, `s_v`: the slice
//!   scale lives in `q₁`, `q₂`.
//! - `latent_affine_zoom_common_factor`: zoom scales `q₁` and `q₂` by one common factor and keeps `z₀`
//!   (the slice scale lives in `q`).
//! - `latent_axis_aligned_equals_alpha_beta`: the slice `q₁ = ê_α`, `q₂ = ê_β` through the shared decoder equals,
//!   pixel by pixel and bitwise, the direct `(α, β)` sweep of chart_reference §5.2, its ICs built from `(α, β)`
//!   through §0.2, under every registered link.
//! - `latent_validate_accepts_every_point`: the latent chart's `validate` is `Valid` inside `[0,1]²` and past it
//!   (every chart declares its domain; inverse_encode_contract § "Chart-aware validation": layer 2 adds nothing for
//!   it).
//! - `latent_name_in_dump_header`: the dump header carries the chart's name.
//! - `latent_allows_energy_normalisation`: the latent chart does not forbid energy normalisation (chart_reference
//!   §0.6).

use crate::decode_support::*;
use kernel::chart::{self, Chart, ChartOut, Latent, ValidationResult};
use kernel::decode::{config, mass, momentum, Decoded, Ic};
use kernel::generated::links::*;
use validation::{negative_control, prop};

/// A chart's `map` at `R`, behind a function pointer, so a control runs the same check on a broken one.
type Map<R> = fn(&Latent<R>, R, R) -> ChartOut<R>;

/// The latent chart's own `map`.
fn map<R: P>(chart: &Latent<R>, u: R, v: R) -> ChartOut<R> {
    chart.map(u, v)
}

/// The chart `(z0, q1, q2)` at `R`, by a struct literal of exactly those fields.
fn latent_chart<R: P>(z0: [f64; 8], q1: [f64; 8], q2: [f64; 8]) -> Latent<R> {
    Latent {
        z0: at(z0),
        q1: at(q1),
        q2: at(q2),
    }
}

/// Three latent vectors `(z₀, q₁, q₂)` over the whole domain, each control at most 10³⁸ in magnitude so that
/// `z₀ ± q₁ ± q₂` stays finite at f32.
fn any_chart() -> impl proptest::strategy::Strategy<Value = ([f64; 8], [f64; 8], [f64; 8])> {
    (any_z(), any_z(), any_z())
}

/// Runs `check` on fixed charts (each fixed `z` as `z₀`, `q₁` and `q₂` in turn, the others the next fixed `z`) and on
/// fuzzed ones.
fn over_charts(check: impl Fn([f64; 8], [f64; 8], [f64; 8])) {
    let fixed = fixed_z();
    for (i, z) in fixed.iter().enumerate() {
        let w = fixed[(i + 1) % fixed.len()];
        check(*z, w, w);
        check(w, *z, w);
        check(w, w, *z);
    }
    prop::run(&any_chart(), |(z0, q1, q2)| {
        check(z0, q1, q2);
        Ok(())
    });
}

// ── latent_affine_centre_and_corners ──────────────────────────────────────────────────────────────────────────

/// `map(½, ½) = z₀` and each corner `(u, v) ∈ {0, 1}²` is `z₀ + (2u − 1)q₁ + (2v − 1)q₂`, componentwise and exactly.
fn check_corners<R: P>(map: Map<R>, z0: [f64; 8], q1: [f64; 8], q2: [f64; 8]) {
    let chart = latent_chart::<R>(z0, q1, q2);
    let half = R::of(0.5);
    assert_eq!(
        map(&chart, half, half).z.z,
        chart.z0,
        "z(½, ½) is not z₀ for {chart:?}"
    );
    for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let got = map(&chart, R::of(u), R::of(v)).z.z;
        let want: [R; 8] = core::array::from_fn(|k| {
            let a = if u == 1.0 { chart.q1[k] } else { -chart.q1[k] };
            let b = if v == 1.0 { chart.q2[k] } else { -chart.q2[k] };
            chart.z0[k] + a + b
        });
        assert_eq!(
            got, want,
            "the corner ({u}, {v}) is not z₀ ± q₁ ± q₂ for {chart:?}"
        );
    }
}

fn check_corners_both(m64: Map<f64>, m32: Map<f32>) {
    over_charts(|z0, q1, q2| {
        check_corners::<f64>(m64, z0, q1, q2);
        check_corners::<f32>(m32, z0, q1, q2);
    });
}

#[test]
fn latent_affine_centre_and_corners() {
    check_corners_both(map::<f64>, map::<f32>);
}

/// A map that places `(u − ½)` rather than `(2u − 1)`: the centre holds, the corners don't.
#[cfg(feature = "controls")]
fn half_scale<R: P>(chart: &Latent<R>, u: R, v: R) -> ChartOut<R> {
    let half = R::of(0.5);
    chart.map(half + (u - half) * half, half + (v - half) * half)
}

negative_control!(
    latent_affine_centre_and_corners,
    "a map placing (u − ½) for (2u − 1) misses the corners",
    expected = "is not z₀ ± q₁ ± q₂",
    check_corners_both(half_scale::<f64>, half_scale::<f32>)
);

// ── latent_affine_zoom_common_factor ──────────────────────────────────────────────────────────────────────────

/// A zoom at `R`, behind a function pointer.
type Zoom<R> = fn(&Latent<R>, R) -> Latent<R>;

fn zoom<R: P>(chart: &Latent<R>, k: R) -> Latent<R> {
    chart.zoomed(k)
}

/// The zoom factors: in and out, powers of two and not.
const ZOOMS: [f64; 5] = [0.5, 0.0009765625, 0.7, 2.0, 3.0];

/// Zoom by `k` keeps `z₀` and scales `q₁` and `q₂` each by `k`, componentwise.
fn check_zoom<R: P>(zoom: Zoom<R>, z0: [f64; 8], q1: [f64; 8], q2: [f64; 8]) {
    let chart = latent_chart::<R>(z0, q1, q2);
    for k in ZOOMS.map(R::of) {
        let zoomed = zoom(&chart, k);
        assert_eq!(zoomed.z0, chart.z0, "zoom by {k:?} moved z₀ of {chart:?}");
        assert_eq!(
            zoomed.q1,
            chart.q1.map(|q| q * k),
            "zoom by {k:?}: q₁ is not scaled by the common factor, {chart:?}"
        );
        assert_eq!(
            zoomed.q2,
            chart.q2.map(|q| q * k),
            "zoom by {k:?}: q₂ is not scaled by the common factor, {chart:?}"
        );
    }
}

fn check_zoom_both(z64: Zoom<f64>, z32: Zoom<f32>) {
    over_charts(|z0, q1, q2| {
        check_zoom::<f64>(z64, z0, q1, q2);
        check_zoom::<f32>(z32, z0, q1, q2);
    });
}

#[test]
fn latent_affine_zoom_common_factor() {
    check_zoom_both(zoom::<f64>, zoom::<f32>);
}

/// A per-axis zoom: `q₁` by `k`, `q₂` by `k²`.
#[cfg(feature = "controls")]
fn per_axis<R: P>(chart: &Latent<R>, k: R) -> Latent<R> {
    let mut z = chart.zoomed(k);
    z.q2 = z.q2.map(|q| q * k);
    z
}

negative_control!(
    latent_affine_zoom_common_factor,
    "a zoom scaling q₂ by another factor than q₁ must fail",
    expected = "q₂ is not scaled by the common factor",
    check_zoom_both(per_axis::<f64>, per_axis::<f32>)
);

// ── latent_axis_aligned_equals_alpha_beta ─────────────────────────────────────────────────────────────────────

/// `ê_k`.
fn basis(k: usize) -> [f64; 8] {
    let mut e = [0.0; 8];
    e[k] = 1.0;
    e
}

/// The pixel coordinates: a 17 × 17 grid over `[0,1]²` and a row and column past each edge.
fn pixels() -> Vec<f64> {
    let mut c: Vec<f64> = (0..=16).map(|i| f64::from(i) / 16.0).collect();
    c.extend([-0.25, 1.25]);
    c
}

/// chart_reference §5.2's direct `(α, β)` sweep at `(u, v)` about `z₀`: `α` and `β` through the selection's links from
/// `z₀_α + (2u − 1)` and `z₀_β + (2v − 1)`, the IC built from them through §0.2 (`ρ̃`, `λ̃`, unweighted and
/// reconstructed), the masses and momenta from `z₀`'s mass and momentum blocks.
fn direct<S: Selection, R: P>(z0: [R; 8], u: R, v: R) -> (R, R, Ic<R>) {
    let one = R::of(1.0);
    let (alpha, beta) = config::angles::<S, R>([z0[0] + (u + u - one), z0[1] + (v + v - one)]);
    let masses = mass::decode::<S, R>([z0[6], z0[7]]);
    let (rho_t, lambda_t) = config::hyperspherical(alpha, beta);
    let (_, _, r) = config::reconstruct(&masses, rho_t, lambda_t);
    let p = momentum::decode::<S, R>([z0[2], z0[3], z0[4], z0[5]], &masses).p;
    (alpha, beta, Ic { m: masses.m, r, p })
}

/// The axis-aligned chart's decode, `D ∘ Φ`, at `R`, behind a function pointer.
type ChartDecode<R> = fn(&Latent<R>, R, R) -> Decoded<R>;

/// Every pixel of the slice `(z₀, q₁, q₂)` decodes, under `S`, bitwise to the direct sweep's `(α, β)` and IC.
fn check_axis_aligned<S: Selection, R: P>(
    decode: ChartDecode<R>,
    link: &str,
    z0: [f64; 8],
    q1: [f64; 8],
    q2: [f64; 8],
) {
    let chart = latent_chart::<R>(z0, q1, q2);
    for &u in &pixels() {
        for &v in &pixels() {
            let (u, v) = (R::of(u), R::of(v));
            let got = decode(&chart, u, v);
            let (alpha, beta, ic) = direct::<S, R>(chart.z0, u, v);
            assert!(
                (got.config.alpha, got.config.beta, got.ic) == (alpha, beta, ic),
                "pixel ({u:?}, {v:?}) under {link}: the slice's IC differs from the direct (α, β) sweep's, \
                 z₀ = {z0:?}: {:?} against {:?}",
                (got.config.alpha, got.config.beta, got.ic),
                (alpha, beta, ic)
            );
        }
    }
}

/// The check at both precisions under every registered link, the slice given by its `(q₁, q₂)`.
fn check_axis_aligned_all(q1: [f64; 8], q2: [f64; 8]) {
    fn each<S: Selection>(link: &str, q1: [f64; 8], q2: [f64; 8]) {
        over_z(|z0| {
            check_axis_aligned::<S, f64>(chart::decode::<S, f64, Latent<f64>>, link, z0, q1, q2);
            check_axis_aligned::<S, f32>(chart::decode::<S, f32, Latent<f32>>, link, z0, q1, q2);
        });
    }
    each::<Defaults>("defaults", q1, q2);
    each::<Stick>("stick_breaking", q1, q2);
    each::<Tanhs>("tanh", q1, q2);
    each::<Softsigns>("softsign", q1, q2);
}

/// Runs `check` on the fixed `z₀` and on fuzzed ones.
fn over_z(check: impl Fn([f64; 8])) {
    over(any_z(), check);
}

#[test]
fn latent_axis_aligned_equals_alpha_beta() {
    check_axis_aligned_all(basis(0), basis(1));
}

negative_control!(
    latent_axis_aligned_equals_alpha_beta,
    "the slice with its axes swapped, q₁ = ê_β and q₂ = ê_α, is not the direct sweep",
    expected = "the slice's IC differs from the direct (α, β) sweep's",
    check_axis_aligned_all(basis(1), basis(0))
);

// ── latent_validate_accepts_every_point ───────────────────────────────────────────────────────────────────────

/// A chart's `validate`, behind a function pointer.
type Validate = fn(&Latent<f64>, f64, f64) -> ValidationResult;

fn validate(chart: &Latent<f64>, u: f64, v: f64) -> ValidationResult {
    chart.validate(u, v)
}

/// The latent chart's `validate` is `Valid` at every pixel, inside `[0,1]²` and past every edge.
fn check_validate(validate: Validate) {
    over_charts(|z0, q1, q2| {
        let chart = latent_chart::<f64>(z0, q1, q2);
        for &u in &pixels() {
            for &v in &pixels() {
                assert_eq!(
                    validate(&chart, u, v),
                    ValidationResult::Valid,
                    "the latent chart refused ({u}, {v}), though layer 2 adds no constraint to it"
                );
            }
        }
    });
}

#[test]
fn latent_validate_accepts_every_point() {
    check_validate(validate);
}

/// A `validate` that applies the hypercube to the chart point, layer 1, which is the encode path's.
#[cfg(feature = "controls")]
fn unit_square(chart: &Latent<f64>, u: f64, v: f64) -> ValidationResult {
    if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
        chart.validate(u, v)
    } else {
        ValidationResult::Reject {
            failed: chart::Constraint::MassPositive,
        }
    }
}

negative_control!(
    latent_validate_accepts_every_point,
    "a validate that rejects past [0,1]² must fail",
    expected = "though layer 2 adds no constraint to it",
    check_validate(unit_square)
);

// ── latent_name_in_dump_header ────────────────────────────────────────────────────────────────────────────────

/// A dump-header writer, behind a function pointer.
type Header = fn(&mut String, &Latent<f64>) -> core::fmt::Result;

fn header(out: &mut String, chart: &Latent<f64>) -> core::fmt::Result {
    chart::write_dump_header(out, chart)
}

/// The header is the line `chart: Latent`.
fn check_header(header: Header) {
    let chart = latent_chart::<f64>([0.0; 8], basis(0), basis(1));
    let mut out = String::new();
    header(&mut out, &chart).expect("writing to a String does not fail");
    assert_eq!(chart.name(), "Latent", "the latent chart's name");
    assert_eq!(
        out, "chart: Latent\n",
        "the dump header does not stamp the chart's name"
    );
}

#[test]
fn latent_name_in_dump_header() {
    check_header(header);
}

/// A header writer that leaves the name out.
#[cfg(feature = "controls")]
fn nameless(out: &mut String, _chart: &Latent<f64>) -> core::fmt::Result {
    use core::fmt::Write;
    writeln!(out, "chart:")
}

negative_control!(
    latent_name_in_dump_header,
    "a header without the chart's name must fail",
    expected = "the dump header does not stamp the chart's name",
    check_header(nameless)
);

// ── latent_allows_energy_normalisation (chart_reference §0.6) ────────────────────────────────────────────────

/// The latent chart, whose energy is no chart coordinate, does not forbid energy normalisation.
fn check_energy(forbids: bool) {
    assert!(
        !forbids,
        "the latent chart forbids energy normalisation, though energy is not one of its coordinates"
    );
}

#[test]
fn latent_allows_energy_normalisation() {
    let chart = latent_chart::<f64>([0.0; 8], basis(0), basis(1));
    check_energy(chart.forbids_energy_normalisation());
}

negative_control!(
    latent_allows_energy_normalisation,
    "a chart that forbids energy normalisation must fail",
    expected = "the latent chart forbids energy normalisation",
    check_energy(true)
);

mod chart_lowering_rows {
    //! The lowering appendix's chart rows (lowering contract, "Appendix — worked enumeration of the current chart set"),
    //! each checked against the chart that carries it, its decode entry and its fragment entry. The Anosova physical-frame
    //! row is region D's third-body pair, lowered and tested with its own baked entry (`engine`'s `region_d_variant`).
    //!
    //! **The criteria, fixed before the first run.** For each of the eight rows:
    //! - the row's chart is the registry's (`REGISTRY` names it; the Burrau lattice, outside it, is checked by its own name), its decode entry's chart is that chart's type, and the fragment source holds its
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
        BurrauLattice, BurrauThetaK, Chart, EuclidPlane, InvariantLE, InvariantLK, Latent,
        MassSimplex, ShapeSphere, SystemImage, ValidationResult, REGISTRY,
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
            // The lattice is outside the registry.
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
}

/// The `Chart` trait, `ValidationResult` and the latent affine chart, written from chart_reference
/// §1.1, §5.1, §5.2 and §5.4, chart_decoder_contract Part 3 and inverse_encode_contract § "Chart-aware validation",
/// not from the implementation. Each check runs behind a function pointer or a generic, so its negative control runs
/// the same check on a deliberately broken variant.
///
/// - The affine slice: on dyadic `z₀, q₁, q₂` and dyadic `(u, v)`, where every product and sum is exact at f32 and
///   f64, `Φ(u, v) = z₀ + (2u − 1)q₁ + (2v − 1)q₂` componentwise and exactly, over `[0,1]²` and past every edge
///   (§5.4: the latent axes are affine, the formula continues), at f64 parameters mapped at f64, f32 at f32 and f32
///   widened to f64; zoom by `k` keeps `z₀`, scales `q₁` and `q₂` by the one `k`, and so maps every pixel to
///   `z₀ + k·((2u − 1)q₁ + (2v − 1)q₂)`; the chart's storage is exactly `z₀, q₁, q₂` (no `s_u`, `s_v`).
/// - The axis-aligned slice: the slice `q₁ = ê_α, q₂ = ê_β` is a direct `(α, β)` sweep: at every pixel the
///   chart's decode equals, bitwise, the shared decoder applied to `z₀` with `z_α = z₀_α + (2u − 1)` and
///   `z_β = z₀_β + (2v − 1)`, and its `α`, `β` are the selection's α and β links of those two controls; and, as a sweep
///   of `(α, β)` alone, the masses and momenta are `z₀`'s at every pixel, `α` depends on `u` only and rises with it,
///   `β` on `v` only and rises with it, and the centre pixel is `D(z₀)`. Under every registered link family.
/// - The trait: a probe chart written here implements the trait's four methods; a generic over `Chart` reaches all
///   four; `map` from the one source runs at f32 and f64; `validate` takes f64; the dump header stamps the chart's own
///   `name()` (the probe's, not a constant); `forbids_energy_normalisation` defaults to false and an override is read.
/// - The shared decode: `chart::decode` is `D ∘ Φ` through the shared decoder, for a chart that is not the latent one.
/// - Validation: the four `ValidationResult` variants, each failure naming its failed constraint, round-trip
///   through a chart's `validate`; the latent chart's `validate` is `Valid` at every pixel inside and past `[0,1]²`,
///   and its decoded masses there are positive (layer 3's mass check holds where `Valid` is returned).
///
/// **Tolerances.** None: every assertion is exact (`==`), on values chosen so the arithmetic is exact, or on bitwise
/// equality the definition (chart_reference §5.2) states.
mod chart_trait {
    use kernel::chart::{self, Chart, ChartOut, Constraint, Latent, ValidationResult};
    use kernel::decode::{self, Decoded};
    use kernel::generated::links::*;
    use kernel::payload::PayloadReal;
    use spirv_std::num_traits::Float;
    use validation::negative_control;

    // ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

    trait Fp:
        LinkReal + PayloadReal + Float + core::fmt::Debug + Copy + PartialEq + From<Self> + 'static
    {
        fn of(x: f64) -> Self;
    }

    impl Fp for f64 {
        fn of(x: f64) -> Self {
            x
        }
    }

    impl Fp for f32 {
        fn of(x: f64) -> Self {
            x as f32
        }
    }

    // Every link family, as in the registry (the default mass link with each angle/momentum family, and the stick-breaking
    // mass link). β has one link, the periodic one, in every family: the bounded β links are retired and no selection can
    // name them, so the families differ in their α and momentum links.
    type Sigmoids = Defaults;
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;
    type Tanhs = Select<SoftmaxTanh, TanhAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>;
    type Softsigns = Select<
        StickBreaking,
        SoftsignAlpha,
        PeriodicBeta,
        SoftsignQ,
        SoftsignQ,
        SoftsignQ,
        SoftsignQ,
    >;

    // ── Fixtures: dyadic charts, so the affine formula is exact at f32 ──────────────────────────────────────────────

    /// Dyadic `(z₀, q₁, q₂)`: small multiples of 1/8, so every `(2u − 1)·q` with `u` a multiple of 1/16 and every sum below
    /// is exact at f32 and f64.
    const CHARTS: [([f64; 8], [f64; 8], [f64; 8]); 3] = [
        (
            [0.0; 8],
            [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        (
            [0.5, -1.25, 0.375, 2.0, -0.75, 0.125, 1.5, -2.5],
            [0.25, -0.5, 1.0, 0.0, -1.75, 0.625, 0.0, 3.0],
            [-1.0, 0.75, 0.0, -0.125, 0.5, 2.25, -0.375, 0.0],
        ),
        (
            [-3.0, 0.0, 1.0, -1.0, 0.25, 0.5, -0.5, 0.75],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0],
        ),
    ];

    /// Pixel coordinates: multiples of 1/16 over `[−½, 3/2]`, so inside `[0,1]²` and past every edge.
    fn coords() -> Vec<f64> {
        (-8..=24).map(|i| f64::from(i) / 16.0).collect()
    }

    fn chart_at<R: Fp>(z0: [f64; 8], q1: [f64; 8], q2: [f64; 8]) -> Latent<R> {
        Latent {
            z0: z0.map(R::of),
            q1: q1.map(R::of),
            q2: q2.map(R::of),
        }
    }

    // ── The affine slice ────────────────────────────────────────────────────────────────────────────────────────────

    /// `Φ` of a latent chart held at `P`, evaluated at `F`, behind a function pointer.
    type MapFn<P, F> = fn(&Latent<P>, F, F) -> [F; 8];

    fn real_map<P: Copy, F: Float + From<P>>(c: &Latent<P>, u: F, v: F) -> [F; 8] {
        c.map(u, v).z.z
    }

    /// `Φ(u, v) = z₀ + (2u − 1)q₁ + (2v − 1)q₂` exactly, the right side evaluated here in f64 (exact on the dyadic grid).
    fn check_affine<P: Fp, F: Fp + From<P>>(map: MapFn<P, F>) {
        for (z0, q1, q2) in CHARTS {
            let c = chart_at::<P>(z0, q1, q2);
            for &u in &coords() {
                for &v in &coords() {
                    let got = map(&c, F::of(u), F::of(v));
                    let want: [F; 8] = core::array::from_fn(|k| {
                        F::of(z0[k] + (2.0 * u - 1.0) * q1[k] + (2.0 * v - 1.0) * q2[k])
                    });
                    assert!(
                        got == want,
                        "Φ({u}, {v}) is not z₀ + (2u − 1)q₁ + (2v − 1)q₂: {got:?} against {want:?}"
                    );
                }
            }
        }
    }

    fn check_affine_all(m64: MapFn<f64, f64>, m32: MapFn<f32, f32>, m32_64: MapFn<f32, f64>) {
        check_affine::<f64, f64>(m64);
        check_affine::<f32, f32>(m32);
        check_affine::<f32, f64>(m32_64);
    }

    #[test]
    fn latent_map_is_the_affine_slice() {
        check_affine_all(real_map, real_map, real_map);
    }

    /// A map with a per-axis factor on the horizontal axis (`s_u = 2`), which the latent chart does not have.
    #[cfg(feature = "controls")]
    fn per_axis_map<P: Copy, F: Float + From<P>>(c: &Latent<P>, u: F, v: F) -> [F; 8] {
        let half = F::one() / (F::one() + F::one());
        // (2u' − 1) = 2(2u − 1) for u' = 2u − ½.
        let u2 = u + u - half;
        c.map(u2, v).z.z
    }

    negative_control!(
        latent_map_is_the_affine_slice,
        "a map with a per-axis factor s_u = 2 is not the affine slice",
        expected = "is not z₀ + (2u − 1)q₁ + (2v − 1)q₂",
        check_affine_all(per_axis_map, per_axis_map, per_axis_map)
    );

    /// A zoom, behind a function pointer.
    type ZoomFn<P> = fn(&Latent<P>, P) -> Latent<P>;

    fn real_zoom<P: Fp>(c: &Latent<P>, k: P) -> Latent<P> {
        c.zoomed(k)
    }

    /// Zoom by `k` keeps `z₀`, scales `q₁` and `q₂` by the one `k`, and the zoomed chart maps every pixel to
    /// `z₀ + k·((2u − 1)q₁ + (2v − 1)q₂)`: the centre stays, and the view shrinks or grows about it uniformly.
    fn check_zoom<P: Fp>(zoom: ZoomFn<P>) {
        for (z0, q1, q2) in CHARTS {
            let c = chart_at::<P>(z0, q1, q2);
            for k in [1.0, 0.5, 2.0, 0.25, 4.0] {
                let z = zoom(&c, P::of(k));
                assert!(z.z0 == c.z0, "zoom by {k} moved z₀");
                let s1: [P; 8] = q1.map(|q| P::of(k * q));
                let s2: [P; 8] = q2.map(|q| P::of(k * q));
                assert!(
                    z.q1 == s1 && z.q2 == s2,
                    "zoom by {k} does not scale q₁ and q₂ by one common factor: {:?}, {:?}",
                    z.q1,
                    z.q2
                );
                for &u in &coords() {
                    for &v in &coords() {
                        let got = z.map(P::of(u), P::of(v)).z.z;
                        let want: [P; 8] = core::array::from_fn(|i| {
                            P::of(z0[i] + k * ((2.0 * u - 1.0) * q1[i] + (2.0 * v - 1.0) * q2[i]))
                        });
                        assert!(
                        got == want,
                        "zoom by {k} does not scale q₁ and q₂ by one common factor at ({u}, {v})"
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn latent_zoom_is_common_scale_on_q() {
        check_zoom::<f64>(real_zoom);
        check_zoom::<f32>(real_zoom);
    }

    /// A zoom that scales only `q₁`.
    #[cfg(feature = "controls")]
    fn q1_only<P: Fp>(c: &Latent<P>, k: P) -> Latent<P> {
        let mut z = *c;
        z.q1 = c.q1.map(|q| q * k);
        z
    }

    negative_control!(
        latent_zoom_is_common_scale_on_q,
        "a zoom scaling q₁ alone is not a common scale",
        expected = "does not scale q₁ and q₂ by one common factor",
        {
            check_zoom::<f64>(q1_only);
            check_zoom::<f32>(q1_only);
        }
    );

    /// The chart's storage is exactly three latent vectors, so it has no `s_u`, `s_v`. The struct literal in
    /// [`chart_at`] names exactly `z0`, `q1`, `q2`; the size check also fails if a field is added beside them.
    fn check_storage(sizes: &[(usize, usize)]) {
        for &(got, want) in sizes {
            assert_eq!(got, want, "the latent chart holds more than z₀, q₁, q₂");
        }
    }

    #[test]
    fn latent_has_no_per_axis_factors() {
        check_storage(&[
            (core::mem::size_of::<Latent<f64>>(), 3 * 8 * 8),
            (core::mem::size_of::<Latent<f32>>(), 3 * 8 * 4),
        ]);
    }

    /// A chart with `s_u`, `s_v` beside `z₀, q₁, q₂`.
    #[cfg(feature = "controls")]
    #[allow(dead_code)] // The control reads only its size.
    struct WithScales {
        z0: [f64; 8],
        q1: [f64; 8],
        q2: [f64; 8],
        s_u: f64,
        s_v: f64,
    }

    negative_control!(
        latent_has_no_per_axis_factors,
        "a chart with s_u, s_v fields is caught",
        expected = "the latent chart holds more than z₀, q₁, q₂",
        check_storage(&[(core::mem::size_of::<WithScales>(), 3 * 8 * 8)])
    );

    // ── The axis-aligned slice is the direct (α, β) sweep ─────────────────────────────────────────────────────────

    fn e(k: usize) -> [f64; 8] {
        let mut v = [0.0; 8];
        v[k] = 1.0;
        v
    }

    /// Slice centres `z₀`, each well inside every link's unsaturated range so `α` and `β` rise strictly pixel to pixel.
    const CENTRES: [[f64; 8]; 3] = [
        [0.0; 8],
        [0.3, -0.7, 0.5, -1.1, 0.9, 0.2, 0.4, -0.6],
        [-1.2, 1.4, -0.3, 0.8, -0.5, 1.6, -1.0, 0.7],
    ];

    /// A chart's `D ∘ Φ` under `S`, behind a function pointer.
    type ChartDecode<R> = fn(&Latent<R>, R, R) -> Decoded<R>;

    /// The direct sweep's `z` at `(u, v)`: `z₀` with `z_α = z₀_α + (2u − 1)` and `z_β = z₀_β + (2v − 1)` (§5.2's
    /// definition), evaluated here.
    fn direct_z<R: Fp>(z0: [R; 8], u: f64, v: f64) -> [R; 8] {
        let mut z = z0;
        z[0] = z0[0] + R::of(2.0 * u - 1.0);
        z[1] = z0[1] + R::of(2.0 * v - 1.0);
        z
    }

    fn check_sweep<S: Selection, R: Fp>(
        decode_chart: ChartDecode<R>,
        link: &str,
        q1: [f64; 8],
        q2: [f64; 8],
    ) {
        let cs = coords();
        for z0f in CENTRES {
            let c = chart_at::<R>(z0f, q1, q2);
            let z0 = c.z0;
            let centre = decode::decode::<S, R>(&decode::Latent::new(z0));
            let mut alpha_of_u: Vec<Option<R>> = vec![None; cs.len()];
            let mut beta_of_v: Vec<Option<R>> = vec![None; cs.len()];
            for (i, &u) in cs.iter().enumerate() {
                for (j, &v) in cs.iter().enumerate() {
                    let got = decode_chart(&c, R::of(u), R::of(v));
                    // Bitwise against the shared decoder on the direct sweep's z.
                    let want = decode::decode::<S, R>(&decode::Latent::new(direct_z(z0, u, v)));
                    assert!(
                    (got.config.alpha, got.config.beta, got.ic) == (want.config.alpha, want.config.beta, want.ic),
                    "under {link}, pixel ({u}, {v}): the slice is not the direct (α, β) sweep, z₀ = {z0f:?}"
                );
                    // α and β are the selection's links of the two controls.
                    let za = direct_z(z0, u, v);
                    let a = <S::AlphaLink as Link<1, 1>>::forward::<R>([za[0]])[0];
                    let b = <S::BetaLink as Link<1, 1>>::forward::<R>([za[1]])[0];
                    assert!(
                    got.config.alpha == a && got.config.beta == b,
                    "under {link}, pixel ({u}, {v}): the slice is not the direct (α, β) sweep (links)"
                );
                    // A sweep of (α, β) alone: masses and momenta are z₀'s at every pixel.
                    assert!(
                    got.ic.m == centre.ic.m && got.ic.p == centre.ic.p,
                    "under {link}, pixel ({u}, {v}): the slice is not the direct (α, β) sweep: mass or momentum moved"
                );
                    // α depends on u alone, β on v alone.
                    match alpha_of_u[i] {
                    None => alpha_of_u[i] = Some(got.config.alpha),
                    Some(a0) => assert!(
                        a0 == got.config.alpha,
                        "under {link}: the slice is not the direct (α, β) sweep: α moves with v at u = {u}"
                    ),
                }
                    match beta_of_v[j] {
                    None => beta_of_v[j] = Some(got.config.beta),
                    Some(b0) => assert!(
                        b0 == got.config.beta,
                        "under {link}: the slice is not the direct (α, β) sweep: β moves with u at v = {v}"
                    ),
                }
                    if u == 0.5 && v == 0.5 {
                        assert!(
                        got.ic == centre.ic,
                        "under {link}: the slice is not the direct (α, β) sweep: the centre pixel is not D(z₀)"
                    );
                    }
                }
            }
            // α rises with u (q₁ = +ê_α), β with v (q₂ = +ê_β).
            for w in alpha_of_u.windows(2) {
                assert!(
                w[0].unwrap() < w[1].unwrap(),
                "under {link}: the slice is not the direct (α, β) sweep: α does not rise with u"
            );
            }
            for w in beta_of_v.windows(2) {
                assert!(
                w[0].unwrap() < w[1].unwrap(),
                "under {link}: the slice is not the direct (α, β) sweep: β does not rise with v"
            );
            }
        }
    }

    fn check_sweep_all(q1: [f64; 8], q2: [f64; 8]) {
        fn each<S: Selection>(link: &str, q1: [f64; 8], q2: [f64; 8]) {
            check_sweep::<S, f64>(chart::decode::<S, f64, Latent<f64>>, link, q1, q2);
            check_sweep::<S, f32>(chart::decode::<S, f32, Latent<f32>>, link, q1, q2);
        }
        each::<Sigmoids>("sigmoid", q1, q2);
        each::<Stick>("stick_breaking", q1, q2);
        each::<Tanhs>("tanh", q1, q2);
        each::<Softsigns>("softsign", q1, q2);
    }

    #[test]
    fn latent_axis_aligned_is_direct_alpha_beta_sweep() {
        check_sweep_all(e(0), e(1));
    }

    negative_control!(
        latent_axis_aligned_is_direct_alpha_beta_sweep,
        "the slice q₁ = ê_α, q₂ = ê_μ1 is not the (α, β) sweep",
        expected = "the slice is not the direct (α, β) sweep",
        check_sweep_all(e(0), e(6))
    );

    /// A second control: the slice zoomed out by 2 (`q₁ = 2ê_α`, `q₂ = 2ê_β`) is not the sweep the definition names (its
    /// `(u, v) → (α, β)` map differs), though it covers the same axes.
    mod zoomed_sweep {
        use super::*;
        negative_control!(
            latent_axis_aligned_is_direct_alpha_beta_sweep,
            "the slice q₁ = 2ê_α, q₂ = 2ê_β is not the direct sweep",
            expected = "the slice is not the direct (α, β) sweep",
            check_sweep_all(e(0).map(|x| 2.0 * x), e(1).map(|x| 2.0 * x))
        );
    }

    // ── The trait, through a chart that is not the latent one ─────────────────────────────────────────────────────

    /// A probe chart: a fixed `z` (any `(u, v)` maps to it), its own name, forbids energy normalisation, and a `validate`
    /// that returns each `ValidationResult` variant on its own region.
    struct Probe<P> {
        z: [P; 8],
    }

    const PROBE_NAME: &str = "QaProbe-7f3a";

    impl<P: Copy> Chart for Probe<P> {
        type Param = P;

        fn map<F: Float + From<P>>(&self, _u: F, _v: F) -> ChartOut<F> {
            ChartOut {
                z: decode::Latent::new(self.z.map(<F as From<P>>::from)),
            }
        }

        fn forbids_energy_normalisation(&self) -> bool {
            true
        }

        fn name(&self) -> &str {
            PROBE_NAME
        }

        fn validate(&self, u: f64, v: f64) -> ValidationResult {
            if u < 0.0 {
                ValidationResult::Reject {
                    failed: Constraint::BurrauNu,
                }
            } else if u > 1.0 {
                ValidationResult::Project {
                    u: 1.0,
                    v,
                    failed: Constraint::LzEParabola,
                }
            } else if v > 1.0 {
                ValidationResult::Clamp {
                    u,
                    v: 1.0,
                    moved: [false, true],
                    failed: Constraint::ShapePhi,
                }
            } else {
                ValidationResult::Valid
            }
        }
    }

    /// What a chart must report through the trait.
    struct Expect {
        name: &'static str,
        forbids: bool,
        /// `(u, v)` and the expected `validate`.
        validations: Vec<((f64, f64), ValidationResult)>,
    }

    fn probe_expect() -> Expect {
        Expect {
            name: PROBE_NAME,
            forbids: true,
            validations: vec![
                ((0.5, 0.5), ValidationResult::Valid),
                (
                    (-0.1, 0.5),
                    ValidationResult::Reject {
                        failed: Constraint::BurrauNu,
                    },
                ),
                (
                    (1.5, 0.25),
                    ValidationResult::Project {
                        u: 1.0,
                        v: 0.25,
                        failed: Constraint::LzEParabola,
                    },
                ),
                (
                    (0.5, 1.5),
                    ValidationResult::Clamp {
                        u: 0.5,
                        v: 1.0,
                        moved: [false, true],
                        failed: Constraint::ShapePhi,
                    },
                ),
            ],
        }
    }

    /// The failed constraint a result names, or none for `Valid`.
    fn failed(r: &ValidationResult) -> Option<Constraint> {
        match *r {
            ValidationResult::Valid => None,
            ValidationResult::Project { failed, .. }
            | ValidationResult::Clamp { failed, .. }
            | ValidationResult::Reject { failed } => Some(failed),
        }
    }

    /// A dump-header writer, behind a function pointer.
    type HeaderFn<C> = fn(&mut String, &C) -> core::fmt::Result;

    /// The four methods through a generic bound: `map` (at f64 for a chart held at f64, and from the same source at f32
    /// for one held at f32, [`map_both`]), `name` stamped in the dump header, `forbids_energy_normalisation`, and
    /// `validate` at f64 naming the failed constraint.
    fn check_trait<C: Chart<Param = f64>>(c: &C, header: HeaderFn<C>, x: &Expect) {
        let validate: fn(&C, f64, f64) -> ValidationResult = C::validate;
        let _: ChartOut<f64> = c.map(0.25f64, 0.75f64);
        assert_eq!(c.name(), x.name, "the chart's name() is not its own");
        let mut out = String::new();
        header(&mut out, c).expect("writing to a String does not fail");
        assert!(
            out.contains(x.name),
            "the dump header does not carry the chart's name: {out:?}"
        );
        assert_eq!(
            c.forbids_energy_normalisation(),
            x.forbids,
            "forbids_energy_normalisation is not the chart's own"
        );
        for &((u, v), want) in &x.validations {
            let got = validate(c, u, v);
            assert_eq!(
                got, want,
                "validate({u}, {v}) is not the chart's own result"
            );
            assert_eq!(
                failed(&got),
                failed(&want),
                "validate({u}, {v}) names another constraint"
            );
        }
    }

    /// `map` from the one generic source at f32 (the kernel's instantiation, parameters held at f32) and at f64 (the CPU's),
    /// through the trait bound alone.
    fn map_both<C32: Chart<Param = f32>, C64: Chart<Param = f64>>(
        c32: &C32,
        c64: &C64,
    ) -> (ChartOut<f32>, ChartOut<f64>) {
        (c32.map(0.25f32, 0.75f32), c64.map(0.25f64, 0.75f64))
    }

    #[test]
    fn chart_trait_four_methods_and_header() {
        let (a, b) = map_both(&Probe { z: [0.5f32; 8] }, &Probe { z: [0.5f64; 8] });
        assert!(
            a.z.z == [0.5f32; 8] && b.z.z == [0.5f64; 8],
            "the probe's map is not its own"
        );
        let (a, b) = map_both(
            &chart_at::<f32>(CHARTS[1].0, CHARTS[1].1, CHARTS[1].2),
            &chart_at::<f64>(CHARTS[1].0, CHARTS[1].1, CHARTS[1].2),
        );
        assert!(
            a.z.z.map(f64::from) == b.z.z,
            "the latent chart's f32 and f64 maps differ on a dyadic chart"
        );
        check_trait(
            &Probe { z: [0.0; 8] },
            chart::write_dump_header,
            &probe_expect(),
        );
        // The latent chart through the same generic: its own name, no energy refusal, Valid.
        let l = chart_at::<f64>(CENTRES[1], e(0), e(1));
        check_trait(
            &l,
            chart::write_dump_header,
            &Expect {
                name: "Latent",
                forbids: false,
                validations: vec![((0.5, 0.5), ValidationResult::Valid)],
            },
        );
    }

    /// A header writer with the name fixed to the latent chart's.
    #[cfg(feature = "controls")]
    fn fixed_header<C: Chart>(out: &mut String, _c: &C) -> core::fmt::Result {
        use core::fmt::Write;
        writeln!(out, "chart: Latent")
    }

    negative_control!(
        chart_trait_four_methods_and_header,
        "a dump header that writes a constant name misses the probe's",
        expected = "the dump header does not carry the chart's name",
        check_trait(&Probe { z: [0.0; 8] }, fixed_header, &probe_expect())
    );

    mod trait_validate_control {
        use super::*;
        // The latent chart judged by the probe's validations: its Valid past the edge is not the probe's Reject, so the
        // check tells charts' validate apart.
        negative_control!(
            chart_trait_four_methods_and_header,
            "the latent chart does not give the probe's validate results",
            expected = "is not the chart's own result",
            check_trait(
                &chart_at::<f64>(CENTRES[1], e(0), e(1)),
                chart::write_dump_header,
                &Expect {
                    name: "Latent",
                    forbids: false,
                    validations: probe_expect().validations,
                },
            )
        );
    }

    /// `chart::decode` is the shared decoder on `Φ`'s output, for a chart that is not the latent one.
    fn check_shared_decode(dec: fn(&Probe<f64>, f64, f64) -> Decoded<f64>) {
        for z in CENTRES {
            let p = Probe { z };
            let want = decode::decode::<Defaults, f64>(&decode::Latent::new(z));
            for (u, v) in [(0.0, 0.0), (0.5, 0.5), (1.0, 0.25), (-0.5, 1.5)] {
                assert!(
                    dec(&p, u, v) == want,
                    "chart::decode is not the shared decoder on Φ's output at ({u}, {v})"
                );
            }
        }
    }

    #[test]
    fn chart_decode_is_shared_decoder_on_phi() {
        check_shared_decode(chart::decode::<Defaults, f64, Probe<f64>>);
    }

    negative_control!(
        chart_decode_is_shared_decoder_on_phi,
        "a decode under another link selection is not D ∘ Φ under the defaults",
        expected = "chart::decode is not the shared decoder on Φ's output",
        check_shared_decode(chart::decode::<Tanhs, f64, Probe<f64>>)
    );

    // ── The latent chart's validate, and layer 3 where it says Valid ───────────────────────────────────────────────

    type LatentValidate = fn(&Latent<f64>, f64, f64) -> ValidationResult;

    /// The latent chart's `validate` is `Valid` at every pixel inside and past `[0,1]²` (layer 2 adds nothing for it;
    /// layer 1 is never a pixel's, chart_decoder_contract Part 3), including far past the edge; and where it says
    /// `Valid`, the decoded masses are positive (layer 3's mass check), under every link family.
    fn check_latent_validate(validate: LatentValidate) {
        let mut far = coords();
        far.extend([-1.0e3, 1.0e3, -1.0e6, 1.0e6]);
        for (z0, q1, q2) in CHARTS {
            let c = chart_at::<f64>(z0, q1, q2);
            for &u in &far {
                for &v in &far {
                    let r = validate(&c, u, v);
                    assert_eq!(
                        r,
                        ValidationResult::Valid,
                        "the latent chart's validate refused ({u}, {v})"
                    );
                    fn masses<S: Selection>(c: &Latent<f64>, u: f64, v: f64) -> [f64; 3] {
                        chart::decode::<S, f64, Latent<f64>>(c, u, v).ic.m
                    }
                    for m in [
                        masses::<Sigmoids>(&c, u, v),
                        masses::<Stick>(&c, u, v),
                        masses::<Tanhs>(&c, u, v),
                        masses::<Softsigns>(&c, u, v),
                    ] {
                        assert!(
                        m.iter().all(|&x| x > 0.0),
                        "validate is Valid at ({u}, {v}) but a decoded mass is not positive: {m:?}"
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn latent_validate_valid_everywhere() {
        check_latent_validate(Latent::validate);
    }

    /// A `validate` that applies the hypercube to the chart point (layer 1, which is never a pixel's).
    #[cfg(feature = "controls")]
    fn hypercube(c: &Latent<f64>, u: f64, v: f64) -> ValidationResult {
        if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
            c.validate(u, v)
        } else {
            ValidationResult::Clamp {
                u: u.clamp(0.0, 1.0),
                v: v.clamp(0.0, 1.0),
                moved: [!(0.0..=1.0).contains(&u), !(0.0..=1.0).contains(&v)],
                failed: Constraint::MassBuffer,
            }
        }
    }

    negative_control!(
        latent_validate_valid_everywhere,
        "a validate clamping to [0,1]² refuses the affine continuation",
        expected = "the latent chart's validate refused",
        check_latent_validate(hypercube)
    );
}

mod principia_ii_chart {
    //! The principia-ii chart (`kernel::chart::principia_ii`): the plane in the original app's and prin-rs's latent
    //! coordinates, decoded through this crate's default links by the conversion at the controls.
    //!
    //! **The criteria, fixed before the first run.** Slots below are this decoder's: `(α, β, q0…q3, μ₁, μ₂)`.
    //! - `principia_ii_matches_reference_decode`: at each of the eight reference points (prin-rs
    //!   `reference/glsl_port.py`, a NumPy port of the original's `decodeIC`, at prin-rs `57a7f5e`, run in f64; the
    //!   ten-slot input is mapped `z′₀ ← glsl[1]`, `z′₁ ← glsl[0]`, the dead slots dropped, so the two angles are
    //!   swapped back), the chart's decode at `(½, ½)` of the plane `z₀′ = z′`, `q = 0` agrees with the reference's masses,
    //!   positions and momenta to `1e-12` at f64 and `3e-5` at f32 (positions and momenta are O(1)). Controls: the same
    //!   `z′` through the plain latent chart (the links differ, so it must disagree), and the conversion with the mass
    //!   half-gain dropped (only the points with `z′_μ ≠ 0` can catch it).
    //! - `principia_ii_landmarks`: the point `z′ = (0, −ln 2, …)` decodes at equal masses to `α = π/4`, `β = π/3`
    //!   (`σ(−ln 2) = 1/3`, `α = α_min + (π/2 − 2α_min)/2`), to `1e-14` at f64 and `2e-6` at f32; the plane's far ends
    //!   decode, at f64 only, to `α → α_min` and `π/2 − α_min` and `β → 0` and `π`, to `1e-12` at `|z′| = 40`. Controls: the
    //!   two angles' slots exchanged, and `α_min = 0.1` for the constant (moving the constant must fire).
    //! - `principia_ii_round_trip`: for a plane through `z₀′ = (0.31, −0.42, 0.2, −0.3, 0.5, 0.1, 0.35, −0.25)` with
    //!   `q₁′ = e₁ + e₄`, `q₂′ = e₀ + e₅` (the crossed-by-slot pairing), the points `(u, v)` over a 5 × 5 grid in
    //!   `[−0.6, 1.6]²` decode, encode and unconvert to the plane point `(u, v)` within `1e-9` at f64 and `2e-3` at f32 (the
    //!   encode's logit amplifies f32 rounding by the links' slope, up to ~10). Controls: the plane read with `q₁′`
    //!   and `q₂′` exchanged (transposed axes), and with the partners crossed (`q₁′ = e₀ + e₄`, `q₂′ = e₁ + e₅`): each must
    //!   miss the point.
    //! - `principia_ii_conversion_inverse`: `unconvert(convert(z′)) = z′` for `z′` over `[−8, 8]`, `1e-9` at f64.

    use super::*;
    use kernel::chart::PrincipiaII;
    use kernel::encode;

    /// One reference point: `(name, ten-slot z in the original's order, masses, positions, momenta)`.
    type Point = (
        &'static str,
        [f64; 10],
        [f64; 3],
        [[f64; 2]; 3],
        [[f64; 2]; 3],
    );

    /// The reference points.
    const REFERENCE: [Point; 8] = [
        (
            "centre",
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.3333333333333333, 0.3333333333333333, 0.3333333333333333],
            [
                [-0.8660254037844387, -0.4999999999999999],
                [0.8660254037844387, -0.4999999999999999],
                [6.123233995736765e-17, 0.9999999999999998],
            ],
            [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
        ),
        (
            "shape_off",
            [0.7, -0.45, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.3333333333333333, 0.3333333333333333, 0.3333333333333333],
            [
                [-0.7869906960967166, -0.3561501421729495],
                [1.2027885346522413, -0.3561501421729495],
                [-0.41579783855552477, 0.712300284345899],
            ],
            [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
        ),
        (
            "shape_pl_off",
            [0.9, -0.6, 0.0, 0.0, 0.0, 0.0, 1.1, -0.8, 0.0, 0.0],
            [0.3333333333333333, 0.3333333333333333, 0.3333333333333333],
            [
                [-0.7951443565253106, -0.30135404863877613],
                [1.2655389410603541, -0.30135404863877613],
                [-0.4703945845350435, 0.6027080972775523],
            ],
            [
                [-0.5005202111902354, 0.3799489622552249],
                [-0.5005202111902354, 0.3799489622552249],
                [1.0010404223804708, -0.7598979245104498],
            ],
        ),
        (
            "prho_off",
            [0.0, 0.0, 0.0, 0.0, 1.3, -0.7, 0.0, 0.0, 0.0, 0.0],
            [0.3333333333333333, 0.3333333333333333, 0.3333333333333333],
            [
                [-0.8660254037844387, -0.4999999999999999],
                [0.8660254037844387, -0.4999999999999999],
                [6.123233995736765e-17, 0.9999999999999998],
            ],
            [
                [-1.1433399321702344, 0.6727510886726644],
                [1.1433399321702344, -0.6727510886726644],
                [0.0, 0.0],
            ],
        ),
        (
            "plambda_off",
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.6, 0.9, 0.0, 0.0],
            [0.3333333333333333, 0.3333333333333333, 0.3333333333333333],
            [
                [-0.8660254037844387, -0.4999999999999999],
                [0.8660254037844387, -0.4999999999999999],
                [6.123233995736765e-17, 0.9999999999999998],
            ],
            [
                [0.6640367702678489, -0.4218990052500078],
                [0.6640367702678489, -0.4218990052500078],
                [-1.3280735405356978, 0.8437980105000156],
            ],
        ),
        (
            "config_stability_z0",
            [
                -0.098, 0.11, -0.034, 0.067, -0.093, -0.066, 0.027, -0.114, 0.107, -0.116,
            ],
            [0.32734647528749733, 0.42763252570487004, 0.2450209990076325],
            [
                [-0.9239841205133908, -0.41753323963094907],
                [0.650492099358456, -0.41753323963094907],
                [0.09913993400704475, 1.2865380086376237],
            ],
            [
                [0.08122698346185576, 0.1153511154960469],
                [-0.10822534333142132, -0.0014744172555589546],
                [0.026998359869565558, -0.11387669824048796],
            ],
        ),
        (
            "config_basin_z0",
            [
                0.006, -0.052, -0.063, 0.095, -0.024, -0.088, 0.036, -0.123, -0.029, -0.044,
            ],
            [0.35386699631074975, 0.3291212442760686, 0.31701175941318166],
            [
                [-0.8385521517319509, -0.47244199763252337],
                [0.9062207335154013, -0.47244199763252337],
                [-0.004796554622685683, 1.0178560231950244],
            ],
            [
                [0.005348693563477516, 0.15159127357280303],
                [-0.04134480606729613, -0.028746111572611456],
                [0.03599611250381862, -0.12284516200019158],
            ],
        ),
        (
            "mass_off",
            [0.3, 0.5, 0.0, 0.0, 0.4, -0.2, 0.7, 0.1, 2.3, -1.7],
            [
                0.016474992104109736,
                0.9830047880353537,
                0.0005202198605364416,
            ],
            [
                [-4.39195956404703, -0.018250347856215127],
                [0.07802908760038778, -0.018250347856215127],
                [-8.35313664012408, 35.06373948120507],
            ],
            [
                [-0.4058399782174683, 0.19768900478995485],
                [-0.26691111045519633, -0.2976057547057149],
                [0.6727510886726646, 0.09991674991576005],
            ],
        ),
    ];

    /// The ten-slot `z` of the original's order as this decoder's eight controls.
    fn spec(g: [f64; 10]) -> [f64; 8] {
        [g[1], g[0], g[4], g[5], g[6], g[7], g[8], g[9]]
    }

    /// The chart at the point `z′` alone: `z₀′ = z′`, no direction.
    fn point<R: P + kernel::chart::principia_ii::Held>(zp: [f64; 8]) -> PrincipiaII<R> {
        PrincipiaII {
            z0: at(zp),
            q1: [R::zero(); 8],
            q2: [R::zero(); 8],
        }
    }

    /// A decode of the point `zp` at `R`, behind a function pointer so a control runs the same check on a broken one.
    type PointDecode<R> = fn([f64; 8]) -> Decoded<R>;

    fn principia_ii_decode<R: P + kernel::chart::principia_ii::Held>(zp: [f64; 8]) -> Decoded<R> {
        point::<R>(zp).decode::<Defaults, R>(R::of(0.5), R::of(0.5))
    }

    /// The reference's `z′` through the plain latent chart: this crate's links, not the reference's.
    #[cfg(feature = "controls")]
    fn plain_latent_decode<R: P + kernel::chart::principia_ii::Held>(zp: [f64; 8]) -> Decoded<R> {
        let chart = Latent::<R> {
            z0: at(zp),
            q1: [R::zero(); 8],
            q2: [R::zero(); 8],
        };
        chart.decode::<Defaults, R>(R::of(0.5), R::of(0.5))
    }

    /// The conversion with the masses' half-gain dropped.
    #[cfg(feature = "controls")]
    fn full_gain_mass_decode<R: P + kernel::chart::principia_ii::Held>(zp: [f64; 8]) -> Decoded<R> {
        let mut z = chart::principia_ii::convert(at::<R, 8>(zp), R::of(0.05));
        z[6] = R::of(zp[6]);
        z[7] = R::of(zp[7]);
        kernel::decode::decode::<Defaults, R>(&kernel::decode::Latent::new(z))
    }

    fn check_reference<R: P + kernel::chart::principia_ii::Held>(
        decode_point: PointDecode<R>,
        tol: f64,
    ) {
        for (name, g, m, r, p) in REFERENCE {
            let d = decode_point(spec(g));
            let mut worst = 0.0f64;
            for i in 0..3 {
                worst = worst.max((d.ic.m[i].f() - m[i]).abs());
                for a in 0..2 {
                    worst = worst
                        .max((d.ic.r[i][a].f() - r[i][a]).abs())
                        .max((d.ic.p[i][a].f() - p[i][a]).abs());
                }
            }
            assert!(
                worst <= tol,
                "the decode differs from the reference decode at {name}: {worst:e} > {tol:e}"
            );
        }
    }

    #[test]
    fn principia_ii_matches_reference_decode() {
        check_reference::<f64>(principia_ii_decode::<f64>, 1e-12);
        check_reference::<f32>(principia_ii_decode::<f32>, 3e-5);
    }

    negative_control!(
        principia_ii_matches_reference_decode,
        "the same z′ through the plain latent chart decodes another system",
        expected = "the decode differs from the reference decode",
        check_reference::<f64>(plain_latent_decode::<f64>, 1e-12)
    );

    negative_control!(
        principia_ii_matches_reference_decode_mass_gain,
        "the masses at full gain differ from the reference's half gain",
        expected = "the decode differs from the reference decode",
        check_reference::<f64>(full_gain_mass_decode::<f64>, 1e-12)
    );

    /// The decoded `(α, β)` and the masses at `zp`, as the decoder's configuration block gives them.
    fn angles_of<R: P + kernel::chart::principia_ii::Held>(
        zp: [f64; 8],
        alpha_min: Option<f64>,
    ) -> (f64, f64, [f64; 3]) {
        let d = match alpha_min {
            None => principia_ii_decode::<R>(zp),
            Some(a) => {
                let z = chart::principia_ii::convert(at::<R, 8>(zp), R::of(a));
                kernel::decode::decode::<Defaults, R>(&kernel::decode::Latent::new(z))
            }
        };
        (
            d.config.alpha.f(),
            d.config.beta.f(),
            d.masses.m.map(|m| m.f()),
        )
    }

    fn check_landmarks<R: P + kernel::chart::principia_ii::Held>(
        swap: bool,
        alpha_min: Option<f64>,
        tol: f64,
        far: Option<f64>,
    ) {
        use core::f64::consts::{FRAC_PI_2, FRAC_PI_3, FRAC_PI_4, PI};
        let ln2 = core::f64::consts::LN_2;
        let (mut a, mut b) = (0.0, -ln2);
        if swap {
            core::mem::swap(&mut a, &mut b);
        }
        let (alpha, beta, m) = angles_of::<R>([a, b, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], alpha_min);
        // The reference's own margin, whatever the decode under test was given.
        let a_min = 0.05;
        let want_alpha = a_min + (FRAC_PI_2 - 2.0 * a_min) * 0.5;
        assert!(
            (alpha - want_alpha).abs() <= tol && (want_alpha - FRAC_PI_4).abs() <= 1e-15,
            "the landmark's α is {alpha}, not π/4"
        );
        assert!(
            (beta - FRAC_PI_3).abs() <= tol,
            "the landmark's β is {beta}, not π/3"
        );
        for x in m {
            assert!(
                (x - 1.0 / 3.0).abs() <= tol,
                "the landmark's masses are {m:?}"
            );
        }
        // The far ends, at f64 only: α inside [α_min, π/2 − α_min], β inside (0, π).
        let Some(far) = far else { return };
        let (lo, ..) = angles_of::<R>([-far, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], alpha_min);
        let (hi, ..) = angles_of::<R>([far, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], alpha_min);
        assert!(
            (lo - a_min).abs() <= 1e-12 && (hi - (FRAC_PI_2 - a_min)).abs() <= 1e-12,
            "the margin is not 0.05: the far ends are α = {lo}, {hi}"
        );
        let (_, b_lo, _) = angles_of::<R>([0.0, -far, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], alpha_min);
        let (_, b_hi, _) = angles_of::<R>([0.0, far, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], alpha_min);
        assert!(
            b_lo.abs() <= 1e-12 && (b_hi - PI).abs() <= 1e-12,
            "β does not span (0, π): the far ends are {b_lo}, {b_hi}"
        );
    }

    #[test]
    fn principia_ii_landmarks() {
        check_landmarks::<f64>(false, None, 1e-14, Some(40.0));
        check_landmarks::<f32>(false, None, 2e-6, None);
    }

    negative_control!(
        principia_ii_landmarks,
        "the angles' slots exchanged miss the landmark",
        expected = "the landmark's α is",
        check_landmarks::<f64>(true, None, 1e-14, Some(40.0))
    );

    negative_control!(
        principia_ii_landmarks_margin,
        "a moved margin fires the far-end check",
        expected = "the margin is not 0.05",
        check_landmarks::<f64>(false, Some(0.1), 1e-14, Some(40.0))
    );

    /// The plane through `z₀′` with directions `q₁′ = e₁ + e₄` (`β` with `p_λx`) and `q₂′ = e₀ + e₅` (`α` with
    /// `p_λy`), the original's `shape_pl` in this decoder's slots; `crossed` pairs `α` with `p_λx` instead.
    fn shape_pl_plane<R: P + kernel::chart::principia_ii::Held>(crossed: bool) -> PrincipiaII<R> {
        let e = |i: usize| {
            let mut v = [0.0; 8];
            v[i] = 1.0;
            v
        };
        let sum = |a: [f64; 8], b: [f64; 8]| core::array::from_fn::<f64, 8, _>(|k| a[k] + b[k]);
        let (q1, q2) = if crossed {
            (sum(e(0), e(4)), sum(e(1), e(5)))
        } else {
            (sum(e(1), e(4)), sum(e(0), e(5)))
        };
        PrincipiaII {
            z0: at([0.31, -0.42, 0.2, -0.3, 0.5, 0.1, 0.35, -0.25]),
            q1: at(q1),
            q2: at(q2),
        }
    }

    /// The plane point the decode of `(u, v)` encodes back to, on `plane`'s own reading of it.
    fn round<R: P + kernel::chart::principia_ii::Held>(
        plane: &PrincipiaII<R>,
        reading: &PrincipiaII<R>,
        u: f64,
        v: f64,
    ) -> [f64; 2] {
        let d = plane.decode::<Defaults, R>(R::of(u), R::of(v));
        let e = encode::encode::<Defaults, R>(&d.ic);
        let zp = chart::principia_ii::unconvert(e.z.z, R::of(0.05));
        let uv = reading
            .plane_point(zp)
            .expect("a plane whose directions are not parallel");
        [uv[0].f(), uv[1].f()]
    }

    fn check_round_trip<R: P + kernel::chart::principia_ii::Held>(
        transposed: bool,
        crossed_reading: bool,
        tol: f64,
    ) {
        let plane = shape_pl_plane::<R>(false);
        let mut reading = shape_pl_plane::<R>(crossed_reading);
        if transposed {
            core::mem::swap(&mut reading.q1, &mut reading.q2);
        }
        let mut worst = 0.0f64;
        for i in 0..5 {
            for j in 0..5 {
                let (u, v) = (-0.6 + 0.55 * i as f64, -0.6 + 0.55 * j as f64);
                let [gu, gv] = round(&plane, &reading, u, v);
                worst = worst.max((gu - u).abs()).max((gv - v).abs());
            }
        }
        assert!(
            worst <= tol,
            "the round trip does not return the plane point: {worst:e} > {tol:e}"
        );
    }

    #[test]
    fn principia_ii_round_trip() {
        check_round_trip::<f64>(false, false, 1e-9);
        check_round_trip::<f32>(false, false, 2e-3);
    }

    negative_control!(
        principia_ii_round_trip,
        "the plane read with its axes transposed misses the point",
        expected = "the round trip does not return the plane point",
        check_round_trip::<f64>(true, false, 1e-9)
    );

    negative_control!(
        principia_ii_round_trip_partners,
        "the plane read with the partners crossed misses the point",
        expected = "the round trip does not return the plane point",
        check_round_trip::<f64>(false, true, 1e-9)
    );

    fn check_conversion_inverse<R: P>(tol: f64, drop_inverse_gain: bool) {
        for i in 0..=32 {
            let x = -8.0 + 0.5 * i as f64;
            let zp = [
                x,
                -x * 0.7,
                x * 0.3,
                -x * 0.2,
                x * 0.9,
                -x * 0.5,
                x,
                -x * 0.4,
            ];
            let z = chart::principia_ii::convert(at::<R, 8>(zp), R::of(0.05));
            let mut back = chart::principia_ii::unconvert(z, R::of(0.05));
            if drop_inverse_gain {
                back[6] = back[6] * R::of(0.5);
            }
            for k in 0..8 {
                assert!(
                    (back[k].f() - zp[k]).abs() <= tol * (1.0 + zp[k].abs()),
                    "the conversion is not inverted at z′ = {zp:?}, slot {k}"
                );
            }
        }
    }

    #[test]
    fn principia_ii_conversion_inverse() {
        check_conversion_inverse::<f64>(1e-9, false);
    }

    negative_control!(
        principia_ii_conversion_inverse,
        "an inverse that drops the mass gain is not an inverse",
        expected = "the conversion is not inverted",
        check_conversion_inverse::<f64>(1e-9, true)
    );
}
// The latent chart's shape sphere and the free-fall plane. Pass criterion, written before the run: the latent chart with
// every control but `z_α`, `z_β` at 0 decodes to equal masses at rest (its mass block at `z_μ = 0`; measured here), so it
// is the free-fall plane at equal masses read in the shape sphere's own coordinates. Over a 33 × 33 grid of
// `[−1.5, 1.5]²` and the pixels `(10⁵, 3·10⁴)`, `(−10⁵, 1)`, each pixel with `10⁻⁶ ≤ |ζ| ≤ 10⁶` is mapped by
// `ζ = tan α·e^{iβ}`, `z_α = logit(2α/π)`, `z_β = β − π/2`, and the two decodes' shape vectors agree within 32 ε, and the
// 15 floats (masses, positions, momenta) within 64 ε·max(1, |x|): the same triangle, not just a similar one. Control:
// `z_α` and `z_β` transposed, which must fail the shape comparison.

fn check_free_fall_matches_latent(transpose: bool) {
    use kernel::chart::third_body::ThirdBody;
    use kernel::shape::{shape_vec, weighted_jacobi};
    let third = 1.0 / 3.0;
    let tb = |xi: f64, eta: f64| ThirdBody {
        m: [third; 3],
        q: [0.0; 4],
        centre: [xi, eta],
        half: [0.0; 2],
    };
    // `ζ = √(μ_λ/μ_ρ)·w` with `δ = 0` at equal masses: `μ_ρ = 1/6`, `μ_λ = 2/9`.
    let scale = (4.0f64 / 3.0).sqrt();
    let mut grid: Vec<[f64; 2]> = (0..33)
        .flat_map(|j| (0..33).map(move |i| [-1.5 + 0.09375 * i as f64, -1.5 + 0.09375 * j as f64]))
        .collect();
    grid.extend([[1e5, 3e4], [-1e5, 1.0]]);
    let (mut used, mut worst_shape, mut worst_ic) = (0, 0.0f64, 0.0f64);
    for [xi, eta] in grid {
        let z = [scale * xi, scale * eta];
        let tan_alpha = z[0].hypot(z[1]);
        if !(1e-6..=1e6).contains(&tan_alpha) {
            continue;
        }
        let alpha = tan_alpha.atan();
        let beta = z[1].atan2(z[0]);
        // logit(2α/π) = ln(α / (π/2 − α)), with π/2 − α = atan(1/tan α) taken directly: no cancellation at large |ζ|.
        let z_alpha = (alpha / (1.0 / tan_alpha).atan()).ln();
        let z_beta = beta - core::f64::consts::FRAC_PI_2;
        let (a, b) = if transpose {
            (z_beta, z_alpha)
        } else {
            (z_alpha, z_beta)
        };
        let latent = latent_chart::<f64>([a, b, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [0.0; 8], [0.0; 8])
            .decode::<Defaults, f64>(0.5, 0.5);
        let free = tb(xi, eta).decode::<Defaults, f64>(0.5, 0.5);
        let n = |ic: &Ic<f64>| {
            let (rho_t, lambda_t) = weighted_jacobi(ic.r, ic.m);
            shape_vec(rho_t, lambda_t)
        };
        let shape_miss = n(&latent.ic)
            .iter()
            .zip(n(&free.ic))
            .map(|(g, w)| (g - w).abs() / (32.0 * f64::EPSILON))
            .fold(0.0, f64::max);
        worst_shape = worst_shape.max(shape_miss);
        assert!(
            shape_miss <= 1.0,
            "pixel ({xi}, {eta}): the shape vector is {shape_miss:.1} x 32 eps from the latent chart's"
        );
        let flat = |ic: &Ic<f64>| -> Vec<f64> {
            ic.m.iter()
                .chain(ic.r.iter().flatten())
                .chain(ic.p.iter().flatten())
                .copied()
                .collect()
        };
        let ic_miss = flat(&latent.ic)
            .iter()
            .zip(flat(&free.ic))
            .map(|(g, w)| (g - w).abs() / (64.0 * f64::EPSILON * w.abs().max(1.0)))
            .fold(0.0, f64::max);
        worst_ic = worst_ic.max(ic_miss);
        assert!(
            ic_miss <= 1.0,
            "pixel ({xi}, {eta}): the 15 floats are {ic_miss:.1} x 64 eps from the latent chart's"
        );
        used += 1;
    }
    eprintln!(
        "free_fall_matches_latent: {used} pixels, worst shape {worst_shape:.2} of 32 eps, worst 15 floats {worst_ic:.2} of 64 eps"
    );
    assert!(used > 1000, "only {used} pixels were compared");
}

#[test]
fn free_fall_matches_latent_shape_chart() {
    check_free_fall_matches_latent(false);
}

negative_control!(
    free_fall_matches_latent_shape_chart,
    "z_alpha and z_beta transposed",
    expected = "the shape vector is",
    check_free_fall_matches_latent(true)
);
