//! The round-trip suite (inverse-encode contract Parts 1, 4, 6 and 8; dd_encode §3.2, §3.5 and §5 tests 1, 3 and 8;
//! dd_decoder §3.3, §3.4 and §5 test 7), on the CPU at f64 and f32, the one source's two instantiations,
//! every residual in physical units (`validation::roundtrip`):
//! - `t2_per_chart`, generated for every chart of the registry (`validation::registered_charts!`): interior samples
//!   `(u, v)` → the chart's `D` → `E` → `D`, `‖·‖_phys ≤ ε_phys`, against the decoded state `x` on every chart, the
//!   shape sphere's included, because `C` has no mirror step; a sample with a control past its clamp asserts its
//!   `lookup_clamped` bit instead, and one inside asserts the bit clear. `t2_per_chart_registry_complete`:
//!   every chart `engine::chart_authoring` and `kernel::chart` declare has a registry entry, so a T2 test.
//! - `t2_qmax_boundary`: random `z` across the momentum clamps; decode applies no per-body cap, the decoded momenta
//!   being the Jacobi map of `q` with `|qₖ| ≤ q_max` alone bounding them; the round trip holds on the interior, and the
//!   clamped samples carry their flags.
//! - `t1_mirror_equivariance`: T1 under the mirror: `E(Π·x)` is the mirrored `E(x)`, `z_β → π̂ − z_β` on the
//!   circle under the offset link (not the identity link's `2π̂ − z_β`), `z_q1` and `z_q3` negated, the rest equal, and
//!   `L_z` negated on the decode; an encode with a mirror step left in `C` fails. There is no half-mirror test:
//!   `C` takes no mirror.
//! - `t3_full_state_rigid_ops`: dd_encode §5 test 3, random-gauge `x`, parity included, → `E` → `D` equals `C(x)`, the
//!   kernel's own, masses, shape and `E` matching, `L_z` with its sign, a lower-half state decoding back to itself;
//!   a configuration-only mirror and a configuration-only rotation each fail it; at `ρ = 0`, every sign of its zeros,
//!   `φ` is +0 and the full-state rotation the identity, at both precisions.
//! - `encode_reuses_decode`: `decode(encode(x)) = canonicalise(x)` within `ε_phys` on random physical states.
//! - `encode_report`: encode's discard report on the T1–T3 inputs: `λ = 1/s` (T1, T3), no
//!   clamp on the interior (T2), a clamped control's bit and the coincident pair's `lookup_clamped`; and the orbit's
//!   decode is its canonical representative.
//! - `conditioning_physical_space`: dd_encode §5 test 8: near the momentum clamps the `z` residual is ~10⁵× the physical
//!   one; the physical tolerance passes and a naive `z` tolerance fails.
//! - `encode_golden_pairs`: encode's golden pairs (dd_encode §5), `fixtures/states/encode_golden.json`: `z = 0` and the
//!   golden IC, and the physical Burrau (3, 4, 5) construction with its `ν = ½` and mass point `(5, 4, 3)/12`.
//!
//! **The tolerance** is `ε_phys` alone (proposed by the `encode-eps-phys` gate, provisional until the M2
//! gate): `ε_phys = k·ε_R`, `k` the register's `eps_phys`, in Part 4's norm `‖·‖_phys`. T3's checks of `L_z`, `E` and the
//! shape against the input's own are held to the change a state within `ε_phys` of the canonical one can make to each,
//! its first-order bound evaluated at the decoded state ([`bounds`]), so no second tolerance is set.
//!
//! **The link set** is the registry's defaults throughout, as the gate's is.
//!
//! **Domain** (pitfalls §10): encode and decode alone, on states held fixed; no trajectory.

use std::path::Path;

use kernel::canon::canonicalise;
use kernel::chart::{Chart, EuclidPlane};
use kernel::decode::momentum::to_particles;
use kernel::decode::{self, Decoded, Ic, Latent};
use kernel::encode::{blocks, encode, Report};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::Defaults;
use kernel::shape::shape;
use validation::decode_f32_eps::SplitMix;
#[cfg(feature = "controls")]
use validation::eps_phys::Mismatched;
use validation::gauge::{uniform, Gauge};
use validation::negative_control;
use validation::roundtrip::{
    self, eps_phys, margins, phys, registry, trip, trip_against, widen, Against, DecodeAt,
    Precision, Registered, Sides, Trip,
};

// ── Shared ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// `x` rounded to `R`.
fn narrow<R: Precision>(x: &Ic<f64>) -> Ic<R> {
    Ic {
        m: x.m.map(R::of),
        r: x.r.map(|v| v.map(R::of)),
        p: x.p.map(|v| v.map(R::of)),
    }
}

/// `x` widened to f64.
fn f<R: Precision>(x: R) -> f64 {
    x.into()
}

/// `R`'s width in bits.
fn bits<R>() -> usize {
    8 * std::mem::size_of::<R>()
}

/// Which encode a round trip runs: the defaults, the decode's own links, or, in the controls, `Mismatched`, every link
/// swapped on the encode side only (dd_encode §4, seam 2/13). Each item only a control reads is
/// compiled with the controls, under their feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Enc {
    Defaults,
    #[cfg(feature = "controls")]
    Mismatched,
}

fn round<R: Precision>(enc: Enc, x: &Ic<R>, against: Against) -> Trip<R> {
    match enc {
        Enc::Defaults => trip_against::<Defaults, Defaults, R>(x, against),
        #[cfg(feature = "controls")]
        Enc::Mismatched => trip_against::<Mismatched, Defaults, R>(x, against),
    }
}

/// `‖v‖`.
fn norm(v: [f64; 2]) -> f64 {
    v[0].hypot(v[1])
}

/// The free decode of `z` at `R`.
fn decode_z<R: Precision>(z: [R; 8]) -> Decoded<R> {
    decode::decode::<Defaults, R>(&Latent::new(z))
}

// ── T2 per chart ────────────────────────────────────────────────────────────────────────────────────────────────

/// The points `(u, v)` drawn per chart and precision.
const T2_SAMPLES: u32 = 4096;

/// T2 at one sample (Parts 4 and 8): every control past its clamp sets its `lookup_clamped` bit and every control inside
/// leaves it clear, by the oracle on `x`; and a sample encode does not clamp is held to `ε_phys`.
fn check_t2_sample<R: Precision>(what: &dyn Fn() -> String, x: &Ic<R>, t: &Trip<R>) {
    let sides = Sides::of(margins(&widen(x)));
    let bits = t.encoded.report.clamped_controls;
    assert!(
        sides.past & !bits == 0,
        "{}: lookup_clamped expected: controls {:08b} are past their clamps, the clamp bits are {bits:08b}",
        what(),
        sides.past
    );
    assert!(
        sides.inside & bits == 0,
        "{}: clamp bits {bits:08b} set on controls {:08b} inside their clamps",
        what(),
        sides.inside
    );
    if !t.encoded.report.lookup_clamped() {
        let eps = eps_phys::<R>();
        assert!(
            t.residual <= eps,
            "{}: the T2 residual {:.3e} exceeds ε_phys {eps:.3e}",
            what(),
            t.residual
        );
    }
}

/// The points `(u, v)` of `[0, 1]²` T2 visits: [`T2_SAMPLES`] uniform draws, then the grid `{0, ¼, ½, ¾, 1}²`, which
/// holds the charts' edges and centre lines, where a chart reaches its clamps (the shape sphere's equator, the
/// collinear shapes, among them).
fn t2_points() -> Vec<(f64, f64)> {
    let mut rng = SplitMix::new(16);
    let mut out: Vec<(f64, f64)> = (0..T2_SAMPLES)
        .map(|_| (uniform(&mut rng, 0.0, 1.0), uniform(&mut rng, 0.0, 1.0)))
        .collect();
    let grid = [0.0, 0.25, 0.5, 0.75, 1.0];
    out.extend(grid.iter().flat_map(|&u| grid.map(|v| (u, v))));
    out
}

/// T2 over `chart` at `R` under `enc`, every sample checked, against the chart's own reference
/// ([`Registered::against`]: `C(x)` on the shape sphere); the interior samples' count.
fn t2_chart<R: DecodeAt>(chart: &dyn Registered, enc: Enc) -> usize {
    let mut interior = 0;
    for (i, (u, v)) in t2_points().into_iter().enumerate() {
        let x = R::decode_at(chart, u, v).ic;
        let t = round::<R>(enc, &x, chart.against());
        let what = || format!("{} f{} sample {i} at ({u}, {v})", chart.key(), bits::<R>());
        check_t2_sample(&what, &x, &t);
        interior += usize::from(Sides::of(margins(&widen(&x))).interior());
    }
    interior
}

/// T2 on the registered chart `key` at both precisions, at least half of its samples interior.
fn t2(key: &str, enc: Enc) {
    let chart = roundtrip::chart(key).unwrap_or_else(|| panic!("no registered chart {key}"));
    for (n, width) in [
        (t2_chart::<f64>(chart.as_ref(), enc), 64),
        (t2_chart::<f32>(chart.as_ref(), enc), 32),
    ] {
        assert!(
            n >= T2_SAMPLES as usize / 2,
            "{key} f{width}: {n} interior samples of {T2_SAMPLES}, too few for T2"
        );
    }
}

/// One T2 test per registered chart, `<key>::t2_per_chart`, with its control.
macro_rules! t2_per_chart {
    ($key:ident) => {
        mod $key {
            use super::*;

            #[test]
            fn t2_per_chart() {
                t2(stringify!($key), Enc::Defaults);
            }

            negative_control!(
                t2_per_chart,
                "E under every link swapped, D under the defaults, must fail T2",
                expected = "exceeds ε_phys",
                t2(stringify!($key), Enc::Mismatched)
            );
        }
    };
}

validation::registered_charts!(t2_per_chart);

/// The type names `src` declares `trait_` for: `impl<…> trait_ for Name<…>` lines.
fn declared(src: &str, trait_: &str) -> Vec<String> {
    let pattern = format!(" {trait_} for ");
    src.lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("impl"))
        .filter_map(|l| {
            let rest = &l[l.find(&pattern)? + pattern.len()..];
            rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .map(str::to_owned)
        })
        .collect()
}

/// Every chart type: `Authored` in `engine::chart_authoring::charts`, the registered charts' descriptors, and `Chart`
/// in `kernel::chart`'s sources, but the wrappers, none a chart of its own: `RestStart`, `HeldLz` and `HeldK`, a registered chart with its held hidden
/// coordinates (`kernel::chart::construction`); and `Paired`, a chart seen through a pair map (`kernel::chart::paired`).
fn chart_types() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |p: &Path| {
        std::fs::read_to_string(p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
    };
    let mut types = declared(
        &read(&root.join("../engine/src/chart_authoring/charts.rs")),
        "Authored",
    );
    let dir = root.join("src/chart");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .map(|e| e.expect("a directory entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    for f in files {
        types.extend(declared(&read(&f), "Chart").into_iter().filter(|t| {
            ![
                "RestStart",
                "HeldLz",
                "HeldK",
                "Paired",
                "ThirdBody",
                "MassRatio",
                "BurrauLattice",
            ]
            .contains(&t.as_str())
        }));
    }
    // `FixedK`, the third-body plane at a fixed virial coefficient, `MassRatio`, the log mass-ratio plane,
    // `MikkolaHietarinta`, the collinear chart, and `Isosceles`, Zare & Chesley's isosceles section, have no registry
    // entry; `engine`'s chart tests and `isosceles` below cover their decodes. All are declared `Authored` too,
    // so they are dropped after both scans.
    types.retain(|t| {
        t != "FixedK" && t != "MassRatio" && t != "MikkolaHietarinta" && t != "Isosceles"
    });
    types.sort();
    types.dedup();
    types
}

/// Every chart type has a registry entry among `registered`, the entries' type names.
fn check_registry_complete(registered: &[&str]) {
    let types = chart_types();
    assert!(
        types.len() >= 11,
        "read only {} chart types: {types:?}",
        types.len()
    );
    for t in &types {
        assert!(
            registered.contains(&t.as_str()),
            "the chart {t} has no registry entry, so no T2 test (registered: {registered:?})"
        );
    }
}

#[test]
fn t2_per_chart_registry_complete() {
    let charts = registry();
    let names: Vec<&str> = charts.iter().map(|c| c.type_name()).collect();
    check_registry_complete(&names);
}

negative_control!(
    t2_per_chart_registry_complete,
    "a registry without its mixed-axis charts must fail the completeness check",
    expected = "has no registry entry",
    {
        let charts = registry();
        let names: Vec<&str> = charts
            .iter()
            .map(|c| c.type_name())
            .filter(|&n| n != "Mixed")
            .collect();
        check_registry_complete(&names);
    }
);

// ── t2_qmax_boundary ────────────────────────────────────────────────────────────────────────────────────────────

/// The draws per precision.
const QMAX_SAMPLES: u32 = 8192;

/// `x` with each body's momentum capped at `q_max`, then the total momentum re-imposed as zero: the rejected cap
/// (philosophy §8.2), the control's decode.
fn capped(x: &Ic<f64>) -> Ic<f64> {
    let q_max = <f64 as ChartConstants>::Q_MAX;
    let mut p = x.p.map(|v| {
        let n = norm(v);
        if n > q_max {
            [v[0] * q_max / n, v[1] * q_max / n]
        } else {
            v
        }
    });
    let total = [p[0][0] + p[1][0] + p[2][0], p[0][1] + p[1][1] + p[2][1]];
    for (pi, mi) in p.iter_mut().zip(x.m) {
        pi[0] -= mi * total[0];
        pi[1] -= mi * total[1];
    }
    Ic { m: x.m, r: x.r, p }
}

/// No per-body cap: `p` is the Jacobi map of the decoded `q` (dd_decoder §3.4), nothing after it, and `|qₖ| ≤ q_max`.
fn check_no_cap<R: Precision>(what: &dyn Fn() -> String, d: &Decoded<R>, p: &[[R; 2]; 3]) {
    let want = to_particles(&d.masses, d.momentum.p_rho, d.momentum.p_lambda);
    let same = want
        .iter()
        .flatten()
        .zip(p.iter().flatten())
        .all(|(&a, &b)| f(a).to_bits() == f(b).to_bits());
    assert!(
        same,
        "{}: the momenta {p:?} are not the Jacobi map {want:?} of q: a per-body cap or another step after it",
        what()
    );
    let q_max: f64 = R::Q_MAX.into();
    for q in d.momentum.q {
        let q: f64 = q.into();
        assert!(q.abs() <= q_max, "{}: |q| = {q} beyond q_max", what());
    }
}

/// What [`qmax`] saw: the samples with a momentum control past its clamp, and the interior samples with a body's
/// momentum above `q_max`, where a per-body cap would bite.
struct Qmax {
    past: usize,
    above: usize,
}

/// `z` with the configuration and mass controls on `[−6, 6]` and the momentum controls on `[−20, 20]`, across their
/// clamps at `|z| ≈ 13.8`; decoded at `R`, capped first where `cap` holds, then checked.
fn qmax<R: Precision>(cap: bool) -> Qmax {
    let mut rng = SplitMix::new(29);
    let mut seen = Qmax { past: 0, above: 0 };
    let q_max: f64 = R::Q_MAX.into();
    for i in 0..QMAX_SAMPLES {
        let z: [f64; 8] = std::array::from_fn(|k| {
            let span = if (2..6).contains(&k) { 20.0 } else { 6.0 };
            uniform(&mut rng, -span, span)
        });
        let d = decode_z(z.map(R::of));
        let x = if cap {
            narrow::<R>(&capped(&widen(&d.ic)))
        } else {
            d.ic
        };
        let what = || format!("f{} sample {i} at z {z:?}", bits::<R>());
        check_no_cap(&what, &d, &x.p);
        let t = trip::<Defaults, R>(&x);
        check_t2_sample(&what, &x, &t);
        let sides = Sides::of(margins(&widen(&x)));
        seen.past += usize::from(sides.past & 0b11_1100 != 0);
        let over = widen(&x).p.iter().any(|&v| norm(v) > q_max);
        seen.above += usize::from(sides.interior() && over);
    }
    seen
}

#[test]
fn t2_qmax_boundary() {
    for (seen, width) in [(qmax::<f64>(false), 64), (qmax::<f32>(false), 32)] {
        assert!(
            seen.past > 0 && seen.above > 0,
            "f{width}: {} samples past the momentum clamps and {} interior samples with a body above q_max: the \
             boundary is not exercised",
            seen.past,
            seen.above
        );
    }
}

negative_control!(
    t2_qmax_boundary,
    "a decode with the rejected per-body cap and CoM re-enforcement must fail the no-cap check",
    expected = "a per-body cap",
    {
        qmax::<f64>(true);
    }
);

// ── T3 ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The T3 draws per precision.
const T3_SAMPLES: u32 = 2048;

/// A T3 draw: `x₀ = D(z)`, `z` on `[−4, 4]⁸` with every control inside its clamp, so `x₀` is the canonical
/// representative of its orbit with `λ̃_y` clear of the mirror's deadband; and a gauge `g` (dd_encode §3.3) with `s` on
/// `2^[−4, 4)`, `θ` on `[−π, π)`, parity with probability ½, the offset `a` on `s·[−2, 2)²` and the boost `u` on
/// `s^{−1/2}·[−2, 2)²`, each in proportion to the state it moves, so the input carries its state to rounding.
fn t3_draw(rng: &mut SplitMix) -> (Ic<f64>, Gauge) {
    for _ in 0..64 {
        let z: [f64; 8] = std::array::from_fn(|_| uniform(rng, -4.0, 4.0));
        let x0 = decode_z(z).ic;
        if Sides::of(margins(&x0)).interior() {
            let mut g = Gauge::random(rng, 2.0, 4.0);
            g.a = g.a.map(|a| a * g.s);
            g.u = g.u.map(|u| u / g.s.sqrt());
            return (x0, g);
        }
    }
    panic!("no interior z in 64 draws");
}

/// A state's invariants in its own CoM frame (f64): `L_z`, `E`, the shape-sphere point `n` and the orientation
/// `ρ × Λ`, `Λ = m₀(r₂ − r₀) + m₁(r₂ − r₁)`, whose sign is the parity the mirror reads (`kernel::canon`).
struct Invariants {
    lz: f64,
    e: f64,
    n: [f64; 3],
    orientation: f64,
}

fn invariants(x: &Ic<f64>) -> Invariants {
    let m = x.m;
    let com = [0, 1].map(|k| (0..3).map(|i| m[i] * x.r[i][k]).sum::<f64>());
    let total = [0, 1].map(|k| (0..3).map(|i| x.p[i][k]).sum::<f64>());
    let r = x.r.map(|v| [v[0] - com[0], v[1] - com[1]]);
    let mut p = x.p;
    for (pi, mi) in p.iter_mut().zip(m) {
        pi[0] -= mi * total[0];
        pi[1] -= mi * total[1];
    }
    let lz = (0..3).map(|i| r[i][0] * p[i][1] - r[i][1] * p[i][0]).sum();
    let k: f64 = (0..3)
        .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
        .sum();
    let u: f64 = [(0, 1), (0, 2), (1, 2)]
        .iter()
        .map(|&(i, j)| -m[i] * m[j] / norm([r[j][0] - r[i][0], r[j][1] - r[i][1]]))
        .sum();
    let d = |a: [f64; 2], b: [f64; 2]| [b[0] - a[0], b[1] - a[1]];
    let (rho, d02, d12) = (d(r[0], r[1]), d(r[0], r[2]), d(r[1], r[2]));
    let big = [0, 1].map(|k| m[0] * d02[k] + m[1] * d12[k]);
    Invariants {
        lz,
        e: k + u,
        n: shape(r, m),
        orientation: rho[0] * big[1] - rho[1] * big[0],
    }
}

/// The first-order changes to `L_z`, `E` and `n` of a state within `δ` of `x` in `‖·‖_phys` (Part 4: `|Δmᵢ| ≤ δ`,
/// `‖Δrᵢ‖ ≤ δR`, `‖Δpᵢ‖ ≤ δP`, `R` and `P` `x`'s extents floored at 1), `x` on the section (CoM at the origin, `I = 1`):
/// - `|ΔL_z| ≤ δ·Σᵢ (R‖pᵢ‖ + P‖rᵢ‖)`;
/// - `|ΔE| ≤ δ·[Σᵢ (P‖pᵢ‖/mᵢ + ‖pᵢ‖²/(2mᵢ²)) + Σᵢ<ⱼ (2R·mᵢmⱼ/rᵢⱼ² + (mᵢ + mⱼ)/rᵢⱼ)]`;
/// - `‖Δn‖ ≤ 16δR`: `n`'s components are quadratic in `(ρ̃, λ̃)` over `I`, `‖ρ̃‖, ‖λ̃‖ ≤ 1`, each Jacobi vector moving by
///   at most `2δR` times a reduced mass's root, at most ½, and `I` by at most `4δR`.
fn bounds(x: &Ic<f64>, delta: f64) -> (f64, f64, f64) {
    let extent = |v: &[[f64; 2]; 3]| v.iter().map(|&w| norm(w)).fold(1.0f64, f64::max);
    let (big_r, big_p) = (extent(&x.r), extent(&x.p));
    let m = x.m;
    let (np, nr) = (x.p.map(norm), x.r.map(norm));
    let tol_l = delta * (0..3).map(|i| big_r * np[i] + big_p * nr[i]).sum::<f64>();
    let kinetic: f64 = (0..3)
        .map(|i| big_p * np[i] / m[i] + np[i] * np[i] / (2.0 * m[i] * m[i]))
        .sum();
    let potential: f64 = [(0, 1), (0, 2), (1, 2)]
        .iter()
        .map(|&(i, j)| {
            let rij = norm([x.r[j][0] - x.r[i][0], x.r[j][1] - x.r[i][1]]);
            2.0 * big_r * m[i] * m[j] / (rij * rij) + (m[i] + m[j]) / rij
        })
        .sum();
    (tol_l, delta * (kinetic + potential), 16.0 * delta * big_r)
}

/// What a T3 encode returned: `z` and the step-0 value the check reads.
#[derive(Clone, Copy)]
struct Out<R> {
    z: [R; 8],
    lambda: R,
}

/// The kernel's encode.
fn full<R: Precision>(x: &Ic<R>) -> Out<R> {
    let e = encode::<Defaults, R>(x);
    Out {
        z: e.z.z,
        lambda: e.report.lambda,
    }
}

/// The classic bug (Part 1), on a mirror: `C(x)` with a mirror applied to the positions only, the momenta left
/// unreflected, where `x` is in the lower half (`C` takes no mirror; the bug is the one a hand-written mirror
/// would carry).
#[cfg(feature = "controls")]
fn half_mirror<R: Precision>(x: &Ic<R>) -> Out<R> {
    let mut c = canonicalise(x);
    if c.lambda_t_y < R::zero() {
        for r in c.ic.r.iter_mut() {
            r[1] = -r[1];
        }
    }
    Out {
        z: blocks::invert::<Defaults, R>(&c.ic).z,
        lambda: c.lambda,
    }
}

/// `C` with the rotation `R(−φ)` applied to the positions only: the momenta left in the input's orientation, `R(−φ)`
/// undone on them.
#[cfg(feature = "controls")]
fn config_rotation<R: Precision>(x: &Ic<R>) -> Out<R> {
    let mut c = canonicalise(x);
    let phi: f64 = c.phi.into();
    let (s, k) = phi.sin_cos();
    for p in c.ic.p.iter_mut() {
        let v: [f64; 2] = [p[0].into(), p[1].into()];
        *p = [R::of(k * v[0] + s * v[1]), R::of(k * v[1] - s * v[0])];
    }
    Out {
        z: blocks::invert::<Defaults, R>(&c.ic).z,
        lambda: c.lambda,
    }
}

/// T3 (Part 8) on the input `x` at `R`, `out` its encode, `reference` the canonical state `D(E(x))` must equal: first the
/// half-mirror catch, `L_z = L_z,in·λ^{1/2}` with its sign (Part 1: `L_canon = L_in/I_in^{1/4}`; no mirror step, so no
/// sign change: for the input `g·x`, `L_z(D(E(g·x))) = det(Π_g)·L_z(C(x))`, `L_z,in` carrying `g`'s parity);
/// then `E = E_in/λ` (`E_canon = √I_in·E_in`), the masses, the shape `n` with its `w` as the
/// input's, and `‖D(E(x)) − reference‖_phys ≤ ε_phys`.
fn check_t3<R: Precision>(what: &dyn Fn() -> String, x: &Ic<R>, reference: &Ic<f64>, out: &Out<R>) {
    let back = widen(&decode_z(out.z).ic);
    let input = widen(x);
    let (have, got) = (invariants(&input), invariants(&back));
    let eps = eps_phys::<R>();
    let lambda: f64 = out.lambda.into();
    let (tol_l, tol_e, tol_n) = bounds(&back, eps);
    let want_l = have.lz * lambda.sqrt();
    assert!(
        (got.lz - want_l).abs() <= tol_l,
        "{}: L_z {:.9e} is not {want_l:.9e}, the input's {:.9e} × λ^½ (within {tol_l:.3e})",
        what(),
        got.lz,
        have.lz,
    );
    let want_e = have.e / lambda;
    assert!(
        (got.e - want_e).abs() <= tol_e,
        "{}: E {:.9e} is not the input's E_in/λ = {want_e:.9e} (within {tol_e:.3e})",
        what(),
        got.e
    );
    for i in 0..3 {
        assert!(
            (back.m[i] - input.m[i]).abs() <= eps,
            "{}: mass {i} is {:e}, the input's {:e}",
            what(),
            back.m[i],
            input.m[i]
        );
    }
    let want_n = have.n;
    let dn = (0..3)
        .map(|k| (got.n[k] - want_n[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!(
        dn <= tol_n,
        "{}: the shape {:?} is {dn:.3e} from the input's {want_n:?} (within {tol_n:.3e})",
        what(),
        got.n
    );
    let r = phys(reference, &back);
    assert!(
        r <= eps,
        "{}: D(E(x)) is {r:.3e} from its canonical representative in ‖·‖_phys, beyond ε_phys {eps:.3e}",
        what()
    );
}

/// An encode, as T3 runs it.
type EncodeFn<R> = fn(&Ic<R>) -> Out<R>;

// ── t1_mirror_equivariance ──────────────────────────────────────────────────────────────────────────────────

/// `E(Π·x)` against the mirrored `E(x)` (dd_encode §3.3) over the T3 draws `x₀` at `R`, `enc` the encode: `z_β` as
/// `π̂ − z_β` on the circle (the difference reduced by whole periods; the offset link, `2c = π̂`), `z_q1` and `z_q3`
/// negated, every other control equal, each within `ε_phys` relative to `1 + |z|`; and `D(E(Π·x₀))`'s `L_z` the
/// negated `L_z` of `D(E(x₀))`. Returns the worst `z` gap.
fn t1_mirror<R: Precision>(enc: fn(&Ic<R>) -> [R; 8]) -> f64 {
    let mut rng = SplitMix::new(61);
    let pi: f64 = <R as kernel::generated::links::Literals>::PI_IMAGE.into();
    let tau = pi + pi;
    let mut worst = 0.0f64;
    for i in 0..T3_SAMPLES {
        let (x0, _) = t3_draw(&mut rng);
        let x = narrow::<R>(&x0);
        let px = narrow::<R>(&kernel::canon::reflect(&x0, true));
        let (z, pz) = (enc(&x).map(f::<R>), enc(&px).map(f::<R>));
        let mut want = z;
        want[1] = pi - z[1];
        want[3] = -z[3];
        want[5] = -z[5];
        for k in 0..8 {
            let mut d = pz[k] - want[k];
            if k == 1 {
                d -= tau * (d / tau).round();
            }
            let gap = d.abs() / (1.0 + want[k].abs());
            worst = worst.max(gap);
            assert!(
                gap <= eps_phys::<R>(),
                "f{} sample {i}: E(Π·x)'s z[{k}] = {:e} is not the mirrored E(x)'s {:e}",
                bits::<R>(),
                pz[k],
                want[k]
            );
        }
        let (lz, plz) = (
            invariants(&widen(&decode_z(z.map(R::of)).ic)).lz,
            invariants(&widen(&decode_z(pz.map(R::of)).ic)).lz,
        );
        assert!(
            (lz + plz).abs() <= 1e3 * eps_phys::<R>() * (1.0 + lz.abs()),
            "f{} sample {i}: L_z of D(E(Π·x)) is {plz:e}, not −{lz:e}",
            bits::<R>()
        );
    }
    worst
}

/// The default encode's `z`.
fn z_of<R: Precision>(x: &Ic<R>) -> [R; 8] {
    encode::<Defaults, R>(x).z.z
}

#[test]
fn t1_mirror_equivariance() {
    let w64 = t1_mirror::<f64>(z_of::<f64>);
    let w32 = t1_mirror::<f32>(z_of::<f32>);
    eprintln!("t1_mirror_equivariance: worst relative z gap f64 {w64:.3e}, f32 {w32:.3e}");
}

negative_control!(
    t1_mirror_equivariance,
    "an encode with C's mirror step left in (R-82's λ̃_y < −δ_λ) maps x and Π·x to one z, so it must fail",
    expected = "is not the mirrored E(x)'s",
    {
        t1_mirror::<f64>(|x| {
            let c = canonicalise(x);
            let flip = c.lambda_t_y < -f64::DELTA_LAMBDA;
            encode::<Defaults, f64>(&kernel::canon::reflect(&c.ic, flip)).z.z
        });
    }
);

/// The coincident inner pair, `ρ = (±0, ±0)` by every sign of its zeros: `r₀ = (+0, +0)` and `r₁` signed zeros,
/// so `ρ = r₁ − r₀` keeps `r₁`'s signs; body 2 on either side of the pair's axis, and nonzero momenta.
fn pole_inputs() -> Vec<Ic<f64>> {
    let mut out = Vec::new();
    for sx in [0.0f64, -0.0] {
        for sy in [0.0f64, -0.0] {
            for r2 in [[1.1, 0.6], [-0.8, -0.5]] {
                out.push(Ic {
                    m: [0.25, 0.35, 0.4],
                    r: [[0.0, 0.0], [sx, sy], r2],
                    p: [[0.3, -0.2], [-0.1, 0.4], [0.05, 0.15]],
                });
            }
        }
    }
    out
}

/// `x` through `C`'s steps 1a, 0 and 1b, with no rotation, in f64: what `C(x)` is when its rotation is the identity.
fn unrotated(x: &Ic<f64>) -> Ic<f64> {
    let m = x.m;
    let com = [0, 1].map(|k| (0..3).map(|i| m[i] * x.r[i][k]).sum::<f64>());
    let r = x.r.map(|v| [v[0] - com[0], v[1] - com[1]]);
    let i_in: f64 = (0..3)
        .map(|i| m[i] * (r[i][0] * r[i][0] + r[i][1] * r[i][1]))
        .sum();
    let (d, q) = (i_in.sqrt(), i_in.sqrt().sqrt());
    let r = r.map(|v| [v[0] / d, v[1] / d]);
    let mut p = x.p.map(|v| [v[0] * q, v[1] * q]);
    let total = [0, 1].map(|k| (0..3).map(|i| p[i][k]).sum::<f64>());
    for (pi, mi) in p.iter_mut().zip(m) {
        pi[0] -= mi * total[0];
        pi[1] -= mi * total[1];
    }
    Ic { m, r, p }
}

/// At `ρ = 0` (dd_decoder §3.3): `C` raises `lookup_clamped` and takes `φ = +0`, so its rotation is the identity
/// and `C(x)` is [`unrotated`] within `ε_phys`; encode gives a finite `z` and `lookup_clamped`, the same bits twice.
fn check_pole<R: Precision>(x: &Ic<f64>) {
    let xr = narrow::<R>(x);
    let what = format!("f{} ρ = 0 input {x:?}", bits::<R>());
    let c = canonicalise(&xr);
    let phi: f64 = c.phi.into();
    assert!(c.clamped, "{what}: no lookup_clamped at ρ = 0");
    assert_eq!(phi.to_bits(), 0, "{what}: φ is {phi:e}, not +0");
    let r = phys(&unrotated(&widen(&xr)), &widen(&c.ic));
    let eps = eps_phys::<R>();
    assert!(
        r <= eps,
        "{what}: C(x) is {r:.3e} from x unrotated: the full-state rotation at ρ = 0 is not the identity"
    );
    let (e1, e2) = (encode::<Defaults, R>(&xr), encode::<Defaults, R>(&xr));
    assert!(
        e1.report.lookup_clamped(),
        "{what}: encode raises no lookup_clamped"
    );
    let z1: Vec<u64> = e1.z.z.iter().map(|&z| f(z).to_bits()).collect();
    let z2: Vec<u64> = e2.z.z.iter().map(|&z| f(z).to_bits()).collect();
    assert_eq!(z1, z2, "{what}: encode is not deterministic");
    let back = widen(&decode_z(e1.z.z).ic);
    assert!(
        e1.z.z.iter().all(|&z| f(z).is_finite())
            && back
                .r
                .iter()
                .chain(&back.p)
                .flatten()
                .all(|v| v.is_finite()),
        "{what}: a non-finite z {:?} or decode",
        e1.z.z
    );
}

/// T3 over random-gauge `x` at `R`, parity included, with `enc` as the encode, `D(E(x))` against `C(x)`, the kernel's
/// canonicaliser at `R`; the lower-half inputs' count (orientation below 0), so a lower-half state is checked to
/// decode back to itself, not its mirror image.
fn t3_full<R: Precision>(enc: EncodeFn<R>) -> usize {
    let mut rng = SplitMix::new(71);
    let mut lower = 0;
    for i in 0..T3_SAMPLES {
        let (x0, g) = t3_draw(&mut rng);
        let x = narrow::<R>(&g.act(&x0));
        let c = widen(&canonicalise(&x).ic);
        let what = || format!("f{} sample {i}, gauge {g:?}", bits::<R>());
        check_t3(&what, &x, &c, &enc(&x));
        lower += usize::from(invariants(&widen(&x)).orientation < 0.0);
    }
    lower
}

#[test]
fn t3_full_state_rigid_ops() {
    for (n, width) in [
        (t3_full::<f64>(full::<f64>), 64),
        (t3_full::<f32>(full::<f32>), 32),
    ] {
        assert!(
            n > 0 && n < T3_SAMPLES as usize,
            "f{width}: {n} of {T3_SAMPLES} samples in the lower half: parity is not exercised both ways"
        );
    }
    for x in pole_inputs() {
        check_pole::<f64>(&x);
        check_pole::<f32>(&x);
    }
}

negative_control!(
    t3_full_state_rigid_ops,
    "a configuration-only mirror must fail the L_z check",
    expected = "L_z",
    {
        t3_full::<f64>(half_mirror::<f64>);
    }
);

mod config_only_rotation {
    use super::*;

    negative_control!(
        t3_full_state_rigid_ops,
        "a configuration-only rotation, the momenta left in the input's orientation, must fail the L_z check",
        expected = "L_z",
        {
            t3_full::<f32>(config_rotation::<f32>);
        }
    );
}

// ── encode_reuses_decode ────────────────────────────────────────────────────────────────────────────────────────

/// The random states per precision.
const REUSE_SAMPLES: u32 = 4096;

/// A random physical state: masses from weights on `[0.05, 1]`, normalised; positions on `[−3, 3]²`; momenta on
/// `[−1, 1]²`, with their total and the CoM wherever they fall.
fn random_state(rng: &mut SplitMix) -> Ic<f64> {
    let w: [f64; 3] = std::array::from_fn(|_| uniform(rng, 0.05, 1.0));
    let total: f64 = w.iter().sum();
    Ic {
        m: w.map(|x| x / total),
        r: std::array::from_fn(|_| [uniform(rng, -3.0, 3.0), uniform(rng, -3.0, 3.0)]),
        p: std::array::from_fn(|_| [uniform(rng, -1.0, 1.0), uniform(rng, -1.0, 1.0)]),
    }
}

/// `decode(encode(x)) = canonicalise(x)` within `ε_phys`, `z` the encode's.
fn check_reuse<R: Precision>(what: &dyn Fn() -> String, x: &Ic<R>, z: [R; 8]) {
    let c = widen(&canonicalise(x).ic);
    let back = widen(&decode_z(z).ic);
    let r = phys(&c, &back);
    let eps = eps_phys::<R>();
    assert!(
        r <= eps,
        "{}: decode(encode(x)) is {r:.3e} from canonicalise(x) in ‖·‖_phys, beyond ε_phys {eps:.3e}",
        what()
    );
}

/// The random states at `R` whose canonical form is interior, checked; their count. With `skip_c`, the block inverses
/// are run on `x` itself, `C` skipped.
fn reuse<R: Precision>(skip_c: bool) -> usize {
    let mut rng = SplitMix::new(97);
    let mut interior = 0;
    for i in 0..REUSE_SAMPLES {
        let x = narrow::<R>(&random_state(&mut rng));
        if !Sides::of(margins(&widen(&canonicalise(&x).ic))).interior() {
            continue;
        }
        interior += 1;
        let z = if skip_c {
            blocks::invert::<Defaults, R>(&x).z
        } else {
            encode::<Defaults, R>(&x).z.z
        };
        check_reuse(&|| format!("f{} state {i}: {x:?}", bits::<R>()), &x, z);
    }
    interior
}

#[test]
fn encode_reuses_decode() {
    for (n, width) in [(reuse::<f64>(false), 64), (reuse::<f32>(false), 32)] {
        assert!(
            n >= REUSE_SAMPLES as usize / 4,
            "f{width}: only {n} of {REUSE_SAMPLES} states interior"
        );
    }
}

negative_control!(
    encode_reuses_decode,
    "an encode that skips canonicalisation, inverting the raw state, must fail the check",
    expected = "from canonicalise(x)",
    {
        reuse::<f64>(true);
    }
);

// ── encode_report ───────────────────────────────────────────────────────────────────────────────────────────────

/// The report on `g·x₀` for an interior `x₀` (Parts 1, 2 and 6): `λ = I_in^{−1/2} = 1/s` (`I_in = s²`) within
/// `ε_phys`, relative; no clamp (T2's interior); no coincident pair.
fn check_report<R: Precision>(what: &dyn Fn() -> String, rep: &Report<R>, g: &Gauge) {
    let lambda: f64 = rep.lambda.into();
    let eps = eps_phys::<R>();
    assert!(
        (lambda * g.s - 1.0).abs() <= eps,
        "{}: lookup_rescaled's λ {lambda:e} is not 1/s = {:e}",
        what(),
        1.0 / g.s
    );
    assert!(
        !rep.lookup_clamped(),
        "{}: lookup_clamped on an interior state",
        what()
    );
}

/// The report over random `g·x₀` at `R`, `alter` applied to each report before it is checked; and the orbit's decode
/// `D(E(g·x₀))` within `ε_phys` of `x₀`, or of `Π·x₀` where `g` mirrors (T1's equivariance and T3 in physical
/// units).
fn reports<R: Precision>(alter: fn(&mut Report<R>)) {
    let mut rng = SplitMix::new(113);
    for i in 0..T3_SAMPLES {
        let (x0, g) = t3_draw(&mut rng);
        let x = narrow::<R>(&g.act(&x0));
        let mut e = encode::<Defaults, R>(&x);
        alter(&mut e.report);
        let what = || format!("f{} sample {i}, gauge {g:?}", bits::<R>());
        check_report(&what, &e.report, &g);
        let want = kernel::canon::reflect(&x0, g.mirror);
        let r = phys(&want, &widen(&decode_z(e.z.z).ic));
        assert!(
            r <= eps_phys::<R>(),
            "{}: D(E(g·x₀)) is {r:.3e} from x₀",
            what()
        );
    }
}

/// The clamp notices: a momentum control past its clamp sets its bit, and the coincident inner pair sets
/// `lookup_clamped` through `coincident`.
fn clamp_notices<R: Precision>() {
    let mut z = [0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.5, -0.4];
    z[2] = 20.0;
    let e = encode::<Defaults, R>(&decode_z(z.map(R::of)).ic);
    assert_eq!(
        e.report.clamped_controls,
        1 << 2,
        "f{}: z_q0 = 20 sets the clamp bits {:08b}",
        bits::<R>(),
        e.report.clamped_controls
    );
    assert!(e.report.lookup_clamped());
    for x in pole_inputs() {
        let e = encode::<Defaults, R>(&narrow::<R>(&x));
        assert!(
            e.report.coincident && e.report.lookup_clamped(),
            "f{}: the coincident pair is not reported",
            bits::<R>()
        );
    }
}

fn keep<R>(_: &mut Report<R>) {}

#[test]
fn encode_report() {
    reports::<f64>(keep::<f64>);
    reports::<f32>(keep::<f32>);
    clamp_notices::<f64>();
    clamp_notices::<f32>();
}

negative_control!(
    encode_report,
    "a report whose λ is doubled must fail the λ = 1/s check",
    expected = "is not 1/s",
    reports::<f64>(|r| r.lambda *= 2.0)
);

// ── conditioning_physical_space ─────────────────────────────────────────────────────────────────────────────────

/// The near-clamp draws per precision.
const COND_SAMPLES: u32 = 1024;

/// What a near-clamp round trip is held to: Part 4's physical tolerance, or the naive `z` one it forbids.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Criterion {
    Physical,
    #[cfg(feature = "controls")]
    Latent,
}

/// `z` with each momentum control at `±11.5 ± 0.05`, `s(1 − s) ≈ 10⁻⁵`, inside its clamp at `|z| ≈ 13.8` (margin
/// about 10 of its `ε`), and the other controls on `[−2, 2]`: `d logit/ds ≈ 10⁵` (Part 4).
fn near_clamp(rng: &mut SplitMix) -> [f64; 8] {
    std::array::from_fn(|k| {
        if (2..6).contains(&k) {
            let sign = if rng.next_u64() & 1 == 1 { 1.0 } else { -1.0 };
            sign * uniform(rng, 11.45, 11.55)
        } else {
            uniform(rng, -2.0, 2.0)
        }
    })
}

/// The near-clamp round trips at `R` held to `criterion`; each sample interior by the oracle and unclamped. Returns the
/// median of `|Δz|∞` over the physical residual (floored at `R`'s epsilon), and how many samples' `|Δz|∞` exceed
/// `ε_phys`, the naive tolerance.
fn conditioning<R: Precision>(criterion: Criterion) -> (f64, usize) {
    let mut rng = SplitMix::new(131);
    let eps = eps_phys::<R>();
    let mut ratios = Vec::new();
    let mut over = 0;
    for i in 0..COND_SAMPLES {
        let z = near_clamp(&mut rng).map(R::of);
        let x = decode_z(z).ic;
        let t = trip::<Defaults, R>(&x);
        let what = format!("f{} sample {i} at z {z:?}", bits::<R>());
        assert!(
            Sides::of(margins(&widen(&x))).interior() && !t.encoded.report.lookup_clamped(),
            "{what}: the near-clamp sample is not inside its clamps"
        );
        let dz = (0..8)
            .map(|k| (f(t.encoded.z.z[k]) - f(z[k])).abs())
            .fold(0.0, f64::max);
        match criterion {
            Criterion::Physical => assert!(
                t.residual <= eps,
                "{what}: the physical residual {:.3e} exceeds ε_phys {eps:.3e}",
                t.residual
            ),
            #[cfg(feature = "controls")]
            Criterion::Latent => assert!(
                dz <= eps,
                "{what}: a naive z-tolerance fails: |Δz| = {dz:.3e} exceeds ε_phys {eps:.3e}"
            ),
        }
        over += usize::from(dz > eps);
        ratios.push(dz / t.residual.max(R::EPS));
    }
    ratios.sort_by(f64::total_cmp);
    (ratios[ratios.len() / 2], over)
}

#[test]
fn conditioning_physical_space() {
    for ((ratio, over), width) in [
        (conditioning::<f64>(Criterion::Physical), 64),
        (conditioning::<f32>(Criterion::Physical), 32),
    ] {
        assert!(
            ratio >= 1e4 && over >= COND_SAMPLES as usize / 2,
            "f{width}: the z residual is {ratio:.3e}× the physical one at the median and exceeds ε_phys on {over} of \
             {COND_SAMPLES}: not the ~10⁵ conditioning Part 4 names"
        );
    }
}

negative_control!(
    conditioning_physical_space,
    "the naive z-space tolerance Part 4 forbids must fail on the near-clamp samples",
    expected = "a naive z-tolerance fails",
    {
        conditioning::<f64>(Criterion::Latent);
    }
);

// ── encode_golden_pairs (dd_encode §5) ──────────────────────────────────────────────────────────────────────────

/// One golden pair, `fixtures/states/encode_golden.json`.
struct Pair {
    name: String,
    state: Ic<f64>,
    z: [f64; 8],
    nu: Option<f64>,
}

fn pairs() -> Vec<Pair> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/states/encode_golden.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let json: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
    let num = |v: &serde_json::Value| v.as_f64().expect("a number");
    let pair2 = |v: &serde_json::Value| [num(&v[0]), num(&v[1])];
    json["pairs"]
        .as_array()
        .expect("pairs")
        .iter()
        .map(|p| Pair {
            name: p["name"].as_str().expect("a name").to_owned(),
            state: Ic {
                m: std::array::from_fn(|i| num(&p["m"][i])),
                r: std::array::from_fn(|i| pair2(&p["r"][i])),
                p: std::array::from_fn(|i| pair2(&p["p"][i])),
            },
            z: std::array::from_fn(|k| num(&p["z"][k])),
            nu: p["nu"].as_f64(),
        })
        .collect()
}

/// One pair at `R`: `E(x)` decodes to `D(z)`, the pair's `z` (so `E(x) = z`, asserted in physical units, Part 4);
/// `D(z)` is `C(x)`; and at a pair with `ν`, `D(E(x))` is the Burrau system at that `ν` (the Euclid plane's decode,
/// rest, masses `(c, b, a)/(a + b + c)`).
fn check_pair<R: Precision>(pair: &Pair, z: [f64; 8]) {
    let what = format!("f{} pair {}", bits::<R>(), pair.name);
    let eps = eps_phys::<R>();
    let x = narrow::<R>(&pair.state);
    let at_z = widen(&decode_z(z.map(R::of)).ic);
    let back = widen(&decode_z(encode::<Defaults, R>(&x).z.z).ic);
    let r = phys(&at_z, &back);
    assert!(
        r <= eps,
        "{what}: D(E(x)) is {r:.3e} from D(z) of the pair's z: E(x) is not z"
    );
    let r = phys(&widen(&canonicalise(&x).ic), &at_z);
    assert!(r <= eps, "{what}: D(z) is {r:.3e} from C(x)");
    if let Some(nu) = pair.nu {
        let plane = EuclidPlane {
            m_range: [1.0, 2.0],
            nu_range: [nu - 0.25, nu + 0.25],
        };
        let burrau = plane.decode::<Defaults, f64>(0.5, 0.5).ic;
        let r = phys(&burrau, &back);
        assert!(
            r <= eps,
            "{what}: D(E(x)) is {r:.3e} from the Burrau system at ν = {nu}"
        );
    }
}

#[test]
fn encode_golden_pairs() {
    let all = pairs();
    assert_eq!(
        all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["z0", "burrau_345"],
        "the golden pairs"
    );
    for p in &all {
        check_pair::<f64>(p, p.z);
        check_pair::<f32>(p, p.z);
    }
}

negative_control!(
    encode_golden_pairs,
    "the Burrau pair's z with z_β moved by 10⁻⁶ is not E(x), so the pair check must fail",
    expected = "E(x) is not z",
    {
        let all = pairs();
        let p = all.iter().find(|p| p.name == "burrau_345").expect("listed");
        let mut z = p.z;
        z[1] += 1e-6;
        check_pair::<f64>(p, z);
    }
);

/// From the requirements and their sources, not from the implementation: the encode
/// contract's theorems T2 and T3 in physical units (inverse-encode contract Parts 1, 3, 4, 6 and 8; dd_encode §3.2,
/// §3.5 and §5; dd_decoder §3.3, §3.4).
///
/// Every expected state comes from an independent construction written here from the text:
/// - [`phys`], Part 4's norm `‖·‖_phys` as Part 4 states it;
/// - [`canon`], Part 6's canonical inverse policy in the normative order 1a → 0 → 1b → 2, every rigid
///   operation on the full state (positions and momenta), `φ = 0` at `ρ = 0` by a select, and no mirror step:
///   a state below the `x`-axis stays there, with its classic bug, a configuration-only rotation;
/// - [`gauge`], dd_encode §3.3's gauge action `r' = s·R(θ)·Π·r + a`, `p' = s^{−1/2}·R(θ)·Π·p + m·u`, with the other
///   classic bug on the test's side, a mirror map `Π` that reflects the positions only;
/// - Part 3's forward momentum link `q = q_max·(2σ(z) − 1)` and the Jacobi map `p₂ = p_λ`, `p₁ = p_ρ − (m₁/M₀₁)p_λ`,
///   `p₀ = −p₁ − p₂` (dd_decoder §3.4).
///
/// The tests:
/// - T3 against the reference (`t3_reference_canon`): random gauge `g` on canonical states `x₀`, on both halves of
///   the `β` circle, both precisions: `D(E(g·x₀)) = C(g·x₀)` against [`canon`], masses within `ε_phys`, the half
///   `C` leaves the state in the one `g`'s parity put it in, `λ = 1/s`, `L_z = +L_z,in·λ^{1/2}` and so
///   `L_z(D(E(g·x₀))) = det(Π_g)·L_z(C(x₀))`, `E = E_in/λ`. Controls: a configuration-only rotation in `C`
///   fails the `L_z` check, and a mirror map reflecting the positions only fails the determinant's.
/// - `ρ = 0` (`t3_rho_zero`): the coincident inner pair at every sign of the zeros: `φ = 0`, the
///   rotation the identity, `lookup_clamped`, at both precisions.
/// - Golden pairs (`encode_golden_z0`, `encode_burrau_345_golden_z`): the golden pairs built from
///   the text: `z = 0`'s equilateral triangle on the unit circle, and Burrau's physical (3, 4, 5) at rest, its `z` by
///   Part 3's closed forms; the scale step at 2× (`λ = ½`, `E_canon = 2·E_in`, dd_encode §5 test 4).
/// - No per-body cap (`t2_qmax_no_cap`): decode applies no per-body cap (a body's `|p|` above `q_max` is
///   kept, the Jacobi map of `q` alone); `|qₖ| ≤ q_max` at any `z`; clamp-adjacent momentum controls set their
///   `lookup_clamped` bit and interior ones hold T2 within `ε_phys`. Control: the rejected cap fails the check.
/// - Conditioning (`conditioning_clamp_sweep`): `z_q0` near its clamp, `d logit/ds ~ 10⁵`: the physical residual
///   passes `ε_phys`, a naive `z` residual exceeds it.
///
/// **Tolerances.** `ε_phys` alone (calibrated: `validation::roundtrip::eps_phys`, the register's `k`
/// times the precision's ε, asserted in `validation/tests/.rs`); a derived quantity (`L_z`, `E`) is held
/// to the first-order change a state within `ε_phys` in `‖·‖_phys` can make to it. No other tolerance is set.
///
/// **Domain** (pitfalls §10): encode and decode on states held fixed; no trajectory. Each test has a registered
/// negative control.
mod encode_round_trip {
    use kernel::canon::canonicalise;
    use kernel::decode::{self, Decoded, Ic, Latent};
    use kernel::encode::encode;
    use kernel::generated::links::Defaults;
    use validation::negative_control;
    use validation::roundtrip::{eps_phys, widen, Precision};

    // ── Independent references ─────────────────────────────────────────────────────────────────────────────────────

    /// `q_max` (settled at 2) and the momentum clamp `ε_q` (Part 3, 10⁻⁶).
    const Q_MAX: f64 = 2.0;
    const EPS_Q: f64 = 1e-6;

    /// A tiny deterministic generator (splitmix64), uniform draws on `[lo, hi)`.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
        }
    }

    fn len(v: [f64; 2]) -> f64 {
        (v[0] * v[0] + v[1] * v[1]).sqrt()
    }

    /// Part 4: `maxᵢ max(|m′ᵢ − mᵢ|, ‖r′ᵢ − rᵢ‖/R_x, ‖p′ᵢ − pᵢ‖/P_x)`, `R_x = max(1, maxⱼ‖rⱼ‖)`, `P_x = max(1,
    /// maxⱼ‖pⱼ‖)`, `x` the reference. A NaN gives NaN (so it fails every `≤`).
    fn phys(x: &Ic<f64>, xp: &Ic<f64>) -> f64 {
        let mut rx = 1.0f64;
        let mut px = 1.0f64;
        for j in 0..3 {
            rx = rx.max(len(x.r[j]));
            px = px.max(len(x.p[j]));
        }
        let mut worst = 0.0f64;
        for i in 0..3 {
            for d in [
                (xp.m[i] - x.m[i]).abs(),
                len([xp.r[i][0] - x.r[i][0], xp.r[i][1] - x.r[i][1]]) / rx,
                len([xp.p[i][0] - x.p[i][0], xp.p[i][1] - x.p[i][1]]) / px,
            ] {
                if d.is_nan() {
                    return f64::NAN;
                }
                worst = worst.max(d);
            }
        }
        worst
    }

    /// Which rigid operations act on the momenta (Part 1): the contract's `FULL`, both; the classic bugs leave the
    /// gauge's mirror map (`.0`, [`gauge`]'s `Π`, on the test's side now that `C` has no mirror step) or `C`'s
    /// rotation (`.1`, [`canon`]'s) off the momenta.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct Rigid(bool, bool);

    const FULL: Rigid = Rigid(true, true);

    /// `C(x)` by Part 6, in f64: 1a CoM subtraction; 0 rescale to `I = 1` (`r ← λr`, `p ← λ^{−1/2}p`, `λ = I_in^{−1/2}`);
    /// 1b boost removal (`pᵢ ← pᵢ − mᵢP/M`); 2 rotate by `R(−φ)`, `φ = atan2(ρ_y, ρ_x)`, `φ = 0` where `ρ = 0`.
    /// No step 3: `λ̃_y` keeps its sign. Returns the state, `λ`, and `λ̃_y`, whose sign is the half the state lies in
    /// (*was:* "3 mirror `y → −y` iff `λ̃_y < −δ_λ` … and whether it mirrored").
    fn canon(x: &Ic<f64>, rigid: Rigid) -> (Ic<f64>, f64, f64) {
        let m = x.m;
        let mt: f64 = m.iter().sum();
        let mut r = x.r;
        let mut p = x.p;
        let com = [
            (0..3).map(|i| m[i] * r[i][0]).sum::<f64>() / mt,
            (0..3).map(|i| m[i] * r[i][1]).sum::<f64>() / mt,
        ];
        for v in &mut r {
            *v = [v[0] - com[0], v[1] - com[1]];
        }
        let inertia: f64 = (0..3)
            .map(|i| m[i] * (r[i][0] * r[i][0] + r[i][1] * r[i][1]))
            .sum();
        let lambda = 1.0 / inertia.sqrt();
        let pscale = 1.0 / lambda.sqrt();
        for i in 0..3 {
            r[i] = [r[i][0] * lambda, r[i][1] * lambda];
            p[i] = [p[i][0] * pscale, p[i][1] * pscale];
        }
        let ptot = [
            p.iter().map(|v| v[0]).sum::<f64>(),
            p.iter().map(|v| v[1]).sum::<f64>(),
        ];
        for i in 0..3 {
            p[i] = [p[i][0] - m[i] * ptot[0] / mt, p[i][1] - m[i] * ptot[1] / mt];
        }
        let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
        let phi = if rho[0] == 0.0 && rho[1] == 0.0 {
            0.0
        } else {
            rho[1].atan2(rho[0])
        };
        let (c, s) = (phi.cos(), phi.sin());
        let rot = |v: [f64; 2]| [c * v[0] + s * v[1], -s * v[0] + c * v[1]];
        for i in 0..3 {
            r[i] = rot(r[i]);
            if rigid.1 {
                p[i] = rot(p[i]);
            }
        }
        let m01 = m[0] + m[1];
        let lam_y = r[2][1] - (m[0] * r[0][1] + m[1] * r[1][1]) / m01;
        let mu_lam = m[2] * m01 / mt;
        (Ic { m, r, p }, lambda, mu_lam.sqrt() * lam_y)
    }

    /// dd_encode §3.3's gauge action on `x`; `mirror_p` false is the half-mirror, `Π` on the positions only.
    fn gauge(
        x: &Ic<f64>,
        a: [f64; 2],
        u: [f64; 2],
        theta: f64,
        s: f64,
        mirror: bool,
        mirror_p: bool,
    ) -> Ic<f64> {
        let (c, sn) = (theta.cos(), theta.sin());
        let act = |v: [f64; 2], k: f64, mirror: bool| {
            let w = if mirror { [v[0], -v[1]] } else { v };
            [k * (c * w[0] - sn * w[1]), k * (sn * w[0] + c * w[1])]
        };
        let mut y = *x;
        for i in 0..3 {
            let r = act(x.r[i], s, mirror);
            let p = act(x.p[i], 1.0 / s.sqrt(), mirror && mirror_p);
            y.r[i] = [r[0] + a[0], r[1] + a[1]];
            y.p[i] = [p[0] + x.m[i] * u[0], p[1] + x.m[i] * u[1]];
        }
        y
    }

    /// `x`'s state in its own CoM frame, at rest: positions about the CoM, momenta less `mᵢP/M`.
    fn com_frame(x: &Ic<f64>) -> Ic<f64> {
        let mt: f64 = x.m.iter().sum();
        let mut y = *x;
        for k in 0..2 {
            let c = (0..3).map(|i| x.m[i] * x.r[i][k]).sum::<f64>() / mt;
            let pt = (0..3).map(|i| x.p[i][k]).sum::<f64>();
            for i in 0..3 {
                y.r[i][k] = x.r[i][k] - c;
                y.p[i][k] = x.p[i][k] - x.m[i] * pt / mt;
            }
        }
        y
    }

    /// `L_z = Σ rᵢ × pᵢ` in the CoM frame.
    fn lz(x: &Ic<f64>) -> f64 {
        let y = com_frame(x);
        (0..3)
            .map(|i| y.r[i][0] * y.p[i][1] - y.r[i][1] * y.p[i][0])
            .sum()
    }

    /// `E = Σ ‖pᵢ‖²/(2mᵢ) − Σ_{i<j} mᵢmⱼ/rᵢⱼ` in the CoM frame (`G = 1`).
    fn energy(x: &Ic<f64>) -> f64 {
        let y = com_frame(x);
        let kin: f64 = (0..3)
            .map(|i| (y.p[i][0].powi(2) + y.p[i][1].powi(2)) / (2.0 * y.m[i]))
            .sum();
        let pot: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| y.m[i] * y.m[j] / len([y.r[i][0] - y.r[j][0], y.r[i][1] - y.r[j][1]]))
            .sum();
        kin - pot
    }

    /// The first-order bounds on `|ΔL_z|` and `|ΔE|` of a state within `δ` of `x` in Part 4's norm (`|Δmᵢ| ≤ δ`,
    /// `‖Δrᵢ‖ ≤ δR`, `‖Δpᵢ‖ ≤ δP`), plus `δ` relative to the value itself for the rescale's own rounding of it.
    fn derived_bounds(x: &Ic<f64>, delta: f64) -> (f64, f64) {
        let (mut rr, mut pp) = (1.0f64, 1.0f64);
        for j in 0..3 {
            rr = rr.max(len(x.r[j]));
            pp = pp.max(len(x.p[j]));
        }
        let mut dl = 0.0;
        let mut de = 0.0;
        for i in 0..3 {
            let (r, p, m) = (len(x.r[i]), len(x.p[i]), x.m[i]);
            dl += rr * p + pp * r;
            de += pp * p / m + p * p / (2.0 * m * m);
        }
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let d = len([x.r[i][0] - x.r[j][0], x.r[i][1] - x.r[j][1]]);
            de += 2.0 * rr * x.m[i] * x.m[j] / (d * d) + (x.m[i] + x.m[j]) / d;
        }
        (delta * (dl + lz(x).abs()), delta * (de + energy(x).abs()))
    }

    fn narrow<R: Precision>(x: &Ic<f64>) -> Ic<R> {
        Ic {
            m: x.m.map(R::of),
            r: x.r.map(|v| v.map(R::of)),
            p: x.p.map(|v| v.map(R::of)),
        }
    }

    fn dec<R: Precision>(z: [R; 8]) -> Decoded<R> {
        decode::decode::<Defaults, R>(&Latent::new(z))
    }

    fn bits<R: Precision>() -> u32 {
        if R::EPS == f64::EPSILON {
            64
        } else {
            32
        }
    }

    // ── T3 against the reference C ───────────────────────────────────────────────────────────────────────────────────

    const T3_SAMPLES: u32 = 1500;

    /// What T3 reads of one sample besides its states: encode's recorded `λ̃_y` and `λ`, the gauge's parity, and the
    /// canonical draw `x₀`'s `L_z` and `λ̃_y`.
    struct Sample {
        lambda_t_y: f64,
        lambda: f64,
        parity: bool,
        lz0: f64,
        lambda_t_y0: f64,
    }

    /// The T3 checks on input `x = g·x₀` (f64 view of what encode saw) and `back = D(E(x))`, against `C(x)` built by
    /// [`canon`] as the contract has it: `L_z` with its sign, `C` reversing no orientation, so `+L_z,in·λ^{1/2}`, and
    /// `det(Π_g)·L_z(C(x₀))` through the gauge; the state within `ε_phys`; the half, the reference's and the one the
    /// gauge's parity put `x₀` in, wherever `λ̃_y` is clear of the axis by `ε_phys`; `λ`, `E` and the masses.
    fn check_t3(what: &str, x: &Ic<f64>, back: &Ic<f64>, sample: &Sample, eps: f64) {
        let (c, lam_ref, lty_ref) = canon(x, FULL);
        // The half-mirror catch first (Part 8): L_z matches with its sign, which nothing in C changes.
        let want_l = lz(x) * lam_ref.sqrt();
        let (bl, be) = derived_bounds(&c, eps);
        let got_l = lz(back);
        assert!(
        (got_l - want_l).abs() <= bl,
        "{what}: L_z of D(E(x)) is {got_l:e}, want {want_l:e} (the input's × λ^½, its sign kept), bound {bl:e}"
    );
        // Through the gauge: Π negates L_z, and the scale's s·s^(−1/2) is undone by λ^(1/2); x₀ is its own C(x₀).
        let det = if sample.parity { -1.0 } else { 1.0 };
        let want_l0 = det * sample.lz0;
        assert!(
        (got_l - want_l0).abs() <= bl,
        "{what}: L_z of D(E(g·x)) is {got_l:e}, against det(Π_g)·L_z(C(x)) = {want_l0:e}, bound {bl:e}"
    );
        let r = phys(&c, back);
        assert!(
            r <= eps,
            "{what}: D(E(x)) is {r:.3e} from C(x) in ‖·‖_phys, beyond ε_phys {eps:.3e}"
        );
        if lty_ref.abs() > eps && sample.lambda_t_y0.abs() > eps {
            assert_eq!(
            sample.lambda_t_y < 0.0,
            lty_ref < 0.0,
            "{what}: the half C left the state in (λ̃_y = {:e}) against the reference's (λ̃_y = {lty_ref:e})",
            sample.lambda_t_y
        );
            assert_eq!(
            sample.lambda_t_y < 0.0,
            (sample.lambda_t_y0 < 0.0) != sample.parity,
            "{what}: the half C left the state in (λ̃_y = {:e}) against the gauge's parity on x₀'s (λ̃_y = {:e})",
            sample.lambda_t_y,
            sample.lambda_t_y0
        );
        }
        let lambda = sample.lambda;
        assert!(
            (lambda / lam_ref - 1.0).abs() <= eps,
            "{what}: λ {lambda:e} against I_in^(−1/2) {lam_ref:e}"
        );
        let want_e = energy(x) / lam_ref;
        let got_e = energy(back);
        assert!(
            (got_e - want_e).abs() <= be,
            "{what}: E of D(E(x)) is {got_e:e}, want E_in/λ {want_e:e}, bound {be:e}"
        );
        for i in 0..3 {
            assert!(
                (back.m[i] - x.m[i]).abs() <= eps,
                "{what}: mass {i} {} against {}",
                back.m[i],
                x.m[i]
            );
        }
    }

    /// T3 over random `g·x₀` at `R`, `x₀ = D(z)` with `z` on `[−4, 4]⁸` (every control well inside its clamp, so `x₀` is
    /// canonical; `z_β` over more than a period, so `x₀` lies in either half); `g` with `s` on `2^[−3, 3)`, `θ` on
    /// `[−π, π)`, parity ½, offset on `s·[−2, 2)²`, boost on `s^{−1/2}·[−1, 1)²`. With `rigid` a bug: the rotation's, `back`
    /// is that bug's `C(x)` instead of `D(E(x))`; the mirror's, `g`'s `Π` reflects the positions only. Returns the counts
    /// of mirroring gauges and of inputs whose canonical form is in the lower half.
    fn t3_run<R: Precision>(rigid: Rigid) -> (u32, u32) {
        let mut rng = Rng(0x5eed_2016);
        let eps = eps_phys::<R>();
        let mut parity_n = 0;
        let mut lower_n = 0;
        for i in 0..T3_SAMPLES {
            let z: [f64; 8] = std::array::from_fn(|_| rng.uniform(-4.0, 4.0));
            let x0 = widen(&dec::<f64>(z).ic);
            let s = rng.uniform(-3.0, 3.0).exp2();
            let theta = rng.uniform(-std::f64::consts::PI, std::f64::consts::PI);
            let parity = rng.next() & 1 == 1;
            let a = [s * rng.uniform(-2.0, 2.0), s * rng.uniform(-2.0, 2.0)];
            let u = [
                rng.uniform(-1.0, 1.0) / s.sqrt(),
                rng.uniform(-1.0, 1.0) / s.sqrt(),
            ];
            let x = narrow::<R>(&gauge(&x0, a, u, theta, s, parity, rigid.0));
            let xw = widen(&x);
            let e = encode::<Defaults, R>(&x);
            let back = if rigid.1 {
                widen(&dec::<R>(e.z.z).ic)
            } else {
                canon(&xw, rigid).0
            };
            let sample = Sample {
                lambda_t_y: e.canonical.lambda_t_y.into(),
                lambda: e.report.lambda.into(),
                parity,
                lz0: lz(&x0),
                lambda_t_y0: canon(&x0, FULL).2,
            };
            parity_n += u32::from(parity);
            lower_n += u32::from(sample.lambda_t_y < 0.0);
            let what = format!(
                "f{} sample {i} (s {s:e}, θ {theta}, parity {parity})",
                bits::<R>()
            );
            check_t3(&what, &xw, &back, &sample, eps);
        }
        (parity_n, lower_n)
    }

    #[test]
    fn t3_reference_canon() {
        let quarter = T3_SAMPLES / 4;
        for (n, w) in [(t3_run::<f64>(FULL), 64), (t3_run::<f32>(FULL), 32)] {
            assert!(
                n.0 >= quarter && T3_SAMPLES - n.0 >= quarter,
                "f{w}: {} of {T3_SAMPLES} gauges mirror: both parities must be exercised",
                n.0
            );
            assert!(
            n.1 >= quarter && T3_SAMPLES - n.1 >= quarter,
            "f{w}: {} of {T3_SAMPLES} canonical forms lie in the lower half: both halves must be exercised",
            n.1
        );
        }
    }

    negative_control!(
        t3_reference_canon,
        "a mirror map reflecting the positions only must fail the determinant's L_z check",
        expected = "against det(Π_g)·L_z(C(x))",
        {
            t3_run::<f64>(Rigid(false, true));
        }
    );

    #[cfg(feature = "controls")]
    mod t3_config_only_rotation {
        use super::*;

        #[test]
        #[should_panic(expected = "L_z of D(E(x))")]
        fn negative_control() {
            validation::control::run("L_z of D(E(x))", || {
                t3_run::<f64>(Rigid(true, false));
            })
        }
    }

    // ── ρ = 0, every sign of its zeros ──────────────────────────────────────────────────────────────────────────────

    /// The coincident inner pair at `R`: `r₀ = r₁ = (±0, ±0)`, body 2 off the pair, nonzero momenta. `C` takes `φ = 0`
    /// (its rotation the identity: the result is [`canon`]'s, whose `φ` is the select's 0) and raises `lookup_clamped`;
    /// encode reports it and its `z` is finite.
    fn rho_zero<R: Precision>(phi_of: fn(&Ic<R>) -> f64) {
        let eps = eps_phys::<R>();
        for sx in [0.0, -0.0] {
            for sy in [0.0, -0.0] {
                for side in [1.0, -1.0] {
                    let x = Ic {
                        m: [0.3, 0.3, 0.4],
                        r: [[sx, sy], [sx, sy], [0.4, side * 0.9]],
                        p: [[0.2, -0.1], [-0.3, 0.25], [0.1, -0.15]],
                    };
                    let xr = narrow::<R>(&x);
                    let what =
                        format!("f{} ρ at ({sx:?}, {sy:?}), body 2 side {side}", bits::<R>());
                    let phi = phi_of(&xr);
                    assert!(phi == 0.0, "{what}: φ = {phi:e}, not's 0");
                    let c = canonicalise(&xr);
                    assert!(c.clamped, "{what}: lookup_clamped not raised at ρ = 0");
                    // Body 2 on either side of the pair: the reference takes no mirror, so C must not either.
                    let (want, _, _) = canon(&widen(&xr), FULL);
                    let r = phys(&want, &widen(&c.ic));
                    assert!(
                        r <= eps,
                        "{what}: C(x) is {r:.3e} from the unrotated reference"
                    );
                    let e = encode::<Defaults, R>(&xr);
                    assert!(
                        e.report.lookup_clamped() && e.report.coincident,
                        "{what}: encode does not report it"
                    );
                    let zf: [f64; 8] = e.z.z.map(Into::into);
                    assert!(
                        zf.iter().all(|v| v.is_finite()),
                        "{what}: z {zf:?} not finite"
                    );
                }
            }
        }
    }

    fn kernel_phi<R: Precision>(x: &Ic<R>) -> f64 {
        canonicalise(x).phi.into()
    }

    #[test]
    fn t3_rho_zero() {
        rho_zero::<f64>(kernel_phi::<f64>);
        rho_zero::<f32>(kernel_phi::<f32>);
    }

    negative_control!(
        t3_rho_zero,
        "a φ taken from a nonzero branch value (π) must fail the check",
        expected = "not's 0",
        rho_zero::<f64>(|_| std::f64::consts::PI)
    );

    // ── Golden pairs (dd_encode §5) ───────────────────────────────────────────────────────────────────────────────────

    /// `z = 0`'s golden state, by dd_decoder §5 / Part 1's section: equal masses, the equilateral triangle on the unit
    /// circle (side √3), `ρ̃` on `+x`, body 2 above, at rest, `I = 1`.
    fn z0_state() -> Ic<f64> {
        let h = 3f64.sqrt() / 2.0;
        Ic {
            m: [1.0 / 3.0; 3],
            r: [[-h, -0.5], [h, -0.5], [0.0, 1.0]],
            p: [[0.0; 2]; 3],
        }
    }

    fn golden_z0<R: Precision>(z0: [f64; 8]) {
        let eps = eps_phys::<R>();
        let x = z0_state();
        let at_z = widen(&dec::<R>(z0.map(R::of)).ic);
        let r = phys(&x, &at_z);
        assert!(
            r <= eps,
            "f{}: D(z) is {r:.3e} from the golden state",
            bits::<R>()
        );
        let e = encode::<Defaults, R>(&narrow::<R>(&x));
        let back = widen(&dec::<R>(e.z.z).ic);
        let r = phys(&x, &back);
        assert!(
            r <= eps,
            "f{}: D(E(x)) is {r:.3e} from the golden state",
            bits::<R>()
        );
        assert!(
            !e.report.lookup_clamped(),
            "f{}: the golden state is interior",
            bits::<R>()
        );
        // Body 2 above the pair: the upper half, kept.
        assert!(
            Into::<f64>::into(e.canonical.lambda_t_y) > 0.0,
            "f{}: the golden state left the upper half",
            bits::<R>()
        );
    }

    #[test]
    fn encode_golden_z0() {
        golden_z0::<f64>([0.0; 8]);
        golden_z0::<f32>([0.0; 8]);
    }

    negative_control!(
        encode_golden_z0,
        "a z moved off 0 by 10⁻⁶ in z_α does not decode to the golden state",
        expected = "D(z) is",
        {
            let mut z = [0.0; 8];
            z[0] = 1e-6;
            golden_z0::<f64>(z);
        }
    );

    /// Burrau's (3, 4, 5) (dd_encode §5 tests 4 and 5; chart_reference §4.2's convention as the fixture records it): the
    /// right angle at body 0, `r₁ = (3, 0)`, `r₂ = (0, 4)`, masses `(5, 4, 3)/12`, at rest.
    fn burrau_345() -> Ic<f64> {
        Ic {
            m: [5.0 / 12.0, 4.0 / 12.0, 3.0 / 12.0],
            r: [[0.0, 0.0], [3.0, 0.0], [0.0, 4.0]],
            p: [[0.0; 2]; 3],
        }
    }

    /// Part 3's closed forms on `C(x)`: `z_α = logit(2α/π)`, `z_β = β − π/2` (the periodic link's inverse; *was:*
    /// "`z_β = logit(β/π)`"), `α = atan2(‖λ̃‖, ‖ρ̃‖)`, `β = atan2(λ̃_y, λ̃_x)`, the signed angle (*was:*
    /// "`atan2(|λ̃_y|, λ̃_x)`"; any of its values a period apart is the same state), the momenta
    /// `z = logit(½(q/q_max + 1))`, `z_μk = artanh(ln(mₖ/m₀)/μ_max)`, `μ_max = 5`.
    fn closed_form_z(x: &Ic<f64>) -> [f64; 8] {
        let (c, _, _) = canon(x, FULL);
        let m = c.m;
        let m01 = m[0] + m[1];
        let rho = [c.r[1][0] - c.r[0][0], c.r[1][1] - c.r[0][1]];
        let lam = [
            c.r[2][0] - (m[0] * c.r[0][0] + m[1] * c.r[1][0]) / m01,
            c.r[2][1] - (m[0] * c.r[0][1] + m[1] * c.r[1][1]) / m01,
        ];
        let (wr, wl) = ((m[0] * m[1] / m01).sqrt(), (m[2] * m01).sqrt());
        let alpha = (wl * len(lam)).atan2(wr * len(rho));
        let beta = (wl * lam[1]).atan2(wl * lam[0]);
        let logit = |s: f64| (s / (1.0 - s)).ln();
        let pi = std::f64::consts::PI;
        let pl = c.p[2];
        let pr = [
            c.p[1][0] + m[1] / m01 * pl[0],
            c.p[1][1] + m[1] / m01 * pl[1],
        ];
        let zq = |q: f64| logit(0.5 * (q / Q_MAX + 1.0));
        [
            logit(2.0 * alpha / pi),
            beta - pi / 2.0,
            zq(pr[0]),
            zq(pr[1]),
            zq(pl[0]),
            zq(pl[1]),
            ((m[1] / m[0]).ln() / 5.0).atanh(),
            ((m[2] / m[0]).ln() / 5.0).atanh(),
        ]
    }

    /// The Burrau pair at `R`, `x` at `scale`× its canonical size: `E(x)` decodes to `D(z)` of Part 3's `z`, which is
    /// `C(x)`: masses `(5, 4, 3)/12`, the triangle kept (the right angle at body 0, sides in 3 : 4 : 5), at rest; the
    /// report records `λ = 1/(scale·…)` with `E_canon = √I_in·E_in`.
    fn burrau_pair<R: Precision>(scale: f64, z: [f64; 8]) {
        let eps = eps_phys::<R>();
        let what = format!("f{} Burrau (3, 4, 5) at {scale}×", bits::<R>());
        let (c0, _, _) = canon(&burrau_345(), FULL);
        let x = narrow::<R>(&Ic {
            m: c0.m,
            r: c0.r.map(|v| v.map(|w| w * scale)),
            p: c0.p,
        });
        let xw = widen(&x);
        let at_z = widen(&dec::<R>(z.map(R::of)).ic);
        let e = encode::<Defaults, R>(&x);
        let back = widen(&dec::<R>(e.z.z).ic);
        let r = phys(&at_z, &back);
        assert!(
            r <= eps,
            "{what}: D(E(x)) is {r:.3e} from D(z) of Part 3's z"
        );
        let (c, lam_ref, _) = canon(&xw, FULL);
        let r = phys(&c, &at_z);
        assert!(r <= eps, "{what}: D(z) is {r:.3e} from C(x)");
        let lambda: f64 = e.report.lambda.into();
        assert!(
            (lambda * scale - 1.0).abs() <= eps,
            "{what}: λ = {lambda}, not 1/{scale}"
        );
        assert!(
            (lam_ref * scale - 1.0).abs() <= eps,
            "{what}: the reference's λ"
        );
        let (_, be) = derived_bounds(&c, eps);
        let (ein, eb) = (energy(&xw), energy(&back));
        assert!(
            (eb - ein * scale).abs() <= be,
            "{what}: E_canon {eb:e} is not √I_in·E_in = {:e}",
            ein * scale
        );
        for (i, want) in [5.0, 4.0, 3.0].iter().enumerate() {
            assert!(
                (back.m[i] - want / 12.0).abs() <= eps,
                "{what}: mass {i} is {}",
                back.m[i]
            );
        }
        let d =
            |i: usize, j: usize| len([back.r[i][0] - back.r[j][0], back.r[i][1] - back.r[j][1]]);
        // `back` is within 2ε_phys of `C(x)` (through `D(z)`), whose sides are 3 : 4 : 5: each side moves by at most
        // 2·(2ε_phys·R), and a ratio a/b, a ≤ b, by at most twice that over b.
        let rr = back.r.iter().map(|&v| len(v)).fold(1.0f64, f64::max);
        let tol = 8.0 * eps * rr / d(1, 2);
        assert!(
            (d(0, 1) / d(1, 2) - 0.6).abs() <= tol,
            "{what}: |r₀r₁|/|r₁r₂| = {}",
            d(0, 1) / d(1, 2)
        );
        assert!(
            (d(0, 2) / d(1, 2) - 0.8).abs() <= tol,
            "{what}: |r₀r₂|/|r₁r₂| = {}",
            d(0, 2) / d(1, 2)
        );
        for i in 0..3 {
            assert!(len(back.p[i]) <= eps, "{what}: body {i} is not at rest");
        }
    }

    #[test]
    fn encode_burrau_345_golden_z() {
        let z = closed_form_z(&burrau_345());
        for scale in [1.0, 2.0] {
            burrau_pair::<f64>(scale, z);
            burrau_pair::<f32>(scale, z);
        }
        // The fixture's z is Part 3's z: D of each within ε_phys.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/states/encode_golden.json");
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read the golden pairs"))
                .expect("JSON");
        let pair = json["pairs"]
            .as_array()
            .expect("pairs")
            .iter()
            .find(|p| p["name"] == "burrau_345")
            .expect("the Burrau pair is listed");
        let fz: [f64; 8] = std::array::from_fn(|k| pair["z"][k].as_f64().expect("a number"));
        let r = phys(&widen(&dec::<f64>(z).ic), &widen(&dec::<f64>(fz).ic));
        assert!(
            r <= eps_phys::<f64>(),
            "the fixture's z decodes {r:.3e} from Part 3's z"
        );
        let fm: [f64; 3] = std::array::from_fn(|i| pair["m"][i].as_f64().expect("a number"));
        assert!(
            phys(
                &burrau_345(),
                &Ic {
                    m: fm,
                    ..burrau_345()
                }
            ) <= eps_phys::<f64>(),
            "the fixture's masses are not (5, 4, 3)/12"
        );
    }

    negative_control!(
        encode_burrau_345_golden_z,
        "Part 3's z with z_μ1 moved by 10⁻⁶ is not E(x)",
        expected = "from D(z) of Part 3's z",
        {
            let mut z = closed_form_z(&burrau_345());
            z[6] += 1e-6;
            burrau_pair::<f64>(1.0, z);
        }
    );

    // ── q_max alone bounds the momenta; no per-body cap ─────────────────────────────────────────────────────────────

    const QMAX_SAMPLES: u32 = 3000;

    /// The rejected cap (philosophy §8.2): every body's `|p|` capped at `q_max`, then the total momentum re-imposed.
    #[cfg(feature = "controls")]
    fn capped(x: Ic<f64>) -> Ic<f64> {
        let mut y = x;
        for v in &mut y.p {
            let n = len(*v);
            if n > Q_MAX {
                *v = [v[0] * Q_MAX / n, v[1] * Q_MAX / n];
            }
        }
        let pt = [
            y.p.iter().map(|v| v[0]).sum::<f64>(),
            y.p.iter().map(|v| v[1]).sum::<f64>(),
        ];
        for i in 0..3 {
            y.p[i] = [y.p[i][0] - y.m[i] * pt[0], y.p[i][1] - y.m[i] * pt[1]];
        }
        y
    }

    /// Random `z` at `R`, the momentum controls on `[−20, 20]` (across their clamps at `|z| = ln((1 − ε_q)/ε_q) ≈ 13.8`),
    /// the rest on `[−3, 3]`: the decoded momenta are the Jacobi map of `q = q_max·(2σ(z) − 1)` within `ε_phys` (nothing
    /// after it), whatever a body's `|p|`; `|qₖ| ≤ q_max`; a momentum control past its clamp (Part 4: `min(s, 1 − s) ≤
    /// ε_q/2`) sets its bit and one clear of it (`≥ 2ε_q`) leaves it clear; on a sample whose every control is clear
    /// nothing is clamped and `‖D(E(D(z))) − D(z)‖_phys ≤ ε_phys`. Returns the samples with a body's `|p|` above `q_max`, and the clamped ones.
    fn qmax_run<R: Precision>(alter: fn(Ic<f64>) -> Ic<f64>) -> (u32, u32) {
        let mut rng = Rng(0x0dec_0029);
        let eps = eps_phys::<R>();
        let (mut over, mut clamped) = (0, 0);
        for i in 0..QMAX_SAMPLES {
            let z: [f64; 8] = std::array::from_fn(|k| {
                if (2..6).contains(&k) {
                    rng.uniform(-20.0, 20.0)
                } else {
                    rng.uniform(-3.0, 3.0)
                }
            });
            let zr = z.map(R::of);
            let d = dec::<R>(zr);
            let x = alter(widen(&d.ic));
            let what = format!("f{} sample {i} z {z:?}", bits::<R>());
            // The Jacobi map of q, which is in the state's own frame: the decoded state is canonical, so its momenta are
            // the frame's. The configuration is rotated by C at most to rounding: q is read in that frame.
            let sig = |t: f64| 1.0 / (1.0 + (-t).exp());
            let q: [f64; 4] = std::array::from_fn(|k| Q_MAX * (2.0 * sig(zr[2 + k].into()) - 1.0));
            let m = x.m;
            let w = m[1] / (m[0] + m[1]);
            let pl = [q[2], q[3]];
            let p1 = [q[0] - w * pl[0], q[1] - w * pl[1]];
            let want = Ic {
                m,
                r: x.r,
                p: [[-p1[0] - pl[0], -p1[1] - pl[1]], p1, pl],
            };
            let r = phys(&want, &x);
            assert!(r <= eps, "{what}: the decoded momenta are {r:.3e} from the Jacobi map of q: a cap or rescale acts");
            for (k, qk) in q.iter().enumerate() {
                assert!(
                    qk.abs() <= Q_MAX,
                    "{what}: |q{k}| = {} above q_max",
                    qk.abs()
                );
            }
            if x.p.iter().any(|&v| len(v) > Q_MAX) {
                over += 1;
            }
            let e = encode::<Defaults, R>(&d.ic);
            // Part 4: `s` within `ε_q/2` of 0 or 1 is past its clamp and sets its bit; `s` in `[2ε_q, 1 − 2ε_q]` leaves it
            // clear. `s` read from `q` as Part 3 does, `s = ½(q/q_max + 1)`.
            let mut interior = true;
            for k in 2..6 {
                let sk = 0.5 * (q[k - 2] / Q_MAX + 1.0);
                let margin = sk.min(1.0 - sk);
                let bit = e.report.clamped_controls & (1 << k) != 0;
                if margin <= EPS_Q / 2.0 {
                    assert!(bit, "{what}: control {k} past its clamp not flagged");
                }
                if margin >= 2.0 * EPS_Q {
                    assert!(!bit, "{what}: control {k} inside its clamp flagged");
                } else {
                    interior = false;
                }
            }
            if e.report.lookup_clamped() {
                clamped += 1;
            }
            if interior {
                assert!(
                    !e.report.lookup_clamped(),
                    "{what}: an interior sample is flagged"
                );
                let back = widen(&dec::<R>(e.z.z).ic);
                let r = phys(&widen(&d.ic), &back);
                assert!(
                    r <= eps,
                    "{what}: T2 residual {r:.3e} beyond ε_phys {eps:.3e}"
                );
            }
        }
        (over, clamped)
    }

    #[test]
    fn t2_qmax_no_cap() {
        for (n, w) in [(qmax_run::<f64>(|x| x), 64), (qmax_run::<f32>(|x| x), 32)] {
            assert!(
            n.0 >= QMAX_SAMPLES / 10 && n.1 >= QMAX_SAMPLES / 10,
            "f{w}: {} samples with a body above q_max and {} clamped: the boundary is not exercised",
            n.0,
            n.1
        );
        }
    }

    negative_control!(
        t2_qmax_no_cap,
        "the rejected per-body cap with CoM re-enforcement must fail the Jacobi-map check",
        expected = "a cap or rescale acts",
        {
            qmax_run::<f64>(capped);
        }
    );

    // ── Conditioning: physical, never z ──────────────────────────────────────────────────────────────────────────────

    /// `z` with `z_q0 = t`, near its clamp, the other controls fixed inside: at `R`, `1/(s(1 − s))` is ~10⁵ (between
    /// 10^4.5 and 10^5.5, the input's definition), the sample is unclamped, its physical residual is within `ε_phys` and its
    /// `z` residual is returned. With `inject`, encode's `z` is moved by 10⁻⁶ in `z_β` first.
    fn near_clamp<R: Precision>(t: f64, inject: bool) -> f64 {
        let eps = eps_phys::<R>();
        let z = [0.4, -0.3, t, 0.2, -0.5, 0.3, 0.1, -0.2];
        let s = 1.0 / (1.0 + (-t).exp());
        let gain = 1.0 / (s * (1.0 - s));
        assert!(
            (10f64.powf(4.5)..=10f64.powf(5.5)).contains(&gain),
            "the input's d logit/ds {gain:e} is not ~10⁵"
        );
        let zr = z.map(R::of);
        let x = dec::<R>(zr).ic;
        let e = encode::<Defaults, R>(&x);
        assert!(
            !e.report.lookup_clamped(),
            "f{} z_q0 = {t}: flagged inside the clamp",
            bits::<R>()
        );
        let mut ze = e.z.z;
        if inject {
            ze[1] = R::of(Into::<f64>::into(ze[1]) + 1e-6);
        }
        let back = widen(&dec::<R>(ze).ic);
        let r = phys(&widen(&x), &back);
        assert!(
            r <= eps,
            "f{} z_q0 = {t}: the physical residual {r:.3e} exceeds ε_phys {eps:.3e}",
            bits::<R>()
        );
        (0..8)
            .map(|k| (Into::<f64>::into(ze[k]) - Into::<f64>::into(zr[k])).abs())
            .fold(0.0, f64::max)
    }

    fn conditioning<R: Precision>(inject: bool) {
        let eps = eps_phys::<R>();
        let mut naive_fails = 0;
        let ts: Vec<f64> = (0..41).map(|k| 10.6 + 0.05 * k as f64).collect();
        for &t in &ts {
            for sign in [1.0, -1.0] {
                if near_clamp::<R>(sign * t, inject) > eps {
                    naive_fails += 1;
                }
            }
        }
        assert!(
            naive_fails >= ts.len(),
            "f{}: a naive z tolerance fails on only {naive_fails} of {} near-clamp inputs",
            bits::<R>(),
            2 * ts.len()
        );
    }

    #[test]
    fn conditioning_clamp_sweep() {
        conditioning::<f64>(false);
        conditioning::<f32>(false);
    }

    negative_control!(
        conditioning_clamp_sweep,
        "an encode error of 10⁻⁶ in z_β must fail the physical tolerance",
        expected = "the physical residual",
        conditioning::<f64>(true)
    );
}

mod isosceles {
    //! The isosceles section chart (`kernel::chart::isosceles`) against Zare & Chesley 1998 (Chaos 8, 475), eq. 11, built
    //! independently here in their own units. Criteria, written before the runs:
    //!
    //! - `isosceles_eq11`: at the paper's units (`G = 1`, `2(m₁ + 4m₃) = 1`, `h = −1/8`) and at two mass ratios (`m₃ = m₁`
    //!   and `m₃ = 2m₁`), over a grid of the open half-disc, the paper's state (`x = Q₁²`, `u = P₁/(2Q₁)`, `y = 0`,
    //!   `v = P₂/α` with eq. 11's `+` root, the masses scaled to `Σm = 1` with the velocities by `1/√M`), canonicalised by
    //!   `C`, equals the chart's decode at the masses `m/M` in each of its 12 position and momentum floats within
    //!   `64 ε·max(1, |want|)`. Control: the paper's `u` with its sign flipped (the pair closing where it separates).
    //! - `isosceles_round_trip`: `coordinates(decode(Q₁, P₁)) = (Q₁, P₁)` over the same grid within `1e-12`. Control: `P₁`'s
    //!   sign flipped before the decode.
    //! - `isosceles_domain`: `validate` accepts the open half-disc and refuses `Q₁ ≤ 0`, the outside of the circle and a pair
    //!   of unequal masses; every point of a 49 × 49 grid over `[−3, 3]²` decodes finite; `(−Q₁, −P₁)` decodes bit for bit as
    //!   `(Q₁, P₁)` (Levi-Civita's two sheets); on the circle `p_λ = 0` (the third body at rest in the middle, the
    //!   collinear triple collision; `√` of a rounding, so within `1e-7·|p_ρ|`). Control: the other sheet read as `(−Q₁, P₁)`.
    //! - `isosceles_nan`: a NaN `Q₁` or `P₁` gives a non-finite momentum block, and `phi_finite` refuses a NaN `u`.
    //!   Control: a finite point read as NaN.

    use kernel::canon;
    use kernel::chart::isosceles::{self, Isosceles};
    use kernel::chart::{Chart, ValidationResult};
    use kernel::decode::mass;
    use kernel::decode::Ic;
    use kernel::generated::links::Defaults;
    use validation::negative_control;

    /// The open half-disc's grid points.
    fn grid() -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for i in 1..10 {
            for j in -9..10 {
                let (q1, p1) = (f64::from(i) / 10.0, f64::from(j) / 10.0);
                if q1 * q1 + p1 * p1 < 1.0 {
                    out.push([q1, p1]);
                }
            }
        }
        out
    }

    /// The paper's state at `(Q₁, P₁)` for pair mass `m1` and apex mass `m3` with `2(m₁ + 4m₃) = 1`, its masses scaled to
    /// `Σm = 1`, then `C`. `flip` reverses the pair's `u`.
    fn paper_state(m1: f64, m3: f64, q1: f64, p1: f64, flip: bool) -> Ic<f64> {
        assert!((2.0 * (m1 + 4.0 * m3) - 1.0).abs() < 1e-15);
        let big_m = 2.0 * m1 + m3;
        let alpha = m3 / big_m;
        let x = q1 * q1;
        let u = p1 / (2.0 * q1) * if flip { -1.0 } else { 1.0 };
        // Eq. 11 at the paper's units: the radicand is 1 − Q₁² − P₁².
        let p2 = alpha.sqrt() / (2.0 * q1) * (1.0 - q1 * q1 - p1 * p1).sqrt();
        let v = p2 / alpha;
        // Bodies 0 and 1 at (∓x, 0), the apex at the origin; the pair's mid-point moves with −(m₃/M)v, the apex with (2m₁/M)v.
        let vel = [
            [-u, -m3 / big_m * v],
            [u, -m3 / big_m * v],
            [0.0, 2.0 * m1 / big_m * v],
        ];
        let m = [m1 / big_m, m1 / big_m, m3 / big_m];
        let s = 1.0 / big_m.sqrt();
        let ic = Ic {
            m,
            r: [[-x, 0.0], [x, 0.0], [0.0, 0.0]],
            p: core::array::from_fn(|i| [m[i] * vel[i][0] * s, m[i] * vel[i][1] * s]),
        };
        canon::canonicalise(&ic).ic
    }

    fn check_eq11(flip: bool) {
        // m₃ = m₁ and m₃ = 2m₁ at 2(m₁ + 4m₃) = 1.
        for (m1, m3) in [(0.1, 0.1), (1.0 / 18.0, 1.0 / 9.0)] {
            let big_m = 2.0 * m1 + m3;
            let m = mass::from_masses([m1 / big_m, m1 / big_m, m3 / big_m]);
            for [q1, p1] in grid() {
                let want = paper_state(m1, m3, q1, p1, flip);
                let got = isosceles::decode_at(&m, q1, p1).ic;
                for (w, g) in want.r.iter().chain(&want.p).zip(got.r.iter().chain(&got.p)) {
                    for k in 0..2 {
                        assert!(
                            (w[k] - g[k]).abs() <= 64.0 * f64::EPSILON * w[k].abs().max(1.0),
                            "({q1}, {p1}) at m₃/m₁ = {}: {g:?} misses eq. 11's state {w:?}",
                            m3 / m1
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn isosceles_eq11() {
        check_eq11(false);
    }

    negative_control!(
        isosceles_eq11,
        "the paper's u with its sign flipped",
        expected = "misses eq. 11's state",
        check_eq11(true)
    );

    fn check_round_trip(flip: bool) {
        let t = 1.0 / 3.0;
        let m = mass::from_masses([t, t, t]);
        let mut worst = 0.0f64;
        for [q1, p1] in grid() {
            let p_in = if flip { -p1 } else { p1 };
            let ic = isosceles::decode_at(&m, q1, p_in).ic;
            let got = isosceles::coordinates(&ic).expect("a bound start");
            let miss = (got[0] - q1).abs().max((got[1] - p1).abs());
            worst = worst.max(miss);
            assert!(
                miss <= 1e-12,
                "({q1}, {p1}) reads back as {got:?}, not round"
            );
        }
        println!("isosceles_round_trip: worst miss {worst:e}");
    }

    #[test]
    fn isosceles_round_trip() {
        check_round_trip(false);
    }

    negative_control!(
        isosceles_round_trip,
        "P₁'s sign flipped before the decode",
        expected = "not round",
        check_round_trip(true)
    );

    fn check_domain(other_sheet_p_sign: f64) {
        let t = 1.0 / 3.0;
        let chart = Isosceles {
            m: [t, t, t],
            centre: [0.0, 0.0],
            half: [3.0, 3.0],
        };
        let valid = |c: &Isosceles<f64>, q1: f64, p1: f64| {
            let [u, v] = [(q1 + 3.0) / 6.0, (p1 + 3.0) / 6.0];
            matches!(c.validate(u, v), ValidationResult::Valid)
        };
        assert!(valid(&chart, 0.5, 0.5) && valid(&chart, 0.999, 0.0) && valid(&chart, 0.6, -0.8));
        assert!(!valid(&chart, 0.0, 0.5), "Q₁ = 0 is accepted");
        assert!(!valid(&chart, -0.5, 0.5), "Q₁ < 0 is accepted");
        assert!(
            !valid(&chart, 0.8, 0.8),
            "a point outside the circle is accepted"
        );
        let unequal = Isosceles {
            m: [0.25, 0.35, 0.4],
            ..chart
        };
        assert!(!valid(&unequal, 0.5, 0.5), "an unequal pair is accepted");
        for i in 0..49 {
            for j in 0..49 {
                let (u, v) = (f64::from(i) / 48.0, f64::from(j) / 48.0);
                assert!(chart.phi_finite(u, v), "({u}, {v}) decodes non-finite");
            }
        }
        let m = mass::from_masses([t, t, t]);
        for [q1, p1] in grid() {
            let a = isosceles::decode_at(&m, q1, p1).ic;
            let b = isosceles::decode_at(&m, -q1, other_sheet_p_sign * p1).ic;
            let bits = |ic: &Ic<f64>| {
                ic.r.iter()
                    .chain(&ic.p)
                    .flatten()
                    .map(|x| x.to_bits())
                    .collect::<Vec<_>>()
            };
            assert!(
                bits(&a) == bits(&b),
                "({q1}, {p1}) and its other sheet decode apart"
            );
        }
        for th in [0.1f64, 0.7, 1.2, -0.4, -1.3] {
            let (q1, p1) = (libm::cos(th), libm::sin(th));
            let q = isosceles::momentum_block(&m, q1, p1);
            // `P₁²/(1 − Q₁²)` rounds to either side of 1, so `p_λ` is `√` of a rounding at most.
            assert!(
                q[3].abs() <= 1e-7 * q[0].abs(),
                "on the circle at θ = {th}, p_λ = {} is not 0",
                q[3]
            );
        }
        let _ = chart.decode::<Defaults, f64>(0.5, 0.5);
    }

    #[test]
    fn isosceles_domain() {
        check_domain(-1.0);
    }

    negative_control!(
        isosceles_domain,
        "the other sheet read as (−Q₁, P₁)",
        expected = "decode apart",
        check_domain(1.0)
    );

    fn check_nan(points: &[[f64; 2]]) {
        let t = 1.0 / 3.0;
        let m = mass::from_masses([t, t, t]);
        for &[q1, p1] in points {
            let q = isosceles::momentum_block(&m, q1, p1);
            assert!(
                q.iter().any(|x| !x.is_finite()),
                "({q1}, {p1}) decodes finite"
            );
        }
        let chart = Isosceles {
            m: [t, t, t],
            centre: [0.5, 0.0],
            half: [0.5, 1.0],
        };
        assert!(!chart.phi_finite(f64::NAN, 0.5), "a NaN u decodes finite");
    }

    #[test]
    fn isosceles_nan() {
        check_nan(&[[f64::NAN, 0.5], [0.5, f64::NAN], [f64::NAN, f64::NAN]]);
    }

    negative_control!(
        isosceles_nan,
        "a finite point read as NaN",
        expected = "decodes finite",
        check_nan(&[[0.5, 0.5]])
    );
}
