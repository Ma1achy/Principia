//! Lookup (inverse_encode_contract Part 6, "Lookup" and § "Chart-aware validation"; R-13; TASK-M2-19): the exact and
//! partial forms and the lock and slice they give (REQ-ENC-012), the three layers in order with each remedy and each
//! failure (REQ-ENC-013), and coincident bodies, clamped and never rejected (REQ-ENC-019). Each test registers its
//! negative control (R-176).

use engine::lookup::{
    after, changed, lookup, lookup_partial, moves, residuals, sanity, slice, Class, Classes, Exact,
    Extents, Failed, Layer, Locked, Moved, Moves, Notices, Partial, Rejected, Tolerances, ORDER,
};
use kernel::chart::mixed::Coordinate;
use kernel::chart::{
    BlockTouch, Burrau, BurrauThetaK, Chart, ChartDecode, ChartOut, Constraint, Float, Latent,
    ValidationResult,
};
use kernel::decode::{self, Decoded, Ic};
use kernel::encode::by_kind::{invariants, ByKind, Coord, Landing};
use kernel::encode::{encode, Encoded};
use kernel::generated::links::{Defaults, LinkReal, Selection};
use kernel::payload::PayloadReal;
use ledger::constants::ZERO_CLASS;
use validation::negative_control;
use validation::roundtrip::{charts, phys};

type Result = std::result::Result<Locked, Rejected>;

/// The curve tolerance: REQ-ENC-026's proposed `k = 128` (`fixtures/gates/curve_projection/measurement.toml`) at f64.
fn tol() -> Tolerances {
    Tolerances::register(128.0 * f64::EPSILON)
}

fn exact<C: ByKind<Param = f64>>(chart: &C, entry: Exact) -> Result {
    lookup::<Defaults, C, _>(chart, &entry, phys, &tol())
}

fn latent_chart() -> Latent<f64> {
    charts::latent::<f64>()
}

fn burrau() -> Burrau<f64> {
    charts::burrau_full::<f64>()
}

/// The free decode of `z`.
fn d(z: [f64; 8]) -> Ic<f64> {
    decode::decode::<Defaults, f64>(&decode::Latent::new(z)).ic
}

fn e(x: &Ic<f64>) -> Encoded<f64> {
    encode::<Defaults, f64>(x)
}

/// Body `i`'s and `j`'s positions `r` with each rotated by `angle` and moved by `shift`, every momentum rotated too.
fn gauge(x: &Ic<f64>, angle: f64, shift: [f64; 2]) -> Ic<f64> {
    let (s, c) = angle.sin_cos();
    let rot = |v: [f64; 2]| [c * v[0] - s * v[1], s * v[0] + c * v[1]];
    Ic {
        m: x.m,
        r: x.r.map(|v| {
            let w = rot(v);
            [w[0] + shift[0], w[1] + shift[1]]
        }),
        p: x.p.map(rot),
    }
}

/// A generic state: unequal masses, a scalene triangle below its own `ρ` (so `C` mirrors it), moving.
fn generic() -> Ic<f64> {
    Ic {
        m: [0.5, 0.3, 0.2],
        r: [[0.1, 0.2], [1.3, 0.4], [0.5, -0.9]],
        p: [[0.15, -0.05], [-0.1, 0.2], [-0.05, -0.15]],
    }
}

// ── REQ-ENC-012: the forms ─────────────────────────────────────────────────────────────────────────────────────────

/// Checks the exact forms: `(2, 1)`, `(3, 4, 5)` and `(6, 8, 10)` lock the classical Burrau system at rest on the
/// `(ν, K)` chart at `ν = ½`, `K = 0`; each entry's lock decodes to `C` of the entered state; a raw `z` is kept bit for
/// bit; a physical state's lock is `E(x)`'s `z` with its notices, its masses read as proportions.
fn check_exact(entry: Exact) {
    let chart = burrau();
    let lock = exact(&chart, entry).expect("an exact Burrau entry is refused");
    let x = kernel::burrau::euclid(2, 1)
        .expect("(2, 1)")
        .burrau::<f64>();
    let x = Ic {
        m: x.m,
        r: x.r,
        p: [[0.0; 2]; 3],
    };
    assert_eq!(
        lock.z,
        e(&x).z.z,
        "the lock is not E of the (3, 4, 5) system"
    );
    let Landing::Chart { u, v } = lock.landing else {
        panic!("the (3, 4, 5) system does not land on the (ν, K) chart");
    };
    assert!(
        (chart.nu(u) - 0.5).abs() < 1e-12,
        "lands at ν = {}",
        chart.nu(u)
    );
    assert_eq!(v, 0.0, "a rest start lands at K = 0");
    assert_eq!(lock.slice, None, "an exact entry sets a slice");
    assert!(
        !lock.notices.lookup_clamped(),
        "the (3, 4, 5) system is clamped"
    );
}

#[test]
fn lookup_forms_pythagorean_and_triple() {
    check_exact(Exact::Pythagorean { m: 2, n: 1 });
    check_exact(Exact::Triple([3, 4, 5]));
    check_exact(Exact::Triple([6, 8, 10]));
}

negative_control!(
    lookup_forms_pythagorean_and_triple,
    "the leg-swapped triple (4, 3, 5) is a different system, so its lock is not (3, 4, 5)'s",
    expected = "the lock is not E of the (3, 4, 5) system",
    check_exact(Exact::Triple([4, 3, 5]))
);

/// Checks the entry refusals: each entry is refused before the ladder, naming `failed`.
fn check_entry(entry: Exact, failed: Failed) {
    let r = exact(&latent_chart(), entry).expect_err("the entry is accepted");
    assert_eq!(
        r,
        Rejected {
            layer: Layer::Entry,
            failed
        },
        "{entry:?}"
    );
    assert!(r.to_string().contains("Entry"), "{r}");
}

#[test]
fn lookup_forms_entry_refused() {
    check_entry(Exact::Pythagorean { m: 2, n: 2 }, Failed::NotPrimitive);
    check_entry(Exact::Pythagorean { m: 3, n: 1 }, Failed::NotPrimitive);
    check_entry(Exact::Triple([3, 4, 6]), Failed::NotATriple);
    check_entry(Exact::Triple([0, 5, 5]), Failed::NotATriple);
    check_entry(Exact::Triple([5, 0, 5]), Failed::NotATriple);
    let mut z = [0.1; 8];
    z[5] = f64::NAN;
    check_entry(Exact::Raw(z), Failed::NonFinite);
    let mut x = generic();
    x.p[2][1] = f64::INFINITY;
    check_entry(Exact::Physical(x), Failed::NonFinite);
    let mut x = generic();
    x.r[0][0] = f64::NAN;
    check_entry(Exact::Physical(x), Failed::NonFinite);
    let mut x = generic();
    x.m[1] = f64::NAN;
    check_entry(Exact::Physical(x), Failed::NonFinite);
    for m in [0.0, -0.2] {
        let mut x = generic();
        x.m[2] = m;
        check_entry(Exact::Physical(x), Failed::MassNotPositive);
    }
}

negative_control!(
    lookup_forms_entry_refused,
    "a valid triple is not refused",
    expected = "the entry is accepted",
    check_entry(Exact::Triple([5, 12, 13]), Failed::NotATriple)
);

/// Checks a triple whose legs reach `u64::MAX`: `a² + b²` past `u128`'s range, and one just inside it, are refused
/// before the ladder as not a triple, with no overflow.
fn check_triple_wide(top: u64) {
    check_entry(Exact::Triple([top, top, 1]), Failed::NotATriple);
    check_entry(Exact::Triple([top, top, top]), Failed::NotATriple);
    check_entry(Exact::Triple([top, 1, top]), Failed::NotATriple);
    check_entry(Exact::Triple([1, top, top]), Failed::NotATriple);
}

#[test]
fn lookup_forms_triple_wide() {
    check_triple_wide(u64::MAX);
}

negative_control!(
    lookup_forms_triple_wide,
    "a valid triple's legs are not refused",
    expected = "the entry is accepted",
    check_entry(Exact::Triple([3, 4, 5]), Failed::NotATriple)
);

/// Checks a raw `z`: on the latent chart, every control the clamp leaves is kept bit for bit and `z[0] = big`, past
/// its clamp, is snapped to the clamp's image and named as moved.
fn check_raw(big: f64) {
    let mut z = [0.4, -0.7, 0.3, 0.9, -1.1, 0.2, 0.5, -0.6];
    let lock = exact(&latent_chart(), Exact::Raw(z)).expect("a raw z is refused");
    assert_eq!(lock.z, z, "an interior raw z is not kept bit for bit");
    assert!(!lock.notices.lookup_clamped());
    z[0] = big;
    z[3] = -big;
    let lock = exact(&latent_chart(), Exact::Raw(z)).expect("a saturated raw z is refused");
    for k in [1, 2, 4, 5, 6, 7] {
        assert_eq!(lock.z[k], z[k], "the unclamped z[{k}] is not kept");
    }
    let image = (1.0f64 - 1e-6).ln() - (1e-6f64).ln();
    for (k, want) in [(0, image), (3, -image)] {
        assert!(
            (lock.z[k] - want).abs() < 1e-6,
            "z[{k}] {} is not at its clamp's image {want}",
            lock.z[k]
        );
    }
    assert_eq!(
        lock.notices.moved.controls, 0b1001,
        "z_α and z_q1 are not named as moved"
    );
    assert!(lock.notices.lookup_clamped());
}

#[test]
fn lookup_forms_raw() {
    check_raw(30.0);
}

negative_control!(
    lookup_forms_raw,
    "a raw z_α inside its clamp is not moved",
    expected = "is not at its clamp's image",
    check_raw(3.0)
);

/// Checks a physical state: the lock is `E(x)`'s `z`, the same under a gauge and for the same system in another mass
/// unit (`mᵢ·M`, `pᵢ·M^{3/2}`), with `λ`, `M` and the landing on the latent chart's plane where it holds `x`; a state
/// below its `ρ` at `β ∈ (π, 2π)` and its mirror image above at `β ∈ (0, π)`, the signed encode (`C` has no mirror
/// step, R-865).
fn check_physical(masses: [f64; 3]) {
    let x = generic();
    let lock = exact(&latent_chart(), Exact::Physical(x)).expect("a physical state is refused");
    let enc = e(&x);
    assert_eq!(lock.z, enc.z.z, "the lock is not E(x)");
    // `β`, not `z_β`: the lock's `z_β` is `β − π/2` under the offset link, so the angle is read off the encode.
    let pi = std::f64::consts::PI;
    let beta = enc.blocks.beta;
    assert!(
        beta > pi && beta < 2.0 * pi,
        "the state below its ρ encodes to β = {beta}, not in (π, 2π)"
    );
    assert_eq!(lock.notices.lambda, enc.report.lambda, "λ is not reported");
    assert_eq!(lock.notices.mass, 1.0, "M is not reported");
    assert!(!lock.notices.past_fold);
    let moved = gauge(&x, 0.7, [3.0, -2.0]);
    let again = exact(&latent_chart(), Exact::Physical(moved)).expect("refused");
    assert!(
        phys(&d(lock.z), &d(again.z)) < 1e-13,
        "a gauge moves the lock"
    );
    let total: f64 = masses.iter().sum();
    let scaled = Ic {
        m: masses,
        r: x.r,
        p: x.p.map(|v| v.map(|c| c * total * total.sqrt())),
    };
    let lock2 = exact(&latent_chart(), Exact::Physical(scaled)).expect("refused");
    assert!(
        phys(&d(lock.z), &d(lock2.z)) < 1e-13,
        "the masses {masses:?} are not read as proportions"
    );
    assert_eq!(lock2.notices.mass, total, "M is not reported");
    // Its mirror image, above: β ∈ (0, π).
    let up = Ic {
        r: x.r.map(|v| [v[0], -v[1]]),
        p: x.p.map(|v| [v[0], -v[1]]),
        ..x
    };
    let lock = exact(&latent_chart(), Exact::Physical(up)).expect("refused");
    let enc_up = e(&up);
    assert_eq!(
        lock.z, enc_up.z.z,
        "the mirror image's lock is not its encode"
    );
    let beta_up = enc_up.blocks.beta;
    assert!(
        beta_up > 0.0 && beta_up < pi,
        "the state above its ρ encodes to β = {beta_up}, not in (0, π)"
    );
    // On a latent plane through x, it lands on the chart at the plane's centre.
    let plane = Latent {
        z0: enc.z.z,
        q1: unit(0),
        q2: unit(1),
    };
    let lock = exact(&plane, Exact::Physical(x)).expect("refused");
    assert_eq!(
        lock.landing,
        Landing::Chart { u: 0.5, v: 0.5 },
        "x does not land on its plane"
    );
}

fn unit(k: usize) -> [f64; 8] {
    std::array::from_fn(|n| if n == k { 1.0 } else { 0.0 })
}

#[test]
fn lookup_forms_physical() {
    check_physical([2.5, 1.5, 1.0]);
}

negative_control!(
    lookup_forms_physical,
    "other mass proportions are another system",
    expected = "are not read as proportions",
    check_physical([2.5, 1.0, 1.5])
);

/// `K/|U|` and `E` of `x`.
fn virial(x: &Ic<f64>) -> (f64, f64) {
    let i = invariants(x);
    (i.k / -i.u, i.e)
}

/// The Lagrange equilateral relative equilibrium as the literature prints it (`G = mᵢ = 1`, so `M = 3`; side 1;
/// `ω² = M/a³`), its momenta times `stretch`.
fn lagrange(stretch: f64) -> Ic<f64> {
    let (m, w, s3) = (1.0, 3.0_f64.sqrt(), 3.0_f64.sqrt());
    let r = [[1.0 / s3, 0.0], [-0.5 / s3, 0.5], [-0.5 / s3, -0.5]];
    Ic {
        m: [m; 3],
        r,
        p: r.map(|v| [-w * v[1] * m * stretch, w * v[0] * m * stretch]),
    }
}

/// Checks the mass unit (Part 6, "The physical form's masses"): the `M = 3` Lagrange entry, its momenta times
/// `stretch`, locks with the entry's own `K/|U| = ½`, `E < 0` and `L_z > 0`, and records `M = 3`; the pair and triple
/// forms record their perimeter, a raw `z` 1, and the partial form 1 by default or the given masses' sum.
fn check_mass_unit(stretch: f64) {
    let entry = lagrange(1.0);
    let (ratio, energy) = virial(&entry);
    assert!(
        (ratio - 0.5).abs() < 1e-14 && energy < 0.0,
        "{ratio}, {energy}"
    );
    let lock = exact(&latent_chart(), Exact::Physical(lagrange(stretch))).expect("refused");
    let x = d(lock.z);
    let (got, e_lock) = virial(&x);
    assert!(
        (got - ratio).abs() < 1e-12,
        "the lock's K/|U| = {got} is not the entry's {ratio}"
    );
    assert!(e_lock < 0.0, "the lock's E = {e_lock} is not bound");
    assert!(invariants(&x).lz > 0.0, "the lock's sense of rotation");
    assert_eq!(lock.notices.mass, 3.0, "M = 3 is not recorded");
    let mass = |entry: Exact| exact(&burrau(), entry).expect("refused").notices.mass;
    assert_eq!(mass(Exact::Pythagorean { m: 2, n: 1 }), 12.0);
    assert_eq!(mass(Exact::Triple([6, 8, 10])), 24.0);
    assert_eq!(mass(Exact::Raw(e(&generic()).z.z)), 1.0);
    let part = |masses| {
        let p = Partial {
            masses,
            positions: None,
            momenta: None,
        };
        lookup_partial::<Defaults, _, _>(&latent_chart(), &p, None, phys, &tol())
            .expect("refused")
            .notices
            .mass
    };
    assert_eq!(part(None), 1.0);
    assert_eq!(part(Some([1.0, 2.0, 3.0])), 6.0);
}

#[test]
fn lookup_forms_mass_unit() {
    check_mass_unit(1.0);
}

negative_control!(
    lookup_forms_mass_unit,
    "the momenta kept as entered, the old reading, is the entry with its momenta times M^{3/2}: unbound",
    expected = "is not the entry's",
    check_mass_unit(3.0 * 3.0_f64.sqrt())
);

/// Checks the fold flag reaches the lock: the leg-swapped twin `(4, 3, 5)` on the folded `(θ, K)` chart is past the
/// fold, `(3, 4, 5)` is not.
fn check_fold(twin: [u64; 3]) {
    let chart: BurrauThetaK<f64> = charts::burrau_theta_k::<f64>();
    let lock = exact(&chart, Exact::Triple(twin)).expect("refused");
    assert!(
        lock.notices.past_fold,
        "{twin:?} is not flagged past the fold"
    );
    let lock = exact(&chart, Exact::Triple([3, 4, 5])).expect("refused");
    assert!(
        !lock.notices.past_fold,
        "(3, 4, 5) is flagged past the fold"
    );
}

#[test]
fn lookup_forms_fold() {
    check_fold([4, 3, 5]);
}

negative_control!(
    lookup_forms_fold,
    "(3, 4, 5) is inside the fold",
    expected = "is not flagged past the fold",
    check_fold([3, 4, 5])
);

fn partial<C: engine::lookup::Fill<Param = f64>>(chart: &C, p: Partial, nu: Option<f64>) -> Result {
    lookup_partial::<Defaults, C, _>(chart, &p, nu, phys, &tol())
}

/// Checks the partial forms on the latent chart: the blocks not given take their defaults, and the slice centred on
/// the lock spans the first two unspecified controls in `ORDER`: `expect[k]` the pair for `cases[k]`.
fn check_partial(expect: [(usize, usize); 5]) {
    let x = generic();
    let cases = [
        Partial::default(),
        Partial {
            masses: Some([2.0, 1.0, 1.0]),
            ..Partial::default()
        },
        Partial {
            positions: Some(x.r),
            momenta: Some(x.p),
            ..Partial::default()
        },
        Partial {
            masses: Some(x.m),
            positions: Some(x.r),
            ..Partial::default()
        },
        Partial {
            masses: Some(x.m),
            momenta: Some(x.p),
            ..Partial::default()
        },
    ];
    for (case, (i, j)) in cases.iter().zip(expect) {
        let lock = partial(&latent_chart(), *case, Some(5.0)).expect("a partial entry is refused");
        let s = lock.slice.expect("a partial entry sets no slice");
        assert_eq!(s.z0, lock.z, "the slice is not centred on the lock");
        assert_eq!(
            (s.q1, s.q2),
            (unit(i), unit(j)),
            "{case:?}: the slice basis"
        );
        if case.momenta.is_none() {
            assert_eq!(
                lock.z[2..6],
                [0.0; 4],
                "{case:?}: the momenta are not at rest"
            );
        }
        if case.positions.is_none() {
            assert!(
                lock.z[..2].iter().all(|v| v.abs() < 1e-12),
                "{case:?}: z_cfg {:?}",
                &lock.z[..2]
            );
        }
    }
    // A chart not of the Burrau family reads no ν, so even one that is not finite leaves its defaults alone.
    let lock = partial(&latent_chart(), cases[0], Some(f64::NAN)).expect("a latent chart reads ν");
    assert_eq!(
        lock.z,
        partial(&latent_chart(), cases[0], None).expect("refused").z
    );
    // The masses default to equal: z_μ = 0 under the defaults links; given [2, 1, 1], to its proportions.
    let lock = partial(&latent_chart(), cases[0], None).expect("refused");
    assert!(
        lock.z[6..].iter().all(|v| v.abs() < 1e-12),
        "z_μ {:?}",
        &lock.z[6..]
    );
    let lock = partial(&latent_chart(), cases[1], None).expect("refused");
    let m = d(lock.z).m;
    assert!(
        (m[0] - 0.5).abs() < 1e-12 && (m[1] - 0.25).abs() < 1e-12,
        "masses {m:?}"
    );
    // All three blocks given: the exact form's lock and no slice.
    let full = Partial {
        masses: Some(x.m),
        positions: Some(x.r),
        momenta: Some(x.p),
    };
    let lock = partial(&latent_chart(), full, None).expect("refused");
    assert_eq!(lock.slice, None, "a full specification sets a slice");
    assert_eq!(lock.z, e(&x).z.z);
}

#[test]
fn lookup_forms_partial() {
    check_partial([(0, 1), (0, 1), (6, 7), (2, 3), (0, 1)]);
}

negative_control!(
    lookup_forms_partial,
    "the momenta are not before the masses",
    expected = "the slice basis",
    check_partial([(0, 1), (0, 1), (2, 3), (2, 3), (0, 1)])
);

/// Checks the partial form on the `(ν, K)` chart: with nothing given it locks the Burrau system at `ν`, the locked one
/// or `½`, at rest, on the chart; masses given keep their own with the Burrau triangle; `ν` outside `(0, 1)` is
/// layer 2's `BurrauNu`, and the latent chart ignores `ν`.
fn check_partial_burrau(nus: [f64; 4]) {
    let chart = burrau();
    for (nu, want) in [(None, 0.5), (Some(0.3), 0.3)] {
        let lock = partial(&chart, Partial::default(), nu).expect("refused");
        let Landing::Chart { u, v } = lock.landing else {
            panic!("the Burrau system at ν = {want} does not land on its chart");
        };
        assert!(
            (chart.nu(u) - want).abs() < 1e-12,
            "lands at ν = {}",
            chart.nu(u)
        );
        assert_eq!(v, 0.0);
        assert_eq!(lock.slice.map(|s| (s.q1, s.q2)), Some((unit(0), unit(1))));
    }
    let given = Partial {
        masses: Some([1.0, 1.0, 1.0]),
        ..Partial::default()
    };
    let lock = partial(&chart, given, None).expect("refused");
    assert!(d(lock.z).m.iter().all(|m| (m - 1.0 / 3.0).abs() < 1e-12));
    assert_eq!(
        lock.landing,
        Landing::Latent,
        "equal masses are on the Burrau curve"
    );
    for nu in nus {
        let r = partial(&chart, Partial::default(), Some(nu))
            .expect_err("ν outside (0, 1) is accepted");
        assert_eq!(r.layer, Layer::Feasibility, "ν = {nu}");
        assert_eq!(
            r.failed,
            Failed::Constraint(Constraint::BurrauNu),
            "ν = {nu}"
        );
        partial(&latent_chart(), Partial::default(), Some(nu)).expect("the latent chart reads ν");
    }
    partial(&chart, Partial::default(), Some(1.0f64.next_down()))
        .expect("ν just below 1 is refused");
    partial(&chart, Partial::default(), Some(1e-3)).expect("ν = 0.001 is refused");
}

#[test]
fn lookup_forms_partial_burrau() {
    check_partial_burrau([0.0, 1.0, 1.5, -0.5]);
}

negative_control!(
    lookup_forms_partial_burrau,
    "ν = ½ is inside the family",
    expected = "ν outside (0, 1) is accepted",
    check_partial_burrau([0.5, 1.0, 1.5, -0.5])
);

/// Checks [`slice`]: no unspecified block gives none; otherwise the first two controls of the unspecified blocks in
/// `ORDER`.
fn check_slice(order: [Coordinate; 8]) {
    assert_eq!(ORDER, order, "the order");
    let z0 = [0.5; 8];
    let blocks = |config, momentum, mass| BlockTouch {
        config,
        momentum,
        mass,
    };
    assert_eq!(
        slice(z0, blocks(false, false, false)),
        None,
        "no block gives a slice"
    );
    for (free, i, j) in [
        (blocks(true, true, true), 0, 1),
        (blocks(true, false, false), 0, 1),
        (blocks(false, true, false), 2, 3),
        (blocks(false, false, true), 6, 7),
        (blocks(false, true, true), 6, 7),
        (blocks(true, true, false), 0, 1),
    ] {
        let s = slice(z0, free).expect("no slice");
        assert_eq!((s.z0, s.q1, s.q2), (z0, unit(i), unit(j)), "free {free:?}");
    }
}

#[test]
fn lookup_forms_slice() {
    use Coordinate::*;
    check_slice([ZAlpha, ZBeta, ZMu1, ZMu2, ZQ0, ZQ1, ZQ2, ZQ3]);
}

negative_control!(
    lookup_forms_slice,
    "the layout order is not the slice's",
    expected = "the order",
    check_slice({
        use Coordinate::*;
        [ZAlpha, ZBeta, ZQ0, ZQ1, ZQ2, ZQ3, ZMu1, ZMu2]
    })
);

// ── REQ-ENC-013: the ladder ────────────────────────────────────────────────────────────────────────────────────────

/// The canonical state at the latent controls `z_cfg`, equal masses, with Jacobi momenta `p_ρ`, `p_λ`: `p₂ = p_λ`,
/// `p₁ = p_ρ − (m₁/M₀₁)p_λ`, `p₀ = −p₁ − p₂`.
fn jacobi_state(z_cfg: [f64; 2], p_rho: [f64; 2], p_lambda: [f64; 2]) -> Ic<f64> {
    let mut z = [0.0; 8];
    z[..2].copy_from_slice(&z_cfg);
    let x = d(z);
    let w = x.m[1] / (x.m[0] + x.m[1]);
    let p1 = [p_rho[0] - w * p_lambda[0], p_rho[1] - w * p_lambda[1]];
    let p0 = [-p1[0] - p_lambda[0], -p1[1] - p_lambda[1]];
    Ic {
        p: [p0, p1, p_lambda],
        ..x
    }
}

/// Checks layer 1's clamp: `p_λx = 2.5` past `q_max` on a wide triangle, `E > 0` before and after, is clamped, `z_q2`
/// named, and locked at its clamp's image.
fn check_layer1_clamp(p: f64) {
    let x = jacobi_state([0.0, 0.0], [0.0, 0.0], [p, 0.0]);
    let lock = exact(&latent_chart(), Exact::Physical(x))
        .expect("a clamp that keeps the classes is refused");
    assert_eq!(
        lock.notices.moved.controls,
        1 << 4,
        "z_q2 is not the control moved"
    );
    assert!(lock.notices.lookup_clamped(), "lookup_clamped is not set");
    let q = 2.0 * (2.0 / (1.0 + (-lock.z[4]).exp()) - 1.0);
    assert!((q - 2.0).abs() < 1e-5, "q₂ = {q} is not at the clamp");
}

#[test]
fn lookup_validation_ladder_layer1_clamp() {
    check_layer1_clamp(2.5);
}

negative_control!(
    lookup_validation_ladder_layer1_clamp,
    "a momentum inside q_max is not clamped",
    expected = "z_q2 is not the control moved",
    check_layer1_clamp(1.5)
);

/// Checks layer 1's rejections: a clamp that changes `sign(E)`, a close pair whose `p_λ` far past `q_max` makes
/// `E > 0` and the clamp `E < 0`, names `Energy`; one that changes `sign(L_z)` names `Rotation`; each layer 1 with
/// its controls, before layer 3 even at a tolerance of 0.
fn check_layer1_reject(class: Class) {
    let energy_p = 10.0;
    let close = Ic {
        m: [1.0 / 3.0; 3],
        r: [[-0.0005, 0.0], [0.0005, 0.0], [0.0, 1.0]],
        p: [
            [-energy_p / 2.0, 0.0],
            [-energy_p / 2.0, 0.0],
            [energy_p, 0.0],
        ],
    };
    let canon = e(&close).canonical.ic;
    assert!(
        invariants(&canon).e > 0.0,
        "the close pair's E is not positive"
    );
    let strict = Tolerances {
        sanity: 0.0,
        ..tol()
    };
    let r = lookup::<Defaults, _, _>(&latent_chart(), &Exact::Physical(close), phys, &strict)
        .expect_err("a clamp that turns E negative is accepted");
    assert_eq!(
        r,
        Rejected {
            layer: Layer::Hypercube,
            failed: Failed::Clamp {
                controls: 1 << 4,
                class
            }
        }
    );
    // L_z = ρ_x p_ρy − λ_y p_λx: p_ρy = 2.5 clamped to 2 takes it from +0.25ρ_x to −0.25ρ_x.
    let x = jacobi_state([1.4, 0.0], [0.0, 1.0], [0.0, 0.0]);
    let (rho_x, lambda_y) = (
        x.r[1][0] - x.r[0][0],
        x.r[2][1] - (x.r[0][1] + x.r[1][1]) / 2.0,
    );
    let x = jacobi_state([1.4, 0.0], [0.0, 2.5], [2.25 * rho_x / lambda_y, 0.0]);
    assert!(
        invariants(&x).lz > 0.0,
        "L_z is not positive before the clamp"
    );
    let r =
        exact(&latent_chart(), Exact::Physical(x)).expect_err("a clamp that turns L_z is accepted");
    assert_eq!(
        r,
        Rejected {
            layer: Layer::Hypercube,
            failed: Failed::Clamp {
                controls: 1 << 3,
                class: Class::Rotation
            }
        }
    );
}

#[test]
fn lookup_validation_ladder_layer1_reject() {
    check_layer1_reject(Class::Energy);
}

negative_control!(
    lookup_validation_ladder_layer1_reject,
    "the close pair's clamp keeps the sense of rotation",
    expected = "class: Energy",
    check_layer1_reject(Class::Rotation)
);

/// A latent chart whose `validate` returns `result` at every point: layer 2's remedies, one fixture each.
struct Walled {
    latent: Latent<f64>,
    result: ValidationResult,
}

impl Chart for Walled {
    type Param = f64;
    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.latent.map(u, v)
    }
    fn name(&self) -> &str {
        "walled"
    }
    fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
        self.result
    }
}

impl ChartDecode for Walled {
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + kernel::chart::invariant::WarpReal + From<f64>,
    {
        self.latent.decode_at::<S, R>(u, v)
    }
}

impl ByKind for Walled {
    fn coords<S, R>(&self, e: &Encoded<R>) -> [Coord<R>; 2]
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<f64>,
    {
        self.latent.coords::<S, R>(e)
    }
}

/// The latent plane through `x`'s `z` along `z_α`, `z_β`, walled by `result`.
fn walled(x: &Ic<f64>, result: ValidationResult) -> Walled {
    Walled {
        latent: Latent {
            z0: e(x).z.z,
            q1: unit(0),
            q2: unit(1),
        },
        result,
    }
}

/// Checks layer 2's three remedies on a state that lands at the plane's centre: a projection moves the lock to its
/// point and names its constraint, unclamped; a clamp moves it, naming the moved coordinate; a reject refuses at
/// layer 2, before layer 3 even at a tolerance of 0. `valid` is what the wall returns first.
fn check_layer2(valid: ValidationResult) {
    let x = generic();
    let lock = exact(&walled(&x, valid), Exact::Physical(x)).expect("refused");
    assert_eq!(
        lock.landing,
        Landing::Chart { u: 0.5, v: 0.5 },
        "the valid state is moved"
    );
    assert_eq!((lock.notices.projected, lock.notices.clamped), (None, None));
    let to = |u: f64, v: f64| {
        e(&walled(&x, valid).decode_at::<Defaults, f64>(u, v).ic)
            .z
            .z
    };
    let project = ValidationResult::Project {
        u: 0.25,
        v: 0.75,
        failed: Constraint::LzEParabola,
    };
    let lock = exact(&walled(&x, project), Exact::Physical(x)).expect("a projection is refused");
    assert_eq!(lock.landing, Landing::Chart { u: 0.25, v: 0.75 });
    assert_eq!(
        lock.z,
        to(0.25, 0.75),
        "the projected lock is not the point's z"
    );
    assert_eq!(lock.notices.projected, Some(Constraint::LzEParabola));
    assert!(
        !lock.notices.lookup_clamped(),
        "a projection sets lookup_clamped"
    );
    let clamp = ValidationResult::Clamp {
        u: 0.5,
        v: 1.0,
        moved: [false, true],
        failed: Constraint::MassBuffer,
    };
    let lock = exact(&walled(&x, clamp), Exact::Physical(x)).expect("a clamp is refused");
    assert_eq!(lock.landing, Landing::Chart { u: 0.5, v: 1.0 });
    assert_eq!(lock.z, to(0.5, 1.0));
    assert_eq!(lock.notices.clamped, Some(Constraint::MassBuffer));
    assert_eq!(
        lock.notices.moved.chart,
        [false, true],
        "the moved coordinate is not shown"
    );
    assert!(lock.notices.lookup_clamped());
    let reject = ValidationResult::Reject {
        failed: Constraint::MassPositive,
    };
    let strict = Tolerances {
        sanity: 0.0,
        ..tol()
    };
    let r = lookup::<Defaults, _, _>(&walled(&x, reject), &Exact::Physical(x), phys, &strict)
        .expect_err("a rejection is accepted");
    assert_eq!(
        r,
        Rejected {
            layer: Layer::Feasibility,
            failed: Failed::Constraint(Constraint::MassPositive)
        }
    );
}

#[test]
fn lookup_validation_ladder_layer2() {
    check_layer2(ValidationResult::Valid);
}

negative_control!(
    lookup_validation_ladder_layer2,
    "a wall that projects every point moves the valid state",
    expected = "the valid state is moved",
    check_layer2(ValidationResult::Project {
        u: 0.1,
        v: 0.1,
        failed: Constraint::LzEParabola
    })
);

/// Checks layer 3: the lock's decode at a tolerance below its residual is refused at layer 3, naming the residual
/// that fails; at the tolerance equal to its residuals it passes.
fn check_layer3(scale: f64) {
    let x = generic();
    let lock = exact(&latent_chart(), Exact::Physical(x)).expect("refused");
    let (com, momentum) = residuals(&d(lock.z));
    assert!(com.max(momentum) > 0.0, "the decode's residuals are 0");
    let at = |sanity: f64| {
        lookup::<Defaults, _, _>(
            &latent_chart(),
            &Exact::Physical(x),
            phys,
            &Tolerances { sanity, ..tol() },
        )
    };
    at(com.max(momentum) * scale).expect("layer 3 refuses at its residual");
    let r = at(com.max(momentum).next_down()).expect_err("layer 3 passes below its residual");
    assert_eq!(r.layer, Layer::Sanity);
    let named = if com >= momentum {
        Constraint::ComAtOrigin
    } else {
        Constraint::MomentumZero
    };
    assert_eq!(r.failed, Failed::Constraint(named));
}

#[test]
fn lookup_validation_ladder_layer3() {
    check_layer3(1.0);
}

negative_control!(
    lookup_validation_ladder_layer3,
    "below its residual the lock fails",
    expected = "layer 3 refuses at its residual",
    check_layer3(0.5)
);

/// Checks [`sanity`] and [`residuals`] on built states: each constraint at its edge, the masses first, the extents
/// floored at 1, a NaN failing.
fn check_sanity(tol: f64) {
    let base = Ic {
        m: [0.5, 0.25, 0.25],
        r: [[0.0, 0.0], [2.0, 0.0], [-2.0, 0.0]],
        p: [[0.0, 0.0], [1.0, 0.0], [-1.0, 0.0]],
    };
    assert_eq!(residuals(&base), (0.0, 0.0));
    assert_eq!(sanity(&base, 0.0), None);
    // ‖Σmᵢrᵢ‖ = 0.25·4 = 1 over R_x = 4; ‖Σpᵢ‖ = 0.5 over P_x = 1.
    let off = Ic {
        r: [[0.0, 0.0], [4.0, 0.0], [0.0, 0.0]],
        p: [[0.5, 0.0], [0.0, 0.0], [0.0, 0.0]],
        ..base
    };
    assert_eq!(residuals(&off), (0.25, 0.5), "the residuals");
    let small = Ic {
        r: [[0.0, 0.25], [0.0, 0.0], [0.0, 0.0]],
        p: [[0.0, 0.0], [0.0, 0.0], [0.0, 3.0]],
        ..base
    };
    assert_eq!(residuals(&small), (0.125, 1.0), "the extents");
    assert_eq!(sanity(&off, tol), Some(Constraint::ComAtOrigin));
    assert_eq!(sanity(&off, 0.25), Some(Constraint::MomentumZero));
    assert_eq!(sanity(&off, 0.5), None, "the tolerance's edge");
    assert_eq!(
        sanity(&off, 0.5f64.next_down()),
        Some(Constraint::MomentumZero)
    );
    for m in [0.0, -0.25, f64::NAN] {
        let x = Ic {
            m: [0.5, m, 0.25],
            ..base
        };
        assert_eq!(
            sanity(&x, 1.0),
            Some(Constraint::DecodedMassPositive),
            "m₁ = {m}"
        );
    }
    let mut x = base;
    x.p[1][1] = f64::NAN;
    assert_eq!(
        sanity(&x, 1.0),
        Some(Constraint::MomentumZero),
        "a NaN passes"
    );
    let mut x = base;
    x.r[1][1] = f64::NAN;
    assert_eq!(
        sanity(&x, 1.0),
        Some(Constraint::ComAtOrigin),
        "a NaN passes"
    );
}

#[test]
fn lookup_validation_ladder_sanity() {
    check_sanity(0.25f64.next_down());
}

negative_control!(
    lookup_validation_ladder_sanity,
    "a tolerance at the CoM's residual passes it",
    expected = "left: Some(MomentumZero)",
    check_sanity(0.25)
);

/// Classes at unit scales: `L_z = lz`, `E = e`.
fn inv(lz: f64, e: f64) -> Classes {
    Classes {
        lz,
        lz_scale: 1.0,
        e,
        e_scale: 1.0,
    }
}

/// Checks [`changed`] at the register's band `b`, `out` a value past it at unit scale: a class is `sign` outside the
/// band and 0 within it, its edge included; a change of `L_z`'s is named first; an entered value that is not finite
/// has none; [`Classes::of`] gives each value's scale; and the notices' `lookup_clamped` reads each moved field.
fn check_changed(out: f64) {
    let b = tol().zero_class;
    assert_eq!(
        changed(&inv(0.0, -1.0), &inv(out, -1.0), b),
        Some(Class::Rotation)
    );
    assert_eq!(
        changed(&inv(0.0, -1.0), &inv(-out, -1.0), b),
        Some(Class::Rotation)
    );
    assert_eq!(
        changed(&inv(1.0, -1.0), &inv(-1.0, 1.0), b),
        Some(Class::Rotation)
    );
    assert_eq!(
        changed(&inv(1.0, 0.0), &inv(2.0, out), b),
        Some(Class::Energy)
    );
    assert_eq!(
        changed(&inv(1.0, 0.0), &inv(2.0, -out), b),
        Some(Class::Energy)
    );
    assert_eq!(
        changed(&inv(1.0, -1.0), &inv(2.0, f64::NAN), b),
        Some(Class::Energy)
    );
    assert_eq!(changed(&inv(1.0, -1.0), &inv(3.0, -2.0), b), None);
    assert_eq!(changed(&inv(0.0, 0.0), &inv(0.0, 0.0), b), None);
    for edge in [b, -b] {
        assert_eq!(
            changed(&inv(0.0, -1.0), &inv(edge, -1.0), b),
            None,
            "L_z on the band's edge is class 0"
        );
        assert_eq!(
            changed(&inv(1.0, edge), &inv(1.0, 0.0), b),
            None,
            "E on the band's edge is class 0"
        );
    }
    let wide = Classes {
        lz_scale: 4.0,
        e_scale: 4.0,
        ..inv(2.0 * b, -2.0 * b)
    };
    assert_eq!(
        changed(&wide, &inv(0.0, 0.0), b),
        None,
        "the band is relative to the scale"
    );
    assert_eq!(
        changed(&inv(0.0, -1.0), &inv(-0.0, -1.0), b),
        None,
        "−0 is not 0's class"
    );
    assert_eq!(
        changed(&inv(1.0, f64::NEG_INFINITY), &inv(1.0, 5.0), b),
        None,
        "−∞ has a class"
    );
    assert_eq!(
        changed(&inv(f64::NAN, -1.0), &inv(1.0, -1.0), b),
        None,
        "NaN has a class"
    );
    assert_eq!(
        changed(&inv(0.0, f64::NEG_INFINITY), &inv(out, 5.0), b),
        None,
        "an entered E of −∞ leaves L_z no class to change"
    );
    assert_eq!(
        changed(&inv(f64::INFINITY, -1.0), &inv(1.0, 1.0), b),
        None,
        "an entered L_z of ∞ leaves E no class to change"
    );
    let unscaled = Classes {
        lz_scale: f64::INFINITY,
        ..inv(1.0, -1.0)
    };
    assert_eq!(
        changed(&unscaled, &inv(-1.0, -1.0), b),
        None,
        "a scale not finite gives no class"
    );
    assert_eq!(
        changed(&inv(1.0, -1.0), &unscaled, b),
        Some(Class::Rotation),
        "nor after the clamp"
    );
    let x = Ic {
        m: [0.5, 0.25, 0.25],
        r: [[3.0, 4.0], [0.0, -2.0], [-6.0, 0.0]],
        p: [[0.0, 1.0], [0.6, 0.8], [-0.6, -1.8]],
    };
    let i = invariants(&x);
    let want = Classes {
        lz: i.lz,
        lz_scale: 5.0 + 2.0 + 6.0 * 1.8973665961010275,
        e: i.e,
        e_scale: i.k - i.u,
    };
    let got = Classes::of(&x);
    assert_eq!(
        (got.lz, got.e, got.e_scale),
        (want.lz, want.e, want.e_scale)
    );
    assert!((got.lz_scale - want.lz_scale).abs() <= 1e-14, "{got:?}");
    let quiet = Notices {
        moved: Moved::default(),
        projected: None,
        clamped: None,
        lambda: 1.0,
        mass: 1.0,
        past_fold: false,
    };
    assert!(!quiet.lookup_clamped());
    for moved in [
        Moved {
            controls: 1 << 7,
            ..Moved::default()
        },
        Moved {
            coincident: true,
            ..Moved::default()
        },
        Moved {
            chart: [true, false],
            ..Moved::default()
        },
        Moved {
            chart: [false, true],
            ..Moved::default()
        },
    ] {
        assert!(Notices { moved, ..quiet }.lookup_clamped(), "{moved:?}");
    }
    let t = Tolerances::register(3.0);
    assert_eq!(
        (t.eps_phys, t.curve_tol, t.sanity, t.zero_class),
        (
            64.0 * f64::EPSILON,
            3.0,
            16.0 * f64::EPSILON,
            16.0 * f64::EPSILON
        )
    );
}

#[test]
fn lookup_validation_ladder_classes() {
    let b = tol().zero_class;
    check_changed(f64::from_bits(b.to_bits() + 1));
}

negative_control!(
    lookup_validation_ladder_classes,
    "a value on the band's edge is class 0, so it changes no class",
    expected = "left: None",
    check_changed(tol().zero_class)
);

/// [`q_case`]'s pulled state, `L_z = 0` up to rounding and `z_q1` past its clamp, turned by `angle`. *Was:* a collinear,
/// equal-mass state moving along its line, whose `β` clamped at the line, which `periodic_beta` does not (R-898).
fn zero_case(angle: f64) -> Ic<f64> {
    gauge(&d(q_case(true)), angle, [0.0, 0.0])
}

/// The 64 orientations `2πk/64`.
fn orientations() -> impl Iterator<Item = f64> {
    (0..64).map(|k| std::f64::consts::TAU * f64::from(k) / 64.0)
}

/// Checks the zero class's gauge invariance (§ "The zero class in floating point", REQ-ENC-036): [`zero_case`] at each
/// of 64 orientations gets one verdict at the zero-class band `band`, the contract's: its true `L_z` is class 0, and the
/// clamp of `z_q1` moves it off 0, so each is rejected as a change of the sense of rotation.
fn check_orientations(band: f64) {
    let t = Tolerances {
        zero_class: band,
        ..tol()
    };
    let verdicts: Vec<Result> = orientations()
        .map(|a| {
            lookup::<Defaults, _, _>(&latent_chart(), &Exact::Physical(zero_case(a)), phys, &t)
        })
        .collect();
    for (k, v) in verdicts.iter().enumerate() {
        assert_eq!(
            v.as_ref().err().map(|r| (r.layer, r.failed)),
            Some((
                Layer::Hypercube,
                Failed::Clamp {
                    controls: 0b1000,
                    class: Class::Rotation
                }
            )),
            "orientation {k} of 64 has its own verdict"
        );
    }
}

#[test]
fn lookup_validation_ladder_zero_band() {
    check_orientations(tol().zero_class);
}

negative_control!(
    lookup_validation_ladder_zero_band,
    "an exact-zero comparison gives a rounded L_z = 0 the sign of its rounding, so the verdict follows the orientation",
    expected = "has its own verdict",
    check_orientations(0.0)
);

/// The rounding the zero-class band absorbs, in f64's ε relative to each scale (§ "The zero class in floating point",
/// REQ-ENC-037): over `n` states decoded from latent `z` on `[−8, 8]⁸`, all but one in nine with one control set to
/// ±20, past its clamp, each against a random gauge image of itself (offsets and boosts on `[−8, 8)²`, scales
/// `2^±12`, either parity): `C`'s rounding of `L_z` and `E` (`C(g·x)` against `C(x)`, one canonical state, each at
/// its own entry's extents), and, where both clamp the same controls, the rounding of the clamps' [`moves`] and of the
/// values after them.
struct Rounding {
    class: f64,
    moves: f64,
}

fn rounding(n: usize) -> Rounding {
    use validation::decode_f32_eps::SplitMix;
    use validation::gauge::{uniform, Gauge};
    let eps = f64::EPSILON;
    let mut rng = SplitMix::new(36);
    let (mut class, mut moved) = (0.0_f64, 0.0_f64);
    let rel = |a: f64, b: f64, sa: f64, sb: f64| {
        let scale = sa.max(sb);
        if scale > 0.0 {
            (a - b).abs() / scale / eps
        } else {
            0.0
        }
    };
    for _ in 0..n {
        let mut z: [f64; 8] = std::array::from_fn(|_| uniform(&mut rng, -8.0, 8.0));
        let pick = (rng.next_u64() % 18) as usize;
        if pick < 16 {
            z[pick / 2] = if pick.is_multiple_of(2) { -20.0 } else { 20.0 };
        }
        let x = d(z);
        // No mirror: `Π·x` is another system, its `L_z` negated (R-865).
        let gx = Gauge {
            mirror: false,
            ..Gauge::random(&mut rng, 8.0, 12.0)
        }
        .act(&x);
        let (ex, ey) = (e(&x), e(&gx));
        let (tx, ty) = (
            Extents::entered(&x, ex.canonical.lambda),
            Extents::entered(&gx, ey.canonical.lambda),
        );
        let (cx, cy) = (
            Classes::within(&ex.canonical.ic, &tx),
            Classes::within(&ey.canonical.ic, &ty),
        );
        class = class
            .max(rel(cx.lz, cy.lz, cx.lz_scale, cy.lz_scale))
            .max(rel(cx.e, cy.e, cx.e_scale, cy.e_scale));
        if ex.blocks.clamped != 0 && ex.blocks.clamped == ey.blocks.clamped {
            let (mx, my) = (
                moves::<Defaults>(&ex, &ex.z.z, &tx),
                moves::<Defaults>(&ey, &ey.z.z, &ty),
            );
            moved = moved
                .max(rel(mx.lz, my.lz, mx.lz_scale, my.lz_scale))
                .max(rel(mx.e, my.e, mx.e_scale, my.e_scale))
                .max(rel(
                    mx.lz_after,
                    my.lz_after,
                    mx.lz_after_scale,
                    my.lz_after_scale,
                ))
                .max(rel(
                    mx.e_after,
                    my.e_after,
                    mx.e_after_scale,
                    my.e_after_scale,
                ));
        }
    }
    Rounding {
        class,
        moves: moved,
    }
}

/// The measurement over 2²⁰ states, made once for the tests that read it.
fn measured() -> &'static Rounding {
    static ONCE: std::sync::OnceLock<Rounding> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| rounding(1 << 20))
}

/// Checks the zero-class band against the measurement, each inequality on its own `k`: `C`'s worst rounding times 4
/// is within `k_class`, and the moves' worst rounding times 4 is within `k_moves`.
fn check_band(k_class: f64, k_moves: f64) {
    let m = measured();
    println!(
        "zero-class band: rounding of the classes {:.2} ε, of the moves {:.2} ε; k = {}",
        m.class,
        m.moves,
        ZERO_CLASS.number()
    );
    assert!(
        4.0 * m.class <= k_class,
        "C's rounding, {:.2} ε, is not within k = {k_class} by 4×",
        m.class
    );
    assert!(
        4.0 * m.moves <= k_moves,
        "the moves' rounding, {:.2} ε, is not within k = {k_moves} by 4×",
        m.moves
    );
}

#[test]
fn lookup_validation_ladder_zero_band_measure() {
    check_band(ZERO_CLASS.number(), ZERO_CLASS.number());
}

negative_control!(
    lookup_validation_ladder_zero_band_measure,
    "a band of one ε does not cover C's rounding of the classes",
    expected = "C's rounding",
    check_band(1.0, ZERO_CLASS.number())
);

#[cfg(feature = "controls")]
mod lookup_validation_ladder_zero_band_measure_moves {
    use super::*;

    negative_control!(
        lookup_validation_ladder_zero_band_measure,
        "a band of one ε does not cover the moves' rounding",
        expected = "the moves' rounding",
        check_band(ZERO_CLASS.number(), 1.0)
    );
}

/// A collinear state moving along its line, the outer body's momentum `t` against the inner pair's ±1, turned by
/// `angle` and moved: `L_z = 0` exactly, and `β` at the line, where `periodic_beta` has no clamp.
fn along(t: f64, angle: f64) -> Ic<f64> {
    let x = Ic {
        m: [1.0 / 3.0; 3],
        r: [[-1.0, 0.0], [0.2, 0.0], [1.3, 0.0]],
        p: [[1.0, 0.0], [-1.0 - t, 0.0], [t, 0.0]],
    };
    gauge(&x, angle, [0.5, -0.2])
}

/// A rest start at the mass ratio `small : 1 : 1`, the masses summing to 1, whose mass controls clamp.
fn rest(small: f64) -> Ic<f64> {
    let total = small + 2.0;
    Ic {
        m: [small / total, 1.0 / total, 1.0 / total],
        r: [[0.0, 0.0], [1.0, 0.1], [0.3, 1.2]],
        p: [[0.0; 2]; 3],
    }
}

/// `x` entered under a gauge element with a boost and an offset, so that `C` removes a momentum and a translation
/// larger than the state's own.
fn boosted(x: &Ic<f64>, u: [f64; 2], s: f64) -> Ic<f64> {
    validation::gauge::Gauge {
        a: [40.0, -25.0],
        u,
        theta: 0.4,
        s,
        mirror: false,
    }
    .act(x)
}

/// `z` with `L_z = 0` up to rounding and a momentum control past its clamp: `z_q1` (`p_ρy`) where `pull`, else `z_q0`
/// (`p_ρx`). `α = (π/2)σ(1)`, `β = π/2`, equal masses; `p_λx` cancels `‖ρ‖·p_ρy`.
fn q_case(pull: bool) -> [f64; 8] {
    let alpha = std::f64::consts::FRAC_PI_2 / (1.0 + (-1.0_f64).exp());
    let (mu_rho, mu_lambda) = (1.0 / 6.0, 2.0 / 9.0);
    let ratio = (alpha.cos() / mu_rho.sqrt()) / (alpha.sin() / mu_lambda.sqrt());
    let logit = |q: f64| {
        let u = (q / 2.0 + 1.0) / 2.0;
        (u / (1.0 - u)).ln()
    };
    let beta = 0.0;
    if pull {
        [1.0, beta, 0.0, 40.0, logit(2.0 * ratio), 0.0, 0.0, 0.0]
    } else {
        [1.0, beta, 40.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    }
}

/// [`q_case`]'s pulled state with `q₁` a relative `1e-10` past its clamp, `q_max·(1 − 2ε_q)`, and `q₂` cancelling it, so
/// `L_z = 0` up to rounding: the clamp moves `L_z` by about `1e-10` of its scale, past the zero-class band (`16ε`,
/// 3.6e-15) and inside `2²⁴ε` (3.7e-9), the band the `clamp_rule` control reads through.
fn q_just_past() -> [f64; 8] {
    let alpha = std::f64::consts::FRAC_PI_2 / (1.0 + (-1.0_f64).exp());
    let (mu_rho, mu_lambda) = (1.0 / 6.0, 2.0 / 9.0);
    let ratio = (alpha.cos() / mu_rho.sqrt()) / (alpha.sin() / mu_lambda.sqrt());
    let logit = |q: f64| {
        let u = (q / 2.0 + 1.0) / 2.0;
        (u / (1.0 - u)).ln()
    };
    let beta = 0.0;
    let q1 = 2.0 * (1.0 - 2.0 * 1e-6) * (1.0 + 1e-10);
    [1.0, beta, 0.0, logit(q1), logit(q1 * ratio), 0.0, 0.0, 0.0]
}

/// The clamp-rule table (§ "The class a clamp moves", REQ-ENC-038): each state, its clamped controls and the class
/// its clamp changes in exact arithmetic. The collinear states moving along their line clamp nothing: `β` at the line
/// is 0 or `π`, inside `periodic_beta`'s circle, which has no clamp (R-898). *Was:* each clamped `β` (`0b10`), the class
/// `Rotation` where `p_λ ≠ 0`. The last row's clamp moves `L_z` between the zero-class band and `2²⁴ε` of its scale
/// ([`q_just_past`]), the move the `clamp_rule` control must not read as rounding.
fn table() -> Vec<(&'static str, Ic<f64>, u32, Option<Class>)> {
    let mut rows = Vec::new();
    for angle in [0.0, 0.3, 2.0] {
        for t in [1e-4, 1e-6, 1e-8] {
            rows.push(("β at the line, p_λ ≠ 0", along(t, angle), 0, None));
        }
        rows.push(("β at the line, p_λ = 0", along(0.0, angle), 0, None));
    }
    for small in [1e-6, 1e-9] {
        rows.push(("masses at rest", rest(small), 0b1100_0000, None));
    }
    rows.push(("masses and α at rest", rest(1e-12), 0b1100_0001, None));
    for u in [[3.0, 1.0], [-2.5, 4.0]] {
        rows.push((
            "masses at rest, boosted",
            boosted(&rest(1e-6), u, 1.0),
            0b1100_0000,
            None,
        ));
        rows.push((
            "β at the line, p_λ = 0, boosted",
            boosted(&along(0.0, 0.0), u, 1e-3),
            0,
            None,
        ));
    }
    rows.push(("q₁ = p_ρy", d(q_case(true)), 0b1000, Some(Class::Rotation)));
    rows.push(("q₀ = p_ρx", d(q_case(false)), 0b100, None));
    rows.push((
        "q₁ just past its clamp",
        d(q_just_past()),
        0b1000,
        Some(Class::Rotation),
    ));
    rows
}

/// Checks `classify`, the class a clamp of the entered `x`, encoded, changes, on the clamp-rule table.
fn check_clamp_rule(classify: impl Fn(&Ic<f64>, &Encoded<f64>) -> Option<Class>) {
    for (what, x, bits, want) in table() {
        let en = e(&x);
        assert_eq!(en.blocks.clamped, bits, "{what}: the clamped controls");
        assert_eq!(classify(&x, &en), want, "{what}: {x:?}");
    }
}

/// The rule: [`changed`] on [`moves`].
fn by_rule(x: &Ic<f64>, en: &Encoded<f64>) -> Option<Class> {
    let b = tol().zero_class;
    let ext = Extents::entered(x, en.canonical.lambda);
    let before = Classes::within(&en.canonical.ic, &ext);
    changed(
        &before,
        &after(&before, &moves::<Defaults>(en, &en.z.z, &ext), b),
        b,
    )
}

/// The class of `v` at `scale` through the band `b`, as the decoded value would give it: the controls' reading.
#[cfg(feature = "controls")]
fn banded(v: f64, scale: f64, b: f64) -> Option<std::cmp::Ordering> {
    (v.is_finite() && scale.is_finite()).then(|| {
        if v.abs() <= b * scale {
            std::cmp::Ordering::Equal
        } else {
            v.total_cmp(&0.0)
        }
    })
}

#[test]
fn lookup_validation_ladder_clamp_rule() {
    check_clamp_rule(by_rule);
}

negative_control!(
    lookup_validation_ladder_clamp_rule,
    "the decoded value read through a band wider than the rounding (round 3's 2^24 eps) takes a clamp's small move of \
     L_z, q₁ a relative 1e-10 past its clamp, for rounding",
    expected = "q₁ just past its clamp",
    check_clamp_rule(|x: &Ic<f64>, en: &Encoded<f64>| {
        let ext = Extents::entered(x, en.canonical.lambda);
        let (a, b) = (Classes::within(&en.canonical.ic, &ext), Classes::within(&d(en.z.z), &ext));
        let k = 16_777_216.0 * f64::EPSILON;
        if banded(a.lz, a.lz_scale, k) != banded(b.lz, b.lz_scale, k) {
            Some(Class::Rotation)
        } else if banded(a.e, a.e_scale, k) != banded(b.e, b.e_scale, k) {
            Some(Class::Energy)
        } else {
            None
        }
    })
);

#[cfg(feature = "controls")]
mod lookup_validation_ladder_clamp_rule_unmoved {
    use super::*;

    negative_control!(
        lookup_validation_ladder_clamp_rule,
        "rejecting every clamp on a class-0 state rejects the clamps that leave L_z at 0",
        expected = "masses at rest",
        check_clamp_rule(|_: &Ic<f64>, en: &Encoded<f64>| {
            let c = Classes::of(&en.canonical.ic);
            (en.blocks.clamped != 0
                && banded(c.lz, c.lz_scale, tol().zero_class) == Some(std::cmp::Ordering::Equal))
            .then_some(Class::Rotation)
        })
    );
}

#[cfg(feature = "controls")]
mod lookup_validation_ladder_clamp_rule_extents {
    use super::*;

    negative_control!(
        lookup_validation_ladder_clamp_rule,
        "the decoded value read at the canonical state's own scales takes the rounding of C's boost for a class",
        expected = "masses at rest, boosted",
        check_clamp_rule(|_: &Ic<f64>, en: &Encoded<f64>| {
            let (a, b) = (Classes::of(&en.canonical.ic), Classes::of(&d(en.z.z)));
            let k = tol().zero_class;
            (banded(a.lz, a.lz_scale, k) != banded(b.lz, b.lz_scale, k)
                || banded(a.e, a.e_scale, k) != banded(b.e, b.e_scale, k))
            .then_some(Class::Rotation)
        })
    );
}

/// Checks the table end to end at the zero-class band `band`: lookup refuses each row whose clamp changes a class,
/// naming it and the clamped controls, and locks every other, clamped.
fn check_clamp_verdicts(band: f64) {
    let t = Tolerances {
        zero_class: band,
        ..tol()
    };
    for (what, x, bits, want) in table() {
        let got = lookup::<Defaults, _, _>(&latent_chart(), &Exact::Physical(x), phys, &t);
        match want {
            Some(class) => assert_eq!(
                got.err(),
                Some(Rejected {
                    layer: Layer::Hypercube,
                    failed: Failed::Clamp {
                        controls: bits,
                        class
                    }
                }),
                "{what}: the clamp's verdict"
            ),
            None => assert_eq!(
                got.map(|l| l.notices.moved.controls).ok(),
                Some(bits),
                "{what}: the clamp's verdict"
            ),
        }
    }
}

#[test]
fn lookup_validation_ladder_clamp_verdicts() {
    check_clamp_verdicts(tol().zero_class);
}

negative_control!(
    lookup_validation_ladder_clamp_verdicts,
    "a band of the whole scale reads every move as rounding",
    expected = "the clamp's verdict",
    check_clamp_verdicts(1.0)
);

/// Checks [`after`] at the register's band `b`, `out` past it: a constant in class 0 takes the move alone at the move's
/// own scale, however large the state's; any other takes its value on the clamped parameters at that value's scale;
/// and a move within its own band leaves class 0 as it was.
fn check_after(out: f64) {
    let b = tol().zero_class;
    let at = |lz: f64, lz_scale: f64, e: f64, e_scale: f64| Classes {
        lz,
        lz_scale,
        e,
        e_scale,
    };
    let moves = |lz: f64, lz_scale: f64, e: f64, e_scale: f64| Moves {
        lz,
        lz_scale,
        e,
        e_scale,
        lz_after: 7.0,
        lz_after_scale: 8.0,
        e_after: -0.75,
        e_after_scale: 1.5,
    };
    let big = at(1e-6, 1e12, -1.0, 1.0);
    let small = moves(out * 1e-9, 1e-9, 0.25, 0.5);
    assert_eq!(
        after(&big, &small, b),
        at(out * 1e-9, 1e-9, -0.75, 1.5),
        "class 0 takes the move alone, a sign class its value after"
    );
    assert_eq!(
        changed(&big, &after(&big, &small, b), b),
        Some(Class::Rotation),
        "a move far below the state's band is read at its own scale"
    );
    let within = moves(b * 1e-9, 1e-9, 0.0, 0.0);
    assert_eq!(
        changed(&big, &after(&big, &within, b), b),
        None,
        "a move within its own band is no move"
    );
    let zero_e = at(1.0, 1.0, 0.0, 1.0);
    assert_eq!(
        after(&zero_e, &moves(0.5, 0.5, -out, 1.0), b),
        at(7.0, 8.0, -out, 1.0)
    );
}

#[test]
fn lookup_validation_ladder_after() {
    check_after(f64::from_bits(tol().zero_class.to_bits() + 1));
}

negative_control!(
    lookup_validation_ladder_after,
    "a move on its band's edge is class 0, so it changes no class",
    expected = "a move far below the state's band",
    check_after(tol().zero_class)
);

// ── REQ-ENC-019: coincident bodies ─────────────────────────────────────────────────────────────────────────────────

/// Entries whose controls clamp: latent `z` on `[−3, 3]⁸` with one control, or both mass controls, pushed to `±20`,
/// each entered under a gauge element with an offset, a boost, a rotation and a scale. `z_β` has no clamp, so the
/// entries that pushed it are drawn and dropped.
fn clamped_entries(n: usize) -> Vec<Ic<f64>> {
    use validation::decode_f32_eps::SplitMix;
    use validation::gauge::{uniform, Gauge};
    let mut rng = SplitMix::new(38);
    (0..n)
        .filter_map(|k| {
            let mut z: [f64; 8] = std::array::from_fn(|_| uniform(&mut rng, -3.0, 3.0));
            let push = if k % 2 == 0 { -20.0 } else { 20.0 };
            let c = (k / 2) % 9;
            match c {
                8 => {
                    z[6] = push;
                    z[7] = -push;
                }
                c => z[c] = push,
            }
            let g = Gauge {
                a: [uniform(&mut rng, -4.0, 4.0), uniform(&mut rng, -4.0, 4.0)],
                u: [uniform(&mut rng, -2.0, 2.0), uniform(&mut rng, -2.0, 2.0)],
                theta: uniform(&mut rng, 0.0, 6.0),
                s: uniform(&mut rng, 0.5, 2.0),
                mirror: false,
            };
            (c != 1).then(|| g.act(&d(z)))
        })
        .collect()
}

/// Checks [`moves`] against the decode: on each clamped entry, `ΔL_z` and `ΔE` are the decoded clamped state's
/// `L_z` and `E` less the canonical state's, and the values after are the decoded clamped state's, each within the
/// rounding of the two states (64 `ε` of their scales) and `sign` times the move. `sign` is 1; the control's is −1.
fn check_moves(sign: f64) {
    let mut seen = 0_u32;
    for x in clamped_entries(720) {
        let en = e(&x);
        if en.blocks.clamped == 0 {
            continue;
        }
        seen |= en.blocks.clamped;
        let ext = Extents::entered(&x, en.canonical.lambda);
        let m = moves::<Defaults>(&en, &en.z.z, &ext);
        let before = Classes::within(&en.canonical.ic, &ext);
        let after = Classes::of(&d(en.z.z));
        let near = |got: f64, want: f64, scales: f64| {
            (got - want).abs() <= 64.0 * f64::EPSILON * scales + 1e-6 * want.abs()
        };
        let (lz, e_) = (after.lz - before.lz, after.e - before.e);
        let (sl, se) = (
            before.lz_scale + after.lz_scale,
            before.e_scale + after.e_scale,
        );
        assert!(
            near(m.lz, sign * lz, sl),
            "ΔL_z: {} against {lz}, {x:?}",
            m.lz
        );
        assert!(near(m.e, sign * e_, se), "ΔE: {} against {e_}, {x:?}", m.e);
        assert!(
            near(m.lz_after, after.lz, sl),
            "L_z after: {} against {}, {x:?}",
            m.lz_after,
            after.lz
        );
        assert!(
            near(m.e_after, after.e, se),
            "E after: {} against {}, {x:?}",
            m.e_after,
            after.e
        );
    }
    // Every control but `z_β`, which has no clamp (R-898). Was: all eight.
    assert_eq!(
        seen & 0b1111_1111,
        0b1111_1101,
        "every control clamps somewhere"
    );
}

#[test]
fn lookup_validation_ladder_moves() {
    check_moves(1.0);
}

negative_control!(
    lookup_validation_ladder_moves,
    "a move of the wrong sign is not the decode's",
    expected = "ΔL_z",
    check_moves(-1.0)
);

/// The rounding bounds of the first 16 [`clamped_entries`] (of 18 drawn; `z_β`'s two dropped), each control
/// but `z_β` clamped at either end and the masses together: `ΔL_z`'s, `ΔE`'s, `L_z`'s after and `E`'s after ([`Moves`]), and `L_z`'s and `E`'s on the canonical state
/// ([`Classes::within`]), the contract's first-order bounds (§ "The zero class in floating point", § "The class a
/// clamp moves") as computed when TASK-M2-19 set `zero_class`, pinned so that a change to a bound is a change to the
/// band's calibration (REQ-ENC-037).
const BOUNDS: [[f64; 6]; 16] = [
    [
        68954.71662753588,
        138.42745462300934,
        79209.44499337254,
        2538976.665350394,
        13377.459803890088,
        1080389.8066814484,
    ],
    [
        93743.38424742519,
        928227703723660.4,
        887971086462.7773,
        43637913820508.86,
        6970.606932837676,
        1525568683948211.0,
    ],
    [
        0.0,
        7605.992475187082,
        141.34491546781334,
        8556.323709724413,
        54.42680373302016,
        3419.7516482756682,
    ],
    [
        0.0,
        4108.717575771337,
        500.8375769009778,
        10926.281206578758,
        331.253633555968,
        5205.993002082288,
    ],
    [
        16.031287886701538,
        1224.6767041268438,
        153.35546745106754,
        3412.130672199508,
        102.40024807712007,
        964.3533823017466,
    ],
    [
        104.383917991644,
        6493.127510173619,
        721.2982538600738,
        9781.136760690262,
        251.7951233385615,
        3824.2603041906086,
    ],
    [
        3.4954640918842848,
        265.5668198624134,
        230.18507077937167,
        2693.2730536438967,
        154.96785740945887,
        794.3160974786484,
    ],
    [
        14.057425701135834,
        273.00254963631727,
        655.5679643334066,
        16109.83712236465,
        396.19257106774535,
        4439.437135793743,
    ],
    [
        42.793687557520904,
        287.83649601702047,
        680.3509411430879,
        18916.51003289431,
        452.9614001272578,
        4900.222587453338,
    ],
    [
        120.46261932384787,
        7270.49638994063,
        676.0253351880986,
        27766.43723168968,
        546.6808836143807,
        11520.036984949185,
    ],
    [
        144.43574574143292,
        17271.168769238484,
        32062.621301839466,
        4455906.447998778,
        15111.577135124448,
        816358.0306864738,
    ],
    [
        55.125920617232204,
        66505.26726462944,
        31567.840938477035,
        7973656.986423866,
        22125.820446403835,
        3181486.7665607682,
    ],
    [
        73.10099281561939,
        69331.38560331186,
        46718.90345137634,
        11507630.419371065,
        27687.784102495854,
        4022261.753789411,
    ],
    [
        190.66769705236908,
        52899.29909821964,
        12471.794305334135,
        3133925.008256568,
        15215.394464178256,
        1402887.5279827835,
    ],
    [
        107.35926106526784,
        149803.62237851668,
        7459.757468887375,
        6653999.832111847,
        7679.151212201634,
        2627180.000864445,
    ],
    [
        241.20370509273727,
        123584.92724665235,
        34966.144987056614,
        14507293.325342895,
        24199.228861969117,
        6099199.373109069,
    ],
];

/// Checks the bounds against [`BOUNDS`] to 1e-9 relative, the entries' extents read through `extents`.
fn check_bounds(extents: impl Fn(&Ic<f64>, f64) -> Extents) {
    let entries = clamped_entries(18);
    assert_eq!(entries.len(), BOUNDS.len(), "the entries");
    for (k, (x, want)) in entries.iter().zip(BOUNDS).enumerate() {
        let en = e(x);
        let ext = extents(x, en.canonical.lambda);
        let m = moves::<Defaults>(&en, &en.z.z, &ext);
        let c = Classes::within(&en.canonical.ic, &ext);
        let got = [
            m.lz_scale,
            m.e_scale,
            m.lz_after_scale,
            m.e_after_scale,
            c.lz_scale,
            c.e_scale,
        ];
        for (n, (g, w)) in got.iter().zip(want).enumerate() {
            assert!(
                (g - w).abs() <= 1e-9 * w.abs(),
                "entry {k}, bound {n}: the scale {g:e} is not the pinned {w:e}"
            );
        }
    }
}

#[test]
fn lookup_validation_ladder_bounds() {
    check_bounds(Extents::entered);
}

negative_control!(
    lookup_validation_ladder_bounds,
    "bounds that leave out the entered extents are not the contract's",
    expected = "the scale",
    check_bounds(|_: &Ic<f64>, _: f64| Extents::default())
);

/// Body 2 at the inner pair's centre of mass, `λ = 0`, so `α = 0` and `b = 0` exactly, and `α` clamps.
fn at_pole() -> Ic<f64> {
    Ic {
        m: [0.25, 0.25, 0.5],
        r: [[-1.0, 0.0], [1.0, 0.0], [0.0, 0.0]],
        p: [[0.0, -0.5], [0.0, 0.5], [0.0, 0.0]],
    }
}

/// Checks that [`moves`] bounds every move at [`at_pole`] with a finite scale, the entry's extents read through
/// `extents`: `β`'s rounding has no `R/b` term at `b = 0`, the frame's direction being `ρ`'s alone.
fn check_pole(extents: impl Fn(&Ic<f64>, f64) -> Extents) {
    let x = at_pole();
    let en = e(&x);
    assert_eq!(en.blocks.clamped & 1, 1, "α clamps");
    let m = moves::<Defaults>(&en, &en.z.z, &extents(&x, en.canonical.lambda));
    for (what, v) in [
        ("ΔL_z", m.lz_scale),
        ("ΔE", m.e_scale),
        ("L_z after", m.lz_after_scale),
        ("E after", m.e_after_scale),
    ] {
        assert!(v.is_finite(), "{what}'s scale is not finite: {v}");
    }
}

#[test]
fn lookup_validation_ladder_moves_at_pole() {
    check_pole(Extents::entered);
}

negative_control!(
    lookup_validation_ladder_moves_at_pole,
    "an entry rounded without bound has no finite bound on its moves",
    expected = "not finite",
    check_pole(|_: &Ic<f64>, _: f64| Extents {
        r: f64::INFINITY,
        p: 0.0,
    })
);

/// States with body 2 at the inner pair's centre of mass, `λ = 0`, so `α = 0` and `β` undefined, `α` clamping, and
/// `L_z = 0` (`q₁ = 0`), with the verdict the interim pole rule gives each (§ "The class a clamp moves", "At the
/// `α = 0` pole"; RQ-565): `p_λ ≠ 0` is rejected, `p_λ = 0` accepted.
fn poles() -> [(&'static str, Ic<f64>, Option<Class>); 4] {
    let euler = |p: [[f64; 2]; 3]| Ic {
        m: [0.25, 0.25, 0.5],
        r: [[-1.0, 0.0], [1.0, 0.0], [0.0, 0.0]],
        p,
    };
    [
        (
            "equal masses, kick across the line",
            euler([[0.0, -0.25], [0.0, -0.25], [0.0, 0.5]]),
            Some(Class::Rotation),
        ),
        (
            "equal masses, kick along the line",
            euler([[-0.25, 0.0], [-0.25, 0.0], [0.5, 0.0]]),
            Some(Class::Rotation),
        ),
        (
            "masses 0.2, 0.3, 0.5, kick across the line",
            Ic {
                m: [0.2, 0.3, 0.5],
                r: [[-0.6, 0.0], [0.4, 0.0], [0.0, 0.0]],
                p: [[0.0, -0.2], [0.0, -0.3], [0.0, 0.5]],
            },
            Some(Class::Rotation),
        ),
        ("equal masses at rest", euler([[0.0; 2]; 3]), None),
    ]
}

/// The verdict lookup gives `x` on the latent chart: `None` where it locks, the class where layer 1 rejects it.
fn verdict(x: &Ic<f64>) -> Option<Class> {
    match lookup::<Defaults, _, _>(&latent_chart(), &Exact::Physical(*x), phys, &tol()) {
        Ok(_) => None,
        Err(Rejected {
            layer: Layer::Hypercube,
            failed: Failed::Clamp { class, .. },
        }) => Some(class),
        Err(other) => panic!("not a layer-1 verdict: {other:?}"),
    }
}

/// Checks that each of [`poles`] gets its one verdict, read by `read`, over 64 gauge images, rotated, offset,
/// scaled by `2^[−3, 3]`, boosted on odd images and mirrored on every other pair, among them images where `C` lands
/// with `λ̃ = 0` exactly (`β` the defined 0) and images where it lands on rounding.
fn check_poles(read: impl Fn(&Ic<f64>) -> Option<Class>) {
    for (what, x, want) in poles() {
        let (mut exact, mut rounded) = (0, 0);
        for k in 0..64 {
            let g = validation::gauge::Gauge {
                a: [0.3 * (k % 5) as f64, -0.7],
                u: if k % 2 == 1 { [0.5, -0.25] } else { [0.0; 2] },
                theta: 0.37 * k as f64,
                s: ((k % 7) as f64 - 3.0).exp2(),
                mirror: k % 4 >= 2,
            }
            .act(&x);
            let en = e(&g);
            assert_eq!(en.blocks.clamped & 1, 1, "{what}, image {k}: α clamps");
            // On `λ̃_y = 0`, `β` exactly 0 or `π̂` by its selects, the defined 0 at `λ̃ = 0` among them;
            // `periodic_beta` has no clamp.
            // `β` itself, not `z_β`, which is `β − π/2` under the offset link.
            let beta = en.blocks.beta;
            if beta == 0.0 || beta == std::f64::consts::PI {
                exact += 1;
            } else {
                rounded += 1;
            }
            assert_eq!(
                read(&g),
                want,
                "{what}, image {k}: one verdict in every gauge"
            );
        }
        assert!(
            exact > 0 && rounded > 0,
            "{what}: images on λ̃ = 0 ({exact}) and on rounding ({rounded})"
        );
    }
}

#[test]
fn lookup_validation_ladder_pole() {
    check_poles(verdict);
}

negative_control!(
    lookup_validation_ladder_pole,
    "reading β at the pole as defined where λ̃ = 0 exactly, and as rounding elsewhere, splits the verdict",
    expected = "one verdict in every gauge",
    check_poles(|x: &Ic<f64>| {
        let en = e(x);
        let ext = Extents::entered(x, en.canonical.lambda);
        let before = Classes::within(&en.canonical.ic, &ext);
        let band = tol().zero_class;
        changed(
            &before,
            &after(&before, &engine::lookup::moves_within::<Defaults>(&en, &en.z.z, &ext, 0.0), band),
            band,
        )
    })
);

/// A state's Jacobi readings: `a = ‖ρ‖`, `b = ‖λ‖`, `A = ρ × p_ρ`, `‖p_λ‖`, the masses and `K`, with
/// `p_ρ = w₀p₁ − w₁p₀` and `p_λ = p₂`.
fn jacobi(x: &Ic<f64>) -> (f64, f64, f64, f64, [f64; 3], f64) {
    let m01 = x.m[0] + x.m[1];
    let (w0, w1) = (x.m[0] / m01, x.m[1] / m01);
    let rho = [x.r[1][0] - x.r[0][0], x.r[1][1] - x.r[0][1]];
    let lam: [f64; 2] = std::array::from_fn(|k| x.r[2][k] - w0 * x.r[0][k] - w1 * x.r[1][k]);
    let p_rho: [f64; 2] = std::array::from_fn(|k| w0 * x.p[1][k] - w1 * x.p[0][k]);
    let kinetic = (0..3)
        .map(|i| (x.p[i][0].powi(2) + x.p[i][1].powi(2)) / (2.0 * x.m[i]))
        .sum();
    (
        rho[0].hypot(rho[1]),
        lam[0].hypot(lam[1]),
        rho[0] * p_rho[1] - rho[1] * p_rho[0],
        x.p[2][0].hypot(x.p[2][1]),
        x.m,
        kinetic,
    )
}

/// Pole starts for the moves' values: body 2 at the inner pair's centre of mass, `q₁ = ±0.1` so `A` of either sign,
/// a bound start and an unbound one, and one with `m₂ = 0.01`, inside the mass clamps, so that `b'/a'` is near 10⁻⁵
/// and `E`'s range over `β'` resolves above rounding, its inner masses `(1 − m₂)(1 ± δ)/2` with `δ = 1.4·10⁻⁵`, which
/// puts `r₀₂' = r₁₂'` at `cos β'` near 0.9.
fn pole_moves() -> Vec<Ic<f64>> {
    let at = |m: [f64; 3], p2: [f64; 2], k: f64| {
        let (w0, w1) = (m[0] / (m[0] + m[1]), m[1] / (m[0] + m[1]));
        Ic {
            m,
            r: [[-w1, 0.0], [w0, 0.0], [0.0, 0.0]],
            p: [
                [-w0 * p2[0], -w0 * p2[1] - k],
                [-w1 * p2[0], -w1 * p2[1] + k],
                p2,
            ],
        }
    };
    let (small, delta) = (0.01, 1.4e-5);
    let inner = (1.0 - small) / 2.0;
    vec![
        at([0.25, 0.25, 0.5], [0.3, 0.5], 0.1),
        at([0.25, 0.25, 0.5], [0.3, 0.5], -0.1),
        at([0.25, 0.25, 0.5], [3.0, 5.0], 0.1),
        at(
            [inner * (1.0 + delta), inner * (1.0 - delta), small],
            [3e-3, 5e-3],
            0.1,
        ),
    ]
}

/// Checks [`moves`] at the pole against the worst case the contract gives (§ "The class a clamp moves", "At the
/// `α = 0` pole"), read from the canonical state and the decoded clamped state, on [`pole_moves`] in 8 gauge images
/// each (rotated, mirrored on odd images), `sign` times each value; and, where `ΔA = 0` exactly (the equal-mass start
/// with `q₁ = 0`, ungauged), that the move is `+b'·‖p_λ'‖`. `sign` is 1; the control's is −1.
fn check_pole_moves(sign: f64) {
    let eps = 64.0 * f64::EPSILON;
    for (n, x) in pole_moves().iter().enumerate() {
        for k in 0..8 {
            let g = validation::gauge::Gauge {
                a: [0.0; 2],
                u: [0.0; 2],
                theta: 0.37 * k as f64,
                s: 1.0,
                mirror: k % 2 == 1,
            }
            .act(x);
            let en = e(&g);
            let ext = Extents::entered(&g, en.canonical.lambda);
            let m = moves::<Defaults>(&en, &en.z.z, &ext);
            let before = Classes::within(&en.canonical.ic, &ext);
            let (_, _, a0, _, _, _) = jacobi(&en.canonical.ic);
            let y = d(en.z.z);
            let (a, b, a1, p, ms, kinetic) = jacobi(&y);
            let what = format!("pole start {n}, image {k}");
            let da = a1 - a0;
            let lz = da + da.signum() * b * p;
            let lz_after = a1 - before.lz.signum() * b * p;
            let tl = eps * (m.lz_scale + before.lz_scale);
            assert!(
                (m.lz - sign * lz).abs() <= tl,
                "{what}: ΔL_z at the pole {} against {lz}",
                m.lz
            );
            assert!(
                (m.lz_after - lz_after).abs() <= eps * (m.lz_after_scale + before.lz_scale),
                "{what}: L_z after at the pole {} against {lz_after}",
                m.lz_after
            );
            let m01 = ms[0] + ms[1];
            let (w0, w1) = (ms[0] / m01, ms[1] / m01);
            let energy = |c: f64| {
                let r02 = (b * b + w1 * w1 * a * a + 2.0 * a * b * w1 * c).sqrt();
                let r12 = (b * b + w0 * w0 * a * a - 2.0 * a * b * w0 * c).sqrt();
                kinetic - (ms[0] * ms[1] / a + ms[0] * ms[2] / r02 + ms[1] * ms[2] / r12)
            };
            let even = (w0 - w1) * a / (2.0 * b);
            let mut range = vec![energy(1.0), energy(-1.0)];
            if even.abs() <= 1.0 {
                range.push(energy(even));
            }
            if n == 3 {
                assert!(range.len() == 3, "{what}: r₀₂' = r₁₂' at cos β' = {even}");
            }
            let e0 = before.e;
            let de = range.iter().map(|v| v - e0).fold(0.0_f64, |acc, v| {
                if v.abs() > acc.abs() {
                    v
                } else {
                    acc
                }
            });
            let e_after = if e0 > 0.0 {
                range.iter().cloned().fold(f64::INFINITY, f64::min)
            } else {
                range.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
            };
            let te = eps * (m.e_scale + before.e_scale);
            assert!(
                (m.e - sign * de).abs() <= te,
                "{what}: ΔE at the pole {} against {de}",
                m.e
            );
            assert!(
                (m.e_after - e_after).abs() <= eps * (m.e_after_scale + before.e_scale),
                "{what}: E after at the pole {} against {e_after}",
                m.e_after
            );
        }
    }
    let x = poles()[0].1;
    let en = e(&x);
    let m = moves::<Defaults>(&en, &en.z.z, &Extents::entered(&x, en.canonical.lambda));
    let (_, b, _, p, _, _) = jacobi(&d(en.z.z));
    assert!(
        (m.lz - sign * b * p).abs() <= 64.0 * f64::EPSILON * m.lz_scale,
        "ΔL_z at the pole where ΔA = 0: {} against +{}",
        m.lz,
        b * p
    );
    assert!(
        (m.lz_after - b * p).abs() <= 64.0 * f64::EPSILON * m.lz_after_scale,
        "L_z after at the pole from L_z = 0, the largest: {} against +{}",
        m.lz_after,
        b * p
    );
}

#[test]
fn lookup_validation_ladder_pole_moves() {
    check_pole_moves(1.0);
}

negative_control!(
    lookup_validation_ladder_pole_moves,
    "a move of the wrong sign is not the worst case",
    expected = "at the pole",
    check_pole_moves(-1.0)
);

/// `generic()` with the bodies `group` made to coincide, at body `group[0]`'s position, momenta scaled by `p`, in a
/// gauge.
fn coincident(group: &[usize], p: f64) -> Ic<f64> {
    let mut x = generic();
    for &j in &group[1..] {
        x.r[j] = x.r[group[0]];
    }
    x.p = x.p.map(|v| [p * v[0], p * v[1]]);
    gauge(&x, 1.1, [0.4, 2.0])
}

/// Checks R-13 as R-1019 reads it for the bodies `group` made to coincide: the coincident inner pair, `[0, 1]`, and all
/// three, `[0, 1, 2]`: the lookup locks it, clamped, never refused, the inner pair's flag raised.
fn check_coincident(groups: &[&[usize]]) {
    for group in groups {
        for p in [0.0, 1.0, 3.0] {
            let lock = exact(&latent_chart(), Exact::Physical(coincident(group, p)))
                .unwrap_or_else(|r| panic!("bodies {group:?} coincident are refused: {r}"));
            assert!(
                lock.notices.lookup_clamped(),
                "bodies {group:?} coincident are not clamped"
            );
            assert!(
                lock.notices.moved.coincident,
                "bodies {group:?}: the inner pair's flag"
            );
        }
    }
}

#[test]
fn lookup_coincident_clamped() {
    check_coincident(&[&[0, 1], &[0, 1, 2]]);
}

negative_control!(
    lookup_coincident_clamped,
    "bodies apart are not clamped",
    expected = "are not clamped",
    check_coincident(&[&[0]])
);

/// Checks R-1019's coincident outer pair, bodies `(i, j)` with `j = 2`: a representable `t = 0` collision state, the
/// lookup locks it unrefused and unclamped, no coincidence flag raised, and the locked state's pair within `r_coll`
/// (10⁻³ by default; integrator_contract Part 7), fenced by the collision detector, not by a flag (REQ-ENC-019).
fn check_outer_coincident(pairs: &[(usize, usize)]) {
    for &(i, j) in pairs {
        for p in [0.0, 1.0, 3.0] {
            let lock = exact(&latent_chart(), Exact::Physical(coincident(&[i, j], p)))
                .unwrap_or_else(|r| panic!("bodies {i} and {j} coincident are refused: {r}"));
            assert!(
                !lock.notices.lookup_clamped(),
                "bodies {i} and {j} coincident are clamped"
            );
            assert!(
                !lock.notices.moved.coincident,
                "bodies {i} and {j}: the inner pair's flag"
            );
            let y = d(lock.z);
            let gap = (y.r[j][0] - y.r[i][0]).hypot(y.r[j][1] - y.r[i][1]);
            assert!(
                gap < 1e-3,
                "the locked pair {i}, {j} is {gap} apart, not within r_coll"
            );
        }
    }
}

#[test]
fn lookup_coincident_outer_pair_unclamped() {
    check_outer_coincident(&[(0, 2), (1, 2)]);
}

negative_control!(
    lookup_coincident_outer_pair_unclamped,
    "the inner pair coincident is clamped, not a representable state",
    expected = "coincident are clamped",
    check_outer_coincident(&[(0, 1)])
);

/// Checks bodies within `r_coll` (10⁻³ by default; integrator_contract Part 7): a pair `sep` apart at `I ≈ 1` locks,
/// unrefused and unclamped, and its lock's pair is still within `r_coll`.
fn check_within(sep: f64) {
    let h = (4.5f64).sqrt();
    let x = Ic {
        m: [1.0 / 3.0; 3],
        r: [[-sep / 2.0, 0.0], [sep / 2.0, 0.0], [0.0, h]],
        p: [[0.1, -0.2], [-0.3, 0.1], [0.2, 0.1]],
    };
    let lock =
        exact(&latent_chart(), Exact::Physical(x)).expect("bodies within r_coll are refused");
    let y = d(lock.z);
    let gap = (y.r[1][0] - y.r[0][0]).hypot(y.r[1][1] - y.r[0][1]);
    assert!(
        gap < 1e-3,
        "the locked pair is {gap} apart, not within r_coll"
    );
    assert!(
        !lock.notices.lookup_clamped(),
        "bodies {sep} apart are clamped"
    );
}

#[test]
fn lookup_coincident_within_r_coll() {
    check_within(5e-4);
}

negative_control!(
    lookup_coincident_within_r_coll,
    "a pair 0.1 apart is not within r_coll",
    expected = "not within r_coll",
    check_within(0.1)
);

// ── latent_plane_lift (TASK-M2-57; dd_decoder § 3.2, "Stored reduced or unreduced"; physics review 5907871580 of PR
// #533, P8) ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The oblique latent plane `z₀ + u·q₁ + v·q₂`, `z₀ = 0`, `q₁ = 4e_β + 4e_q0`, `q₂ = e_q1`.
fn oblique_beta_plane() -> Latent<f64> {
    let mut q1 = [0.0; 8];
    q1[1] = 4.0;
    q1[2] = 4.0;
    Latent {
        z0: [0.0; 8],
        q1,
        q2: unit(3),
    }
}

/// The bounds written before the test ran (R-649): `|u − 1| ≤ 10⁻¹⁰` and `|v| ≤ 10⁻¹⁰`, against `E∘D`'s recovery at
/// f64 of about `10⁻¹³` in the ball and the `q` link's `1/(σ(1 − σ)) ≈ 57` at `z_q0 = 4`.
fn check_on_plane(u: f64, v: f64) {
    assert!(
        (u - 1.0).abs() <= 1e-10 && v.abs() <= 1e-10,
        "the state at u = 1, v = 0 lands at u = {u}, v = {v}: |u − 1| or |v| above 10⁻¹⁰"
    );
}

/// The state whose encode is the plane's point at `u = 1, v = 0`: `z_β = z_q0 = 4`, every other component 0.
fn on_plane_state() -> Ic<f64> {
    let mut z = [0.0; 8];
    z[1] = 4.0;
    z[2] = 4.0;
    d(z)
}

#[test]
fn latent_plane_lift() {
    let lock = exact(&oblique_beta_plane(), Exact::Physical(on_plane_state())).expect("refused");
    let Landing::Chart { u, v } = lock.landing else {
        panic!("the state on the plane lands in latent z, not on the chart");
    };
    // The chart's `(u, v)` is `((a + 1)/2, (b + 1)/2)` of the plane's `z₀ + a·q₁ + b·q₂`.
    check_on_plane(2.0 * u - 1.0, 2.0 * v - 1.0);
}

negative_control!(
    latent_plane_lift,
    "the lift nearest the centre, z_β = 4 − 2π, leaves the plane: its residual nonzero and its u = 1 − π/4",
    expected = "|u − 1| or |v| above 10⁻¹⁰",
    {
        let plane = oblique_beta_plane();
        let mut dz = e(&on_plane_state()).z.z;
        dz[1] = kernel::encode::by_kind::nearest_lift(dz[1], 0.0);
        assert!((dz[1] - (4.0 - std::f64::consts::TAU)).abs() < 1e-9, "the nearest lift is {}", dz[1]);
        let (a, b) = kernel::encode::by_kind::plane(&dz, &plane.q1, &plane.q2).expect("independent");
        let r: f64 = (0..8)
            .map(|i| dz[i] - a * plane.q1[i] - b * plane.q2[i])
            .map(|x| x * x)
            .sum();
        assert!(r > 1.0, "the nearest lift's residual is {r}, not off the plane");
        assert!((a - (1.0 - std::f64::consts::FRAC_PI_4)).abs() < 1e-9, "its u is {a}");
        check_on_plane(a, b);
    }
);

// ── The landing lift at t = 0: a pixel's system lands on that pixel, at any period ───────────────────────────────────

/// The plane `z_α × z_β`, `z = (2u − 1)·e_α + (2v − 1)·π·e_β`: one period of `z_β` per unit of `v`.
fn alpha_beta_plane() -> Latent<f64> {
    let mut q2 = [0.0; 8];
    q2[1] = std::f64::consts::PI;
    Latent {
        z0: [0.0; 8],
        q1: unit(0),
        q2,
    }
}

/// Where a state lands: the plane, `E(x)` and the pixel it came from.
type Lands = dyn Fn(&Latent<f64>, &Encoded<f64>, [f64; 2]) -> [Coord<f64>; 2];

/// Every pixel of `v ∈ (−2.5, 2.5)` (five periods), decoded and its state encoded with no time between: where it lands
/// is `land(plane, E(x), (u, v))`; the criterion, written before the run: within `10⁻⁹` of `(u, v)` at every pixel.
fn check_lands_on_itself(land: &Lands) {
    let plane = alpha_beta_plane();
    let mut worst = 0.0f64;
    for iu in 0..3 {
        let u = 0.25 + 0.25 * f64::from(iu);
        for iv in 0..40 {
            let v = -2.5 + (f64::from(iv) + 0.5) / 8.0;
            let z: [f64; 8] = std::array::from_fn(|i| {
                (2.0 * u - 1.0) * plane.q1[i] + (2.0 * v - 1.0) * plane.q2[i]
            });
            let enc = e(&d(z));
            let [Coord::At(a), Coord::At(b)] = land(&plane, &enc, [u, v]) else {
                panic!("pixel ({u}, {v}) is not placed");
            };
            worst = worst.max((a - u).abs()).max((b - v).abs());
            assert!(
                (a - u).abs() <= 1e-9 && (b - v).abs() <= 1e-9,
                "self-landing: the pixel ({u}, {v}) lands at ({a}, {b})"
            );
        }
    }
    println!("self-landing: worst |landing − pixel| = {worst:e}");
}

#[test]
fn landing_lift_returns_a_pixel_to_itself_on_every_period() {
    check_lands_on_itself(&|plane, enc, near| plane.coords_near::<Defaults, f64>(enc, near));
}

negative_control!(
    landing_lift_returns_a_pixel_to_itself_on_every_period,
    "the lift nearest the plane's centre, which puts every pixel on the middle period",
    expected = "self-landing:",
    check_lands_on_itself(&|plane, enc, _| plane.coords::<Defaults, f64>(enc))
);

/// Lookup forms and the validation ladder, with random and fixed inputs.
mod lookup_ladder {
    use engine::lookup::{
        after, changed, lookup, lookup_partial, moves, residuals, sanity, Class, Classes, Exact,
        Extents, Failed, Layer, Locked, Moves, Partial, Rejected, Tolerances,
    };
    use kernel::chart::{Burrau, Constraint, Latent};
    use kernel::decode::{self, Ic};
    use kernel::encode::by_kind::Landing;
    use kernel::encode::encode;
    use kernel::generated::links::Defaults;
    use ledger::constants::{DECODE_SANITY, EPS_PHYS, ZERO_CLASS};
    use validation::negative_control;
    use validation::roundtrip::{charts, phys};

    type Outcome = Result<Locked, Rejected>;

    /// `q_max`, settled (inverse_encode_contract Part 3), the default link parameter.
    const Q_MAX: f64 = 2.0;
    /// `ε_q`, the momentum clamp (Part 3 quotes `ε_z = 10⁻⁶` for `s`, and the momentum clamp is the same interval).
    const EPS_Q: f64 = 1e-6;

    /// The curve tolerance proposes, `k = 128` at f64; only the Burrau chart reads it.
    fn tol() -> Tolerances {
        Tolerances::register(128.0 * f64::EPSILON)
    }

    fn exact<C: kernel::encode::by_kind::ByKind<Param = f64>>(chart: &C, entry: Exact) -> Outcome {
        lookup::<Defaults, C, _>(chart, &entry, phys, &tol())
    }

    fn partial<C: engine::lookup::Fill<Param = f64>>(
        chart: &C,
        p: Partial,
        nu: Option<f64>,
    ) -> Outcome {
        lookup_partial::<Defaults, C, _>(chart, &p, nu, phys, &tol())
    }

    fn latent() -> Latent<f64> {
        charts::latent::<f64>()
    }

    fn burrau() -> Burrau<f64> {
        charts::burrau_full::<f64>()
    }

    /// The free decode of `z`.
    fn d(z: [f64; 8]) -> Ic<f64> {
        decode::decode::<Defaults, f64>(&decode::Latent::new(z)).ic
    }

    /// The lock decoded as a pixel decodes it: its chart point on the chart, else its latent `z`.
    fn decoded<C: kernel::encode::by_kind::ByKind<Param = f64>>(
        chart: &C,
        lock: &Locked,
    ) -> Ic<f64> {
        match lock.landing {
            Landing::Chart { u, v } => chart.decode_at::<Defaults, f64>(u, v).ic,
            Landing::Latent => d(lock.z),
        }
    }

    /// `ε_phys`, the register's `k` times f64's epsilon.
    fn eps_phys() -> f64 {
        EPS_PHYS.number() * f64::EPSILON
    }

    fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
        (a[0] - b[0]).hypot(a[1] - b[1])
    }

    /// `L_z = Σ rᵢ × pᵢ`.
    fn lz(x: &Ic<f64>) -> f64 {
        (0..3)
            .map(|i| x.r[i][0] * x.p[i][1] - x.r[i][1] * x.p[i][0])
            .sum()
    }

    /// `E = Σ|pᵢ|²/2mᵢ − Σ mᵢmⱼ/rᵢⱼ` (`G = 1`).
    fn energy(x: &Ic<f64>) -> f64 {
        let k: f64 = (0..3)
            .map(|i| (x.p[i][0].powi(2) + x.p[i][1].powi(2)) / (2.0 * x.m[i]))
            .sum();
        let u: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| -x.m[i] * x.m[j] / dist(x.r[i], x.r[j]))
            .sum();
        k + u
    }

    /// The sums of the magnitudes of `E`'s and `L_z`'s terms, `K + |U|` and `Σ|rᵢ × pᵢ|`, each floored at 1.
    fn magnitude(x: &Ic<f64>) -> (f64, f64) {
        let k: f64 = (0..3)
            .map(|i| (x.p[i][0].powi(2) + x.p[i][1].powi(2)) / (2.0 * x.m[i]))
            .sum();
        let u: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| x.m[i] * x.m[j] / dist(x.r[i], x.r[j]))
            .sum();
        let l: f64 = (0..3)
            .map(|i| (x.r[i][0] * x.p[i][1]).abs() + (x.r[i][1] * x.p[i][0]).abs())
            .sum();
        ((k + u).max(1.0), l.max(1.0))
    }

    /// A small deterministic generator (SplitMix64), so the fuzzed points are fixed by their seed.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = self.0;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^ (x >> 31)
        }

        /// Uniform on `[lo, hi]`.
        fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
        }
    }

    // ── the exact forms ───────────────────────────────────────────────────────────────────────────────────

    /// The lock's decoded state is a Burrau system (chart_reference §4.1–4.2): the masses proportional to the sides
    /// `(a, b, c)` of the given triangle, each body opposite the side its mass is proportional to, at rest, and its CoM at
    /// the origin.
    fn check_burrau_state(x: &Ic<f64>, sides: [f64; 3], what: &str) {
        let tol = eps_phys();
        let total: f64 = sides.iter().sum();
        let mut got = x.m;
        got.sort_by(f64::total_cmp);
        let mut want = sides.map(|s| s / total);
        want.sort_by(f64::total_cmp);
        for k in 0..3 {
            assert!(
                (got[k] - want[k]).abs() <= tol,
                "{what}: the masses {:?} are not the sides' proportions {want:?}",
                x.m
            );
        }
        // Body i sits opposite the side joining the other two, whose length is proportional to mᵢ.
        let opposite = [
            dist(x.r[1], x.r[2]),
            dist(x.r[0], x.r[2]),
            dist(x.r[0], x.r[1]),
        ];
        let ratio = opposite[0] / x.m[0];
        for (i, (side, m)) in opposite.iter().zip(x.m).enumerate().skip(1) {
            assert!(
                (side / m / ratio - 1.0).abs() <= tol,
                "{what}: body {i}'s opposite side over its mass is {}, body 0's {ratio}",
                side / m
            );
        }
        assert!(
            x.p.iter().flatten().all(|&p| p.abs() <= tol),
            "{what}: the lock is not at rest: {:?}",
            x.p
        );
    }

    /// Each `(m, n)` of chart_reference §4.1's table, Euclid's triple and that triple times `k` lock the same Burrau system
    /// on the Burrau chart, no notice raised and no slice set.
    fn check_pythagorean(table: &[((u32, u32), [u64; 3])]) {
        let chart = burrau();
        for &((m, n), t) in table {
            let sides = t.map(|s| s as f64);
            let pair =
                exact(&chart, Exact::Pythagorean { m, n }).expect("a primitive pair is refused");
            check_burrau_state(&decoded(&chart, &pair), sides, &format!("({m}, {n})"));
            assert_eq!(pair.slice, None, "({m}, {n}): an exact entry sets a slice");
            assert!(!pair.notices.lookup_clamped(), "({m}, {n}) is clamped");
            for k in [1, 3] {
                let triple = exact(&chart, Exact::Triple(t.map(|s| s * k)))
                    .expect("a Pythagorean triple is refused");
                let (xp, xt) = (decoded(&chart, &pair), decoded(&chart, &triple));
                assert!(
                    phys(&xp, &xt) <= eps_phys(),
                    "({m}, {n}) and {k}·{t:?} lock different systems: {}",
                    phys(&xp, &xt)
                );
            }
        }
    }

    #[test]
    fn lookup_forms_pythagorean_and_triple_lock_burrau() {
        check_pythagorean(&[
            ((2, 1), [3, 4, 5]),
            ((3, 2), [5, 12, 13]),
            ((4, 1), [15, 8, 17]),
            ((4, 3), [7, 24, 25]),
        ]);
    }

    negative_control!(
        lookup_forms_pythagorean_and_triple_lock_burrau,
        "(3, 2)'s triple is (5, 12, 13); its lock checked against (3, 4, 5)'s sides must fail",
        expected = "are not the sides' proportions",
        check_pythagorean(&[((3, 2), [3, 4, 5])])
    );

    /// Each entry is refused before the ladder, naming what it fails: `(m, n)` not coprime with `m > n > 0` and `m − n`
    /// odd (chart_reference §4.1); sides that are no Pythagorean triple or have a zero side; a value not finite; a mass not
    /// positive (Part 6, "The physical form's masses").
    fn check_refused(entries: &[(Exact, Failed)]) {
        for &(entry, failed) in entries {
            let got = exact(&latent(), entry);
            assert_eq!(
                got.err(),
                Some(Rejected {
                    layer: Layer::Entry,
                    failed
                }),
                "{entry:?} is not refused as {failed:?}"
            );
        }
    }

    fn some_state() -> Ic<f64> {
        Ic {
            m: [0.4, 0.35, 0.25],
            r: [[-0.6, 0.1], [0.7, 0.3], [0.1, -0.8]],
            p: [[0.1, 0.2], [-0.3, 0.05], [0.2, -0.25]],
        }
    }

    #[test]
    fn lookup_forms_entries_refused() {
        let with = |f: &dyn Fn(&mut Ic<f64>)| {
            let mut x = some_state();
            f(&mut x);
            Exact::Physical(x)
        };
        check_refused(&[
            (Exact::Pythagorean { m: 1, n: 2 }, Failed::NotPrimitive),
            (Exact::Pythagorean { m: 3, n: 1 }, Failed::NotPrimitive),
            (Exact::Pythagorean { m: 4, n: 2 }, Failed::NotPrimitive),
            (Exact::Pythagorean { m: 2, n: 2 }, Failed::NotPrimitive),
            (Exact::Pythagorean { m: 1, n: 0 }, Failed::NotPrimitive),
            (Exact::Pythagorean { m: 0, n: 0 }, Failed::NotPrimitive),
            (Exact::Triple([3, 4, 6]), Failed::NotATriple),
            (Exact::Triple([0, 4, 4]), Failed::NotATriple),
            (Exact::Triple([4, 0, 4]), Failed::NotATriple),
            (
                Exact::Raw([0.0, 0.0, f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0]),
                Failed::NonFinite,
            ),
            (
                Exact::Raw([f64::INFINITY, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
                Failed::NonFinite,
            ),
            (with(&|x| x.r[2][1] = f64::INFINITY), Failed::NonFinite),
            (with(&|x| x.p[0][0] = f64::NAN), Failed::NonFinite),
            (with(&|x| x.m[1] = 0.0), Failed::MassNotPositive),
            (with(&|x| x.m[2] = -0.25), Failed::MassNotPositive),
        ]);
    }

    negative_control!(
        lookup_forms_entries_refused,
        "(2, 1) is a primitive pair, so a check expecting it refused must fail",
        expected = "is not refused as",
        check_refused(&[(Exact::Pythagorean { m: 2, n: 1 }, Failed::NotPrimitive)])
    );

    /// An entered raw `z` inside every clamp locks at that `z` bit for bit, with no notice and no slice; one control past
    /// its clamp is the only control moved, onto the clamp, every other kept bit for bit (§ "Layer 1's space and bounds").
    fn check_raw(past: f64) {
        let mut rng = Rng(0x5EED_0019);
        for _ in 0..64 {
            let z: [f64; 8] = std::array::from_fn(|_| rng.uniform(-4.0, 4.0));
            let lock = exact(&latent(), Exact::Raw(z)).expect("an interior raw z is refused");
            assert_eq!(
                lock.z.map(f64::to_bits),
                z.map(f64::to_bits),
                "an interior raw z is not locked bit for bit"
            );
            assert!(
                !lock.notices.lookup_clamped(),
                "an interior raw z is clamped"
            );
            assert_eq!(lock.slice, None, "an exact entry sets a slice");
            // z_q1 past its clamp: s = σ(z) above 1 − ε_q.
            let mut zc = z;
            zc[3] = past;
            let lock = exact(&latent(), Exact::Raw(zc)).expect("a clamped raw z is refused");
            assert_eq!(
                lock.notices.moved.controls,
                1 << 3,
                "z = {zc:?}: the moved controls are not z_q1 alone"
            );
            for k in (0..8).filter(|&k| k != 3) {
                assert_eq!(lock.z[k].to_bits(), zc[k].to_bits(), "control {k} moved");
            }
            let s = 1.0 / (1.0 + (-lock.z[3]).exp());
            assert!(
                ((1.0 - s) - EPS_Q).abs() <= 1e-3 * EPS_Q,
                "z_q1 is not on its clamp: 1 − s = {:e}",
                1.0 - s
            );
        }
    }

    #[test]
    fn lookup_forms_raw_kept_and_clamped() {
        // σ(30) = 1 − 9.4e-14, past the clamp's 1 − 10⁻⁶.
        check_raw(30.0);
    }

    negative_control!(
        lookup_forms_raw_kept_and_clamped,
        "z_q1 = 3 is inside its clamp, so nothing moves and the check that z_q1 moved must fail",
        expected = "the moved controls are not z_q1 alone",
        check_raw(3.0)
    );

    /// `g·x` under a translation, a boost, a rotation, a rescale and the full-state mirror (inverse_encode_contract
    /// Part 1's gauge group), in the mass unit `1/mass`: the masses times `mass` and, with `G = 1` and the length unit
    /// kept, the velocities times `√mass`, so the momenta times `mass^{3/2}` (Part 6, "The physical form's masses", the
    /// similarity T3 preserves the physics under), so every image is the same system.
    fn gauge(
        x: &Ic<f64>,
        shift: [f64; 2],
        boost: [f64; 2],
        angle: f64,
        (scale, mass): (f64, f64),
        mirror: bool,
    ) -> Ic<f64> {
        let (s, c) = angle.sin_cos();
        let f = |v: [f64; 2]| {
            let w = [c * v[0] - s * v[1], s * v[0] + c * v[1]];
            if mirror {
                [w[0], -w[1]]
            } else {
                w
            }
        };
        let carry = mass * mass.sqrt();
        Ic {
            m: x.m.map(|m| mass * m),
            r: x.r.map(|v| {
                let w = f(v);
                [scale * w[0] + shift[0], scale * w[1] + shift[1]]
            }),
            p: std::array::from_fn(|i| {
                let w = f(x.p[i]);
                [
                    carry * w[0] / scale.sqrt() + mass * x.m[i] * boost[0],
                    carry * w[1] / scale.sqrt() + mass * x.m[i] * boost[1],
                ]
            }),
        }
    }

    /// A physical entry locks `C(x)`'s `z`: every member of `x`'s orbit under translation, boost, rotation and rescale,
    /// in any mass unit, locks the same state, its masses the entry's proportions, its CoM at the origin and
    /// `Σpᵢ = 0` though the entry's were not, `I = 1`, `M = Σmᵢ` recorded, and `E` and `L_z` the entry's own carried to
    /// `M = 1` (`E/M²`, `L_z/M^{3/2}`; Part 6) and then by Part 2's rescale. `C` has no mirror step, so the full-state
    /// mirror of the entry is another system, its `L_z` negated: its lock is the mirror image of the entry's lock
    /// (`y → −y` on every `rᵢ` and `pᵢ`), the equivariance, and no notice records it.
    fn check_physical(x: &Ic<f64>, orbit: &[(Ic<f64>, bool)]) {
        let chart = latent();
        let base = exact(&chart, Exact::Physical(*x)).expect("a physical entry is refused");
        let xb = decoded(&chart, &base);
        let total: f64 = x.m.iter().sum();
        for i in 0..3 {
            assert!(
                (xb.m[i] - x.m[i] / total).abs() <= eps_phys(),
                "the lock's masses {:?} are not the entry's proportions",
                xb.m
            );
        }
        let (com, mom) = residuals(&xb);
        assert!(
            com <= tol().sanity && mom <= tol().sanity,
            "the lock is off the section: {com:e}, {mom:e}"
        );
        let inertia: f64 = (0..3)
            .map(|i| xb.m[i] * (xb.r[i][0].powi(2) + xb.r[i][1].powi(2)))
            .sum();
        assert!(
            (inertia - 1.0).abs() <= eps_phys(),
            "the lock's I = {inertia}"
        );
        for (g, mirrored) in orbit {
            let lock = exact(&chart, Exact::Physical(*g)).expect("a gauge image is refused");
            let xg = decoded(&chart, &lock);
            // The base lock, mirrored where the image is: the state the image must lock.
            let want = kernel::canon::reflect(&xb, *mirrored);
            assert!(
                phys(&want, &xg) <= eps_phys(),
                "a gauge image locks a different state: ‖Δ‖_phys = {:e}",
                phys(&want, &xg)
            );
            if *mirrored {
                assert!(
                phys(&xb, &xg) > eps_phys(),
                "a mirrored image locks the entry's own state, not its mirror image: the lock does not follow the \
                 mirror"
            );
            }
            // M = Σmᵢ is recorded with the lock (Part 6).
            let gm: f64 = g.m.iter().sum();
            assert!(
                (lock.notices.mass - gm).abs() <= 4.0 * f64::EPSILON * gm,
                "the lock records M = {}, not the entry's {gm}",
                lock.notices.mass
            );
            // E and L_z of the entry in its own units and its own CoM frame, carried to M = 1 (Part 6: `E/M²`,
            // `L_z/M^{3/2}`, the positions kept, so `I_in` is read with the masses `mᵢ/M`), then by Part 2's rescale,
            // `E·√I_in` and `L_z/I_in^{1/4}`.
            let prop = g.m.map(|m| m / gm);
            let com: [f64; 2] = std::array::from_fn(|k| (0..3).map(|i| prop[i] * g.r[i][k]).sum());
            let ptot: [f64; 2] = std::array::from_fn(|k| (0..3).map(|i| g.p[i][k]).sum());
            let frame = Ic {
                m: g.m,
                r: g.r.map(|v| [v[0] - com[0], v[1] - com[1]]),
                p: std::array::from_fn(|i| {
                    [g.p[i][0] - prop[i] * ptot[0], g.p[i][1] - prop[i] * ptot[1]]
                }),
            };
            let i_in: f64 = (0..3)
                .map(|i| prop[i] * (frame.r[i][0].powi(2) + frame.r[i][1].powi(2)))
                .sum();
            let (e_want, lz_want) = (
                energy(&frame) / (gm * gm) * i_in.sqrt(),
                lz(&frame) / (gm * gm.sqrt()) / i_in.powf(0.25),
            );
            // Each to ε_phys relative to the magnitude of its terms, the scale of its rounding.
            assert!(
                (energy(&xg) - e_want).abs() <= eps_phys() * magnitude(&xg).0,
                "the lock's E = {} is not the entry's rescaled {e_want}",
                energy(&xg)
            );
            // The image's own `L_z`, sign and all: a mirrored image turns the other way and its lock with it.
            let lz_lock = lz(&xg);
            assert!(
                (lz_lock - lz_want).abs() <= eps_phys() * magnitude(&xg).1,
                "the lock's L_z = {lz_lock} is not the entry's rescaled {lz_want}"
            );
        }
    }

    fn orbit(x: &Ic<f64>) -> Vec<(Ic<f64>, bool)> {
        vec![
            (
                gauge(x, [0.0, 0.0], [0.0, 0.0], 0.0, (1.0, 1.0), false),
                false,
            ),
            (
                gauge(x, [0.0, 0.0], [0.0, 0.0], 0.0, (1.0, 3.0), false),
                false,
            ),
            (
                gauge(x, [0.0, 0.0], [0.0, 0.0], 0.0, (1.0, 0.01), false),
                false,
            ),
            (
                gauge(x, [3.5, -1.25], [0.0, 0.0], 0.0, (1.0, 3.0), false),
                false,
            ),
            (
                gauge(x, [0.0, 0.0], [0.7, -0.4], 0.0, (1.0, 3.0), false),
                false,
            ),
            (
                gauge(x, [0.0, 0.0], [0.0, 0.0], 2.1, (1.0, 3.0), false),
                false,
            ),
            (
                gauge(x, [0.0, 0.0], [0.0, 0.0], 0.0, (4.0, 3.0), false),
                false,
            ),
            (
                gauge(x, [-2.0, 0.5], [0.3, 0.9], -0.8, (0.25, 12.0), false),
                false,
            ),
            (
                gauge(x, [0.0, 0.0], [0.0, 0.0], 0.0, (1.0, 3.0), true),
                true,
            ),
            (
                gauge(x, [1.0, 2.0], [-0.2, 0.1], 0.4, (2.5, 1000.0), true),
                true,
            ),
        ]
    }

    #[test]
    fn lookup_forms_physical_locks_the_canonical_state() {
        let x = some_state();
        check_physical(&x, &orbit(&x));
    }

    negative_control!(
    lookup_forms_physical_locks_the_canonical_state,
    "a configuration-only mirror is no gauge image (Part 1's classic bug), so its lock must differ",
    expected = "a gauge image locks a different state",
    {
        let x = some_state();
        let mut bad = gauge(&x, [0.0, 0.0], [0.0, 0.0], 0.0, (1.0, 3.0), true);
        bad.p = x.p;
        check_physical(&x, &[(bad, true)])
    }
);

    mod momenta_kept {
        use super::*;
        negative_control!(
        lookup_forms_physical_locks_the_canonical_state,
        "the masses times 3 with the momenta kept, the stale reading, is another system (velocities times 3), so its \
         lock must differ",
        expected = "a gauge image locks a different state",
        {
            let x = some_state();
            let mut bad = gauge(&x, [0.0, 0.0], [0.0, 0.0], 0.0, (1.0, 3.0), false);
            bad.p = x.p;
            check_physical(&x, &[(bad, false)])
        }
    );
    }

    // ── the partial form and its slice ──────────────────────────────────────────────────────

    fn unit(k: usize) -> [f64; 8] {
        std::array::from_fn(|n| if n == k { 1.0 } else { 0.0 })
    }

    /// The slice the rule gives (Part 6): the first two unspecified controls in the order `z_α, z_β`, then
    /// `z_μ1, z_μ2`, then `z_q0 … z_q3`, in the block layout `z_α, z_β | z_q0 … z_q3 | z_μ1, z_μ2`; none when every block
    /// is given.
    fn rule(
        masses: bool,
        positions: bool,
        momenta: bool,
        order: [usize; 8],
    ) -> Option<(usize, usize)> {
        let free = |k: usize| match k {
            0 | 1 => !positions,
            2..=5 => !momenta,
            _ => !masses,
        };
        let mut open = order.into_iter().filter(|&k| free(k));
        Some((open.next()?, open.next()?))
    }

    const ORDER: [usize; 8] = [0, 1, 6, 7, 2, 3, 4, 5];

    /// On the latent chart, each combination of given blocks: the blocks not given take Part 6's defaults (masses equal,
    /// latent configuration controls 0, momenta at rest), the given masses are read as proportions, and the slice is
    /// centred on the lock and spans the two unit directions `order` picks.
    fn check_partial(order: [usize; 8]) {
        let chart = latent();
        let given_m = [1.0, 2.0, 3.0];
        let x = some_state();
        for bits in 0..8u8 {
            let (gm, gr, gp) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            let p = Partial {
                masses: gm.then_some(given_m),
                positions: gr.then_some(x.r),
                momenta: gp.then_some(x.p),
            };
            let lock = partial(&chart, p, None).expect("a partial entry is refused");
            let xl = decoded(&chart, &lock);
            let want_m = if gm {
                given_m.map(|m| m / 6.0)
            } else {
                [1.0 / 3.0; 3]
            };
            for i in 0..3 {
                assert!(
                    (xl.m[i] - want_m[i]).abs() <= eps_phys(),
                    "{p:?}: the lock's masses {:?} are not {want_m:?}",
                    xl.m
                );
            }
            if !gp {
                assert!(
                    xl.p.iter().flatten().all(|v| v.abs() <= eps_phys()),
                    "{p:?}: momenta not given, but the lock is not at rest: {:?}",
                    xl.p
                );
            }
            if !gr {
                assert!(
                    lock.z[0].abs() <= eps_phys() && lock.z[1].abs() <= eps_phys(),
                    "{p:?}: positions not given, but z_α, z_β = {:?}",
                    &lock.z[..2]
                );
            }
            match (rule(gm, gr, gp, order), lock.slice) {
                (None, None) => {}
                (Some((i, j)), Some(s)) => {
                    assert_eq!(s.z0, lock.z, "{p:?}: the slice is not centred on the lock");
                    assert_eq!(
                        (s.q1, s.q2),
                        (unit(i), unit(j)),
                        "{p:?}: the slice spans the wrong controls"
                    );
                }
                (want, got) => {
                    panic!("{p:?}: the slice spans the wrong controls: want {want:?}, got {got:?}")
                }
            }
        }
    }

    #[test]
    fn lookup_forms_partial_defaults_and_slice() {
        check_partial(ORDER);
    }

    negative_control!(
    lookup_forms_partial_defaults_and_slice,
    "the momenta before the masses is not the specified order, so a slice checked against it must fail",
    expected = "the slice spans the wrong controls",
    check_partial([0, 1, 2, 3, 4, 5, 6, 7])
);

    /// On a Burrau chart, a partial entry with no block given is the Burrau system at the locked `ν`, or at `ν = 1/2`
    /// with none, at rest: `ν = sec θ − tan θ` (Part 5, kind 4), so `θ = π/2 − 2·atan ν` and the sides are
    /// `(sin θ, cos θ, 1)`; the slice spans `z_α, z_β`.
    fn check_partial_burrau(nus: &[(Option<f64>, f64)]) {
        let chart = burrau();
        for &(locked, nu) in nus {
            let lock = partial(&chart, Partial::default(), locked)
                .expect("a Burrau partial entry is refused");
            let theta = std::f64::consts::FRAC_PI_2 - 2.0 * nu.atan();
            check_burrau_state(
                &decoded(&chart, &lock),
                [theta.sin(), theta.cos(), 1.0],
                &format!("ν = {nu}"),
            );
            let s = lock.slice.expect("a partial entry sets no slice");
            assert_eq!(
                (s.q1, s.q2),
                (unit(0), unit(1)),
                "ν = {nu}: the slice is not z_α, z_β"
            );
        }
    }

    #[test]
    fn lookup_forms_partial_burrau_default_and_locked_nu() {
        check_partial_burrau(&[
            (None, 0.5),
            (Some(0.5), 0.5),
            (Some(0.2), 0.2),
            (Some(0.7), 0.7),
        ]);
    }

    negative_control!(
        lookup_forms_partial_burrau_default_and_locked_nu,
        "a locked ν = 0.2 is not ν = 1/2's system, so a check expecting the default must fail",
        expected = "ν = 0.5",
        check_partial_burrau(&[(Some(0.2), 0.5)])
    );

    // ── the ladder ────────────────────────────────────────────────────────────────────────────────────────

    /// The free Jacobi momenta `q = (p_ρ, p_λ)` (Part 3): `p_λ = p₂`, `p_ρ = p₁ + (m₁/M₀₁)p_λ`.
    fn jacobi_q(x: &Ic<f64>) -> [f64; 4] {
        let w = x.m[1] / (x.m[0] + x.m[1]);
        let pl = x.p[2];
        [x.p[1][0] + w * pl[0], x.p[1][1] + w * pl[1], pl[0], pl[1]]
    }

    /// A canonical state, `D(z)`, with its momenta scaled by `c`: layer 1 clamps exactly the momentum controls whose
    /// `|q_k|` now exceeds `q_max`, the lock's `q` is inside `[−q_max, q_max]`, the classes of `L_z` and `E` are kept, so the
    /// clamp stands, `lookup_clamped` (§ "Layer 1's space and bounds").
    fn check_layer1_clamp(c: f64) {
        let z = [0.4, -0.3, 1.0, -0.05, 0.3, 0.0, 0.2, -0.1];
        let mut x = d(z);
        x.p = x.p.map(|p| [c * p[0], c * p[1]]);
        let q = jacobi_q(&x);
        let want: u32 = (0..4)
            .filter(|&k| q[k].abs() > Q_MAX)
            .map(|k| 1 << (k + 2))
            .sum();
        let lock = exact(&latent(), Exact::Physical(x))
            .expect("a momentum clamp that keeps every class is refused");
        let xl = decoded(&latent(), &lock);
        assert!(
            lz(&xl).signum() == lz(&x).signum() && energy(&xl).signum() == energy(&x).signum(),
            "fixture: the clamp changes a class"
        );
        assert!(
            lock.notices.lookup_clamped(),
            "q = {q:?} beyond q_max is not clamped"
        );
        assert_eq!(
            lock.notices.moved.controls, want,
            "q = {q:?}: the moved controls are not those beyond q_max"
        );
        for (k, v) in jacobi_q(&xl).iter().enumerate() {
            assert!(v.abs() <= Q_MAX, "the lock's q_{k} = {v} is beyond q_max");
        }
    }

    #[test]
    fn lookup_validation_ladder_layer1_clamp_scaled_momenta() {
        check_layer1_clamp(10.0);
    }

    negative_control!(
        lookup_validation_ladder_layer1_clamp_scaled_momenta,
        "unscaled, every q is inside q_max, so nothing is clamped and the check must fail",
        expected = "beyond q_max is not clamped",
        check_layer1_clamp(1.0)
    );

    /// Bodies 0 and 1 close (`z_α = 12`), the inner pair moving apart along `ρ` at `|p_ρ| = a`, body 2 at rest, so
    /// `L_z = 0`: with `E > 0`, the clamp of `p_ρ` to `q_max` makes `E < 0`, a qualitatively different IC, and lookup
    /// rejects at layer 1 naming the energy class (§ "A qualitatively different IC"); with `E < 0` the clamp keeps it.
    fn tight_pair(e_over_u: f64) -> Ic<f64> {
        let mut x = d([12.0, 0.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(x.r[0][1], x.r[1][1], "fixture: ρ is not on the x axis");
        x.p = [[0.0; 2]; 3];
        let u = energy(&x);
        // K = a²/2m₀ + a²/2m₁ with p₁ = −p₀ = (a, 0).
        let a = (-u * e_over_u / (0.5 / x.m[0] + 0.5 / x.m[1])).sqrt();
        x.p[0] = [-a, 0.0];
        x.p[1] = [a, 0.0];
        x
    }

    fn check_layer1_reject(e_over_u: f64) {
        let x = tight_pair(e_over_u);
        assert!(
            energy(&x) > 0.0 && lz(&x) == 0.0,
            "fixture: E = {}, L_z = {}",
            energy(&x),
            lz(&x)
        );
        assert!(jacobi_q(&x)[0] > Q_MAX, "fixture: p_ρ is inside q_max");
        match exact(&latent(), Exact::Physical(x)) {
            Err(Rejected {
                layer: Layer::Hypercube,
                failed:
                    Failed::Clamp {
                        controls,
                        class: Class::Energy,
                    },
            }) => assert_eq!(controls, 1 << 2, "the rejection names the wrong controls"),
            other => {
                panic!("a clamp turning E > 0 into E < 0 is not rejected at layer 1: {other:?}")
            }
        }
    }

    #[test]
    fn lookup_validation_ladder_layer1_reject_tight_pair() {
        check_layer1_reject(1.01);
        // The same pair bound, E < 0: the clamp keeps the class and stands.
        let x = tight_pair(0.5);
        let lock = exact(&latent(), Exact::Physical(x)).expect("a clamp keeping E < 0 is refused");
        assert_eq!(
            lock.notices.moved.controls,
            1 << 2,
            "the bound pair's p_ρ is not the control clamped"
        );
    }

    negative_control!(
        lookup_validation_ladder_layer1_reject_tight_pair,
        "at E < 0 the clamp keeps the class, so the check expecting a rejection must fail",
        expected = "fixture: E =",
        check_layer1_reject(0.5)
    );

    /// Layer 3's residuals are `‖Σmᵢrᵢ‖/R_x` and `‖Σpᵢ‖/P_x`, `R_x`, `P_x` the largest `‖rⱼ‖`, `‖pⱼ‖` floored at 1
    /// (§ "Layer 3's tolerance"); a decoded state passes at the register's tolerance, and a CoM or `Σpᵢ` off by twice the
    /// tolerance relative to its extent, or a mass not positive, fails, naming that constraint.
    fn check_sanity(factor: f64) {
        let t = tol().sanity;
        let x = d([0.3, -0.7, 0.5, -0.2, 0.1, 0.9, -0.4, 0.6]);
        assert_eq!(sanity(&x, t), None, "a decoded state fails decode sanity");
        let extent = |v: &[[f64; 2]; 3]| v.iter().map(|w| w[0].hypot(w[1])).fold(1.0, f64::max);
        let shift = |x: &Ic<f64>, by: f64| Ic {
            r: x.r.map(|v| [v[0] + by, v[1]]),
            ..*x
        };
        let push = |x: &Ic<f64>, by: f64| Ic {
            p: [[x.p[0][0] + by, x.p[0][1]], x.p[1], x.p[2]],
            ..*x
        };
        // Inside the unit extent the residual is absolute; at extent 1000 it is relative to it.
        let big = Ic {
            r: x.r.map(|v| [1000.0 * v[0], 1000.0 * v[1]]),
            p: x.p.map(|v| [1000.0 * v[0], 1000.0 * v[1]]),
            ..x
        };
        let (shifted, pushed) = (shift(&big, 0.5), push(&big, 0.5));
        let (com, _) = residuals(&shifted);
        let r_x = extent(&shifted.r);
        assert!(r_x > 100.0, "fixture: R_x = {r_x}");
        assert!(
            (com * r_x - 0.5).abs() <= 1e-9,
            "the CoM residual is {com}, not 0.5/R_x = {}",
            0.5 / r_x
        );
        let (_, mom) = residuals(&pushed);
        let p_x = extent(&pushed.p);
        assert!(p_x > 100.0, "fixture: P_x = {p_x}");
        assert!(
            (mom * p_x - 0.5).abs() <= 1e-9,
            "the Σp residual is {mom}, not 0.5/P_x = {}",
            0.5 / p_x
        );
        // Offsets in units of the tolerance times the state's own extent.
        let (rx, px) = (extent(&x.r), extent(&x.p));
        assert_eq!(
            sanity(&shift(&x, factor * t * rx), t),
            Some(Constraint::ComAtOrigin),
            "a CoM {factor}× the tolerance off passes"
        );
        assert_eq!(
            sanity(&push(&x, factor * t * px), t),
            Some(Constraint::MomentumZero),
            "a Σp {factor}× the tolerance off passes"
        );
        assert_eq!(
            sanity(&shift(&x, t * rx / 4.0), t),
            None,
            "a CoM a quarter of the tolerance off fails"
        );
        let mut light = x;
        light.m[2] = 0.0;
        assert!(sanity(&light, t).is_some(), "a zero decoded mass passes");
        let mut nan = x;
        nan.r[1][0] = f64::NAN;
        assert!(sanity(&nan, t).is_some(), "a NaN position passes");
    }

    #[test]
    fn lookup_validation_ladder_sanity_residual_factor() {
        check_sanity(2.0);
    }

    negative_control!(
        lookup_validation_ladder_sanity_residual_factor,
        "a CoM half the tolerance off is within it, so the check expecting it to fail must fail",
        expected = "the tolerance off passes",
        check_sanity(0.5)
    );

    /// Bodies within `r_coll` (10⁻³ by default) but apart pass lookup unrejected (§ "Chart-aware validation").
    fn check_within(seps: &[f64]) {
        for &sep in seps {
            for (i, j) in [(0, 1), (1, 2), (0, 2)] {
                let mut x = some_state();
                x.r[j] = [x.r[i][0] + sep, x.r[i][1] + 0.5 * sep];
                let got = exact(&latent(), Exact::Physical(x));
                assert!(
                    got.is_ok(),
                    "bodies {i} and {j} {sep:e} apart are rejected: {got:?}"
                );
            }
        }
    }

    #[test]
    fn lookup_validation_ladder_within_r_coll() {
        check_within(&[1e-3, 1e-6, 1e-9, 1e-12]);
    }

    negative_control!(
        lookup_validation_ladder_within_r_coll,
        "a NaN separation is no entry, so it is refused and the check must fail",
        expected = "are rejected",
        check_within(&[f64::NAN])
    );

    // ── exactly coincident bodies ─────────────────────────────────────────────────────────────────────────

    /// Bodies `i` and `j` exactly coincident, at rest and moving, and moving with `L_z = 0` on a line.
    fn coincident_pair(i: usize, j: usize) -> Vec<(String, Ic<f64>)> {
        let mut out = Vec::new();
        let mut x = some_state();
        x.r[j] = x.r[i];
        out.push((format!("{i}{j} moving"), x));
        let mut rest = x;
        rest.p = [[0.0; 2]; 3];
        out.push((format!("{i}{j} at rest"), rest));
        // Collinear on the x axis, moving along it: L_z = 0 exactly.
        let mut line = Ic {
            m: [0.4, 0.35, 0.25],
            r: [[-0.6, 0.0], [0.7, 0.0], [0.1, 0.0]],
            p: [[0.1, 0.0], [-0.3, 0.0], [0.2, 0.0]],
        };
        line.r[j] = line.r[i];
        out.push((format!("{i}{j} on a line, L_z = 0"), line));
        out
    }

    /// The coincidences the section cannot represent: the inner pair, bodies 0 and 1 (`ρ = 0`), and all three. Lookup
    /// locks each, with `lookup_clamped`, and never rejects ("no coincident-bodies rejection branch").
    fn coincident_states() -> Vec<(String, Ic<f64>)> {
        let mut out = coincident_pair(0, 1);
        let mut all = some_state();
        all.r = [[0.2, -0.1]; 3];
        out.push(("all three".into(), all));
        out
    }

    fn check_coincident(states: &[(String, Ic<f64>)]) {
        let mut failures = Vec::new();
        for (what, x) in states {
            match exact(&latent(), Exact::Physical(*x)) {
                Ok(lock) if lock.notices.lookup_clamped() => {}
                Ok(_) => failures.push(format!(
                    "{what}: coincident bodies lock without lookup_clamped"
                )),
                Err(e) => failures.push(format!("{what}: coincident bodies are rejected: {e}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn lookup_coincident_clamped_never_rejected() {
        check_coincident(&coincident_states());
    }

    negative_control!(
        lookup_coincident_clamped_never_rejected,
        "bodies apart raise no lookup_clamped, so the coincident check must fail on them",
        expected = "lock without lookup_clamped",
        check_coincident(&[("apart".into(), some_state())])
    );

    /// An outer pair exactly coincident, body 2 on body 0 or on body 1: the three bodies are on a line with `λ̃` along
    /// `∓ρ̃`, so `β` is `π` or 0, inside the circle the periodic `β` runs over, which has no edge there. It is a
    /// representable state, a collision at `t = 0`: lookup locks it, never rejects it, raises no `lookup_clamped` and no
    /// coincidence flag (that one is the inner pair's), and the locked state's pair is still together, within `r_coll`
    /// (10⁻³ by default; integrator_contract Part 7), so the collision detector meets it, not a notice.
    fn check_outer_coincident(states: &[(String, Ic<f64>, (usize, usize))]) {
        let mut failures = Vec::new();
        for (what, x, (i, j)) in states {
            match exact(&latent(), Exact::Physical(*x)) {
                Ok(lock) if lock.notices.lookup_clamped() || lock.notices.moved.coincident => {
                    failures.push(format!(
                        "{what}: a coincident outer pair is clamped: {:?}",
                        lock.notices.moved
                    ))
                }
                Ok(lock) => {
                    let y = decoded(&latent(), &lock);
                    let gap = (y.r[*j][0] - y.r[*i][0]).hypot(y.r[*j][1] - y.r[*i][1]);
                    if gap >= 1e-3 {
                        failures.push(format!(
                            "{what}: the locked pair is {gap:e} apart, not within r_coll"
                        ));
                    }
                }
                Err(e) => failures.push(format!("{what}: coincident bodies are rejected: {e}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// [`coincident_pair`]'s states, each with its pair.
    fn outer_states(i: usize, j: usize) -> Vec<(String, Ic<f64>, (usize, usize))> {
        coincident_pair(i, j)
            .into_iter()
            .map(|(what, x)| (what, x, (i, j)))
            .collect()
    }

    #[test]
    fn lookup_coincident_outer_pair_unclamped_decoded_states() {
        let mut states = outer_states(1, 2);
        states.extend(outer_states(0, 2));
        check_outer_coincident(&states);
    }

    negative_control!(
    lookup_coincident_outer_pair_unclamped_decoded_states,
    "the inner pair coincident cannot be represented and is clamped, so the outer pair's check must fail on it",
    expected = "a coincident outer pair is clamped",
    check_outer_coincident(&outer_states(0, 1))
);

    // ── decode's residuals under the proposed tolerance ──────────────────────────────────────────────────

    /// The largest CoM and `Σpᵢ` residual, in units of the precision's epsilon, of decode over `n` fuzzed `z` on
    /// `[−16, 16]⁸` and its corners, at f64 and f32, each residual computed at f64 from the decoded values.
    fn worst_residuals(n: usize, shift: f64) -> (f64, f64) {
        let mut rng = Rng(0xDEC0_DE19);
        let mut zs: Vec<[f64; 8]> = (0..n)
            .map(|_| std::array::from_fn(|_| rng.uniform(-16.0, 16.0)))
            .collect();
        zs.push([0.0; 8]);
        zs.push([16.0; 8]);
        zs.push([-16.0; 8]);
        zs.push(std::array::from_fn(
            |k| if k % 2 == 0 { 16.0 } else { -16.0 },
        ));
        let res = |x: &Ic<f64>| {
            let x = Ic {
                r: x.r.map(|v| [v[0] + shift, v[1]]),
                ..*x
            };
            let (c, p) = residuals(&x);
            c.max(p)
        };
        let (mut w64, mut w32) = (0.0f64, 0.0f64);
        for z in zs {
            w64 = w64.max(res(&d(z)) / f64::EPSILON);
            let x32 = decode::decode::<Defaults, f32>(&decode::Latent::new(z.map(|v| v as f32))).ic;
            let x = Ic {
                m: x32.m.map(f64::from),
                r: x32.r.map(|v| v.map(f64::from)),
                p: x32.p.map(|v| v.map(f64::from)),
            };
            assert!(
                x.m.iter().all(|&m| m > 0.0),
                "z = {z:?}: a decoded f32 mass is not positive"
            );
            w32 = w32.max(res(&x) / f64::from(f32::EPSILON));
        }
        (w64, w32)
    }

    fn check_decode_residuals(shift: f64) {
        let k = DECODE_SANITY.number();
        let (w64, w32) = worst_residuals(20_000, shift);
        assert!(
            w64 <= k,
            "decode's worst f64 residual is {w64} ε, above decode_sanity's {k}"
        );
        assert!(
            w32 <= k,
            "decode's worst f32 residual is {w32} ε, above decode_sanity's {k}"
        );
    }

    #[test]
    fn lookup_validation_ladder_decode_sanity_covers_decode() {
        check_decode_residuals(0.0);
    }

    negative_control!(
        lookup_validation_ladder_decode_sanity_covers_decode,
        "a CoM moved 10⁻⁶ off the origin is far above k·ε at f64, so the check must fail",
        expected = "above decode_sanity's",
        check_decode_residuals(1e-6)
    );

    // ── the mass unit (Part 6, "The physical form's masses"; physics review 5630998530 of PR #284, P1) ────

    /// `K/|U|` of `x` (`G = 1`), each from its own definition.
    fn virial(x: &Ic<f64>) -> f64 {
        let k: f64 = (0..3)
            .map(|i| (x.p[i][0].powi(2) + x.p[i][1].powi(2)) / (2.0 * x.m[i]))
            .sum();
        k / (k - energy(x))
    }

    /// Lagrange's equilateral relative equilibrium with the masses `m` (any masses, `G = 1`), side `a`, turning rigidly
    /// about its CoM at `ω² = M/a³`, `M = Σmᵢ`: a circular central-configuration orbit, so `K/|U| = ½` and `E < 0`.
    fn lagrange(m: [f64; 3], a: f64) -> Ic<f64> {
        let total: f64 = m.iter().sum();
        let w = (total / a.powi(3)).sqrt();
        let h = a * 3.0_f64.sqrt() / 2.0;
        let corners = [[0.0, 0.0], [a, 0.0], [a / 2.0, h]];
        let com: [f64; 2] =
            std::array::from_fn(|k| (0..3).map(|i| m[i] * corners[i][k]).sum::<f64>() / total);
        let r = corners.map(|v| [v[0] - com[0], v[1] - com[1]]);
        Ic {
            m,
            r,
            p: std::array::from_fn(|i| [-w * r[i][1] * m[i], w * r[i][0] * m[i]]),
        }
    }

    /// An entry of mass `M ≠ 1` with momenta locks the same motion (Part 6: `mᵢ ← mᵢ/M`, `pᵢ ← pᵢ/M^{3/2}`, which keeps
    /// `K/|U|` and the signs of `E` and `L_z`): its lock's `K/|U|` is the entry's, its `E < 0`, its `L_z` the entry's sign
    /// (`C` takes no mirror), `E·L_z²` the entry's over `M⁵` (`E/M²`, `L_z/M^{3/2}`, and Part 2's rescale keeps `E·L_z²`),
    /// and `M` is recorded.
    fn check_mass_unit(entry: &Ic<f64>, want_ratio: f64) {
        let total: f64 = entry.m.iter().sum();
        let lock = exact(&latent(), Exact::Physical(*entry)).expect("the entry is refused");
        assert!(
            !lock.notices.lookup_clamped(),
            "fixture: the entry is clamped"
        );
        let x = decoded(&latent(), &lock);
        assert!(
            (virial(&x) - want_ratio).abs() <= 1e-12,
            "the lock's K/|U| = {} is not the entry's {want_ratio}",
            virial(&x)
        );
        assert!(
            energy(&x) < 0.0,
            "the lock's E = {} is not bound",
            energy(&x)
        );
        assert_eq!(
            lz(&x).signum(),
            lz(entry).signum(),
            "the lock's sense of rotation is not the entry's"
        );
        let invariant = |x: &Ic<f64>| energy(x) * lz(x).powi(2);
        let want = invariant(entry) / total.powi(5);
        assert!(
            (invariant(&x) - want).abs() <= 1e-12 * want.abs(),
            "the lock's E·L_z² = {} is not the entry's over M⁵, {want}",
            invariant(&x)
        );
        assert!(
            (lock.notices.mass - total).abs() <= 4.0 * f64::EPSILON * total,
            "the lock records M = {}, not {total}",
            lock.notices.mass
        );
    }

    #[test]
    fn lookup_forms_mass_unit_keeps_the_motion() {
        for (m, a) in [
            ([1.0, 2.0, 3.0], 1.5),
            ([1.0, 1.0, 1.0], 1.0),
            ([0.002, 0.003, 0.004], 0.7),
            ([400.0, 250.0, 350.0], 2.0),
        ] {
            let x = lagrange(m, a);
            assert!(
                (virial(&x) - 0.5).abs() <= 1e-13 && energy(&x) < 0.0,
                "fixture: K/|U| = {}, E = {}",
                virial(&x),
                energy(&x)
            );
            check_mass_unit(&x, 0.5);
        }
    }

    negative_control!(
    lookup_forms_mass_unit_keeps_the_motion,
    "the stale reading's lock is the masses as proportions with the M = 3/2 momenta kept, velocities times 3/2: \
     K/|U| = ½·(3/2)³, so the check must fail",
    expected = "is not the entry's",
    {
        let mut x = lagrange([0.25, 0.5, 0.75], 1.5);
        x.m = x.m.map(|m| m / 1.5);
        check_mass_unit(&x, 0.5)
    }
);

    /// `M` is recorded with the lock (Part 6): the pair and triple forms' masses are the sides, so `M` is the perimeter;
    /// a raw `z` decodes at `M = 1`.
    fn check_mass_recorded(entries: &[(Exact, f64)]) {
        for &(entry, want) in entries {
            let lock = exact(&burrau(), entry).expect("the entry is refused");
            assert_eq!(
                lock.notices.mass, want,
                "{entry:?} records M = {}",
                lock.notices.mass
            );
        }
    }

    #[test]
    fn lookup_forms_mass_recorded() {
        check_mass_recorded(&[
            (Exact::Pythagorean { m: 3, n: 2 }, 30.0),
            (Exact::Pythagorean { m: 4, n: 1 }, 40.0),
            (Exact::Triple([10, 24, 26]), 60.0),
            (Exact::Triple([8, 15, 17]), 40.0),
            (Exact::Raw([0.3, -0.2, 0.1, 0.4, -0.5, 0.2, 0.6, -0.1]), 1.0),
        ]);
    }

    negative_control!(
        lookup_forms_mass_recorded,
        "(3, 2)'s triangle is (5, 12, 13), perimeter 30; a check expecting the unit mass must fail",
        expected = "records M =",
        check_mass_recorded(&[(Exact::Pythagorean { m: 3, n: 2 }, 1.0)])
    );

    /// The partial form's default masses are `⅓` each, so a momentum block given without masses is read in `M = 1` units,
    /// and masses given carry the momenta given with them (Part 6): on the latent chart, the configuration and momenta of
    /// `some_state` with no masses lock as the exact entry with `default` masses, and with masses `(1, 2, 3)` as the exact
    /// entry `(1, 2, 3)` and as its carried form `(⅙, ⅓, ½)` with the momenta over `6^{3/2}`; `M` is 1 and 6.
    fn check_partial_mass_unit(default: [f64; 3]) {
        let chart = latent();
        let x = some_state();
        let given = [1.0, 2.0, 3.0];
        let carry = 6.0 * 6.0_f64.sqrt();
        let cases = [
            (None, Ic { m: default, ..x }, 1.0),
            (Some(given), Ic { m: given, ..x }, 6.0),
            (
                Some(given),
                Ic {
                    m: given.map(|m| m / 6.0),
                    r: x.r,
                    p: x.p.map(|v| [v[0] / carry, v[1] / carry]),
                },
                6.0,
            ),
        ];
        for (masses, reference, total) in cases {
            let p = Partial {
                masses,
                positions: Some(x.r),
                momenta: Some(x.p),
            };
            let lock = partial(&chart, p, None).expect("a partial entry is refused");
            let want =
                exact(&chart, Exact::Physical(reference)).expect("the exact entry is refused");
            let (xl, xw) = (decoded(&chart, &lock), decoded(&chart, &want));
            assert!(
                phys(&xl, &xw) <= eps_phys(),
                "{p:?} does not lock as the exact {:?}: ‖Δ‖_phys = {:e}",
                reference.m,
                phys(&xl, &xw)
            );
            assert!(
                (lock.notices.mass - total).abs() <= 4.0 * f64::EPSILON * total,
                "{p:?} records M = {}, not {total}",
                lock.notices.mass
            );
        }
    }

    #[test]
    fn lookup_forms_partial_mass_unit() {
        check_partial_mass_unit([1.0 / 3.0; 3]);
    }

    negative_control!(
    lookup_forms_partial_mass_unit,
    "default masses (1, 1, 1) are M = 3, whose momenta are carried by 3^{3/2}: another system, so the check must fail",
    expected = "does not lock as the exact",
    check_partial_mass_unit([1.0; 3])
);

    // ── the zero class in floating point ─────────────────────────────────────────────────────────────────

    /// The entered state's extents as the contract defines them (§ "The zero class in floating point"):
    /// `R = λ·maxᵢ‖rᵢ‖` and `P = λ^{−1/2}·maxᵢ‖pᵢ‖` of the entry, before `C`'s translation, boost, rotation and rescale.
    fn contract_extents(entry: &Ic<f64>, lambda: f64) -> (f64, f64) {
        let max = |v: &[[f64; 2]; 3]| v.iter().map(|w| w[0].hypot(w[1])).fold(0.0, f64::max);
        (lambda * max(&entry.r), max(&entry.p) / lambda.sqrt())
    }

    /// The first-order bounds on `L_z`'s and `E`'s rounding on `C(x)` at the entry's extents `(R, P)`, as the contract
    /// writes them: `S_{L_z} = Σᵢ((1 + R)‖rᵢ‖‖pᵢ‖ + R‖pᵢ‖ + ‖rᵢ‖P)` and
    /// `S_E = Σᵢ((1 + R)‖pᵢ‖²/2 + ‖pᵢ‖P)/mᵢ + Σ_{i<j} mᵢmⱼ/rᵢⱼ·(1 + R + 2R/rᵢⱼ)`.
    fn contract_bounds(x: &Ic<f64>, (r, p): (f64, f64)) -> (f64, f64) {
        let norm = |v: [f64; 2]| v[0].hypot(v[1]);
        let s_lz: f64 = (0..3)
            .map(|i| {
                let (ri, pi) = (norm(x.r[i]), norm(x.p[i]));
                (1.0 + r) * ri * pi + r * pi + ri * p
            })
            .sum();
        let kinetic: f64 = (0..3)
            .map(|i| {
                let pi = norm(x.p[i]);
                ((1.0 + r) * pi * pi / 2.0 + pi * p) / x.m[i]
            })
            .sum();
        let potential: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| {
                let d = dist(x.r[i], x.r[j]);
                x.m[i] * x.m[j] / d * (1.0 + r + 2.0 * r / d)
            })
            .sum();
        (s_lz, kinetic + potential)
    }

    /// A random state: masses on the simplex's interior, positions and momenta on `[−1, 1]²`.
    fn random_state(rng: &mut Rng) -> Ic<f64> {
        let m: [f64; 3] = std::array::from_fn(|_| rng.uniform(0.05, 1.0));
        let t: f64 = m.iter().sum();
        Ic {
            m: m.map(|v| v / t),
            r: std::array::from_fn(|_| [rng.uniform(-1.0, 1.0), rng.uniform(-1.0, 1.0)]),
            p: std::array::from_fn(|_| [rng.uniform(-1.0, 1.0), rng.uniform(-1.0, 1.0)]),
        }
    }

    /// A random image of `x` in its own mass unit: offset and boost on `[−span, span)²`, any rotation, scale
    /// `2^[−octaves, octaves]`, either parity. A mirrored image is `x`'s mirror image, another system: its `E` is `x`'s
    /// and its `L_z` is `x`'s negated.
    fn random_image(rng: &mut Rng, x: &Ic<f64>, span: f64, octaves: f64) -> Ic<f64> {
        signed_image(rng, x, span, octaves).0
    }

    /// [`random_image`] and its parity, `−1` where mirrored, the factor its `L_z` carries against `x`'s.
    fn signed_image(rng: &mut Rng, x: &Ic<f64>, span: f64, octaves: f64) -> (Ic<f64>, f64) {
        let g = proper_image(rng, x, span, octaves);
        if rng.next() & 1 == 1 {
            (gauge(&g, [0.0; 2], [0.0; 2], 0.0, (1.0, 1.0), true), -1.0)
        } else {
            (g, 1.0)
        }
    }

    /// A random gauge image of `x` as [`random_image`]'s, its parity kept.
    fn proper_image(rng: &mut Rng, x: &Ic<f64>, span: f64, octaves: f64) -> Ic<f64> {
        gauge(
            x,
            [rng.uniform(-span, span), rng.uniform(-span, span)],
            [rng.uniform(-span, span), rng.uniform(-span, span)],
            rng.uniform(0.0, std::f64::consts::TAU),
            (2.0_f64.powf(rng.uniform(-octaves, octaves)), 1.0),
            false,
        )
    }

    /// `Extents::entered` gives the contract's `R` and `P`, and `Classes::within` gives `L_z`, `E` and the contract's
    /// bounds `S_{L_z}` and `S_E` on the entered extents, at 64 gauge images of fuzzed states, each with
    /// its own offset, boost and scale. `drop_p` leaves the boost's term `P` out of the expected bounds.
    fn check_class_bounds(drop_p: bool) {
        let mut rng = Rng(0x2E80_0036);
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * b.abs().max(1e-300);
        for _ in 0..64 {
            let x = random_state(&mut rng);
            let g = random_image(&mut rng, &x, 8.0, 6.0);
            let e = encode::<Defaults, f64>(&g);
            let lambda = e.canonical.lambda;
            let ext = Extents::entered(&g, lambda);
            let (r, p) = contract_extents(&g, lambda);
            assert!(close(ext.r, r), "R is {}, not λ·maxᵢ‖rᵢ‖ = {r}", ext.r);
            assert!(
                close(ext.p, p),
                "P is {}, not λ^(−1/2)·maxᵢ‖pᵢ‖ = {p}",
                ext.p
            );
            let c = e.canonical.ic;
            let got = Classes::within(&c, &ext);
            let (s_lz, s_e) = contract_bounds(&c, (r, if drop_p { 0.0 } else { p }));
            let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * b.abs().max(1.0);
            assert!(near(got.lz, lz(&c)), "L_z = {}, not {}", got.lz, lz(&c));
            assert!(near(got.e, energy(&c)), "E = {}, not {}", got.e, energy(&c));
            assert!(
                close(got.lz_scale, s_lz),
                "L_z's bound is {}, not S_Lz = {s_lz}",
                got.lz_scale
            );
            assert!(
                close(got.e_scale, s_e),
                "E's bound is {}, not S_E = {s_e}",
                got.e_scale
            );
        }
    }

    #[test]
    fn lookup_validation_ladder_zero_band_bounds() {
        check_class_bounds(false);
    }

    negative_control!(
    lookup_validation_ladder_zero_band_bounds,
    "without the boost's term P, the bound is the canonical state's alone, so the bound check must fail",
    expected = "L_z's bound is",
    check_class_bounds(true)
);

    /// Class 0 is `|v| ≤ band·scale`, the edge included; outside it the class is `v`'s sign; a value whose scale is not
    /// finite has no class to change (§ "The zero class in floating point"). `edge` is the value placed where the band
    /// ends, at a scale and band whose product is exact.
    fn check_zero_band(edge: f64) {
        let band = 2.0_f64.powi(-28);
        let scale = 3.0;
        let at = |lz: f64, e: f64| Classes {
            lz,
            lz_scale: scale,
            e,
            e_scale: scale,
        };
        let bound = -1.0;
        for sign in [1.0, -1.0] {
            // L_z at the band's edge and L_z = 0 are one class, so a clamp between them changes nothing.
            assert_eq!(
                changed(&at(sign * edge, bound), &at(0.0, bound), band),
                None,
                "L_z = {:e} at the band's edge is not class 0",
                sign * edge
            );
            assert_eq!(
                changed(&at(0.0, bound), &at(-sign * edge, bound), band),
                None,
                "L_z = {:e} at the band's edge is not class 0",
                -sign * edge
            );
            // E likewise.
            assert_eq!(
                changed(&at(1.0, sign * edge), &at(1.0, 0.0), band),
                None,
                "E = {:e} at the band's edge is not class 0",
                sign * edge
            );
            // One ulp past the edge is the sign's class: a clamp to 0 changes it.
            let past = (band * scale).next_up();
            assert_eq!(
                changed(&at(sign * past, bound), &at(0.0, bound), band),
                Some(Class::Rotation),
                "L_z one ulp past the band is class 0"
            );
            assert_eq!(
                changed(&at(1.0, sign * past), &at(1.0, 0.0), band),
                Some(Class::Energy),
                "E one ulp past the band is class 0"
            );
            // Opposite signs outside the band are two classes.
            assert_eq!(
                changed(&at(sign * past, bound), &at(-sign * past, bound), band),
                Some(Class::Rotation),
                "L_z's sign flipped outside the band is no change"
            );
        }
        // Relative: the same L_z is class 0 at a large scale and its sign's at a small one.
        let small = Classes {
            lz_scale: 1e-3,
            ..at(1e-9, bound)
        };
        assert_eq!(
            changed(&small, &Classes { lz: 0.0, ..small }, band),
            Some(Class::Rotation),
            "L_z = 1e-9 at scale 1e-3 is class 0"
        );
        let large = Classes {
            lz_scale: 1e3,
            ..at(1e-9, bound)
        };
        assert_eq!(
            changed(&large, &Classes { lz: 0.0, ..large }, band),
            None,
            "L_z = 1e-9 at scale 1e3 is not class 0"
        );
        // A scale not finite: the entered value has no class, so its clamp changes none.
        let unscaled = Classes {
            lz_scale: f64::INFINITY,
            ..at(1.0, bound)
        };
        assert_eq!(
            changed(&unscaled, &at(-1.0, bound), band),
            None,
            "an L_z whose scale is not finite has a class"
        );
    }

    #[test]
    fn lookup_validation_ladder_zero_band_edge() {
        check_zero_band(2.0_f64.powi(-28) * 3.0);
    }

    negative_control!(
    lookup_validation_ladder_zero_band_edge,
    "one ulp past the band's edge is outside class 0, so the check that the edge is class 0 must fail",
    expected = "at the band's edge is not class 0",
    check_zero_band((2.0_f64.powi(-28) * 3.0).next_up())
);

    /// [`q1_start`]'s balanced state, `L_z = 0` in exact arithmetic (`a·q₁` cancelled by `b·q₂`) and a rounding of either
    /// sign as entered, with `q₁` past `q_max`, entered at 64 orientations, each with its own offset, boost, scale and
    /// mass unit: one physical state, so one verdict. `q₁`'s clamp moves `L_z` off 0 by `a·Δq`, a change of
    /// the sense of rotation, so that verdict is a layer-1 rejection naming `L_z`'s class. (A collinear state moving
    /// along its line, this check's first subject, clamps nothing under the periodic `β`, whose circle has no edge at
    /// the line, so it would lock at any band and tell the bands apart no longer.)
    fn check_one_verdict(band: f64) {
        let t = Tolerances {
            zero_class: band,
            ..tol()
        };
        let x = q1_start(true);
        let mut verdicts = Vec::new();
        for k in 0..64 {
            let angle = std::f64::consts::TAU * f64::from(k) / 64.0;
            let scale = [0.015625, 1.0, 64.0][k as usize % 3];
            let mass = [1.0, 5.0][k as usize % 2];
            let (s, c) = angle.sin_cos();
            let along = 0.3 * f64::from(k % 5) - 0.6;
            let g = gauge(
                &x,
                [2.5 - 0.1 * f64::from(k), -1.3],
                [along * c, along * s],
                angle,
                (scale, mass),
                false,
            );
            let got = lookup::<Defaults, _, _>(&latent(), &Exact::Physical(g), phys, &t);
            verdicts.push(got.map(|l| l.notices.moved.controls));
        }
        let first = verdicts[0];
        for (k, v) in verdicts.iter().enumerate() {
            assert_eq!(
                *v, first,
                "orientation {k} of 64 has its own verdict: {v:?}, not {first:?}"
            );
        }
        assert!(
            matches!(
                first,
                Err(Rejected {
                    layer: Layer::Hypercube,
                    failed: Failed::Clamp {
                        class: Class::Rotation,
                        ..
                    }
                })
            ),
            "the L_z = 0 state's verdict is {first:?}, not a layer-1 rejection naming L_z's class"
        );
    }

    #[test]
    fn lookup_validation_ladder_zero_band_one_verdict() {
        check_one_verdict(tol().zero_class);
    }

    negative_control!(
    lookup_validation_ladder_zero_band_one_verdict,
    "compared against exactly 0, a rounded L_z = 0 takes its rounding's sign, so the verdict follows the gauge",
    expected = "has its own verdict",
    check_one_verdict(0.0)
);

    // ── the class a clamp moves ───────────────────────────────────────────────────────────────────────────

    /// `σ`, the default links' logistic (inverse_encode_contract Part 3).
    fn sigma(z: f64) -> f64 {
        1.0 / (1.0 + (-z).exp())
    }

    /// The canonical state of the decoder's parameters (dd_decoder §3.1, §3.2, §3.4; § "The class a clamp moves"): masses
    /// `m` (`Σmᵢ = 1`), `α`, `β` and the Jacobi momenta `q = (p_ρ, p_λ)`, with `a = cos α/√μ_ρ`, `b = sin α/√μ_λ`,
    /// `ρ = (a, 0)`, `λ = b·(cos β, sin β)`, the CoM at the origin and `Σpᵢ = 0`: `p₂ = p_λ`, `p₁ = p_ρ − (m₁/M₀₁)p_λ`.
    fn canonical_state(m: [f64; 3], alpha: f64, beta: f64, q: [f64; 4]) -> Ic<f64> {
        let t: f64 = m.iter().sum();
        let m = m.map(|v| v / t);
        let m01 = m[0] + m[1];
        let (a, b) = (
            alpha.cos() / (m[0] * m[1] / m01).sqrt(),
            alpha.sin() / (m[2] * m01).sqrt(),
        );
        let lam = [b * beta.cos(), b * beta.sin()];
        let c = [-m[2] * lam[0], -m[2] * lam[1]];
        let (w0, w1) = (m[0] / m01, m[1] / m01);
        let p2 = [q[2], q[3]];
        let p1 = [q[0] - w1 * q[2], q[1] - w1 * q[3]];
        Ic {
            m,
            r: [
                [c[0] - w1 * a, c[1]],
                [c[0] + w0 * a, c[1]],
                [c[0] + lam[0], c[1] + lam[1]],
            ],
            p: [[-p1[0] - p2[0], -p1[1] - p2[1]], p1, p2],
        }
    }

    /// `a` and `b` of a canonical state's masses at `α`.
    fn ab(m: [f64; 3], alpha: f64) -> (f64, f64) {
        let m01 = m[0] + m[1];
        (
            alpha.cos() / (m[0] * m[1] / m01).sqrt(),
            alpha.sin() / (m[2] * m01).sqrt(),
        )
    }

    /// 64 gauge images of `x`: offset, rotation, scale `2^[−4, 4]`, mass unit, parity, and on every odd image a boost on
    /// `[−4, 4)²`, so half are boosted and half not.
    fn images(x: &Ic<f64>, seed: u64) -> Vec<Ic<f64>> {
        let mut rng = Rng(seed);
        (0..64)
            .map(|k| {
                let shift = [rng.uniform(-4.0, 4.0), rng.uniform(-4.0, 4.0)];
                let boost = [rng.uniform(-4.0, 4.0), rng.uniform(-4.0, 4.0)];
                let angle = rng.uniform(0.0, std::f64::consts::TAU);
                let scale = 2.0_f64.powf(rng.uniform(-4.0, 4.0));
                let mass = [1.0, 5.0, 0.2][k % 3];
                let boost = if k % 2 == 1 { boost } else { [0.0; 2] };
                gauge(x, shift, boost, angle, (scale, mass), k % 4 == 3)
            })
            .collect()
    }

    /// Every image of `x` is accepted at layer 1 with exactly the controls `want` clamped.
    fn check_accepted(what: &str, x: &Ic<f64>, want: u32) {
        for (k, g) in images(x, 0x2E80_0038).iter().enumerate() {
            match exact(&latent(), Exact::Physical(*g)) {
                Ok(l) => assert_eq!(
                    l.notices.moved.controls, want,
                    "{what}: image {k}'s moved controls are not {want:#b}"
                ),
                Err(e) => panic!("{what}: image {k} of 64 is refused: {e:?}"),
            }
        }
    }

    /// Every image of `x` is rejected at layer 1, naming the controls `want` and the sense of rotation.
    fn check_rejected(what: &str, x: &Ic<f64>, want: u32) {
        for (k, g) in images(x, 0x2E80_0039).iter().enumerate() {
            match exact(&latent(), Exact::Physical(*g)) {
                Err(Rejected {
                    layer: Layer::Hypercube,
                    failed:
                        Failed::Clamp {
                            controls,
                            class: Class::Rotation,
                        },
                }) => assert_eq!(controls, want, "{what}: image {k} names the wrong controls"),
                other => {
                    panic!("{what}: image {k} of 64 is not rejected naming L_z's class: {other:?}")
                }
            }
        }
    }

    const Z_Q0: u32 = 1 << 2;
    const Z_Q1: u32 = 1 << 3;
    const Z_MASS: u32 = 0b1100_0000;

    /// A collinear start, every momentum along the line, so `L_z = 0`, with `p_λ = (t, 0)`: `β = 0`, on the line. The
    /// periodic `β` runs over the whole circle, which has no edge at the line, so nothing clamps there and nothing
    /// moves `L_z`: the start is represented as it is.
    fn collinear(t: f64) -> Ic<f64> {
        canonical_state([0.5, 0.3, 0.2], 0.8, 0.0, [0.4, 0.0, t, 0.0])
    }

    /// The collinear starts with `p_λ ≠ 0`, however small ('s `t = 10⁻⁴, 10⁻⁶, 10⁻⁸`): each encodes with no
    /// control clamped and locks in every gauge with no control moved, so its `L_z = 0` is kept. Under the bounded `β`
    /// link these were rejected: the line was that link's edge, and its clamp turned `λ` off the line and `L_z` off 0.
    fn check_beta_line_moving(starts: &[(String, Ic<f64>)]) {
        for (what, x) in starts {
            assert_eq!(
                encode::<Defaults, f64>(x).report.clamped_controls,
                0,
                "{what}: a control clamps"
            );
            check_accepted(what, x, 0);
        }
    }

    #[test]
    fn lookup_validation_ladder_clamp_rule_beta_line_moving_stands() {
        let starts: Vec<(String, Ic<f64>)> = [1e-4, 1e-6, 1e-8]
            .into_iter()
            .map(|t| {
                let x = collinear(t);
                assert_eq!(lz(&x), 0.0, "fixture: L_z is not 0");
                (format!("β on the line at p_λ = {t:e}"), x)
            })
            .collect();
        check_beta_line_moving(&starts);
    }

    negative_control!(
    lookup_validation_ladder_clamp_rule_beta_line_moving_stands,
    "an L_z = 0 start with a control that does clamp, q₁ past q_max, is not represented as it is, so the check must \
     fail",
    expected = "a control clamps",
    check_beta_line_moving(&[("q₁ past q_max".into(), q1_start(true))])
);

    /// The same collinear start at `p_λ = 0`, `p_ρ = (q₀, 0)` along the line, bound (`E < 0`, `q₀ = 0.05`) and unbound
    /// (`E > 0`, `q₀ = 1.5`): `β` on the line clamps nothing, so every image locks with no control moved, boosted or
    /// not.
    fn check_beta_accepted(q0s: [f64; 2]) {
        let (t, want) = (0.0, 0);
        for q0 in q0s {
            let x = canonical_state([0.5, 0.3, 0.2], 0.8, 0.0, [q0, 0.0, t, 0.0]);
            assert_eq!(lz(&x), 0.0, "fixture: L_z is not 0");
            check_accepted(
                &format!("β on the line at p_λ = {t:e}, E = {:.3}", energy(&x)),
                &x,
                want,
            );
        }
    }

    #[test]
    fn lookup_validation_ladder_clamp_rule_beta_accepted() {
        assert!(
            energy(&canonical_state(
                [0.5, 0.3, 0.2],
                0.8,
                0.0,
                [0.05, 0.0, 0.0, 0.0]
            )) < 0.0
                && energy(&canonical_state(
                    [0.5, 0.3, 0.2],
                    0.8,
                    0.0,
                    [1.5, 0.0, 0.0, 0.0]
                )) > 0.0,
            "fixture: the two starts are not one bound and one unbound"
        );
        check_beta_accepted([0.05, 1.5]);
    }

    negative_control!(
    lookup_validation_ladder_clamp_rule_beta_accepted,
    "with p_ρ past q_max the same start locks with z_q0 clamped and moved, so the check that no control moves must \
     fail",
    expected = "moved controls are not 0b0",
    check_beta_accepted([0.05, 3.0])
);

    /// `L_z = 0` with `A = a·q₁ ≠ 0` cancelled by `B = −b·q₂` (`β = π/2`), `q₁ = 2.5` past `q_max`: `q₁`'s clamp moves
    /// `L_z` by `a·Δq ≠ 0`, so it is rejected in every gauge. `balanced` false sets `q₂ = 0`, `L_z = a·q₁ > 0`, which the
    /// clamp keeps positive.
    fn q1_start(balanced: bool) -> Ic<f64> {
        let (m, alpha) = ([1.0 / 3.0; 3], 1.1);
        let (a, b) = ab(m, alpha);
        let q2 = if balanced { a * 2.5 / b } else { 0.0 };
        canonical_state(m, alpha, std::f64::consts::FRAC_PI_2, [0.3, 2.5, q2, 0.2])
    }

    fn check_q1_rejected(balanced: bool) {
        let x = q1_start(balanced);
        let (m, alpha) = ([1.0 / 3.0; 3], 1.1);
        let (a, b) = ab(m, alpha);
        assert!(
            a * 2.5 / b < Q_MAX * (1.0 - 2.0 * EPS_Q),
            "fixture: q₂ is past q_max"
        );
        check_rejected(&format!("q₁'s clamp at L_z = {:.1e}", lz(&x)), &x, Z_Q1);
    }

    #[test]
    fn lookup_validation_ladder_clamp_rule_q1_rejected() {
        check_q1_rejected(true);
    }

    negative_control!(
    lookup_validation_ladder_clamp_rule_q1_rejected,
    "with q₂ = 0, L_z = a·q₁ > 0 and the clamp keeps it positive, so the check expecting a rejection must fail",
    expected = "is not rejected naming L_z's class",
    check_q1_rejected(false)
);

    /// `q₀` past `q_max`: its clamp never moves `L_z` and lowers `E` (`ΔE = Δq·(q₀ + q₀')/2μ_ρ < 0`), here keeping `E > 0`,
    /// at `L_z = 0` and at `L_z ≠ 0`, so it stands in every gauge. `with_q1` also puts `q₁ = 2.5` past `q_max`, balanced
    /// by `q₂` to `L_z = 0`, whose clamp is rejected.
    fn check_q0_accepted(with_q1: bool) {
        let (m, alpha, beta) = ([1.0 / 3.0; 3], 1.1, std::f64::consts::FRAC_PI_2);
        let (a, b) = ab(m, alpha);
        let starts = if with_q1 {
            vec![[3.0, 2.5, a * 2.5 / b, 0.0]]
        } else {
            vec![[3.0, 0.0, 0.0, 0.0], [3.0, 0.4, -0.5, 0.6]]
        };
        for q in starts {
            let x = canonical_state(m, alpha, beta, q);
            // After the clamp, q₀ = q_max: E stays above 0.
            let after = canonical_state(m, alpha, beta, [Q_MAX, q[1].min(Q_MAX), q[2], q[3]]);
            assert!(energy(&after) > 0.0, "fixture: the clamp makes E < 0");
            check_accepted(&format!("q₀'s clamp at q = {q:?}"), &x, Z_Q0);
        }
    }

    #[test]
    fn lookup_validation_ladder_clamp_rule_q0_accepted() {
        check_q0_accepted(false);
    }

    negative_control!(
    lookup_validation_ladder_clamp_rule_q0_accepted,
    "with q₁ also past q_max at L_z = 0, q₁'s clamp moves L_z, so the check expecting the clamp to stand must fail",
    expected = "is refused",
    check_q0_accepted(true)
);

    /// Extreme-mass-ratio rest starts, past `μ_max`: at rest `L_z = 0` and `E = U < 0`, and the mass clamp keeps both,
    /// so it stands in every gauge, boosted or not. `moving` gives the third start `L_z = 0` with `A = a·q₁ ≠ 0`
    /// cancelled by `B`, where the clamp changes `μ_ρ` and `μ_λ` by different ratios and so moves `L_z`
    /// (`ΔL_z = A(√(μ_ρ/μ_ρ') − √(μ_λ/μ_λ'))`), which is rejected.
    fn check_mass_accepted(moving: bool) {
        let starts: [([f64; 3], f64); 3] = [
            ([1.0, 1e-3, 1e-3], 0.8),
            ([1e3, 1.0, 1.0], 0.8),
            ([1.0, 1e-3, 0.5], 1.4),
        ];
        for (k, &(m, alpha)) in starts.iter().enumerate() {
            let t: f64 = m.iter().sum();
            let (a, b) = ab(m.map(|v| v / t), alpha);
            let beta = std::f64::consts::FRAC_PI_2;
            let q = if moving && k == 2 {
                [0.0, 0.5, a * 0.5 / b, 0.0]
            } else {
                [0.0; 4]
            };
            let x = canonical_state(m, alpha, beta, q);
            let e = encode::<Defaults, f64>(&x);
            let bits = e.report.clamped_controls;
            assert!(
                bits & Z_MASS != 0 && bits & !Z_MASS == 0,
                "fixture: masses {m:?} clamp {bits:#b}, not the masses alone"
            );
            check_accepted(&format!("the mass clamp at m = {m:?}, q = {q:?}"), &x, bits);
        }
    }

    #[test]
    fn lookup_validation_ladder_clamp_rule_mass_accepted() {
        check_mass_accepted(false);
    }

    negative_control!(
    lookup_validation_ladder_clamp_rule_mass_accepted,
    "a moving L_z = 0 start with A ≠ 0 has its L_z moved by the mass clamp, so the check expecting it to stand must fail",
    expected = "is refused",
    check_mass_accepted(true)
);

    /// The rule itself (§ "The zero class in floating point", "The class a clamp moves"): a constant in class 0 before the
    /// clamp takes the class of its move at the move's bound, whatever its decoded value after; any other takes the class
    /// of its value after at that value's bound. `band` is the zero class's `k·ε`.
    fn check_rule(band: f64) {
        let before = |lz: f64, e: f64| Classes {
            lz,
            lz_scale: 1.0,
            e,
            e_scale: 1.0,
        };
        let moves = |lz: f64, lz_after: f64, e: f64, e_after: f64| Moves {
            lz,
            lz_scale: 1e-13,
            e,
            e_scale: 1e-13,
            lz_after,
            lz_after_scale: 1.0,
            e_after,
            e_after_scale: 1.0,
        };
        let verdict = |b: Classes, m: Moves| changed(&b, &after(&b, &m, band), band);
        // L_z in class 0: a move of 10⁻¹² against its bound of 10⁻¹³ is a sign, though the decoded value is in class 0.
        assert_eq!(
            verdict(before(1e-20, -1.0), moves(1e-12, 1e-20, 0.0, -1.0)),
            Some(Class::Rotation),
            "a move outside its own band is read as rounding"
        );
        // A move inside its own band is no change, though the decoded value is outside the band.
        assert_eq!(
            verdict(before(1e-20, -1.0), moves(1e-30, 0.5, 0.0, -1.0)),
            None,
            "the class after a clamp is read from the decoded value, not the move"
        );
        // L_z outside class 0: the value after decides, at its own bound.
        assert_eq!(
            verdict(before(0.3, -1.0), moves(-0.5, -0.2, 0.0, -1.0)),
            Some(Class::Rotation),
            "L_z's sign flipped by the clamp is no change"
        );
        assert_eq!(
            verdict(before(0.3, -1.0), moves(-0.1, 0.2, 0.0, -1.0)),
            None,
            "L_z kept positive by the clamp is a change"
        );
        // E in class 0: its move's sign is its class after.
        assert_eq!(
            verdict(before(0.3, 1e-20), moves(0.0, 0.3, -1e-12, 1e-20)),
            Some(Class::Energy),
            "E's move outside its own band is read as rounding"
        );
    }

    #[test]
    fn lookup_validation_ladder_clamp_rule_rule() {
        check_rule(ZERO_CLASS.number() * f64::EPSILON);
    }

    negative_control!(
    lookup_validation_ladder_clamp_rule_rule,
    "a band of 10³, ten times the move over its bound, swallows the move, so the check that it is a sign must fail",
    expected = "a move outside its own band is read as rounding",
    check_rule(1e3)
);

    /// Each clamped control's move against the contract's closed form, evaluated here from the encoded parameters and the
    /// clamp's image `σ(z)` (§ "The class a clamp moves"; dd_decoder §3.2, §3.4), within the zero class's band of the
    /// move's own bound, with its direction: `β` at a collinear start, where the periodic link clamps nothing, both
    /// moves exactly 0; `q₁`, `ΔL_z = a·Δq`
    /// and `ΔE = Δq(q₁ + q₁')/2μ_ρ < 0`; `q₀`, `ΔL_z` in class 0 and `ΔE = Δq(q₀ + q₀')/2μ_ρ < 0`; a rest start's
    /// masses, `ΔL_z` in class 0 and `E` after equal to `U` at the clamped masses, below 0. `sign` multiplies the
    /// expected `q₁` move of `L_z`.
    fn check_closed_forms(sign: f64) {
        let k = ZERO_CLASS.number() * f64::EPSILON;
        let within = |got: f64, want: f64, bound: f64, what: &str| {
            assert!(
                (got - want).abs() <= k * bound,
                "{what} is {got:e}, not the closed form's {want:e} within k·ε·{bound:e}"
            );
        };
        let moved = |x: &Ic<f64>, want: u32| {
            let e = encode::<Defaults, f64>(x);
            assert_eq!(
                e.report.clamped_controls, want,
                "fixture: the clamped controls"
            );
            let ext = Extents::entered(x, e.canonical.lambda);
            let mv = moves::<Defaults>(&e, &e.z.z, &ext);
            (e, mv)
        };
        let mu_rho = |m: [f64; 3]| m[0] * m[1] / (m[0] + m[1]);
        // β at a collinear start, p_λ = (0.3, 0): on the line, inside the circle, so no control clamps and nothing moves.
        {
            let (_, mv) = moved(&collinear(0.3), 0);
            assert!(
                mv.lz == 0.0 && mv.e == 0.0,
                "an unclamped start's moves are ΔL_z = {:e}, ΔE = {:e}, not 0",
                mv.lz,
                mv.e
            );
        }
        // q₁ past q_max at L_z = 0.
        {
            let (e, mv) = moved(&q1_start(true), Z_Q1);
            let m = e.canonical.ic.m;
            let (a, _) = ab(m, e.blocks.alpha);
            let q = e.blocks.jacobi.p_rho[1];
            let qc = Q_MAX * (2.0 * sigma(e.z.z[3]) - 1.0);
            within(mv.lz, sign * a * (qc - q), mv.lz_scale, "q₁'s ΔL_z");
            assert!(mv.lz < 0.0, "q₁'s ΔL_z is not −sign(q₁)·a");
            within(
                mv.e,
                (qc - q) * (q + qc) / (2.0 * mu_rho(m)),
                mv.e_scale,
                "q₁'s ΔE",
            );
            assert!(mv.e < 0.0, "q₁'s ΔE is not below 0");
        }
        // q₀ past q_max.
        {
            let x = canonical_state([1.0 / 3.0; 3], 1.1, 1.2, [3.0, 0.4, -0.5, 0.6]);
            let (e, mv) = moved(&x, Z_Q0);
            let m = e.canonical.ic.m;
            let q = e.blocks.jacobi.p_rho[0];
            let qc = Q_MAX * (2.0 * sigma(e.z.z[2]) - 1.0);
            within(mv.lz, 0.0, mv.lz_scale, "q₀'s ΔL_z");
            within(
                mv.e,
                (qc - q) * (q + qc) / (2.0 * mu_rho(m)),
                mv.e_scale,
                "q₀'s ΔE",
            );
            assert!(mv.e < 0.0, "q₀'s ΔE is not below 0");
        }
        // A rest start's masses.
        {
            let x = canonical_state([1.0, 1e-3, 1e-3], 0.8, 1.3, [0.0; 4]);
            let bits = encode::<Defaults, f64>(&x).report.clamped_controls;
            let (e, mv) = moved(&x, bits);
            within(mv.lz, 0.0, mv.lz_scale, "the masses' ΔL_z");
            let mc = kernel::decode::mass::decode::<Defaults, f64>([e.z.z[6], e.z.z[7]]).m;
            let (alpha, beta) = (e.blocks.alpha, e.blocks.beta);
            let after = canonical_state(mc, alpha, beta, [0.0; 4]);
            within(
                mv.e_after,
                energy(&after),
                mv.e_after_scale,
                "E after the mass clamp",
            );
            assert!(
                mv.e_after < 0.0,
                "E after a rest start's mass clamp is not below 0"
            );
        }
    }

    #[test]
    fn lookup_validation_ladder_clamp_closed_forms() {
        check_closed_forms(1.0);
    }

    negative_control!(
    lookup_validation_ladder_clamp_closed_forms,
    "q₁'s move of L_z with its sign flipped is not the contract's closed form, so the check must fail",
    expected = "q₁'s ΔL_z is",
    check_closed_forms(-1.0)
);

    // ── the band's k against the rounding, each measurement on its own ───────────────────────────────────

    /// `C`'s rounding of `L_z` and `E` against its bound, in units of `ε`, over gauge images of `n` fuzzed states (offset
    /// and boost on `[−8, 8)²`, any rotation, scale `2^[−12, 12]`, either parity): two images of one state are one
    /// physical state up to the mirror, which `C` no longer undoes and which negates `L_z` and keeps `E`, so `L_z` is
    /// read with its image's parity; then `|v₁ − v₂| ≤ ρ·ε·(S₁ + S₂)` where `ρ` bounds each one's rounding over its
    /// bound, and the worst `|v₁ − v₂|/(ε(S₁ + S₂))` is a measurement of `ρ`; and for `n` collinear states moving along
    /// their line, whose `L_z` is 0 exactly, `|L_z|/(ε·S_{L_z})` of one image. `canonical_only` reads the bounds at `R =
    /// P = 0`, the canonical state's alone.
    fn measure_gauge(n: usize, canonical_only: bool) -> f64 {
        let eps = f64::EPSILON;
        let mut rng = Rng(0x2E80_0037);
        let bounds = |g: &Ic<f64>, c: &kernel::encode::Encoded<f64>| {
            let ext = if canonical_only {
                (0.0, 0.0)
            } else {
                contract_extents(g, c.canonical.lambda)
            };
            contract_bounds(&c.canonical.ic, ext)
        };
        let ratio = |d: f64, s: f64| if d == 0.0 { 0.0 } else { d / (eps * s) };
        let mut worst = 0.0_f64;
        for _ in 0..n {
            let x = random_state(&mut rng);
            let ((g1, parity1), (g2, parity2)) = (
                signed_image(&mut rng, &x, 8.0, 12.0),
                signed_image(&mut rng, &x, 8.0, 12.0),
            );
            let (e1, e2) = (encode::<Defaults, f64>(&g1), encode::<Defaults, f64>(&g2));
            let (c1, c2) = (Classes::of(&e1.canonical.ic), Classes::of(&e2.canonical.ic));
            let (s1, s2) = (bounds(&g1, &e1), bounds(&g2, &e2));
            worst = worst
                .max(ratio(
                    (parity1 * c1.lz - parity2 * c2.lz).abs(),
                    s1.0 + s2.0,
                ))
                .max(ratio((c1.e - c2.e).abs(), s1.1 + s2.1));
        }
        for _ in 0..n {
            let mut x = random_state(&mut rng);
            x.r = x.r.map(|v| [v[0], 0.0]);
            x.p = x.p.map(|v| [v[0], 0.0]);
            let g = random_image(&mut rng, &x, 8.0, 12.0);
            let e = encode::<Defaults, f64>(&g);
            let c = Classes::of(&e.canonical.ic);
            worst = worst.max(ratio(c.lz.abs(), bounds(&g, &e).0));
        }
        worst
    }

    /// `k` is at least 4× above `C`'s measured rounding against its bound (the first measurement).
    fn check_gauge_k(k: f64, canonical_only: bool) {
        let worst = measure_gauge(1 << 13, canonical_only);
        println!("zero_class: C's rounding {worst:.3e} ε of its bound; k = {k:e}");
        assert!(
            4.0 * worst <= k,
            "C's rounding, {worst:.3e} ε of its bound, is not within k = {k:e} by 4×"
        );
    }

    #[test]
    fn lookup_validation_ladder_zero_band_measure_gauge() {
        check_gauge_k(ZERO_CLASS.number(), false);
    }

    negative_control!(
    lookup_validation_ladder_zero_band_measure_gauge,
    "the canonical state's bound alone misses the entry's translation and boost, so C's rounding exceeds it",
    expected = "is not within k",
    check_gauge_k(ZERO_CLASS.number(), true)
);

    /// A `z` past its clamp: controls on `[−1.5, 1.5]`, one or two of them pushed past the clamp (`|z| ∈ [16, 22]` for
    /// `α` and the momenta, `[8, 12]` for the masses), decoded. A push of `z_β` clamps nothing, `β` being periodic; a
    /// state with no other push is one [`measure_moves`] passes over.
    fn clamped_state(rng: &mut Rng) -> Ic<f64> {
        let mut z: [f64; 8] = std::array::from_fn(|_| rng.uniform(-1.5, 1.5));
        for _ in 0..1 + (rng.next() & 1) {
            let k = (rng.next() % 8) as usize;
            let sign = if rng.next() & 1 == 1 { 1.0 } else { -1.0 };
            z[k] = sign
                * if k < 6 {
                    rng.uniform(16.0, 22.0)
                } else {
                    rng.uniform(8.0, 12.0)
                };
        }
        d(z)
    }

    /// The moves' and the values after them, their rounding against their bounds, in units of `ε`, over two gauge images
    /// each of `n` clamped states (offset and boost on `[−4, 4)²`, scale `2^[−4, 4]`, parity kept), the pair taken where
    /// both images clamp the same controls, so that they are one canonical state and one clamp: `|v₁ − v₂|/(ε(s₁ + s₂))`
    /// for `ΔL_z`, `ΔE`, and `L_z` and `E` after; and for moves 0 in exact arithmetic (a collinear start with `p_λ = 0`,
    /// where nothing clamps, and `q₀`'s `ΔL_z`), `|Δ|/(ε·s)` of one image. `by_difference` replaces each move by the
    /// difference of the two rounded values, after (the decode of the clamped `z`) less before (`C(x)`), the form the
    /// contract forbids.
    fn measure_moves(n: usize, by_difference: bool) -> (f64, usize) {
        let eps = f64::EPSILON;
        let mut rng = Rng(0x2E80_003A);
        let ratio = |d: f64, s: f64| if d == 0.0 { 0.0 } else { d / (eps * s) };
        let of = |g: &Ic<f64>| {
            let e = encode::<Defaults, f64>(g);
            let mut mv = moves::<Defaults>(&e, &e.z.z, &Extents::entered(g, e.canonical.lambda));
            if by_difference {
                let (b, a) = (Classes::of(&e.canonical.ic), Classes::of(&d(e.z.z)));
                mv.lz = a.lz - b.lz;
                mv.e = a.e - b.e;
            }
            (e.report.clamped_controls, mv)
        };
        let mut worst = 0.0_f64;
        let mut pairs = 0;
        for _ in 0..n {
            let x = clamped_state(&mut rng);
            let (g1, g2) = (
                proper_image(&mut rng, &x, 4.0, 4.0),
                proper_image(&mut rng, &x, 4.0, 4.0),
            );
            let ((b1, m1), (b2, m2)) = (of(&g1), of(&g2));
            // Two images that clamp different controls (at a clamp's edge, the rounding's choice) are not one clamp.
            if b1 != b2 || b1 == 0 {
                continue;
            }
            pairs += 1;
            worst = worst
                .max(ratio((m1.lz - m2.lz).abs(), m1.lz_scale + m2.lz_scale))
                .max(ratio((m1.e - m2.e).abs(), m1.e_scale + m2.e_scale))
                .max(ratio(
                    (m1.lz_after - m2.lz_after).abs(),
                    m1.lz_after_scale + m2.lz_after_scale,
                ))
                .max(ratio(
                    (m1.e_after - m2.e_after).abs(),
                    m1.e_after_scale + m2.e_after_scale,
                ));
        }
        for _ in 0..n / 4 {
            let m = std::array::from_fn(|_| rng.uniform(0.1, 1.0));
            let alpha = rng.uniform(0.3, 1.3);
            let at_line = canonical_state(m, alpha, 0.0, [rng.uniform(-1.0, 1.0), 0.0, 0.0, 0.0]);
            let q0 = canonical_state(
                m,
                alpha,
                rng.uniform(0.3, 2.8),
                [
                    3.0,
                    rng.uniform(-1.0, 1.0),
                    rng.uniform(-1.0, 1.0),
                    rng.uniform(-1.0, 1.0),
                ],
            );
            for x in [at_line, q0] {
                let (_, mv) = of(&random_image(&mut rng, &x, 4.0, 4.0));
                worst = worst.max(ratio(mv.lz.abs(), mv.lz_scale));
            }
        }
        (worst, pairs)
    }

    /// `k` is at least 4× above the moves' and after-values' measured rounding against their bounds ('s
    /// second measurement).
    fn check_moves_k(k: f64, by_difference: bool) {
        let n = 1 << 12;
        let (worst, pairs) = measure_moves(n, by_difference);
        println!("zero_class: the moves' rounding {worst:.3e} ε of their bound over {pairs} pairs; k = {k:e}");
        assert!(
            pairs >= n / 2,
            "fixture: only {pairs} of {n} pairs are one clamp"
        );
        assert!(
            4.0 * worst <= k,
            "the moves' rounding, {worst:.3e} ε of their bound, is not within k = {k:e} by 4×"
        );
    }

    #[test]
    fn lookup_validation_ladder_zero_band_moves_random_images() {
        check_moves_k(ZERO_CLASS.number(), false);
    }

    negative_control!(
    lookup_validation_ladder_zero_band_moves_random_images,
    "a move as the difference of two rounded values carries their rounding, far above the move's own bound",
    expected = "is not within k",
    check_moves_k(ZERO_CLASS.number(), true)
);

    // ── the α = 0 pole ─────────────────────────────────────────────────────────────────────────────

    /// Masses for the pole starts: unequal (so `U`'s gradient in `λ` at the pole is not 0) and equal.
    const POLE_MASSES: [[f64; 3]; 2] = [[0.5, 0.3, 0.2], [1.0 / 3.0; 3]];

    /// A start at the `α = 0` pole (`b = 0`, body 2 at the inner pair's centre of mass, `β` undefined; `canonical_state`
    /// is given `β = 0.7`, which `b = 0` erases), the inner pair breathing along `ρ` with `q₀` and `q₁ = 0`, so `A = 0`,
    /// `λ × p_λ = 0` and `L_z = 0`, and `p_λ = t·(cos φ, sin φ)`.
    fn pole_start(m: [f64; 3], q0: f64, t: f64, phi: f64) -> Ic<f64> {
        canonical_state(m, 0.0, 0.7, [q0, 0.0, t * phi.cos(), t * phi.sin()])
    }

    /// The verdict on `x` and its 64 gauge images, plus `x` itself (on `λ̃ = 0` exactly): `Ok` where lookup locks it
    /// with `α` among the clamped controls, `Err` naming what it gave otherwise.
    fn pole_verdicts(x: &Ic<f64>) -> Vec<Result<(), String>> {
        let mut all = vec![*x];
        all.extend(images(x, 0x2E80_0591));
        all.iter()
            .map(|g| match exact(&latent(), Exact::Physical(*g)) {
                Ok(l) if l.notices.moved.controls & 1 == 1 => Ok(()),
                other => Err(format!("{other:?}")),
            })
            .collect()
    }

    /// at the pole a clamp of `α` with `p_λ ≠ 0` is rejected in every gauge, naming `L_z`'s class and `α` among the
    /// controls, whatever `p_λ`'s direction (along `ρ`, across it, between) and however small above rounding, bound or
    /// unbound, equal masses or not.
    fn check_pole_rejected(t: f64) {
        for m in POLE_MASSES {
            for q0 in [0.1, 1.5] {
                for phi in [0.0, std::f64::consts::FRAC_PI_2, 2.3] {
                    let x = pole_start(m, q0, t, phi);
                    assert!(lz(&x).abs() <= 1e-15, "fixture: L_z is not 0");
                    let mut all = vec![x];
                    all.extend(images(&x, 0x2E80_0592));
                    for (k, g) in all.iter().enumerate() {
                        match exact(&latent(), Exact::Physical(*g)) {
                        Err(Rejected {
                            layer: Layer::Hypercube,
                            failed:
                                Failed::Clamp {
                                    controls,
                                    class: Class::Rotation,
                                },
                        }) => assert_eq!(
                            controls & 1,
                            1,
                            "pole, m = {m:?}, p_λ = {t:e}: image {k} does not name α"
                        ),
                        other => panic!(
                            "pole, m = {m:?}, q₀ = {q0}, p_λ = {t:e} at φ = {phi}: image {k} is not rejected \
                             naming L_z's class: {other:?}"
                        ),
                    }
                    }
                }
            }
        }
    }

    #[test]
    fn lookup_validation_ladder_pole_rejected() {
        check_pole_rejected(1e-2);
        check_pole_rejected(1e-9);
    }

    negative_control!(
    lookup_validation_ladder_pole_rejected,
    "with p_λ = 0 the pole's clamp moves L_z by nothing, so it stands and the check expecting it rejected must fail",
    expected = "is not rejected",
    check_pole_rejected(0.0)
);

    /// at the pole a clamp of `α` with `p_λ = 0` is accepted in every gauge, boosts included (where `p_λ` is 0
    /// only within its rounding), bound or unbound, the inner pair breathing either way; one physical state, one verdict.
    fn check_pole_accepted(t: f64) {
        for m in POLE_MASSES {
            for q0 in [0.1, -0.1, 1.5] {
                let x = pole_start(m, q0, t, 0.4);
                for (k, v) in pole_verdicts(&x).iter().enumerate() {
                    if let Err(e) = v {
                        panic!(
                            "pole, m = {m:?}, q₀ = {q0}, p_λ = {t:e}: image {k} is refused: {e}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn lookup_validation_ladder_pole_accepted() {
        let (bound, unbound) = (
            pole_start(POLE_MASSES[0], 0.1, 0.0, 0.0),
            pole_start(POLE_MASSES[0], 1.5, 0.0, 0.0),
        );
        assert!(
            energy(&bound) < 0.0 && energy(&unbound) > 0.0,
            "fixture: the starts are not one bound and one unbound"
        );
        check_pole_accepted(0.0);
    }

    negative_control!(
    lookup_validation_ladder_pole_accepted,
    "at p_λ = 10⁻⁶ the worst case over β moves L_z off 0, so the clamp is rejected and the check expecting it to stand \
     must fail",
    expected = "is refused",
    check_pole_accepted(1e-6)
);
}
