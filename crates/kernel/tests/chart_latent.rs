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

mod decode_support;

use decode_support::*;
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
}
