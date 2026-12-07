//! Encode `E = (block inverses) ∘ C` on the CPU, at f64 and f32, the one source's two instantiations
//! (`kernel::encode`). The GPU-f32 build's checks are `engine/tests/encode_gpu.rs`.
//! - `encode_block_inverses`: forward substituted into inverse for fuzzed interior `z`, under the default links and
//!   under a second selection: the Jacobi map, `α` and `β` recover the decoder's own, and each block recovers its `z`;
//!   a `|q| > q_max` input sets `lookup_clamped`.
//! - `encode_clamp_edges`: each control's clamp bit at its edge, one step either side, for every link of both
//!   selections; a clamped input's `z` is the clamp's image; the simplex corner gives no NaN.
//! - `encode_collinear_beta`: dd_encode §5 test 10 at the Euler landmarks, `λ̃_y ∈ {−1e-13, −0, +0, +1e-13}`, and
//!   the pole landmark on its own.
//! - `encode_t1_gauge`: dd_encode §5 test 2, T1 as the equivariance: `E(g·x) = E(x)` over random `g` per §3.3,
//!   the mirrored `E(x)` where `g` mirrors, on interior states, across the `λ̃_y = 0` seam, and the old tie twice.
//! - `encode_t1_full_state_mirror`: `E(Π·x)` is the mirrored `E(x)` with `Π` on every `rᵢ` and `pᵢ`.
//! - `encode_notices`: canonical inputs raise no notice, `lookup_rescaled` included (step 0 skipped within `τ_I`);
//!   each operation forced alone raises exactly its own, `lookup_rescaled` with its `λ`.
//! - `stage_encode_native`: the compute entry points `kernel::stage::encode::{encode, beta}`, called natively, write
//!   each sample's encode and `β` in their word layout, and nothing past the last sample.
//!
//! **Tolerances.** The plan is unclear here (dd_decoder §5 test 1 asks only for a "precision-appropriate tolerance");
//! chose each a multiple of the precision's epsilon, set from the worst case these tests measure and print, with
//! headroom.
//! `z` is compared only on the interior, `|z| ≤ 4`, where `d logit/ds` and `d artanh/dt` are bounded (dd_encode §3.5).
//! `ε_phys` is not yet calibrated; test 10's "within `ε_phys`" components are held to a multiple of the
//! precision's epsilon, tighter than any round-trip tolerance over interior `z`.
//!
//! **Domain** (pitfalls §10): encode alone, on states held fixed; no trajectory.

use kernel::decode::config::reconstruct;
use kernel::decode::mass::from_masses;
use kernel::decode::momentum::to_particles;
use kernel::decode::{decode, Ic, Latent};
use kernel::encode::blocks::{alpha, beta, clamps, guard, jacobi, Ends, SimplexClamp};
use kernel::encode::{encode, Encoded, Report};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::{
    Alpha, Beta, Defaults, Link, LinkReal, Momentum, PeriodicBeta, Select, Selection, SigmoidAlpha,
    SigmoidQ, SoftmaxTanh, SoftsignAlpha, SoftsignQ, StickBreaking, TanhAlpha, TanhQ,
};
use kernel::payload::PayloadReal;
use kernel::real::IeeeBits;
use kernel::stage::decode::{ic_words, write_ic};
use kernel::stage::encode::{
    beta as beta_entry, encode as encode_entry, encode_words, notices, read_encoded, write_encoded,
    EncodeOut,
};
use spirv_std::glam::UVec3;
use validation::decode_f32_eps::SplitMix;
use validation::gauge::{uniform, Gauge};
use validation::negative_control;

/// The second selection: the edge-reaching simplex link and the tanh and softsign links, so that every inverse kind
/// is exercised (dd_encode §4 seam 2/13: a link swapped, encode's inverse swaps with it).
type Alt = Select<StickBreaking, TanhAlpha, PeriodicBeta, TanhQ, SoftsignQ, SigmoidQ, TanhQ>;

// ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

/// A precision encode is instantiated at, with conversions to and from f64 for the checks.
trait P: LinkReal + IeeeBits + PayloadReal + std::fmt::LowerExp {
    fn of(x: f64) -> Self;
    fn f(self) -> f64;
    fn eps() -> f64;
    fn up(self) -> Self;
    fn down(self) -> Self;
    fn bits(self) -> u64;
}

impl P for f64 {
    fn of(x: f64) -> f64 {
        x
    }
    fn f(self) -> f64 {
        self
    }
    fn eps() -> f64 {
        f64::EPSILON
    }
    fn up(self) -> f64 {
        self.next_up()
    }
    fn down(self) -> f64 {
        self.next_down()
    }
    fn bits(self) -> u64 {
        self.to_bits()
    }
}

impl P for f32 {
    fn of(x: f64) -> f32 {
        x as f32
    }
    fn f(self) -> f64 {
        f64::from(self)
    }
    fn eps() -> f64 {
        f64::from(f32::EPSILON)
    }
    fn up(self) -> f32 {
        self.next_up()
    }
    fn down(self) -> f32 {
        self.next_down()
    }
    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }
}

fn ic_of<R: P>(x: &Ic<f64>) -> Ic<R> {
    Ic {
        m: x.m.map(R::of),
        r: x.r.map(|v| v.map(R::of)),
        p: x.p.map(|v| v.map(R::of)),
    }
}

/// A random interior `z`, each control uniform on `[−span, span)`.
fn random_z<R: P>(rng: &mut SplitMix, span: f64) -> [R; 8] {
    std::array::from_fn(|_| R::of(uniform(rng, -span, span)))
}

/// The bits of every output of `e`: `z`, `α`, `β`, `λ` and the notices.
fn out_bits<R: P>(e: &Encoded<R>) -> Vec<u64> {
    let r = &e.report;
    e.z.z
        .iter()
        .chain(&[e.blocks.alpha, e.blocks.beta, r.lambda])
        .map(|x| x.bits())
        .chain([u64::from(r.coincident), u64::from(r.clamped_controls)])
        .collect()
}

/// The interior span of the fuzzed controls: `|z| ≤ 4`, inside every clamp (the module's note).
const SPAN: f64 = 4.0;

// ── encode_block_inverses ───────────────────────────────────────────────────────────────────────────────────────────

/// The worst errors of the forward-into-inverse check, in eps: the Jacobi map, `α` and `β`, then `z`'s config,
/// momentum and mass blocks.
#[derive(Debug, Default)]
struct BlockWorst {
    jacobi: f64,
    angles: f64,
    config: f64,
    momentum: f64,
    mass: f64,
}

/// Limits on [`BlockWorst`], in eps.
struct BlockLimits {
    jacobi: f64,
    angles: f64,
    z: f64,
}

/// `|a − b|` over `scale`, in eps.
fn err<R: P>(a: R, b: R, scale: f64) -> f64 {
    (a.f() - b.f()).abs() / (scale * R::eps())
}

/// [`err`] on the circle: `a − b` reduced by whole periods `2π̂` first, `z_β` and `z_β + 2π` being one state, the
/// decoder's `z_β` anywhere on the line and the encode's representative in `[−π̂/2, 3π̂/2]`.
fn circ_err<R: P>(a: R, b: R, scale: f64) -> f64 {
    let t = (R::PI_IMAGE + R::PI_IMAGE).f();
    let d = a.f() - b.f();
    (d - t * (d / t).round()).abs() / (scale * R::eps())
}

/// The larger of `a` and `b`, or NaN if either is (pitfalls §9): a worst-case fold that `f64::max` would make drop a
/// NaN error, so a NaN output fails the limit it is held to.
fn worse(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// The forward-into-inverse check on one decoded `z`: the Jacobi map on the decoded state recovers the decoder's `ρ̃`,
/// `λ̃`, `p_ρ` and `p_λ`; `α` and `β` from the decoder's `ρ̃` and `λ̃` recover its own; and the encode of the decoded
/// state recovers each block of `z`, with no notice.
fn check_block<S, R>(z: [R; 8], worst: &mut BlockWorst, limits: &BlockLimits)
where
    S: Selection,
    S::MassLink: SimplexClamp,
    R: P,
{
    let d = decode::<S, R>(&Latent::new(z));
    let j = jacobi(&d.ic);
    let pairs = [
        (j.rho_t, d.config.rho_t),
        (j.lambda_t, d.config.lambda_t),
        (j.p_rho, d.momentum.p_rho),
        (j.p_lambda, d.momentum.p_lambda),
    ];
    for (got, want) in pairs {
        for k in 0..2 {
            worst.jacobi = worse(worst.jacobi, err(got[k], want[k], 1.0));
        }
    }
    let (a, b) = (
        alpha(d.config.rho_t, d.config.lambda_t),
        beta(d.config.lambda_t),
    );
    worst.angles = worse(
        worse(worst.angles, err(a, d.config.alpha, 1.0)),
        circ_err(b, d.config.beta, 1.0),
    );
    let e = encode::<S, R>(&d.ic);
    for (k, (got, want)) in e.z.z.iter().zip(z).enumerate() {
        let x = if k == 1 {
            circ_err(*got, want, 1.0 + want.f().abs())
        } else {
            err(*got, want, 1.0 + want.f().abs())
        };
        let slot = match k {
            0 | 1 => &mut worst.config,
            2..=5 => &mut worst.momentum,
            _ => &mut worst.mass,
        };
        *slot = worse(*slot, x);
    }
    let at = format!("z = {z:?}");
    assert!(
        worst.jacobi <= limits.jacobi,
        "the Jacobi map misses the decoder's by {:.1} eps at {at}",
        worst.jacobi
    );
    assert!(
        worst.angles <= limits.angles,
        "α or β misses the decoder's by {:.1} eps at {at}",
        worst.angles
    );
    for (name, x) in [
        ("config", worst.config),
        ("momentum", worst.momentum),
        ("mass", worst.mass),
    ] {
        assert!(
            x <= limits.z,
            "the {name} block recovers z only to {x:.1} eps at {at}"
        );
    }
    assert!(
        !e.report.lookup_clamped(),
        "an interior decode raised a notice, {:?}, at {at}",
        e.report
    );
}

fn block_inverses<S, R>(seed: u64, limits: &BlockLimits) -> BlockWorst
where
    S: Selection,
    S::MassLink: SimplexClamp,
    R: P,
{
    let mut rng = SplitMix::new(seed);
    let mut worst = BlockWorst::default();
    for _ in 0..20_000 {
        check_block::<S, R>(random_z(&mut rng, SPAN), &mut worst, limits);
    }
    worst
}

const BLOCK_LIMITS: BlockLimits = BlockLimits {
    jacobi: 8.0,
    angles: 4.0,
    z: 4096.0,
};

/// A canonical state of `z` under the defaults with `p_ρ` set to `p_rho`.
fn with_p_rho<R: P>(z: [R; 8], p_rho: [R; 2]) -> Ic<R> {
    let d = decode::<Defaults, R>(&Latent::new(z));
    with_momenta(z, p_rho, d.momentum.p_lambda)
}

/// A canonical state of `z` under the defaults with its momenta set to `p_rho` and `p_lambda`.
fn with_momenta<R: P>(z: [R; 8], p_rho: [R; 2], p_lambda: [R; 2]) -> Ic<R> {
    let d = decode::<Defaults, R>(&Latent::new(z));
    let masses = from_masses(d.ic.m);
    Ic {
        p: to_particles(&masses, p_rho, p_lambda),
        ..d.ic
    }
}

/// `|q| > q_max` in `p_ρ`'s components, either sign: `lookup_clamped` and exactly the control's bit; and `q_max·(1 − ½ε)`,
/// past σ's clamp, too; a `q` well inside raises nothing.
fn check_q_clamp<R: P>() {
    let z = [R::zero(); 8];
    let q = R::Q_MAX;
    let cases = [
        ([R::of(2.5), R::zero()], 1u32 << 2),
        ([R::zero(), R::of(-2.5)], 1 << 3),
        ([q + q, R::zero()], 1 << 2),
        ([R::zero(), q * (R::one() - R::EPS_Q / R::of(2.0))], 1 << 3),
        ([R::of(1.9), R::of(-1.9)], 0),
    ];
    for (p_rho, bits) in cases {
        let e = encode::<Defaults, R>(&with_p_rho(z, p_rho));
        assert_eq!(
            e.report.clamped_controls, bits,
            "p_ρ = {p_rho:?} clamps controls {:#b}, not {bits:#b}",
            e.report.clamped_controls
        );
        assert_eq!(
            e.report.lookup_clamped(),
            bits != 0,
            "lookup_clamped is {} at p_ρ = {p_rho:?}",
            e.report.lookup_clamped()
        );
    }
    // `p_λ`'s components, `q₂` and `q₃`, each its own bit, and with `p_ρ`'s.
    let lambda_cases = [
        ([R::zero(); 2], [R::of(2.5), R::zero()], 1u32 << 4),
        ([R::zero(); 2], [R::zero(), R::of(-2.5)], 1 << 5),
        (
            [R::of(2.5), R::zero()],
            [R::zero(), R::of(2.5)],
            (1 << 2) | (1 << 5),
        ),
        (
            [R::zero(), R::of(-2.5)],
            [R::of(-2.5), R::zero()],
            (1 << 3) | (1 << 4),
        ),
    ];
    for (p_rho, p_lambda, bits) in lambda_cases {
        let e = encode::<Defaults, R>(&with_momenta(z, p_rho, p_lambda));
        assert_eq!(
            e.report.clamped_controls, bits,
            "p_ρ = {p_rho:?}, p_λ = {p_lambda:?} clamps controls {:#b}, not {bits:#b}",
            e.report.clamped_controls
        );
    }
    // The masses' bits 6 and 7, `μ₁ = log(m₁/m₀)` and `μ₂` past `±(1 − ε_μ)·μ_max = ±5(1 − 10⁻⁶)`: `log(0.99/0.004)`
    // is 5.5 and `log(0.006/0.004)` 0.4; `log(0.5/10⁻³)` and `log(0.499/10⁻³)` are 6.2.
    let base = with_p_rho(z, [R::zero(); 2]);
    for (m, bits) in [
        ([0.004, 0.99, 0.006], 1u32 << 6),
        ([0.004, 0.006, 0.99], 1 << 7),
        ([1e-3, 0.5, 0.499], (1 << 6) | (1 << 7)),
        ([0.3, 0.3, 0.4], 0),
    ] {
        let x = Ic {
            m: m.map(R::of),
            ..base
        };
        let e = encode::<Defaults, R>(&x);
        assert_eq!(
            e.report.clamped_controls, bits,
            "m = {m:?} clamps controls {:#b}, not {bits:#b}",
            e.report.clamped_controls
        );
    }
}

#[test]
fn encode_block_inverses() {
    let runs = [
        (
            "defaults f64",
            block_inverses::<Defaults, f64>(1, &BLOCK_LIMITS),
        ),
        (
            "defaults f32",
            block_inverses::<Defaults, f32>(2, &BLOCK_LIMITS),
        ),
        ("alt f64", block_inverses::<Alt, f64>(3, &BLOCK_LIMITS)),
        ("alt f32", block_inverses::<Alt, f32>(4, &BLOCK_LIMITS)),
    ];
    for (name, w) in runs {
        eprintln!("encode_block_inverses {name}: worst (eps) {w:?}");
    }
    check_q_clamp::<f64>();
    check_q_clamp::<f32>();
}

negative_control!(
    encode_block_inverses,
    "a z the decode does not reach must fail the block's recovery",
    expected = "block recovers z only to",
    {
        // `z_μ1 = 8` is past the mass clamp's image, `atanh(1 − ε_μ) ≈ 7.25`: the inverse returns the image.
        let mut z = [0.0f64; 8];
        z[6] = 8.0;
        check_block::<Defaults, f64>(z, &mut BlockWorst::default(), &BLOCK_LIMITS);
    }
);

// ── encode_clamp_edges ──────────────────────────────────────────────────────────────────────────────────────────

/// `L`'s clamp bit at the ends of the range the decode reaches, `lo` and `hi`, and one step past each: clear on the
/// range, set past it, at the codomain's ends and at a NaN. And the bit agrees with the inverse's own clamp outside a
/// band of `8·eps·max(|a|, |b|)` about each end, the rounding of the clamp's argument (`kernel::encode::blocks`' note):
/// past the band the inverse returns the clamp's image, bit for bit, as at the codomain's ends; inside it, it does not.
/// Returns the range.
fn check_edges<L, R>(name: &str) -> (R, R)
where
    L: Link<1, 1>,
    L::Codomain: Ends,
    R: P,
{
    let (a, b) = <L::Codomain as Ends>::ends::<R>();
    let [lo] = L::forward(L::inverse([a]));
    let [hi] = L::forward(L::inverse([b]));
    let at = |v: R| format!("{name} at v = {v:e}");
    for (v, clamped) in [
        (lo, false),
        (hi, false),
        (lo.down(), true),
        (hi.up(), true),
        (a, true),
        (b, true),
        (R::nan(), true),
    ] {
        assert_eq!(
            clamps::<L, R>(v),
            clamped,
            "the clamp bit is {} {}",
            !clamped,
            at(v)
        );
    }
    let band = R::of(8.0 * R::eps() * a.f().abs().max(b.f().abs()));
    let image = |v: R| L::inverse([v])[0].bits();
    for (v, end, clamped) in [
        (lo - band, a, true),
        (hi + band, b, true),
        (lo + band, a, false),
        (hi - band, b, false),
    ] {
        assert_eq!(
            image(v) == image(end),
            clamped,
            "the inverse's own clamp {} {}",
            if clamped { "did not act" } else { "acted" },
            at(v)
        );
        assert_eq!(
            clamps::<L, R>(v),
            clamped,
            "the clamp bit is {} {}",
            !clamped,
            at(v)
        );
    }
    (lo, hi)
}

/// `periodic_beta`, `β`'s one link: the offset `β = z_β + c`, `c = π̂/2`, its inverse `β − c` and its forward `z_β + c`
/// each one rounding at `R`, with no clamp on the period `[0, 2π̂]` the encode's `β` lies in, its ends included; outside
/// it, and at a NaN, the bit is set, which the encode's `β` never reaches. At the landmarks the offset is exact:
/// `0 ↦ −c`, `π̂ ↦ c` and back.
fn check_periodic<R: P>() {
    let (a, b) = <Beta as Ends>::ends::<R>();
    let c = R::PI_IMAGE / (R::one() + R::one());
    assert!(
        a == R::of(0.0) && (b.f() - std::f64::consts::TAU).abs() < 1e-3,
        "β's period is not [0, 2π̂]"
    );
    assert!(
        PeriodicBeta::inverse([R::zero()])[0] == -c
            && PeriodicBeta::inverse([R::PI_IMAGE])[0] == c
            && PeriodicBeta::forward([-c])[0] == R::zero()
            && PeriodicBeta::forward([c])[0] == R::PI_IMAGE
            && PeriodicBeta::forward([R::zero()])[0] == c,
        "periodic_beta is not exact at its landmarks"
    );
    for v in [a, b, R::of(1.0), R::of(3.0), b.down()] {
        assert_eq!(
            PeriodicBeta::inverse([v])[0].bits(),
            (v - c).bits(),
            "periodic_beta's inverse at {v:e}"
        );
        assert_eq!(
            PeriodicBeta::forward([v])[0].bits(),
            (v + c).bits(),
            "periodic_beta's forward at {v:e}"
        );
        assert!(
            !clamps::<PeriodicBeta, R>(v),
            "the clamp bit is set on the period at {v:e}"
        );
    }
    for v in [a.down(), b.up(), R::nan()] {
        assert!(
            clamps::<PeriodicBeta, R>(v),
            "the clamp bit is clear off the period at {v:e}"
        );
    }
}

fn edges_at<R: P>() {
    check_edges::<SigmoidAlpha, R>("sigmoid_alpha");
    check_edges::<TanhAlpha, R>("tanh_alpha");
    check_edges::<SoftsignAlpha, R>("softsign_alpha");
    check_periodic::<R>();
    check_edges::<SigmoidQ, R>("sigmoid_q");
    check_edges::<TanhQ, R>("tanh_q");
    check_edges::<SoftsignQ, R>("softsign_q");
}

/// The ends the codomains give: `α`'s `α_min` and the registry's `π/2`, `β`'s one period, 0 and `2π̂`, the momenta's
/// `±q_max`.
fn check_ends<R: P>() {
    let pi = R::PI_IMAGE;
    let cases = [
        (Alpha::ends::<R>(), (R::ALPHA_MIN, R::LIT_6), "α"),
        (Beta::ends::<R>(), (R::zero(), pi + pi), "β"),
        (Momentum::ends::<R>(), (-R::Q_MAX, R::Q_MAX), "q"),
    ];
    for (got, want, name) in cases {
        assert!(
            got.0.bits() == want.0.bits() && got.1.bits() == want.1.bits(),
            "{name}'s ends are {got:?}, not {want:?}"
        );
    }
}

/// A mass point `(m₀, r·m₀, 1 − m₀ − m₁)`, `m₀` a power of two, so `m₁/m₀ = r` exactly: `m₀ = 2⁻⁸` for `r > 1`, `¼`
/// otherwise, so that `m₂/m₀` stays well inside `e^{±cap}` for `r` near either edge.
fn ratio_point<R: P>(r: R) -> [R; 3] {
    let m0 = R::of(if r > R::one() { 1.0 / 256.0 } else { 0.25 });
    let m1 = r * m0;
    [m0, m1, R::one() - m0 - m1]
}

/// The `r` nearest `e^{target}` whose `log` is `target` exactly, searched over 64 steps either side; `None` if none.
fn exact_log<R: P>(target: R) -> Option<R> {
    let mut r = Float::exp(target);
    for _ in 0..64 {
        r = r.down();
    }
    (0..128)
        .map(|_| {
            r = r.up();
            r
        })
        .find(|r| Float::ln(*r) == target)
}

use spirv_std::num_traits::Float;

/// `softmax_tanh`'s clamp bits: `log(m₁/m₀)` exactly at `±cap` is not clamped, one step past is; each control alone.
fn check_softmax_edges<R: P>() {
    let cap = (R::one() - R::EPS_MU) * R::MU_MAX;
    for (sign, label) in [(R::one(), "+cap"), (-R::one(), "−cap")] {
        let target = sign * cap;
        let mut edge = exact_log(target).unwrap_or_else(|| panic!("no r with log r = {label}"));
        // The outermost `r` whose `log` is the edge exactly, and the next one out, whose `log` is past it.
        let out = |r: R| if sign > R::zero() { r.up() } else { r.down() };
        while Float::ln(out(edge)) == target {
            edge = out(edge);
        }
        let past = out(edge);
        let at_edge = ratio_point(edge);
        let past_edge = ratio_point(past);
        assert_eq!(
            <SoftmaxTanh as SimplexClamp>::clamps(at_edge),
            0,
            "softmax_tanh clamps at log(m₁/m₀) = {label} exactly"
        );
        assert_eq!(
            <SoftmaxTanh as SimplexClamp>::clamps(past_edge),
            1,
            "softmax_tanh does not clamp z_μ1 alone one step past {label}"
        );
        // The same edge on m₂: the second bit alone.
        let swap = |m: [R; 3]| [m[0], m[2], m[1]];
        assert_eq!(
            <SoftmaxTanh as SimplexClamp>::clamps(swap(past_edge)),
            2,
            "softmax_tanh does not clamp z_μ2 alone one step past {label}"
        );
        assert_eq!(
            SoftmaxTanh::inverse(past_edge)[0].bits(),
            SoftmaxTanh::inverse(ratio_point(Float::exp(sign * R::of(10.0))))[0].bits(),
            "softmax_tanh's own clamp did not act one step past {label}"
        );
    }
}

/// `stick_breaking`'s clamp bits on each of its controls, aimed by the table's arguments, `2(m₁ + m₂) − 1` and
/// `2m₂/(m₁ + m₂) − 1`, inside and past `±(1 − ε_μ)²`, a margin wide enough for either arithmetic. [`check_stick_flag`]
/// aims at the edge itself.
fn check_stick_edges<R: P>() {
    let keep = R::one() - R::EPS_MU;
    let cap = (keep * keep).f();
    // `s = m₁ + m₂` with `2s − 1` a little inside or past `±cap`, `u = ½`: bit 0 alone.
    let point = |s: f64, u: f64| -> [R; 3] {
        let (s, u) = (R::of(s), R::of(u));
        [R::one() - s, s * (R::one() - u), s * u]
    };
    let margin = 64.0 * R::eps();
    let cases = [
        (point((1.0 + cap * (1.0 - margin)) / 2.0, 0.5), 0u32),
        (point((1.0 + cap * (1.0 + margin)) / 2.0, 0.5), 1),
        (point((1.0 - cap * (1.0 + margin)) / 2.0, 0.5), 1),
        (point(0.5, (1.0 + cap * (1.0 - margin)) / 2.0), 0),
        (point(0.5, (1.0 + cap * (1.0 + margin)) / 2.0), 2),
        (point(0.5, (1.0 - cap * (1.0 + margin)) / 2.0), 2),
        (point(0.5, (1.0 - cap * (1.0 - margin)) / 2.0), 0),
    ];
    for (m, bits) in cases {
        // Past the clamp at `s` near 0 the point leaves the simplex at f32, and `guard` is how a mass gets here.
        let m = guard(m);
        assert_eq!(
            <StickBreaking as SimplexClamp>::clamps(m),
            bits,
            "stick_breaking clamps {:#b} at m = {m:?}, not {bits:#b}",
            <StickBreaking as SimplexClamp>::clamps(m)
        );
    }
}

/// Masses a relative `x` from control `k`'s clamp edge at the tiny end of its fraction: `v/t = x` for `z_k`, or
/// `w/t = x` where `large`.
fn stick_aimed<R: P>(k: usize, large: bool, x: f64) -> [R; 3] {
    let half = R::of(0.5);
    if k == 0 {
        let small = R::of(x);
        let rest = half * (R::one() - small);
        if large {
            [small, rest, rest]
        } else {
            [R::one() - small, half * small, half * small]
        }
    } else {
        let small = half * R::of(x);
        let big = half - small;
        if large {
            [half, small, big]
        } else {
            [half, big, small]
        }
    }
}

/// The clamp bit at `stick_breaking`'s edge is the inverse's clamp: each of the four clamps of `N`
/// (dd_generation_root §3.9's form), a relative `d` of `ladder` past the edge and short of it. Past it the bit is set
/// and `z` is the clamped value, read off the inverse deep past the edge; short of it neither. `ladder` starts where
/// `z` resolves `d` at `R`.
fn check_stick_flag<R: P>(flag: impl Fn([R; 3]) -> u32, ladder: &[f64]) {
    let e = R::EPS_MU.f();
    let end = 0.5 * e * (2.0 - e);
    for k in 0..2_usize {
        for large in [false, true] {
            let bit = 1_u32 << k;
            let inverse = |m: [R; 3]| <StickBreaking as Link<2, 3>>::inverse(m)[k].f();
            let held = inverse(stick_aimed::<R>(k, large, 0.25 * end));
            for &d in ladder {
                for (past, x) in [(true, end * (1.0 - d)), (false, end * (1.0 + d))] {
                    let m = stick_aimed::<R>(k, large, x);
                    let z = inverse(m);
                    let at_end = (z - held).abs() <= 2.0 * R::eps().f() * held.abs();
                    assert_eq!(
                        (flag(m), at_end),
                        (if past { bit } else { 0 }, past),
                        "control {k}, large side {large}, d = {d:e}, m = {m:?}: bits and clamped, z = {z:e} (edge)"
                    );
                }
            }
        }
    }
}

const STICK_LADDER_F64: [f64; 7] = [1e-13, 1e-12, 1e-11, 1e-10, 1e-9, 1e-8, 1e-7];
const STICK_LADDER_F32: [f64; 3] = [1e-5, 1e-4, 1e-3];

#[test]
fn encode_core_stick_flag_is_the_clamp() {
    check_stick_flag::<f64>(<StickBreaking as SimplexClamp>::clamps, &STICK_LADDER_F64);
    check_stick_flag::<f32>(<StickBreaking as SimplexClamp>::clamps, &STICK_LADDER_F32);
}

negative_control!(
    encode_core_stick_flag_is_the_clamp,
    "the table's arguments, `2v − 1` against `±c²`, place the edge a relative 3e-11 away, which the inverse does not",
    expected = "(edge)",
    check_stick_flag::<f64>(
        |m| {
            let cap = (1.0 - f64::EPS_MU) * (1.0 - f64::EPS_MU);
            let stick = m[1] + m[2];
            let out = |x: f64| !((x >= -cap) & (x <= cap));
            u32::from(out(2.0 * stick - 1.0)) | (u32::from(out(2.0 * (m[2] / stick) - 1.0)) << 1)
        },
        &STICK_LADDER_F64
    )
);

/// The simplex's corners and edges through [`guard`]: every mass that is not positive is the smallest positive normal,
/// so the inverse sees no `0/0`; each gives a finite `z` with the clamp flagged, the corner `m₂ = 1` the `m₀ = m₁` limit
/// `z_μ1 = 0`.
fn check_corners<R: P>() {
    let (zero, one, half) = (R::zero(), R::one(), R::of(0.5));
    let tiny = R::min_positive_value();
    for m in [
        [zero, -zero, R::nan()],
        [R::nan(), zero, -zero],
        [-zero, R::nan(), zero],
    ] {
        assert_eq!(
            guard(m).map(P::bits),
            [tiny; 3].map(P::bits),
            "guard keeps a mass that is not positive in {m:?}"
        );
    }
    assert_eq!(
        guard([half, R::of(0.25), R::of(0.25)]).map(P::bits),
        [half, R::of(0.25), R::of(0.25)].map(P::bits),
        "guard moves a positive mass"
    );
    for m in [
        [zero, zero, one],
        [zero, one, zero],
        [one, zero, zero],
        [zero, half, half],
        [half, zero, half],
    ] {
        for (name, z, bits) in [
            (
                "softmax_tanh",
                SoftmaxTanh::inverse(guard(m)),
                <SoftmaxTanh as SimplexClamp>::clamps(guard(m)),
            ),
            (
                "stick_breaking",
                StickBreaking::inverse(guard(m)),
                <StickBreaking as SimplexClamp>::clamps(guard(m)),
            ),
        ] {
            assert!(
                z.iter().all(|x| x.is_finite()),
                "{name}'s inverse is {z:?} at the corner {m:?}"
            );
            assert_ne!(bits, 0, "{name} does not flag the corner {m:?}");
        }
    }
    let corner = SoftmaxTanh::inverse(guard([zero, zero, one]));
    assert_eq!(
        corner[0], zero,
        "softmax_tanh's z_μ1 at the corner m₂ = 1 is {:e}, not the m₀ = m₁ limit 0",
        corner[0]
    );
}

#[test]
fn encode_clamp_edges() {
    edges_at::<f64>();
    edges_at::<f32>();
    check_ends::<f64>();
    check_ends::<f32>();
    check_softmax_edges::<f64>();
    check_softmax_edges::<f32>();
    check_stick_edges::<f64>();
    check_stick_edges::<f32>();
    check_corners::<f64>();
    check_corners::<f32>();
}

negative_control!(
    encode_clamp_edges,
    "a test that reads the range one step inside its end must fail",
    expected = "the clamp bit is",
    {
        let (lo, _) = check_edges::<SigmoidAlpha, f64>("sigmoid_alpha");
        assert!(
            clamps::<SigmoidAlpha, f64>(lo.up()),
            "the clamp bit is false at sigmoid_alpha at v = {:e}",
            lo.up()
        );
    }
);

// ── encode_collinear_beta (dd_encode §5 test 10) ─────────────────────────────────────────────────────────────────

/// The collinear central configuration with bodies `order = [left, middle, right]` on the x axis under masses `m`:
/// the middle body's place `t ∈ (0, 1)` between the outer ones at 0 and 1, by bisection on Euler's condition that each
/// body's acceleration is proportional to its distance from the left one, `(a_mid − a_left)/t = a_right − a_left`.
fn euler_positions(m: [f64; 3], order: [usize; 3]) -> [f64; 3] {
    let accel = |x: [f64; 3], i: usize| -> f64 {
        (0..3)
            .filter(|&j| j != i)
            .map(|j| {
                let d = x[j] - x[i];
                m[j] * d.signum() / (d * d)
            })
            .sum()
    };
    let [l, c, r] = order;
    let place = |t: f64| {
        let mut x = [0.0; 3];
        x[c] = t;
        x[r] = 1.0;
        x
    };
    let gap = |t: f64| {
        let x = place(t);
        (accel(x, c) - accel(x, l)) / t - (accel(x, r) - accel(x, l))
    };
    let (mut lo, mut hi) = (1e-9, 1.0 - 1e-9);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if gap(mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    place(0.5 * (lo + hi))
}

/// The canonical-frame `(ρ̃, λ̃)` of the collinear positions `x` (on the x axis) under `m`, at `I = 1`, `ρ̃` on `+x`.
fn collinear_jacobi(m: [f64; 3], x: [f64; 3]) -> ([f64; 2], [f64; 2]) {
    let sign = (x[1] - x[0]).signum();
    let r = x.map(|v| [sign * v, 0.0]);
    let j = jacobi(&Ic {
        m,
        r,
        p: [[0.0; 2]; 3],
    });
    let norm = j.rho_t[0].hypot(j.lambda_t[0]);
    ([j.rho_t[0] / norm, 0.0], [j.lambda_t[0] / norm, 0.0])
}

/// The input state: masses `m`, `ρ̃` and `λ̃` reconstructed by the decoder's own map, and the Jacobi momenta `p_ρ`,
/// `p_λ` through its own.
fn state<R: P>(
    m: [f64; 3],
    rho_t: [R; 2],
    lambda_t: [R; 2],
    p_rho: [R; 2],
    p_lambda: [R; 2],
) -> Ic<R> {
    let masses = from_masses(m.map(R::of));
    let (_, _, r) = reconstruct(&masses, rho_t, lambda_t);
    Ic {
        m: masses.m,
        r,
        p: to_particles(&masses, p_rho, p_lambda),
    }
}

const P_RHO: [f64; 2] = [0.3, -0.2];
const P_LAMBDA: [f64; 2] = [-0.4, 0.25];

/// The four `λ̃_y` inputs of test 10.
fn deadband_inputs<R: P>() -> [R; 4] {
    [R::of(-1e-13), -R::zero(), R::zero(), R::of(1e-13)]
}

/// The worst round-trip errors at one landmark, in eps: `λ̃_y` and `λ̃_x` past their bounds, and the rest.
#[derive(Debug, Default)]
struct RoundTrip {
    lambda_y: f64,
    lambda_x: f64,
    rest: f64,
}

/// Rounding headroom of the round trip, in eps.
const ROUND_TRIP_EPS: f64 = 64.0;

/// Test 10 at one landmark off the pole: `ρ̃`, `λ̃_x` of the landmark at `I = 1`, body 2's `side` the sign of `λ̃_x`.
/// Under the signed encode (dd_encode §3.2): `±0` give `π̂` (side `−x`) or `+0` (`+x`) exactly by the selects; `+1e-13`
/// a `β` just above 0 or just below π, `−1e-13` one just below `2π̂` or just above π, never near `−π`; `z_β` is
/// `β − π̂/2` (the offset link, one rounding) and nothing is clamped; and `decode(encode(x))` keeps the side and `λ̃`
/// within rounding, `λ̃_y`'s sign wherever `|λ̃_y|` is past that rounding, the rest within rounding.
fn check_landmark<R: P>(
    m: [f64; 3],
    rho_t: [f64; 2],
    lambda_t: [f64; 2],
    side: f64,
    worst: &mut RoundTrip,
) {
    assert!(lambda_t[0] != 0.0, "the landmark sits on the pole");
    let pi = R::PI_IMAGE;
    let tau = (pi + pi).f();
    for y in deadband_inputs::<R>() {
        let lt = [R::of(lambda_t[0]), y];
        let rt = rho_t.map(R::of);
        let x = state(m, rt, lt, P_RHO.map(R::of), P_LAMBDA.map(R::of));
        let e = encode::<Defaults, R>(&x);
        let at = format!("λ̃ = ({:e}, {y:e}), m = {m:?}", lt[0]);
        let b = e.blocks.beta;
        let slope = y.f().abs() / lambda_t[0].abs();
        if side < 0.0 {
            assert!(
                (b.f() - std::f64::consts::PI).abs() <= slope + 4.0 * R::eps(),
                "β = {b:e}, not π, with body 2 on the −x side, at {at}"
            );
            if y == R::zero() {
                assert_eq!(
                    b.bits(),
                    pi.bits(),
                    "β = {b:e}, not π̂ by the select, at {at}"
                );
            }
        } else if y < R::zero() {
            assert!(
                (b.f() - tau).abs() <= slope + 8.0 * R::eps() && b.f() <= tau,
                "β = {b:e}, not just below 2π̂, with body 2 on the +x side below it, at {at}"
            );
        } else {
            assert!(
                b.f() <= slope + 4.0 * R::eps() && b >= R::zero(),
                "β = {b:e}, not 0, with body 2 on the +x side, at {at}"
            );
            if y == R::zero() {
                assert_eq!(
                    b.bits(),
                    R::zero().bits(),
                    "β = {b:e}, not +0 by the select, at {at}"
                );
            }
        }
        // `z_β = β − c` under the offset link, `c = π̂/2`, one rounding.
        let c = R::PI_IMAGE / (R::one() + R::one());
        assert_eq!(
            e.z.z[1].bits(),
            (b - c).bits(),
            "z_β is not β − π̂/2 at {at}"
        );
        assert!(!e.report.lookup_clamped(), "lookup_clamped is set at {at}");
        // The round trip, in mass-weighted Jacobi coordinates.
        let d = decode::<Defaults, R>(&e.z);
        let norm = R::of(lambda_t[0].abs()).f();
        let back = d.config.lambda_t;
        assert_eq!(
            back[0].f().signum(),
            side.signum(),
            "decode(encode(x)) put body 2 on the other side at {at}"
        );
        let round = ROUND_TRIP_EPS * R::eps();
        let dy = (back[1].f() - y.f()).abs();
        let bound_y = 4.0 * std::f64::consts::PI * R::eps() * norm;
        worst.lambda_y = worse(worst.lambda_y, (dy - bound_y) / R::eps());
        assert!(
            dy <= bound_y + round,
            "|Δλ̃_y| = {dy:e} over rounding {bound_y:e} at {at}"
        );
        if y.f().abs() > bound_y + round {
            assert_eq!(
                back[1].f().signum(),
                y.f().signum(),
                "decode(encode(x)) mirrored λ̃_y at {at}"
            );
        }
        let dx = (back[0].f() - lambda_t[0]).abs();
        worst.lambda_x = worse(worst.lambda_x, dx / R::eps());
        assert!(dx <= round, "|Δλ̃_x| = {dx:e} over rounding at {at}");
        let rest = [
            (d.ic.m.to_vec(), x.m.to_vec()),
            (d.config.rho_t.to_vec(), rt.to_vec()),
            (d.momentum.p_rho.to_vec(), P_RHO.map(R::of).to_vec()),
            (d.momentum.p_lambda.to_vec(), P_LAMBDA.map(R::of).to_vec()),
        ];
        for (got, want) in rest {
            for (g, w) in got.iter().zip(&want) {
                let e = err(*g, *w, 1.0);
                worst.rest = worse(worst.rest, e);
                assert!(
                    e <= ROUND_TRIP_EPS,
                    "a mass, ρ̃, p_ρ or p_λ is {e:.1} eps off at {at}"
                );
            }
        }
    }
}

/// Test 10's pole landmark on its own: `m₀ = m₁`, body 2 in the middle, at the inner pair's centre of mass, so `λ̃ = 0`
/// exactly. `λ̃_y = ±0` gives `β = 0` by the select; `λ̃_y = +1e-13` with `λ̃_x = 0` gives `β = π/2` as `atan2`
/// computes it at the precision, and `−1e-13` the lower half's `−π/2 + 2π̂` (the signed encode); each sets
/// `lookup_clamped` (`α` at its pole), gives no NaN, and the same bits twice.
///
/// The masses are `(¼, ¼, ½)`: every product `C` and the Jacobi map form of a
/// mass and a coordinate is then exact, so `C`'s CoM is 0 and `λ̃_x` stays exactly 0 through the encode. With masses
/// such as `(0.3, 0.3, 0.4)`, `C`'s `fma` CoM leaves a residual of about `1e-17` in `λ̃_x`, and `β = atan2(1e-13, 1e-17)`
/// is `π/2` only to about `1e-4`, `β` being ill-conditioned at the pole: the landmark is no longer on it.
fn check_pole<R: P>() {
    let m = [0.25, 0.25, 0.5];
    for y in deadband_inputs::<R>() {
        let x = state(
            m,
            [R::one(), R::zero()],
            [R::zero(), y],
            P_RHO.map(R::of),
            P_LAMBDA.map(R::of),
        );
        let e = encode::<Defaults, R>(&x);
        let at = format!("the pole landmark, λ̃_y = {y:e}");
        let b = e.blocks.beta;
        let pi = R::PI_IMAGE;
        let want = if y == R::zero() {
            R::zero()
        } else if y > R::zero() {
            Float::atan2(R::one(), R::zero())
        } else {
            Float::atan2(-R::one(), R::zero()) + (pi + pi)
        };
        assert_eq!(b.bits(), want.bits(), "β = {b:e}, not {want:e}, at {at}");
        assert!(
            e.report.lookup_clamped(),
            "lookup_clamped is not set at {at}"
        );
        assert!(
            e.z.z.iter().all(|v| !v.is_nan()),
            "a NaN in z = {:?} at {at}",
            e.z.z
        );
        assert_eq!(
            out_bits(&encode::<Defaults, R>(&x)),
            out_bits(&e),
            "the pole encodes differently twice at {at}"
        );
    }
    // `β` at `λ̃ = 0` itself, each sign of each zero: 0 by the select, never `atan2(+0, −0) = π`.
    for lambda_t in [
        [R::zero(), R::zero()],
        [-R::zero(), R::zero()],
        [R::zero(), -R::zero()],
        [-R::zero(), -R::zero()],
    ] {
        let b = beta(lambda_t);
        assert_eq!(
            b.bits(),
            R::zero().bits(),
            "β = {b:e}, not +0, at λ̃ = {lambda_t:?}"
        );
    }
}

/// Test 10 at one precision: masses `(0.2, 0.3, 0.5)`, the three Euler landmarks, body 0, 1 or 2 in the middle; the
/// first puts body 2 on the `−x` side, the second on `+x`; the third, body 2 in the middle, off the pole since
/// `m₀ ≠ m₁`. Then the pole landmark.
fn collinear_at<R: P>() -> RoundTrip {
    let m = [0.2, 0.3, 0.5];
    let mut worst = RoundTrip::default();
    for (order, side) in [([2, 0, 1], -1.0), ([0, 1, 2], 1.0), ([0, 2, 1], 0.0)] {
        let x = euler_positions(m, order);
        let (rho_t, lambda_t) = collinear_jacobi(m, x);
        if side != 0.0 {
            assert_eq!(
                lambda_t[0].signum(),
                side,
                "the landmark {order:?} puts body 2 on the other side"
            );
        }
        assert!(
            lambda_t[0].abs() > 1e-3,
            "the landmark {order:?} is within 1e-3 of the pole"
        );
        check_landmark::<R>(m, rho_t, lambda_t, lambda_t[0].signum(), &mut worst);
    }
    check_pole::<R>();
    worst
}

/// Just off the `−x` half-axis, `λ̃_y = ±1e-13` and `±1e-9`: the true `β` is within `10⁻¹³` of π, which a
/// round-to-nearest f32 `atan2` returns as f32's nearest π, above `π̂`; above the axis `β` is then `π̂` by the select,
/// never above it (C8/Q5; dd_encode §3.1); below it, the lower half's `atan2(λ̃_y, λ̃_x) + 2π̂` (the signed encode).
/// glibc's `atan2f` returns f32's π here; Apple's returns `π̂`, so on macOS the select is not reached and this checks
/// only the bound. At f64, `π̂` is f64's nearest π, which `atan2` never exceeds. Below `π̂`, as at `λ̃_y = 1e-6`, `β`
/// is `atan2`'s own value.
fn check_near_half_axis<R: P>() {
    let pi = R::PI_IMAGE;
    for (x, y) in [
        (-17.157846897416682, 1.110852467838388e-13),
        (-1.0, 1e-13),
        (-0.6, -1e-9),
    ] {
        let lambda_t = [R::of(x), R::of(y)];
        let b = beta(lambda_t);
        let raw = Float::atan2(lambda_t[1], lambda_t[0]);
        // Below the axis no select is reached: the kernel's own `atan2` (`kernel::Real`), whose last bit there can differ
        // from the platform's.
        let below = <R as kernel::Real>::arctan2(lambda_t[1], lambda_t[0]);
        let want = if lambda_t[1] < R::zero() {
            below + (pi + pi)
        } else if raw > pi {
            pi
        } else {
            raw
        };
        assert_eq!(
            b.bits(),
            want.bits(),
            "β = {b:e}, not {want:e}, at λ̃ = {lambda_t:?}"
        );
        assert!(
            lambda_t[1] < R::zero() || b <= pi,
            "β = {b:e} above π̂ = {pi:e} at λ̃ = {lambda_t:?}"
        );
    }
    let lambda_t = [R::of(-1.0), R::of(1e-6)];
    let raw = Float::atan2(lambda_t[1], lambda_t[0]);
    assert!(raw < pi, "atan2 at λ̃ = {lambda_t:?} is not below π̂");
    assert_eq!(
        beta(lambda_t).bits(),
        raw.bits(),
        "β is not atan2's value below π̂"
    );
}

#[test]
fn encode_collinear_beta() {
    check_near_half_axis::<f64>();
    check_near_half_axis::<f32>();
    let w64 = collinear_at::<f64>();
    let w32 = collinear_at::<f32>();
    eprintln!("encode_collinear_beta: worst past the bounds (eps): f64 {w64:?}; f32 {w32:?}");
}

negative_control!(
    encode_collinear_beta,
    "a landmark with body 2 on the +x side, checked against the −x side's β = π, must fail",
    expected = "not π, with body 2 on the −x side",
    {
        let m = [0.2, 0.3, 0.5];
        let (rho_t, lambda_t) = collinear_jacobi(m, euler_positions(m, [0, 1, 2]));
        check_landmark::<f64>(m, rho_t, lambda_t, -1.0, &mut RoundTrip::default());
    }
);

// ── encode_t1_gauge (dd_encode §5 test 2, §3.3) ─────────────────────────────────────────────────────────────────

/// `β`'s period at `R`, `2π̂`.
fn tau<R: P>() -> f64 {
    (R::PI_IMAGE + R::PI_IMAGE).f()
}

/// `|a − b|` over `z`, each control's difference over `1 + |b|`, in eps; `z_β`'s on the circle, the difference reduced
/// by whole periods `2π̂` (`z_β` and `z_β + 2π` are one state).
fn z_gap_to<R: P>(a: &[R; 8], b: &[R; 8]) -> f64 {
    let t = tau::<R>();
    a.iter()
        .zip(b)
        .enumerate()
        .map(|(k, (x, y))| {
            let mut d = x.f() - y.f();
            if k == 1 {
                d -= t * (d / t).round();
            }
            d.abs() / ((1.0 + y.f().abs()) * R::eps())
        })
        .fold(0.0, worse)
}

/// The mirrored `z` (dd_encode §3.3): `z_β → π̂ − z_β` under the offset link (`β → 2π − β`, and
/// `2c = π̂`), compared on the circle, the momentum controls of `p_ρ,y` and `p_λ,y` (`z_q1`, `z_q3`) negated, every
/// other control as it is.
fn mirrored<R: P>(z: &[R; 8]) -> [R; 8] {
    let mut out = *z;
    out[1] = R::PI_IMAGE - z[1];
    out[3] = -z[3];
    out[5] = -z[5];
    out
}

/// The T1 limit, in eps of the precision, over `1 + |z|`: `z`'s error after `C` on a moved and rescaled state,
/// conditioned by the interior's `d logit/ds` and `d artanh/dt`.
const T1_EPS: f64 = 128.0;

/// A random interior state: the default decode of a random `z`, `|z| ≤ 4`, at f64, `z_β` on both halves of the
/// circle.
fn interior_state(rng: &mut SplitMix) -> Ic<f64> {
    decode::<Defaults, f64>(&Latent::new(random_z(rng, SPAN))).ic
}

/// `g`'s conditioning of `C`'s arithmetic on a state of unit size: `1 + ‖a‖/s + ‖u‖·√s`. Removing a translation `a`
/// from positions of size `s`, or a boost `u` from momenta of size `s^{−1/2}`, leaves an absolute rounding of the
/// larger, so a relative one of that ratio.
fn kappa(g: &Gauge) -> f64 {
    1.0 + g.a[0].hypot(g.a[1]) / g.s + g.u[0].hypot(g.u[1]) * g.s.sqrt()
}

/// An encode under test, at `R`.
type Enc<R> = fn(&Ic<R>) -> Encoded<R>;

/// T1 on one state and one `g`, under the encode `enc`: `E(g·x)` agrees with `E(x)`, or with the mirrored `E(x)`
/// where `g` mirrors (the equivariance), to [`T1_EPS`] times `g`'s [`kappa`]; `λ` scales as `1/s`. Returns the
/// `z` gap over `κ`, in eps.
fn check_t1<R: P>(enc: Enc<R>, x: &Ic<f64>, g: &Gauge) -> f64 {
    let ex = enc(&ic_of(x));
    let egx = enc(&ic_of(&g.act(x)));
    let k = kappa(g);
    let want = if g.mirror { mirrored(&ex.z.z) } else { ex.z.z };
    let gap = z_gap_to(&egx.z.z, &want) / k;
    let at = format!("g = {g:?}, x = {x:?}");
    assert!(
        gap <= T1_EPS,
        "E(g·x) differs from E(x) (mirrored where g mirrors) by {gap:.1} eps (over κ = {k:.1}) at {at}"
    );
    let scaled = egx.report.lambda.f() * g.s / ex.report.lambda.f();
    assert!(
        (scaled - 1.0).abs() <= 64.0 * R::eps() * k,
        "λ·s is {scaled}, not E(x)'s λ, at {at}"
    );
    gap
}

/// The encode under the defaults at `R`.
fn defaults<R: P>(x: &Ic<R>) -> Encoded<R> {
    encode::<Defaults, R>(x)
}

fn t1_generic<R: P>(enc: Enc<R>, seed: u64) -> (f64, usize) {
    let mut rng = SplitMix::new(seed);
    let (mut worst, mut mirrors) = (0.0f64, 0);
    for _ in 0..2000 {
        let x = interior_state(&mut rng);
        for _ in 0..5 {
            let g = Gauge::random(&mut rng, 10.0, 8.0);
            mirrors += usize::from(g.mirror);
            worst = worse(worst, check_t1::<R>(enc, &x, &g));
        }
    }
    (worst, mirrors)
}

/// A near-collinear state in the deadband: `ρ̃ = (cos α, 0)`, `λ̃ = (±sin α, y)`, `|y| ≤ 0.9·δ_λ`, interior momenta.
fn deadband_state(rng: &mut SplitMix) -> Ic<f64> {
    let a = uniform(rng, 0.1, 1.4);
    let side = if rng.next_u64() & 1 == 1 { 1.0 } else { -1.0 };
    let y = uniform(rng, -0.9, 0.9) * f64::DELTA_LAMBDA;
    let p = |rng: &mut SplitMix| [uniform(rng, -1.5, 1.5), uniform(rng, -1.5, 1.5)];
    let m = [uniform(rng, 0.1, 0.5), uniform(rng, 0.1, 0.5), 0.0];
    let m = [m[0], m[1], 1.0 - m[0] - m[1]];
    let (p_rho, p_lambda) = (p(rng), p(rng));
    state(m, [a.cos(), 0.0], [side * a.sin(), y], p_rho, p_lambda)
}

/// T1 across the `λ̃_y = 0` seam (f64), the old mirror's deadband: each `g` drawn, mirroring or not, on states with
/// `|λ̃_y| ≤ 0.9·δ_λ`, body 2 on either side, so `β` near 0, `2π̂` or π: the equivariance holds there too, on the
/// circle, and each state encodes twice to the same bits. Returns the `z` gap, in eps.
fn t1_seam(seed: u64) -> f64 {
    let mut rng = SplitMix::new(seed);
    let mut worst = 0.0f64;
    for _ in 0..2000 {
        let x = deadband_state(&mut rng);
        for _ in 0..5 {
            let g = Gauge::random(&mut rng, 1.0, 2.0);
            let gx = g.act(&x);
            let egx = encode::<Defaults, f64>(&gx);
            assert_eq!(
                out_bits(&encode::<Defaults, f64>(&gx)),
                out_bits(&egx),
                "a seam state encodes differently twice at g = {g:?}, x = {x:?}"
            );
            worst = worse(worst, check_t1::<f64>(defaults, &x, &g));
        }
    }
    worst
}

/// The old tie, at each precision: masses `(¼, ¼, ½)`, `r₀ = r₁ = (−1, a)`, `r₂ = (1, −a)`, at rest, so that `λ̃_y`
/// is `−a` exactly and body 2 on the `+x` side: at `a = ±δ_λ` and one step past, the encode keeps `λ̃_y`'s side, `β`
/// just below `2π̂` where `λ̃_y < 0` and just above 0 where `λ̃_y > 0`, the same bits twice.
fn check_tie<R: P>() {
    let tie = |a: R| -> Ic<R> {
        let (q, h, one) = (R::of(0.25), R::of(0.5), R::one());
        Ic {
            m: [q, q, h],
            r: [[-one, a], [-one, a], [one, -a]],
            p: [[R::zero(); 2]; 3],
        }
    };
    let d = R::DELTA_LAMBDA;
    for a in [d, -d, d.up()] {
        let first = encode::<Defaults, R>(&tie(a));
        let again = encode::<Defaults, R>(&tie(a));
        let b = first.blocks.beta.f();
        assert!(
            (b > std::f64::consts::PI) == (a > R::zero()),
            "the tie at λ̃_y = {:e} encodes to β = {b:e}, the other side",
            -a
        );
        assert_eq!(
            out_bits(&first),
            out_bits(&again),
            "the tie at λ̃_y = {:e} encodes differently twice",
            -a
        );
    }
}

#[test]
fn encode_t1_gauge() {
    let (generic64, m64) = t1_generic::<f64>(defaults, 11);
    let (generic32, m32) = t1_generic::<f32>(defaults, 12);
    assert!(
        m64 > 1000 && m32 > 1000,
        "too few mirroring g drawn: {m64}, {m32}"
    );
    let seam = t1_seam(13);
    check_tie::<f64>();
    check_tie::<f32>();
    eprintln!(
        "encode_t1_gauge: worst z gap (eps): generic f64 {generic64:.1}, f32 {generic32:.1}; seam f64 {seam:.1}"
    );
}

negative_control!(
    encode_t1_gauge,
    "an encode with C's mirror step left in (R-82's λ̃_y < −δ_λ) is invariant, not equivariant, so it must fail",
    expected = "differs from E(x)",
    {
        t1_generic::<f64>(
            |x| {
                let c = kernel::canon::canonicalise(x);
                let flip = c.lambda_t_y < -f64::DELTA_LAMBDA;
                encode::<Defaults, f64>(&kernel::canon::reflect(&c.ic, flip))
            },
            22,
        );
    }
);

/// T1 under the mirror alone on 200 interior states: `E(Π·x)` is the mirrored `E(x)`, `Π` reflecting every `rᵢ` and
/// every `pᵢ`; `act` applies `Π` to a state, the kernel's full-state mirror or a control's.
fn check_full_state_mirror(act: fn(&Ic<f64>) -> Ic<f64>) {
    let mut rng = SplitMix::new(23);
    for _ in 0..200 {
        let x = interior_state(&mut rng);
        let (ex, epx) = (
            encode::<Defaults, f64>(&x),
            encode::<Defaults, f64>(&act(&x)),
        );
        let gap = z_gap_to(&epx.z.z, &mirrored(&ex.z.z));
        assert!(
            gap <= T1_EPS,
            "E(Π·x) differs from the mirrored E(x) by {gap:.1} eps at x = {x:?}"
        );
    }
}

#[test]
fn encode_t1_full_state_mirror() {
    check_full_state_mirror(|x| kernel::canon::reflect(x, true));
}

negative_control!(
    encode_t1_full_state_mirror,
    "a mirror of the positions but not the momenta must break T1's equivariance",
    expected = "differs from the mirrored E(x)",
    check_full_state_mirror(|x| Ic {
        p: x.p,
        ..kernel::canon::reflect(x, true)
    })
);

// ── encode_notices ──────────────────────────────────────────────────────────────────────────────────────────────

/// The notices `e` raised: `(lookup_clamped, lookup_rescaled)`, and `λ`.
fn raised<R: P>(e: &Encoded<R>) -> ((bool, bool), f64) {
    (
        (e.report.lookup_clamped(), e.report.lookup_rescaled()),
        e.report.lambda.f(),
    )
}

/// One forced operation's notices: `want`, `(lookup_clamped, lookup_rescaled)`, and `λ`, exactly 1
/// where `lookup_rescaled` is not raised (step 0 skipped), else within 16 eps of `lambda`.
fn check_notice<R: P>(name: &str, x: &Ic<R>, want: (bool, bool), lambda: f64) {
    let (got, l) = raised(&encode::<Defaults, R>(x));
    assert_eq!(
        got, want,
        "{name}: (lookup_clamped, lookup_rescaled) = {got:?}, not {want:?}"
    );
    if want.1 {
        assert!(
            (l - lambda).abs() <= 16.0 * R::eps() * lambda,
            "{name}: λ = {l}, not {lambda}"
        );
    } else {
        assert!(l == 1.0, "{name}: λ = {l}, not 1, where step 0 was skipped");
    }
}

fn notices_at<R: P>(seed: u64) {
    let mut rng = SplitMix::new(seed);
    // Canonical inputs, the decode's own output: no notice, step 0 skipped, λ = 1 exactly.
    for _ in 0..2000 {
        let z: [R; 8] = random_z(&mut rng, SPAN);
        let x = decode::<Defaults, R>(&Latent::new(z)).ic;
        check_notice("a canonical input", &x, (false, false), 1.0);
    }
    let x = interior_state(&mut rng);
    let moved = Gauge {
        mirror: false,
        s: 1.0,
        ..Gauge::random(&mut rng, 10.0, 0.0)
    };
    check_notice(
        "translated, boosted and turned",
        &ic_of::<R>(&moved.act(&x)),
        (false, false),
        1.0,
    );
    let scaled = Gauge {
        s: 4.0,
        ..Gauge::identity()
    };
    check_notice(
        "rescaled by 4",
        &ic_of::<R>(&scaled.act(&x)),
        (false, true),
        0.25,
    );
    let mirrored = Gauge {
        mirror: true,
        ..Gauge::identity()
    };
    // A mirrored state raises nothing: the encode has no mirror step.
    let lower = ic_of::<R>(&mirrored.act(&x));
    check_notice("mirrored", &lower, (false, false), 1.0);
    let z = [R::zero(); 8];
    check_notice(
        "|q| > q_max",
        &with_p_rho(z, [R::of(2.5), R::zero()]),
        (true, false),
        1.0,
    );
    // The coincident inner pair at `I = 1` exactly: `r₀ = r₁ = (−1, 0)`, `r₂ = (1, 0)`, masses `(¼, ¼, ½)`.
    let (q, h, one, zero) = (R::of(0.25), R::of(0.5), R::one(), R::zero());
    let coincident = Ic {
        m: [q, q, h],
        r: [[-one, zero], [-one, zero], [one, zero]],
        p: [
            [R::of(0.1), R::of(-0.2)],
            [R::of(0.3), zero],
            [R::of(-0.2), R::of(0.1)],
        ],
    };
    check_notice("the coincident inner pair", &coincident, (true, false), 1.0);
    let e = encode::<Defaults, R>(&coincident);
    assert!(
        e.report.coincident,
        "the coincident inner pair is not reported as coincident (R-13)"
    );
}

/// [`Report`]'s two notices from its fields: `lookup_clamped` iff the coincident pair or any control's bit,
/// `lookup_rescaled` its own.
fn check_report() {
    let report = |coincident, clamped_controls, rescaled| Report {
        lambda: 1.0f64,
        rescaled,
        coincident,
        clamped_controls,
    };
    for (r, want) in [
        (report(false, 0, false), (false, false)),
        (report(true, 0, false), (true, false)),
        (report(false, 1 << 7, false), (true, false)),
        (report(true, 1, false), (true, false)),
        (report(false, 0, true), (false, true)),
    ] {
        assert_eq!(
            (r.lookup_clamped(), r.lookup_rescaled()),
            want,
            "the report {r:?} raises the wrong notices"
        );
    }
}

#[test]
fn encode_notices() {
    notices_at::<f64>(31);
    notices_at::<f32>(32);
    check_report();
}

negative_control!(
    encode_notices,
    "a canonical input read with a raised rescale must fail",
    expected = "(lookup_clamped, lookup_rescaled)",
    {
        let mut rng = SplitMix::new(33);
        let x = interior_state(&mut rng);
        check_notice("a canonical input", &x, (false, true), 1.0);
    }
);

// ── stage_encode_native ─────────────────────────────────────────────────────────────────────────────────────────

/// The words of an [`EncodeOut`], for a bitwise comparison.
fn out_words(o: &EncodeOut) -> Vec<u32> {
    o.z.iter()
        .chain(&[o.alpha, o.beta, o.report.lambda])
        .map(|x| x.to_bits())
        .chain([
            u32::from(o.report.coincident),
            o.report.clamped_controls,
            u32::from(o.report.rescaled),
        ])
        .collect()
}

fn check_stage(states: &[Ic<f32>]) {
    let mut words = vec![0; states.len() * ic_words()];
    for (i, x) in states.iter().enumerate() {
        write_ic(&mut words, i, x);
    }
    let sentinel = 0xDEAD_BEEF;
    let mut out = vec![sentinel; (states.len() + 1) * encode_words()];
    for i in 0..=states.len() {
        encode_entry(UVec3::new(i as u32, 0, 0), &words, &mut out);
    }
    for (i, x) in states.iter().enumerate() {
        let want = EncodeOut::of(&encode::<Defaults, f32>(x));
        assert_eq!(
            out_words(&read_encoded(&out, i)),
            out_words(&want),
            "the entry point's sample {i} is not its encode"
        );
    }
    assert!(
        out[states.len() * encode_words()..]
            .iter()
            .all(|w| *w == sentinel),
        "the entry point wrote past the last sample"
    );
}

#[test]
fn stage_encode_native() {
    let mut rng = SplitMix::new(41);
    let mut states: Vec<Ic<f32>> = (0..32).map(|_| ic_of(&interior_state(&mut rng))).collect();
    let mirrored = Gauge {
        mirror: true,
        ..Gauge::identity()
    };
    states.push(ic_of(&mirrored.act(&interior_state(&mut rng))));
    states.push(with_p_rho([0.0f32; 8], [2.5, -2.5]));
    let (q, h) = (0.25f32, 0.5f32);
    states.push(Ic {
        m: [q, q, h],
        r: [[-1.0, 0.0], [-1.0, 0.0], [1.0, 0.0]],
        p: [[0.0; 2]; 3],
    });
    check_stage(&states);
    // The notices word's bits, and its round trip through the words.
    for (coincident, rescaled, controls) in [
        (true, false, 0),
        (false, true, 0),
        (false, false, 0xA5),
        (true, true, 0xFF),
    ] {
        let report = Report {
            lambda: 0.5f32,
            rescaled,
            coincident,
            clamped_controls: controls,
        };
        let want = u32::from(coincident) | (u32::from(rescaled) << 2) | (controls << 8);
        assert_eq!(notices(&report), want, "the notices word of {report:?}");
        let e = Encoded {
            report,
            ..encode::<Defaults, f32>(&states[0])
        };
        let mut out = vec![0; encode_words()];
        write_encoded(&mut out, 0, &e);
        assert_eq!(
            read_encoded(&out, 0).report,
            report,
            "the report's words do not round-trip"
        );
    }
    // `β`'s entry point on its operands' bits, `±0` included.
    let pairs: [[f32; 2]; 8] = [
        [-0.5, 0.0],
        [-0.5, -0.0],
        [0.0, 0.0],
        [-0.0, -0.0],
        [0.5, 0.0],
        [0.0, 1e-13],
        [-0.3, -0.2],
        [0.3, 0.4],
    ];
    let words: Vec<u32> = pairs.as_flattened().iter().map(|x| x.to_bits()).collect();
    let mut out = vec![0xDEAD_BEEFu32; pairs.len() + 1];
    for i in 0..=pairs.len() {
        beta_entry(UVec3::new(i as u32, 0, 0), &words, &mut out);
    }
    for (i, pair) in pairs.iter().enumerate() {
        assert_eq!(out[i], beta(*pair).to_bits(), "β's entry point at {pair:?}");
    }
    assert_eq!(
        out[pairs.len()],
        0xDEAD_BEEF,
        "β's entry point wrote past the last pair"
    );
}

negative_control!(
    stage_encode_native,
    "a sample read back from the next sample's words must fail",
    expected = "is not its encode",
    {
        let mut rng = SplitMix::new(42);
        let states: Vec<Ic<f32>> = (0..2).map(|_| ic_of(&interior_state(&mut rng))).collect();
        let mut words = vec![0; states.len() * ic_words()];
        for (i, x) in states.iter().enumerate() {
            write_ic(&mut words, i, x);
        }
        let mut out = vec![0; states.len() * encode_words()];
        for i in 0..states.len() {
            encode_entry(UVec3::new(i as u32, 0, 0), &words, &mut out);
        }
        let want = EncodeOut::of(&encode::<Defaults, f32>(&states[0]));
        assert_eq!(
            out_words(&read_encoded(&out, 1)),
            out_words(&want),
            "the entry point's sample 0 is not its encode"
        );
    }
);

/// Encode, written from the requirements, not the implementation: encode `E = (block inverses) ∘ C`
/// on the CPU at f64 and f32. The GPU side is `engine`'s GPU test.
///
/// **No mirror step**: the decoder has no mirror step and latent `β` is a periodic angle over the full circle,
/// `β = z_β + π/2`, so a state below the `x`-axis encodes to `β ∈ (π, 2π)` and raises no notice of its own.
///
/// - `encode_m215_block_inverses`: the forward mates of inverse-encode Part 3 / dd_encode §3.1 are written here from
///   the docs (softmax ∘ μ_max·tanh, `α = (π/2)σ`, `β = z_β + π/2`, `q = q_max(2σ − 1)`, the Jacobi map of dd_decoder
///   §3.2 and the momentum table of §3.1), never taken from the kernel. Fuzzed interior `z`, `z_β` on both halves of
///   the circle, put through that forward map and a random gauge element `g` of dd_encode §3.3 (translation, boost,
///   rotation, scale `s` with `p` scaled by `s^(−1/2)`, and the mirror on positions *and* momenta), encodes back to
///   `z`, or where `g` mirrors to the mirrored `z` (`z_β → π − z_β`, `z_q1` and `z_q3` negated: the equivariance),
///   `z_β` read on the circle, and its decode is the canonical state in physical units (Part 4), reflected where `g`
///   mirrors. The controls: the half-mirror §3.3 names, positions only; and an encode with the mirror step left in.
/// - `encode_m215_clamp_iff`: each `q` component and each mass ratio is driven across its clamp: the control's bit
///   and `lookup_clamped` are set iff the inverse's argument lies outside the clamp interval (`|q| > q_max(1 − 2ε_q)`,
///   the `s` clamp; `|μ| > (1 − ε_μ)μ_max`), `|q| > q_max` always clamped and flagged, the clamped `z` finite and on
///   the clamp's image.
/// - `encode_m215_beta_quotient`: `β` alone: the signed angle on `[0, 2π̂]`, so `β(x, −y)` is `2π̂ − β(x, y)`, the
///   mirror's image, off the axis and the same bits on it, at or below `π̂` above the axis and at or above it below
///   (f32 to one ulp there), `(±0, ±0)` gives `+0`, the `−x` half-axis `π̂` at each precision (the nearest value at
///   f64, rounded toward zero at f32), never `atan2`'s negative values.
/// - `encode_m215_collinear_beta`: dd_encode §5 test 10 at the three Euler collinear central configurations of
///   masses `(0.2, 0.3, 0.5)` (solved here by bisection on Euler's condition, so no landmark sits on the pole), with
///   `λ̃_y ∈ {−1e-13, −0, +0, +1e-13}`: `β` at π or at 0 on the circle (just below `2π̂` for body 2 on `+x` below the
///   axis), nothing clamped, and the decode keeping `λ̃_y`'s sign; and the pole landmark `m₀ = m₁` on its own.
/// - `encode_m215_exact_poles`: `‖λ̃‖ = 0` and `‖ρ̃‖ = 0` exactly, every sign of the zero components: no NaN,
///   identical on repeat and across the zeros' signs, `lookup_clamped` set, `β` and `φ` exactly `+0`, and the CPU-f32
///   instantiation agreeing with CPU-f64 (angles, notices, decoded state).
/// - `encode_m215_notices`: a canonical input raises no notice; its mirror image, in the other half, raises none
///   either and stays in that half; an out-of-range momentum only `lookup_clamped`.
/// - `encode_m215_no_wgsl_decode`: no checked-in `.wgsl` file carries the decode's or encode's link formulae (a
///   grep, including `.wgsl`): the fragment decode/encode can only be the translation's output. The exception: the
///   translated snippets of the shared Rust source, `crates/render/wgsl/decode.wgsl`, `encode.wgsl` and
///   `project.wgsl` (which inlines the encode), are checked in, and naga writes the encode's inverse `tanh` as the WGSL
///   builtin `atanh`. Those three paths alone, and only while each carries `cargo xtask build-kernel`'s GENERATED header, may
///   hold the WGSL builtin [`TRANSLATION_BUILTINS`]; every other token stays forbidden in them, and every token in
///   every other `.wgsl` file.
///
/// **Tolerances** (test decisions): f64 rounding bounds, each the precision's epsilon times the conditioning the docs
/// give (`d logit/ds = 1/(s(1 − s))`, `d artanh/dt = 1/(1 − t²)`, Part 4) times the input's magnitude after the gauge,
/// with headroom; stated at each constant. `ε_phys` is uncalibrated, so the "within `ε_phys`" components of test 10 are
/// held to a rounding bound, tighter than any calibrated `ε_phys` can be.
///
/// **Domain** (pitfalls §10): encode alone, on states held fixed; no trajectory.
mod encode_spec {
    use std::f64::consts::{FRAC_PI_2, PI};
    use std::path::{Path, PathBuf};

    #[cfg(feature = "controls")]
    use kernel::canon::canonicalise;
    use kernel::decode::{decode, Ic, Latent};
    use kernel::encode::blocks::beta;
    use kernel::encode::{encode, Encoded};
    use kernel::generated::links::Defaults;
    use validation::negative_control;

    // The link constants and `δ_λ`, inverse-encode Part 3.
    const MU_MAX: f64 = 5.0;
    const Q_MAX: f64 = 2.0;
    const EPS_MU: f64 = 1e-6;
    const EPS_Q: f64 = 1e-6;
    const DELTA_LAMBDA: f64 = 1e-12;

    /// The latent layout `z_α, z_β | z_q0 … z_q3 | z_μ1, z_μ2` (dd_decoder §3).
    const Z_ALPHA: usize = 0;
    const Z_BETA: usize = 1;
    const Z_Q0: usize = 2;
    const Z_MU1: usize = 6;

    /// `z` recovered to this, f64, on `|z| ≤ 3`: the gauge's inputs reach `|a| + |r|·s ≤ 5 + 4·4`, so a coordinate carries
    /// up to ~20 eps of absolute rounding after `C` undoes it; the controls' conditioning at `|z| = 3` is at most
    /// `cosh²(3) ≈ 101` (artanh) and `1/(σ(3)σ(−3)) ≈ 22` (logit); 20 · 101 · 2.2e-16 ≈ 4.5e-13; ×200 headroom.
    const Z_TOL_F64: f64 = 1e-10;
    /// The canonical state recovered in physical units, f64 (Part 4): positions and momenta are O(1) on the section.
    const PHYS_TOL_F64: f64 = 1e-12;
    /// Test 10's "within ε_phys" and "plus rounding" terms, f64: a rounding bound, ε_phys being uncalibrated.
    const ROUND_F64: f64 = 1e-13;

    // ── A small generator, so the cases do not hang on the implementation's ─────────────────────────────────────────

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
        fn range(&mut self, a: f64, b: f64) -> f64 {
            a + (b - a) * self.unit()
        }
    }

    // ── The forward mates, from the docs ────────────────────────────────────────────────────────────────────────────

    fn sigma(z: f64) -> f64 {
        1.0 / (1.0 + (-z).exp())
    }

    fn logit(s: f64) -> f64 {
        (s / (1.0 - s)).ln()
    }

    /// The physical state, CoM at the origin, of masses `m`, mass-weighted Jacobi vectors `ρ̃`, `λ̃` and Jacobi momenta
    /// `p_ρ`, `p_λ` (dd_decoder §3.2; dd_encode §3.1's momentum row: `p₀ = −p_ρ − (m₀/M₀₁)p_λ`, `p₁ = p_ρ − (m₁/M₀₁)p_λ`,
    /// `p₂ = p_λ`).
    fn from_jacobi(
        m: [f64; 3],
        rho_t: [f64; 2],
        lam_t: [f64; 2],
        p_rho: [f64; 2],
        p_lam: [f64; 2],
    ) -> Ic<f64> {
        let m01 = m[0] + m[1];
        let (srho, slam) = ((m[0] * m[1] / m01).sqrt(), (m[2] * m01).sqrt());
        let rho = rho_t.map(|v| v / srho);
        let lam = lam_t.map(|v| v / slam);
        // M = 1: M₀₁·R₀₁ + m₂(R₀₁ + λ) = 0.
        let r01 = lam.map(|v| -m[2] * v);
        let r0 = [0, 1].map(|k| r01[k] - m[1] / m01 * rho[k]);
        let r1 = [0, 1].map(|k| r01[k] + m[0] / m01 * rho[k]);
        let r2 = [0, 1].map(|k| r01[k] + lam[k]);
        let p0 = [0, 1].map(|k| -p_rho[k] - m[0] / m01 * p_lam[k]);
        let p1 = [0, 1].map(|k| p_rho[k] - m[1] / m01 * p_lam[k]);
        Ic {
            m,
            r: [r0, r1, r2],
            p: [p0, p1, p_lam],
        }
    }

    /// The decode's forward map under the default links, from the docs: the canonical state of `z`.
    fn forward(z: [f64; 8]) -> Ic<f64> {
        let (mu1, mu2) = (MU_MAX * z[6].tanh(), MU_MAX * z[7].tanh());
        let w = [1.0, mu1.exp(), mu2.exp()];
        let t: f64 = w.iter().sum();
        let m = w.map(|v| v / t);
        let a = FRAC_PI_2 * sigma(z[0]);
        // The periodic link: β = z_β + π/2, an angle over the full circle (was: β = π·σ(z_β)).
        let b = z[1] + FRAC_PI_2;
        let q = [2, 3, 4, 5].map(|k| Q_MAX * (2.0 * sigma(z[k]) - 1.0));
        from_jacobi(
            m,
            [a.cos(), 0.0],
            [a.sin() * b.cos(), a.sin() * b.sin()],
            [q[0], q[1]],
            [q[2], q[3]],
        )
    }

    /// The Jacobi coordinates of a state, from its positions and momenta (dd_decoder §3.2; dd_encode §3.1).
    #[derive(Debug, Clone, Copy)]
    struct Jac {
        m: [f64; 3],
        rho_t: [f64; 2],
        lam_t: [f64; 2],
        p_rho: [f64; 2],
        p_lam: [f64; 2],
    }

    fn jac(ic: &Ic<f64>) -> Jac {
        let m = ic.m;
        let m01 = m[0] + m[1];
        let (srho, slam) = ((m[0] * m[1] / m01).sqrt(), (m[2] * m01).sqrt());
        let [r0, r1, r2] = ic.r;
        let rho_t = [0, 1].map(|k| srho * (r1[k] - r0[k]));
        let lam_t = [0, 1].map(|k| slam * (r2[k] - (m[0] * r0[k] + m[1] * r1[k]) / m01));
        let p_rho = [0, 1].map(|k| ic.p[1][k] + m[1] / m01 * ic.p[2][k]);
        Jac {
            m,
            rho_t,
            lam_t,
            p_rho,
            p_lam: ic.p[2],
        }
    }

    /// A gauge element of dd_encode §3.3: `rᵢ' = s·R(θ)·Π·rᵢ + a`, `pᵢ' = s^(−1/2)·R(θ)·Π·pᵢ + mᵢ·u`. `mirror_p` false is
    /// the half-mirror §3.3 warns of (`Π` forgotten on `p`), for the control.
    #[derive(Debug, Clone, Copy)]
    struct G {
        a: [f64; 2],
        u: [f64; 2],
        theta: f64,
        s: f64,
        mirror: bool,
        mirror_p: bool,
    }

    impl G {
        fn random(rng: &mut Rng) -> G {
            G {
                a: [rng.range(-5.0, 5.0), rng.range(-5.0, 5.0)],
                u: [rng.range(-2.0, 2.0), rng.range(-2.0, 2.0)],
                theta: rng.range(-PI, PI),
                s: 4f64.powf(rng.range(-1.0, 1.0)),
                mirror: rng.unit() < 0.5,
                mirror_p: true,
            }
        }

        fn act(&self, x: &Ic<f64>) -> Ic<f64> {
            let (c, sn) = (self.theta.cos(), self.theta.sin());
            let turn = |v: [f64; 2], k: f64, mirror: bool| {
                let y = if mirror { -v[1] } else { v[1] };
                [k * (c * v[0] - sn * y), k * (sn * v[0] + c * y)]
            };
            let r =
                x.r.map(|v| turn(v, self.s, self.mirror))
                    .map(|v| [v[0] + self.a[0], v[1] + self.a[1]]);
            let mut p =
                x.p.map(|v| turn(v, self.s.powf(-0.5), self.mirror && self.mirror_p));
            for (i, pi) in p.iter_mut().enumerate() {
                pi[0] += x.m[i] * self.u[0];
                pi[1] += x.m[i] * self.u[1];
            }
            Ic { m: x.m, r, p }
        }
    }

    fn enc64(x: &Ic<f64>) -> Encoded<f64> {
        encode::<Defaults, f64>(x)
    }

    fn enc32(x: &Ic<f64>) -> Encoded<f32> {
        encode::<Defaults, f32>(&narrow(x))
    }

    fn narrow(x: &Ic<f64>) -> Ic<f32> {
        Ic {
            m: x.m.map(|v| v as f32),
            r: x.r.map(|v| v.map(|c| c as f32)),
            p: x.p.map(|v| v.map(|c| c as f32)),
        }
    }

    /// The larger of `a` and `b`, or NaN if either is (pitfalls §9): `f64::max` drops a NaN operand, so a fold through it
    /// would let a NaN output pass the limit it is held to.
    fn worse(a: f64, b: f64) -> f64 {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else {
            a.max(b)
        }
    }

    fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
        worse((a[0] - b[0]).abs(), (a[1] - b[1]).abs())
    }

    /// The folds keep a NaN in any place, so a NaN output fails each `≤` limit they feed (pitfalls §9); `f64::max`'s fold
    /// would drop it and pass. `fold` is the fold under test.
    fn check_folds_keep_nan(fold: fn(f64, f64) -> f64) {
        for v in [[f64::NAN, 0.0], [0.0, f64::NAN]] {
            assert!(dist(v, [0.0, 0.0]).is_nan(), "dist({v:?}) dropped the NaN");
        }
        for xs in [
            [f64::NAN, 1.0, 2.0],
            [1.0, f64::NAN, 2.0],
            [1.0, 2.0, f64::NAN],
        ] {
            let folded = xs.iter().copied().fold(0.0f64, fold);
            assert!(
                folded.is_nan(),
                "the fold of {xs:?} dropped the NaN, so a limit would pass it: {folded}"
            );
        }
        assert_eq!([1.0, 3.0, 2.0].iter().copied().fold(0.0f64, fold), 3.0);
    }

    #[test]
    fn encode_m215_folds_keep_nan() {
        check_folds_keep_nan(worse);
    }

    negative_control!(
        encode_m215_folds_keep_nan,
        "a worst-case fold through f64::max must drop the NaN and fail",
        expected = "dropped the NaN",
        check_folds_keep_nan(f64::max)
    );

    // ── Each block recovers z, under the gauge ────────────────────────────────────────────────────────────────────────

    /// `x` with every `rᵢ` and every `pᵢ` reflected in the `x`-axis: the mirror map `Π` on the full state.
    fn mirror_image(x: &Ic<f64>) -> Ic<f64> {
        Ic {
            m: x.m,
            r: x.r.map(|v| [v[0], -v[1]]),
            p: x.p.map(|v| [v[0], -v[1]]),
        }
    }

    /// The mirrored `z` (dd_encode §3.3): `β → 2π − β`, which under `β = z_β + π/2` is `z_β → π − z_β`, read on the circle;
    /// the controls of `p_ρ,y` and `p_λ,y` (`z_q1`, `z_q3`) negated, the momentum link being odd; every other control as
    /// it is.
    fn mirrored_z(z: [f64; 8]) -> [f64; 8] {
        let mut out = z;
        out[Z_BETA] = PI - z[Z_BETA];
        out[Z_Q0 + 1] = -z[Z_Q0 + 1];
        out[Z_Q0 + 3] = -z[Z_Q0 + 3];
        out
    }

    /// `|got − want|` for control `k`: `z_β`'s on the circle, the difference reduced by whole periods `2π` (`z_β` and
    /// `z_β + 2π` are one state, and the encode returns the representative with `β ∈ [0, 2π]`).
    fn z_gap(k: usize, got: f64, want: f64) -> f64 {
        let d = got - want;
        if k == Z_BETA {
            (d - 2.0 * PI * (d / (2.0 * PI)).round()).abs()
        } else {
            d.abs()
        }
    }

    /// An encode under test, at f64.
    type Enc = fn(&Ic<f64>) -> Encoded<f64>;

    /// Encodes `g·forward(z)` for `n` random interior `z` and `g`, and checks that `z` comes back, mirrored where `g`
    /// mirrors (the equivariance: no mirror step folds the lower half onto the upper), and that its decode is
    /// `forward(z)` in physical units, reflected where `g` mirrors. Both halves of the circle and both parities are
    /// reached.
    fn check_block_inverses(enc: Enc, n: usize, seed: u64, half_mirror: bool) {
        let mut rng = Rng(seed);
        let mut worst = (0.0f64, 0.0f64);
        let (mut lower, mut mirrors) = (0, 0);
        for case in 0..n {
            let z: [f64; 8] = [0; 8].map(|_| rng.range(-3.0, 3.0));
            let x = forward(z);
            let mut g = G::random(&mut rng);
            g.mirror_p = !half_mirror;
            let e = enc(&g.act(&x));
            let (z, x) = if g.mirror {
                (mirrored_z(z), mirror_image(&x))
            } else {
                (z, x)
            };
            lower += usize::from(jac(&x).lam_t[1] < 0.0);
            mirrors += usize::from(g.mirror);
            for (k, (got, want)) in e.z.z.iter().zip(z).enumerate() {
                let d = z_gap(k, *got, want);
                worst.0 = worse(worst.0, d);
                assert!(
                    d <= Z_TOL_F64,
                    "case {case}: z[{k}] does not recover: {got} for {want} (g = {g:?})"
                );
            }
            let back = decode::<Defaults, f64>(&Latent::new(e.z.z)).ic;
            for i in 0..3 {
                let d = worse(
                    worse(dist(back.r[i], x.r[i]), dist(back.p[i], x.p[i])),
                    (back.m[i] - x.m[i]).abs(),
                );
                worst.1 = worse(worst.1, d);
                assert!(
                    d <= PHYS_TOL_F64,
                    "case {case}: body {i}'s decode does not recover the canonical state: {d:e}"
                );
            }
        }
        assert!(
        lower > n / 8 && n - lower > n / 8 && mirrors > n / 8 && n - mirrors > n / 8,
        "the cases do not reach both halves and both parities: {lower} of {n} in the lower half, {mirrors} mirrored"
    );
        println!(
        "block inverses: worst |Δz| {:e}, worst physical {:e}; {lower} of {n} in the lower half, {mirrors} mirrored",
        worst.0, worst.1
    );
    }

    #[test]
    fn encode_m215_block_inverses() {
        check_block_inverses(enc64, 4000, 0x2150_0001, false);
    }

    negative_control!(
        encode_m215_block_inverses,
        "the half-mirror (Π on positions only, dd_encode §3.3) must fail the recovery",
        expected = "does not recover",
        check_block_inverses(enc64, 4000, 0x2150_0001, true)
    );

    /// An encode with the removed mirror step left in: the canonical state reflected in full where `λ̃_y < −δ_λ`, then
    /// encoded, so a lower-half state comes back as its upper-half image.
    #[cfg(feature = "controls")]
    fn mirror_left_in(x: &Ic<f64>) -> Encoded<f64> {
        let c = canonicalise(x);
        if c.lambda_t_y < -DELTA_LAMBDA {
            enc64(&mirror_image(&c.ic))
        } else {
            enc64(x)
        }
    }

    /// A second control: the mirror step left in the encode.
    #[cfg(feature = "controls")]
    mod block_inverses_mirror_left_in {
        use super::*;

        negative_control!(
        encode_m215_block_inverses,
        "an encode with the mirror step left in folds the lower half onto the upper and must fail the recovery",
        expected = "does not recover",
        check_block_inverses(mirror_left_in, 4000, 0x2150_0001, false)
    );
    }

    /// At f32, the same source recovers `z` from `forward(z)` (no gauge) to f32's rounding times the conditioning.
    fn check_block_inverses_f32(n: usize, seed: u64, offset: f32) {
        // 2 · 101 · 1.19e-7 ≈ 2.4e-5 (as Z_TOL_F64's derivation, the gauge's 20 replaced by the canonical state's ~2);
        // ×40 headroom.
        const Z_TOL_F32: f64 = 1e-3;
        let mut rng = Rng(seed);
        let mut worst = 0.0f64;
        for case in 0..n {
            let z: [f64; 8] = [0; 8].map(|_| rng.range(-3.0, 3.0));
            let e = enc32(&forward(z));
            for (k, (got, want)) in e.z.z.iter().zip(z).enumerate() {
                let d = z_gap(k, f64::from(got + offset), want);
                worst = worse(worst, d);
                assert!(
                    d <= Z_TOL_F32,
                    "case {case}: f32 z[{k}] does not recover: {got} for {want}"
                );
            }
        }
        println!("block inverses f32: worst |Δz| {worst:e}");
    }

    #[test]
    fn encode_m215_block_inverses_f32() {
        check_block_inverses_f32(2000, 0x2150_0002, 0.0);
    }

    negative_control!(
        encode_m215_block_inverses_f32,
        "an f32 z off by 2e-3 must fail the recovery",
        expected = "does not recover",
        check_block_inverses_f32(2000, 0x2150_0002, 2e-3)
    );

    // ── The clamps, iff ───────────────────────────────────────────────────────────────────────────────────────────────

    /// The canonical state of interior masses and angles with Jacobi momenta `q = (p_ρx, p_ρy, p_λx, p_λy)`.
    fn with_q(q: [f64; 4]) -> Ic<f64> {
        let base = forward([0.3, -0.4, 0.0, 0.0, 0.0, 0.0, 0.2, -0.1]);
        let j = jac(&base);
        from_jacobi(j.m, j.rho_t, j.lam_t, [q[0], q[1]], [q[2], q[3]])
    }

    /// Checks that control `k`'s clamp bit and `lookup_clamped` are set iff `clamped`, and a clamped `z` is finite, on the
    /// clamp's image `logit(1 − ε)` with the input's sign.
    fn check_clamp(e: &Encoded<f64>, k: usize, clamped: bool, what: &str) {
        let bit = e.report.clamped_controls >> k & 1 == 1;
        assert_eq!(
            bit, clamped,
            "{what}: control {k}'s clamp bit is {bit}, the clamp operated: {clamped}"
        );
        assert_eq!(
            e.report.lookup_clamped(),
            clamped,
            "{what}: lookup_clamped is {}, the clamp operated: {clamped}",
            e.report.lookup_clamped()
        );
        let z = e.z.z[k];
        assert!(z.is_finite(), "{what}: z[{k}] = {z}");
        if clamped && k < Z_MU1 {
            let image = logit(1.0 - EPS_Q);
            assert!(
                (z.abs() - image).abs() <= 1e-6 * image,
                "{what}: clamped z[{k}] = {z} is off the clamp's image ±{image}"
            );
        }
    }

    fn check_clamp_iff(flip_bit: bool) {
        // The `s` clamp operates iff s = ½(q/q_max + 1) ∉ [ε_q, 1 − ε_q] ⇔ |q| > q_max(1 − 2ε_q); probed 1e-9 relative
        // either side, clear of rounding.
        let edge = Q_MAX * (1.0 - 2.0 * EPS_Q);
        let probes = [
            (0.0, false),
            (1.0, false),
            (edge * (1.0 - 1e-9), false),
            (edge * (1.0 + 1e-9), true),
            (Q_MAX, true),
            (Q_MAX * (1.0 + 1e-12), true),
            (2.5, true),
            (1e3, true),
        ];
        for k in 0..4 {
            for (v, clamped) in probes {
                for sign in [1.0, -1.0] {
                    let mut q = [0.3, -0.2, -0.4, 0.25];
                    q[k] = sign * v;
                    let mut e = enc64(&with_q(q));
                    if flip_bit && v == 2.5 {
                        e.report.clamped_controls &= !(1 << (Z_Q0 + k));
                    }
                    check_clamp(&e, Z_Q0 + k, clamped, &format!("q[{k}] = {}", sign * v));
                    if clamped {
                        assert_eq!(
                            e.z.z[Z_Q0 + k].signum(),
                            sign,
                            "q[{k}] = {}: the clamped z has the wrong sign",
                            sign * v
                        );
                    }
                }
            }
        }
        // The mass: μ₁ = log(m₁/m₀) against (1 − ε_μ)μ_max (Part 3), m₂ held at m₀.
        for (mu, clamped) in [
            (0.0, false),
            (4.9, false),
            (MU_MAX * (1.0 - EPS_MU) * (1.0 - 1e-9), false),
            (MU_MAX * (1.0 - EPS_MU) * (1.0 + 1e-9), true),
            (5.5, true),
            (-5.5, true),
        ] {
            let w = [1.0, f64::exp(mu), 1.0];
            let t: f64 = w.iter().sum();
            let j = jac(&with_q([0.3, -0.2, -0.4, 0.25]));
            let x = from_jacobi(w.map(|v| v / t), j.rho_t, j.lam_t, j.p_rho, j.p_lam);
            let e = enc64(&x);
            check_clamp(&e, Z_MU1, clamped, &format!("μ₁ = {mu}"));
            if !clamped {
                assert!(
                    (e.z.z[Z_MU1] - (mu / MU_MAX).atanh()).abs() <= 1e-9,
                    "μ₁ = {mu}: z_μ1 = {} is not artanh(μ₁/μ_max)",
                    e.z.z[Z_MU1]
                );
            }
        }
    }

    #[test]
    fn encode_m215_clamp_iff() {
        check_clamp_iff(false);
    }

    negative_control!(
        encode_m215_clamp_iff,
        "a |q| > q_max input whose clamp bit is cleared must fail",
        expected = "the clamp operated: true",
        check_clamp_iff(true)
    );

    // ── β alone (the signed angle over the full circle) ───────────────────────────────────────────────────────────────

    /// f32's π̂: the image of π rounded toward zero.
    fn pi_hat_f32() -> f32 {
        let nearest = PI as f32;
        if f64::from(nearest) > PI {
            f32::from_bits(nearest.to_bits() - 1)
        } else {
            nearest
        }
    }

    /// The bound on `β(x, y) + β(x, −y) − 2π̂` off the axis, in eps of `2π`: the lower half's `β` is `atan2 + 2π̂`, one
    /// rounded add onto a rounded constant, and the upper half's `atan2` is its mirror's to an ulp; under 2, with room.
    const IMAGE_EPS: f64 = 4.0;

    /// `β` is the signed angle on `[0, 2π̂]`: `β(x, −y)` is the mirror's image `2π̂ − β(x, y)` off the axis (within
    /// [`IMAGE_EPS`]) and the same bits on it; `β < π̂` strictly above the axis and `> π̂` strictly below; `π̂` on the `−x`
    /// half-axis; 0 at the pole. *Was:* `β(x, −y)` and `β(x, y)` the same bits, `β ∈ [0, π̂]`, the mirror's quotient.
    fn check_beta_quotient(beta64: fn([f64; 2]) -> f64) {
        let mut rng = Rng(0x2150_0003);
        let pairs: Vec<[f64; 2]> = (0..20000)
            .map(|i| {
                let mag = 10f64.powf(rng.range(-14.0, 2.0));
                let x = rng.range(-1.0, 1.0) * mag;
                let y = match i % 5 {
                    0 => 0.0,
                    1 => -0.0,
                    2 => rng.range(-1.0, 1.0) * DELTA_LAMBDA,
                    _ => rng.range(-1.0, 1.0) * mag,
                };
                [x, y]
            })
            .collect();
        for [x, y] in pairs.iter().copied() {
            let (b, bm) = (beta64([x, y]), beta64([x, -y]));
            let image = if y == 0.0 {
                b.to_bits() == bm.to_bits()
            } else {
                (b + bm - 2.0 * PI).abs() <= IMAGE_EPS * f64::EPSILON * 2.0 * PI
            };
            assert!(
                image,
                "β({x:e}, {y:e}) = {b} but β({x:e}, {:e}) = {bm}: not the mirror's image",
                -y
            );
            assert!(
                (0.0..=2.0 * PI).contains(&b),
                "β({x:e}, {y:e}) = {b} ∉ [0, 2π]"
            );
            assert!(
                (y <= 0.0 || b <= PI) && (y >= 0.0 || b >= PI),
                "β({x:e}, {y:e}) = {b} is in the other half of the circle"
            );
            if y == 0.0 && x < 0.0 {
                assert!(b == PI, "β({x:e}, {y:e}) = {b}, not π̂ on the −x half-axis");
            }
            let (x32, y32) = (x as f32, y as f32);
            let b32 = beta([x32, y32]);
            let bm32 = beta([x32, -y32]);
            let tau32 = 2.0 * f64::from(pi_hat_f32());
            let image32 = if y32 == 0.0 {
                b32.to_bits() == bm32.to_bits()
            } else {
                (f64::from(b32) + f64::from(bm32) - tau32).abs()
                    <= IMAGE_EPS * f64::from(f32::EPSILON) * tau32
            };
            assert!(
                image32,
                "f32 β({x:e}, {y:e}) = {b32} but {bm32} mirrored: not the mirror's image"
            );
            assert!(
                (0.0..=2.0 * pi_hat_f32()).contains(&b32),
                "f32 β({x:e}, {y:e}) = {b32} ∉ [0, 2π̂]"
            );
            // Above the axis β never passes π̂ (the select). Below it, f32's β may sit one ulp under π̂ and no more:
            // π̂ is π rounded toward zero, so within about 3e-8 rad of the −x half-axis `atan2`'s −π, the nearest f32 and
            // past π̂, plus 2π̂ lands on the f32 below π̂ (measured: 423 of these 20000 pairs, each exactly one ulp,
            // every one with |λ̃_y/λ̃_x| ≤ 3.1e-8; none at f64).
            let below_pi_hat = f32::from_bits(pi_hat_f32().to_bits() - 1);
            assert!(
                (y32 <= 0.0 || b32 <= pi_hat_f32()) && (y32 >= 0.0 || b32 >= below_pi_hat),
                "f32 β({x:e}, {y:e}) = {b32} is in the other half of the circle"
            );
            if (y as f32) == 0.0 && (x as f32) < 0.0 {
                assert!(
                    b32.to_bits() == pi_hat_f32().to_bits(),
                    "f32 β({x:e}, {y:e}) = {b32}, not π̂ on the −x half-axis"
                );
            }
        }
        for x in [0.0, -0.0] {
            for y in [0.0, -0.0] {
                let b = beta64([x, y]);
                assert!(
                    b.to_bits() == 0.0f64.to_bits(),
                    "β at the pole ({x:?}, {y:?}) = {b:?}, not's 0"
                );
                let b32 = beta([x as f32, y as f32]);
                assert!(
                    b32.to_bits() == 0.0f32.to_bits(),
                    "f32 β at the pole ({x:?}, {y:?}) = {b32:?}, not's 0"
                );
            }
        }
    }

    #[test]
    fn encode_m215_beta_quotient() {
        check_beta_quotient(beta::<f64>);
    }

    negative_control!(
    encode_m215_beta_quotient,
    "β with the mirror's fold left in, atan2(|λ̃_y|, λ̃_x), must fail: β(x, −y) is then β(x, y), not its image",
    expected = "not the mirror's image",
    check_beta_quotient(|[x, y]| if x == 0.0 && y == 0.0 {
        0.0
    } else {
        y.abs().atan2(x)
    })
);

    /// A second control: `atan2`'s own value, negative below the axis.
    #[cfg(feature = "controls")]
    mod beta_raw_atan2 {
        use super::*;

        negative_control!(
            encode_m215_beta_quotient,
            "β read as atan2(λ̃_y, λ̃_x), unreduced, is negative below the axis and must fail",
            expected = "not the mirror's image",
            check_beta_quotient(|[x, y]| y.atan2(x))
        );
    }

    // ── dd_encode §5 test 10 ──────────────────────────────────────────────────────────────────────────────────────────

    /// Euler's collinear central configuration of masses `m` with body `order[1]` in the middle: positions on a line,
    /// `x[order[0]] = 0`, `x[order[1]] = 1`, `x[order[2]] = 1 + t`, `t` solving `(a₃ − a₂)/t = a₂ − a₁` (accelerations
    /// proportional to the distance from the CoM) by bisection.
    fn euler(m: [f64; 3], order: [usize; 3]) -> [f64; 3] {
        let pos = |t: f64| {
            let mut x = [0.0; 3];
            x[order[1]] = 1.0;
            x[order[2]] = 1.0 + t;
            x
        };
        let acc = |x: [f64; 3], i: usize| -> f64 {
            (0..3)
                .filter(|&j| j != i)
                .map(|j| m[j] * (x[j] - x[i]).signum() / (x[j] - x[i]).powi(2))
                .sum()
        };
        let g = |t: f64| {
            let x = pos(t);
            let (a1, a2, a3) = (acc(x, order[0]), acc(x, order[1]), acc(x, order[2]));
            (a3 - a2) / t - (a2 - a1)
        };
        let (mut lo, mut hi) = (1e-6, 1e6);
        assert!(
            g(lo).signum() != g(hi).signum(),
            "Euler's root is not bracketed"
        );
        for _ in 0..200 {
            let mid = (lo * hi).sqrt();
            if g(mid).signum() == g(lo).signum() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        pos(lo)
    }

    /// The canonical Jacobi coordinates (`ρ̃` on `+x`, `I = 1`) of the collinear positions `x`.
    fn collinear_jacobi(m: [f64; 3], x: [f64; 3]) -> (f64, f64) {
        let m01 = m[0] + m[1];
        let rho = x[1] - x[0];
        let lam = x[2] - (m[0] * x[0] + m[1] * x[1]) / m01;
        let (rt, lt) = ((m[0] * m[1] / m01).sqrt() * rho, (m[2] * m01).sqrt() * lam);
        let i = (rt * rt + lt * lt).sqrt();
        // ρ̃ to +x: a half turn, if needed, flips both.
        let s = rho.signum() / i;
        (rt * s, lt * s)
    }

    const P_RHO: [f64; 2] = [0.3, -0.2];
    const P_LAM: [f64; 2] = [-0.4, 0.25];

    /// A `β` put in the encode's place, from `(λ̃_x, λ̃_y)`: the controls' tampering.
    type Tamper = Option<fn(f64, f64) -> f64>;

    /// Test 10 under the signed encode: at each landmark and each `λ̃_y`, `β` is at π (body 2 on `−x`) or at 0 on the
    /// circle (body 2 on `+x`: just above 0 for `λ̃_y ≥ 0`, just below `2π` for `λ̃_y < 0`), `π̂` and `+0` exactly at
    /// `λ̃_y = ±0` by the selects; nothing is clamped, `β` having no clamp; the decode keeps the side, `λ̃_y`'s sign and
    /// `λ̃` to rounding; and the four inputs' `z` agree to their `λ̃_y`s' own spread, `z_β` on the circle. *Was:* the four
    /// inputs folded by `|λ̃_y|` onto one `z` with `lookup_clamped` and `s_β` reported clamped, `λ̃_y` recovered only to
    /// `π·ε_z·‖λ̃‖ + |λ̃_y|`.
    fn check_collinear(m: [f64; 3], tamper: Tamper) {
        let ys = [-1e-13, -0.0, 0.0, 1e-13];
        let mut sides = (0, 0);
        for middle in 0..3 {
            let order = match middle {
                0 => [1, 0, 2],
                1 => [0, 1, 2],
                _ => [0, 2, 1],
            };
            let (rt, lx) = collinear_jacobi(m, euler(m, order));
            assert!(
                lx.abs() > 1e-3,
                "landmark {middle}: λ̃_x = {lx:e}, on the pole; choose other masses"
            );
            let lam_norm = lx.abs();
            let mut zs: Vec<[f64; 8]> = Vec::new();
            for y in ys {
                let x = from_jacobi(m, [rt, 0.0], [lx, y], P_RHO, P_LAM);
                let mut e = enc64(&x);
                if let Some(f) = tamper {
                    e.blocks.beta = f(lx, y);
                }
                let b = e.blocks.beta;
                let what = format!("landmark {middle} (λ̃_x = {lx:.4}), λ̃_y = {y:?}");
                if lx < 0.0 {
                    // β = atan2(λ̃_y, λ̃_x), reduced to [0, 2π], is π − λ̃_y/‖λ̃‖ to first order.
                    assert!(
                        (b - PI).abs() <= y.abs() / lam_norm + ROUND_F64,
                        "{what}: β = {b}, not π (body 2 on the −x side)"
                    );
                    if y == 0.0 {
                        assert!(b == PI, "{what}: β = {b}, not π̂ by the select");
                    }
                } else if y < 0.0 {
                    // Below the axis: β = 2π − |λ̃_y|/‖λ̃‖ to first order, the lower half's, never folded onto 0.
                    assert!(
                    (b - 2.0 * PI).abs() <= y.abs() / lam_norm + ROUND_F64 && b <= 2.0 * PI,
                    "{what}: β = {b}, not just below 2π (body 2 on the +x side, below the axis)"
                );
                } else {
                    assert!(
                        (0.0..=y.abs() / lam_norm + ROUND_F64).contains(&b),
                        "{what}: β = {b}, not 0 (body 2 on the +x side)"
                    );
                    if y == 0.0 {
                        assert!(
                            b.to_bits() == 0.0f64.to_bits(),
                            "{what}: β = {b:?}, not +0 by the select"
                        );
                    }
                }
                // β has no clamp: a collinear state is an ordinary point of the circle and raises nothing.
                assert!(
                    !e.report.lookup_clamped(),
                    "{what}: lookup_clamped is set: {:?}",
                    e.report
                );
                assert!(
                    e.report.clamped_controls >> Z_BETA & 1 == 0,
                    "{what}: z_β reported clamped"
                );
                zs.push(e.z.z);
                // The round trip, in mass-weighted Jacobi coordinates.
                let j = jac(&decode::<Defaults, f64>(&Latent::new(e.z.z)).ic);
                assert!(
                    j.lam_t[0].signum() == lx.signum(),
                    "{what}: the decode moved body 2 to the other side: λ̃_x = {}",
                    j.lam_t[0]
                );
                // No clamp moves β and no fold drops λ̃_y's sign, so the clamp's and the fold's terms are gone and the
                // rounding term alone is left (was: π·ε_z·‖λ̃‖ + |λ̃_y| + rounding, and ‖λ̃‖(1 − cos(π·ε_z)) + rounding).
                let dy = (j.lam_t[1] - y).abs();
                assert!(dy <= ROUND_F64, "{what}: |Δλ̃_y| = {dy:e} over rounding");
                if y != 0.0 {
                    assert!(
                        j.lam_t[1].signum() == y.signum(),
                        "{what}: the decode mirrored λ̃_y: {:e}",
                        j.lam_t[1]
                    );
                }
                let dx = (j.lam_t[0] - lx).abs();
                assert!(dx <= ROUND_F64, "{what}: |Δλ̃_x| = {dx:e} over rounding");
                let rest = (0..3)
                    .map(|i| (j.m[i] - m[i]).abs())
                    .chain([
                        dist(j.rho_t, [rt, 0.0]),
                        dist(j.p_rho, P_RHO),
                        dist(j.p_lam, P_LAM),
                    ])
                    .fold(0.0f64, worse);
                assert!(
                    rest <= ROUND_F64,
                    "{what}: the masses, ρ̃ or the momenta move by {rest:e}"
                );
            }
            // The four inputs are one configuration to within their λ̃_y: z_β, on the circle, differs by the angles
            // those subtend, the other controls by rounding.
            for (k, z) in zs.iter().enumerate().skip(1) {
                for c in 0..8 {
                    let spread = if c == Z_BETA {
                        (ys[0].abs() + ys[k].abs()) / lam_norm
                    } else {
                        0.0
                    };
                    assert!(
                    z_gap(c, z[c], zs[0][c]) <= spread + ROUND_F64 * (1.0 + z[c].abs()),
                    "landmark {middle}: λ̃_y = {:?} and {:?} encode to different z[{c}]: {} and {}",
                    ys[0],
                    ys[k],
                    zs[0][c],
                    z[c]
                );
                }
            }
            if lx < 0.0 {
                sides.0 += 1;
            } else {
                sides.1 += 1;
            }
        }
        assert!(
            sides.0 > 0 && sides.1 > 0,
            "the landmarks cover only one side: {sides:?}"
        );
    }

    /// The pole landmark: `m₀ = m₁` with body 2 at the inner pair's centre of mass, `λ̃ = 0` exactly. Dyadic masses and
    /// symmetric positions keep every product exact, so `λ̃_x` is 0 whatever `C` rounds.
    ///
    /// `λ̃_y = ±0` gives `β = +0` by the select; `+1e-13` gives π/2 and `−1e-13` the lower half's 3π/2 (*was:* π/2 at
    /// either sign, `λ̃_y` folded), each to 4 eps of π/2 per quarter turn.
    fn check_pole_landmark(tamper: bool) {
        let m = [0.25, 0.25, 0.5];
        for y in [-1e-13, -0.0, 0.0, 1e-13] {
            // λ̃_y = √μ_λ·λ_y, μ_λ = m₂M₀₁ = 1/4.
            let x = Ic {
                m,
                r: [[-1.0, 0.0], [1.0, 0.0], [0.0, 2.0 * y]],
                p: [[0.1, 0.2], [-0.3, 0.05], [0.2, -0.25]],
            };
            let mut e = enc64(&x);
            if tamper && y == 0.0 {
                // atan2(−0, −0) = −π: the value the select to `+0` at the pole exists to avoid.
                e.blocks.beta = (-0.0f64).atan2(-0.0);
            }
            let b = e.blocks.beta;
            if y == 0.0 {
                assert!(
                    b.to_bits() == 0.0f64.to_bits(),
                    "pole, λ̃_y = {y:?}: β = {b:?}, not's 0 by the select"
                );
            } else {
                let quarters = if y > 0.0 { 1.0 } else { 3.0 };
                assert!(
                    (b - quarters * FRAC_PI_2).abs() <= 4.0 * f64::EPSILON * quarters,
                    "pole, λ̃_y = {y:?}: β = {b}, not {quarters}·π/2"
                );
            }
            assert!(
                e.report.lookup_clamped(),
                "pole, λ̃_y = {y:?}: lookup_clamped not set"
            );
            assert!(
                e.z.z.iter().all(|v| v.is_finite()),
                "pole, λ̃_y = {y:?}: z = {:?}",
                e.z.z
            );
        }
    }

    #[test]
    fn encode_m215_collinear_beta() {
        check_collinear([0.2, 0.3, 0.5], None);
    }

    negative_control!(
        encode_m215_collinear_beta,
        "β read as atan2(λ̃_y, λ̃_x), unreduced, must fail on the −x side at λ̃_y < 0",
        expected = "not π (body 2 on the −x side)",
        check_collinear([0.2, 0.3, 0.5], Some(|lx, y| y.atan2(lx)))
    );

    /// A second control: the mirror's fold left in `β`.
    #[cfg(feature = "controls")]
    mod collinear_fold_left_in {
        use super::*;

        negative_control!(
        encode_m215_collinear_beta,
        "β read as atan2(|λ̃_y|, λ̃_x), the mirror's fold left in, must fail below the axis on the +x side",
        expected = "not just below 2π",
        check_collinear([0.2, 0.3, 0.5], Some(|lx, y: f64| y.abs().atan2(lx)))
    );
    }

    negative_control!(
        encode_m215_collinear_beta_pole,
        "β taken from atan2(−0, −0) at the pole must fail",
        expected = "not's 0 by the select",
        check_pole_landmark(true)
    );

    #[test]
    fn encode_m215_collinear_beta_pole() {
        check_pole_landmark(false);
    }

    // ── The exact α-poles ─────────────────────────────────────────────────────────────────────────────────────────────

    const ZEROS: [f64; 2] = [0.0, -0.0];

    /// `‖λ̃‖ = 0` exactly: `m₀ = m₁`, body 2 at the inner pair's centre, every sign of the zero components.
    fn lambda_pole_states() -> Vec<Ic<f64>> {
        let mut v = Vec::new();
        for a in ZEROS {
            for b in ZEROS {
                for c in ZEROS {
                    v.push(Ic {
                        m: [0.25, 0.25, 0.5],
                        r: [[-1.0, a], [1.0, b], [c, a]],
                        p: [[0.1, 0.2], [-0.3, 0.05], [0.2, -0.25]],
                    });
                }
            }
        }
        v
    }

    /// `‖ρ̃‖ = 0` exactly: bodies 0 and 1 coincide, every sign of the zero components of `ρ`.
    fn rho_pole_states() -> Vec<Ic<f64>> {
        let mut v = Vec::new();
        for a in ZEROS {
            for b in ZEROS {
                for c in ZEROS {
                    v.push(Ic {
                        m: [0.25, 0.25, 0.5],
                        r: [[-1.0, a], [-1.0, b], [1.0, c]],
                        p: [[0.1, 0.2], [-0.3, 0.05], [0.2, -0.25]],
                    });
                }
            }
        }
        v
    }

    fn bits64(e: &Encoded<f64>) -> Vec<u64> {
        let mut w: Vec<u64> = e.z.z.iter().map(|v| v.to_bits()).collect();
        w.extend([e.blocks.alpha.to_bits(), e.blocks.beta.to_bits()]);
        w.extend([
            u64::from(e.report.lookup_clamped()),
            u64::from(e.report.clamped_controls),
        ]);
        w
    }

    fn bits32(e: &Encoded<f32>) -> Vec<u32> {
        let mut w: Vec<u32> = e.z.z.iter().map(|v| v.to_bits()).collect();
        w.extend([e.blocks.alpha.to_bits(), e.blocks.beta.to_bits()]);
        w.extend([
            u32::from(e.report.lookup_clamped()),
            e.report.clamped_controls,
        ]);
        w
    }

    /// Checks one pole family: `alpha` its α, `rho_pole` whether `φ` is the select's.
    fn check_poles(
        name: &str,
        states: &[Ic<f64>],
        alpha: f64,
        rho_pole: bool,
        nan_at: Option<usize>,
    ) {
        let first64 = bits64(&enc64(&states[0]));
        let first32 = bits32(&enc32(&states[0]));
        for (i, x) in states.iter().enumerate() {
            let what = format!("{name} state {i} ({:?})", x.r);
            let mut e = enc64(x);
            if nan_at == Some(i) {
                e.z.z[Z_ALPHA] = f64::NAN;
            }
            let f = enc32(x);
            let finite =
                e.z.z
                    .iter()
                    .chain([&e.blocks.alpha, &e.blocks.beta])
                    .all(|v| v.is_finite())
                    && f.z
                        .z
                        .iter()
                        .chain([&f.blocks.alpha, &f.blocks.beta])
                        .all(|v| v.is_finite());
            assert!(
                finite,
                "{what}: a NaN or infinity at the pole: {e:?} / {f:?}"
            );
            assert_eq!(
                bits64(&e),
                bits64(&enc64(x)),
                "{what}: f64 not identical on repeat"
            );
            assert_eq!(
                bits32(&f),
                bits32(&enc32(x)),
                "{what}: f32 not identical on repeat"
            );
            assert_eq!(
                bits64(&e),
                first64,
                "{what}: f64 depends on the zeros' signs"
            );
            assert_eq!(
                bits32(&f),
                first32,
                "{what}: f32 depends on the zeros' signs"
            );
            assert!(
                e.report.lookup_clamped(),
                "{what}: f64 lookup_clamped not set"
            );
            assert!(
                f.report.lookup_clamped(),
                "{what}: f32 lookup_clamped not set"
            );
            assert!(
                e.report.clamped_controls >> Z_ALPHA & 1 == 1
                    && f.report.clamped_controls >> Z_ALPHA & 1 == 1,
                "{what}: s_α at the pole is not reported clamped"
            );
            assert!(
                (e.blocks.alpha - alpha).abs() <= 4.0 * f64::EPSILON,
                "{what}: α = {}, not {alpha}",
                e.blocks.alpha
            );
            assert!(
                (f64::from(f.blocks.alpha) - alpha).abs() <= 4.0 * f64::from(f32::EPSILON),
                "{what}: f32 α = {}, not {alpha}",
                f.blocks.alpha
            );
            // The cross-precision check, in physical units and on the notices (Part 4).
            assert_eq!(
                (
                    e.report.lookup_clamped(),
                    e.report.clamped_controls,
                    e.report.coincident
                ),
                (
                    f.report.lookup_clamped(),
                    f.report.clamped_controls,
                    f.report.coincident
                ),
                "{what}: the notices differ between f64 and f32"
            );
            assert!(
                (e.blocks.beta - f64::from(f.blocks.beta)).abs() <= 4.0 * f64::from(f32::EPSILON),
                "{what}: β differs between f64 ({}) and f32 ({})",
                e.blocks.beta,
                f.blocks.beta
            );
            if rho_pole {
                assert!(e.report.coincident, "{what}: ρ = 0 not reported");
                assert!(
                    e.canonical.phi.to_bits() == 0.0f64.to_bits()
                        && f.canonical.phi.to_bits() == 0.0f32.to_bits(),
                    "{what}: φ = {:?} / {:?}, not's 0",
                    e.canonical.phi,
                    f.canonical.phi
                );
            } else {
                assert!(
                    e.blocks.beta.to_bits() == 0.0f64.to_bits()
                        && f.blocks.beta.to_bits() == 0.0f32.to_bits(),
                    "{what}: β = {:?} / {:?}, not's 0",
                    e.blocks.beta,
                    f.blocks.beta
                );
            }
        }
    }

    #[test]
    fn encode_m215_exact_poles() {
        check_poles("λ̃ = 0", &lambda_pole_states(), 0.0, false, None);
        check_poles("ρ̃ = 0", &rho_pole_states(), FRAC_PI_2, true, None);
    }

    negative_control!(
        encode_m215_exact_poles,
        "a NaN in one pole state's z must fail",
        expected = "a NaN or infinity at the pole",
        check_poles("λ̃ = 0", &lambda_pole_states(), 0.0, false, Some(5))
    );

    // ── The notices ───────────────────────────────────────────────────────────────────────────────────────────────────

    /// A canonical input raises no notice; nor does its mirror image, which the encode leaves in its own half (`λ̃_y`'s
    /// sign reversed from the input's, `β` on the other side of `π̂`), there being no mirror step to report; `|q| > q_max` raises `lookup_clamped` alone. Both halves are
    /// reached by the canonical inputs.
    fn check_notices(enc: Enc) {
        let mut rng = Rng(0x2150_0004);
        let mut halves = [0usize; 2];
        for case in 0..500 {
            let z: [f64; 8] = [0; 8].map(|_| rng.range(-3.0, 3.0));
            let x = forward(z);
            let e = enc(&x);
            assert!(
                !e.report.lookup_clamped() && !e.report.lookup_rescaled(),
                "case {case}: a canonical input raised a notice: {:?}",
                e.report
            );
            let ly = jac(&x).lam_t[1];
            halves[usize::from(ly < 0.0)] += 1;
            let e = enc(&mirror_image(&x));
            assert!(
                !e.report.lookup_clamped() && !e.report.lookup_rescaled(),
                "case {case}: a mirrored input raised a notice: {:?}",
                e.report
            );
            // Clear of the axis, where rounding cannot move the state across it.
            if ly.abs() > 1e-9 {
                let got = e.canonical.lambda_t_y;
                assert!(
                (got < 0.0) == (ly > 0.0) && (e.blocks.beta > PI) == (ly > 0.0),
                "case {case}: the mirrored input did not keep its half: λ̃_y = {got:e}, β = {}, for the input's \
                 λ̃_y = {ly:e}",
                e.blocks.beta
            );
            }
        }
        assert!(
            halves[0] > 50 && halves[1] > 50,
            "the canonical inputs do not reach both halves: {halves:?}"
        );
        let e = enc(&with_q([2.5, -0.2, -0.4, 0.25]));
        assert!(
            e.report.lookup_clamped() && !e.report.lookup_rescaled(),
            "|q| > q_max did not raise lookup_clamped alone: {:?}",
            e.report
        );
    }

    #[test]
    fn encode_m215_notices() {
        check_notices(enc64);
    }

    negative_control!(
        encode_m215_notices,
        "an encode with the mirror step left in, taken and not reported, must fail",
        expected = "the mirrored input did not keep its half",
        check_notices(mirror_left_in)
    );

    // ── No hand-written WGSL decode or encode ─────────────────────────────────────────────────────────────────────────

    /// The decode's and encode's link formulae and constants, as a WGSL transcription would name them.
    const DECODE_TOKENS: [&str; 10] = [
        "mu_max",
        "q_max",
        "eps_mu",
        "eps_z",
        "eps_q",
        "alpha_min",
        "artanh",
        "atanh",
        "logit",
        "softmax",
    ];

    /// The tokens of `DECODE_TOKENS` that `text` carries, case-insensitively.
    fn decode_tokens(text: &str) -> Vec<&'static str> {
        let lower = text.to_lowercase();
        DECODE_TOKENS
            .iter()
            .copied()
            .filter(|t| lower.contains(t))
            .collect()
    }

    fn wgsl_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if name == "target" || name == ".git" {
                continue;
            }
            if path.is_dir() {
                wgsl_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "wgsl") {
                out.push(path);
            }
        }
    }

    /// The translated snippets of the shared source, by their path under the repository root: checked-in build outputs of
    /// the rust-gpu → SPIR-V → WGSL translation, which `cargo xtask build-kernel` refuses to find edited by hand.
    const TRANSLATED_SNIPPETS: [&str; 3] = [
        "crates/render/wgsl/decode.wgsl",
        "crates/render/wgsl/encode.wgsl",
        "crates/render/wgsl/project.wgsl",
    ];

    /// The WGSL builtins among `DECODE_TOKENS` that naga's translation emits for the shared source's own calls (the encode's
    /// inverse `tanh`, which the fragment projection inlines too): allowed in a [`TRANSLATED_SNIPPETS`] file only, where the translation emits it.
    const TRANSLATION_BUILTINS: [&str; 1] = ["atanh"];

    /// The header `cargo xtask build-kernel` writes on every translated snippet.
    const TRANSLATION_HEADER: &str = "// GENERATED by `cargo xtask build-kernel`";

    /// Whether `path` names one of the translated snippets and `text` carries the translation's header.
    fn is_translated_snippet(path: &str, text: &str) -> bool {
        let path = path.replace('\\', "/");
        TRANSLATED_SNIPPETS
            .iter()
            .any(|s| path.ends_with(&format!("/{s}")) || path == *s)
            && text.starts_with(TRANSLATION_HEADER)
    }

    fn check_no_wgsl_decode(files: &[(String, String)]) {
        let hits: Vec<String> = files
            .iter()
            .filter_map(|(path, text)| {
                let mut t = decode_tokens(text);
                if is_translated_snippet(path, text) {
                    t.retain(|tok| !TRANSLATION_BUILTINS.contains(tok));
                }
                (!t.is_empty()).then(|| format!("{path}: {t:?}"))
            })
            .collect();
        assert!(
            hits.is_empty(),
            "a checked-in .wgsl file carries decode/encode formulae: {hits:?}"
        );
    }

    #[test]
    fn encode_m215_no_wgsl_decode() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for top in ["crates", "xtask", "fixtures"] {
            wgsl_files(&root.join(top), &mut files);
        }
        assert!(
            files.len() > 50,
            "the scan found only {} .wgsl files: it is not reading the tree",
            files.len()
        );
        let texts: Vec<(String, String)> = files
            .iter()
            .map(|p| (p.display().to_string(), std::fs::read_to_string(p).unwrap()))
            .collect();
        check_no_wgsl_decode(&texts);
    }

    negative_control!(
        encode_m215_no_wgsl_decode,
        "a hand-written WGSL mass inverse must be found",
        expected = "carries decode/encode formulae",
        check_no_wgsl_decode(&[(
            "frag/encode.wgsl".into(),
            "fn z_mu(m1: f32, m0: f32) -> f32 { return atanh(log(m1 / m0) / MU_MAX); }".into()
        )])
    );

    /// The translated snippets as checked in, each with `plant` appended: the exemption's controls start from the real files.
    fn snippets_with(plant: &str) -> Vec<(String, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        TRANSLATED_SNIPPETS
            .iter()
            .map(|s| {
                let path = root.join(s);
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(
                    text.starts_with(TRANSLATION_HEADER),
                    "{s} has lost its header"
                );
                (path.display().to_string(), format!("{text}{plant}"))
            })
            .collect()
    }

    /// The exemption holds exactly: the translated snippets pass as checked in, and the builtin they may hold is still
    /// found in any other `.wgsl` file.
    #[test]
    fn encode_m215_no_wgsl_decode_exemption_is_exact() {
        check_no_wgsl_decode(&snippets_with(""));
        let elsewhere = "fn f(x: f32) -> f32 { return atanh(x); }".to_owned();
        for path in [
            "crates/render/frag/generated/read_side.wgsl",
            "crates/render/wgsl/roundtrip.wgsl",
            "crates/ledger/wgsl/shape.wgsl",
        ] {
            let found = std::panic::catch_unwind(|| {
                check_no_wgsl_decode(&[(path.to_owned(), elsewhere.clone())])
            });
            assert!(
                found.is_err(),
                "atanh in {path}, no translated snippet, was not found"
            );
        }
    }

    negative_control!(
    encode_m215_no_wgsl_decode_exemption_is_exact,
    "a link constant planted in a translated snippet is still found: the exemption covers the builtin alone",
    expected = "carries decode/encode formulae",
    check_no_wgsl_decode(&snippets_with("\nconst MU_MAX: f32 = 5.0;\n"))
);

    negative_control!(
        encode_m215_no_wgsl_decode_needs_header,
        "atanh in a translated snippet's path without the translation's header is found",
        expected = "carries decode/encode formulae",
        check_no_wgsl_decode(&[(
            "crates/render/wgsl/encode.wgsl".into(),
            "fn z_mu(m1: f32, m0: f32) -> f32 { return atanh(log(m1 / m0) / 5.0); }".into()
        )])
    );

    negative_control!(
    encode_m215_no_wgsl_decode_projection_needs_header,
    "atanh in project.wgsl without the translation's header (a hand-written projection) is found",
    expected = "carries decode/encode formulae",
    check_no_wgsl_decode(&[(
        "crates/render/wgsl/project.wgsl".into(),
        "fn z_mu(m1: f32, m0: f32) -> f32 { return atanh(log(m1 / m0) / 5.0); }".into()
    )])
);
}

/// The encode's conditioning number, written from inverse-encode contract Part 4, "The conditioning
/// number `κ`", not from `kernel::encode::ingest`'s code.
///
/// - **The section identity.** On the section `E ∘ D` is the identity, so `J_E(D(z))·J_D(z) = I` (Part 4, "The
///   section's tangent is a lower bound, not the bound"), and with the weight `W` at `x = D(z)`,
///   `(J_E·W⁻¹)·(W·J_D) = I₈`. `weighted_encode_jacobian` (the encode side, read at `x`) and `weighted_jacobian` (the
///   decode side, read at `z`) are formed by different differences of different maps, so their product is an oracle
///   for each: a wrong weight on either side, a wrong step, or a column read off the wrong component leaves it away
///   from `I₈`.
/// - **The lower bound.** Hence `κ(D(z)) ≥ 1/σ_min(W·J_D(z))`: checked on interior states of the section, the
///   canonical representatives of the Lagrange, Burrau and light starts and on hand-picked `z`.
///
/// **Tolerances** (the test's own): both Jacobians are Part 4's central differences at
/// `hₖ = ε^{1/3}·max(1, |·ₖ|)`, whose truncation and rounding errors are each `O(ε^{2/3})` relative to the entries
/// they difference. The checks allow `ε^{1/3}` (≈ 6·10⁻⁶), the step itself, relative to the two factors' norms: the
/// identity's worst entry was measured at 10⁻¹¹ to 6·10⁻¹⁰ of that product at the interior points and 7·10⁻⁸ at the
/// clamp-ward `z` (`κ` ≈ 2·10³), and the controls' faults move it by 10⁻¹ or more.
mod conditioning_number {
    use kernel::decode::{self, Ic, Latent};
    use kernel::encode::encode;
    use kernel::encode::ingest::{
        condition, kappa, sigma_max, weighted_encode_jacobian, weighted_jacobian, Phys,
    };
    use kernel::generated::links::Defaults;
    use validation::negative_control;

    /// Part 4's relative step, the checks' slack.
    fn slack() -> f64 {
        f64::EPSILON.cbrt()
    }

    /// The equilateral Lagrange start, masses ⅓, in a foreign frame (shifted, rotated, boosted).
    fn lagrange() -> Ic<f64> {
        let (c, s) = (0.6_f64.cos(), 0.6_f64.sin());
        let rot = |v: [f64; 2]| [c * v[0] - s * v[1], s * v[0] + c * v[1]];
        let r0 = [
            [1.0, 0.0],
            [-0.5, 0.75_f64.sqrt()],
            [-0.5, -(0.75_f64.sqrt())],
        ];
        let w = 0.7;
        let third = 1.0 / 3.0;
        Ic {
            m: [third; 3],
            r: r0.map(|v| {
                let q = rot(v);
                [q[0] + 0.4, q[1] - 1.2]
            }),
            p: r0.map(|v| {
                let q = rot([-w * v[1], w * v[0]]);
                [third * q[0] + 0.01, third * q[1] - 0.02]
            }),
        }
    }

    /// Burrau's 3-4-5 rest start, masses `(3, 4, 5)/12` at `(1, 3)`, `(−2, −1)`, `(1, −1)`, at rest.
    fn burrau() -> Ic<f64> {
        Ic {
            m: [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0],
            r: [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]],
            p: [[0.0; 2]; 3],
        }
    }

    /// Unequal masses with slow momenta (the physics review's light start of PR #294, P1).
    fn light() -> Ic<f64> {
        Ic {
            m: [0.05, 0.15, 0.8],
            r: [[0.3, 0.1], [-0.9, 0.4], [0.05, -0.08]],
            p: [[0.001, 0.002], [-0.003, 0.001], [0.002, -0.003]],
        }
    }

    /// The interior points of the section the checks run on, each as its `z`.
    fn points() -> Vec<(&'static str, Latent<f64>)> {
        let mut v: Vec<(&'static str, Latent<f64>)> = [
            ("Lagrange", lagrange()),
            ("Burrau", burrau()),
            ("light", light()),
        ]
        .into_iter()
        .map(|(n, x)| (n, encode::<Defaults, f64>(&x).z))
        .collect();
        v.push((
            "hand-picked z, near the middle",
            Latent::new([0.3, -0.2, 0.5, -0.4, 0.1, 0.2, 0.4, -0.3]),
        ));
        v.push((
            "hand-picked z, toward the clamps",
            Latent::new([1.1, 0.8, -2.0, 1.5, -1.2, 2.2, -0.9, 1.3]),
        ));
        v
    }

    /// `(J_E(x)·W⁻¹)·(W·J_D(z))`, `x = D(z)`, as an 8 × 8 matrix.
    fn product(enc: &[Phys<f64>; 8], dec: &[Phys<f64>; 8]) -> [[f64; 8]; 8] {
        std::array::from_fn(|i| {
            std::array::from_fn(|j| (0..15).map(|k| enc[i][k] * dec[j][k]).sum())
        })
    }

    /// `(J_E·W⁻¹)·(W·J_D)` is `I₈` within `slack · ‖J_E·W⁻¹‖₂ · ‖W·J_D‖₂` in every entry, `dec` the decode side's
    /// columns at `z` and the encode side read at `D(z)`.
    fn check_identity(name: &str, z: &Latent<f64>, dec: [Phys<f64>; 8]) {
        let x = decode::decode::<Defaults, f64>(z).ic;
        let enc = weighted_encode_jacobian::<Defaults, f64>(&x);
        let p = product(&enc, &dec);
        let tol = slack() * sigma_max(enc) * sigma_max(dec);
        for (i, row) in p.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                let want = if i == j { 1.0 } else { 0.0 };
                assert!(
                (v - want).abs() <= tol,
                "{name}: entry ({i}, {j}) of (J_E·W⁻¹)·(W·J_D) is {v:e}, not {want} within {tol:e}"
            );
            }
        }
    }

    #[test]
    fn encode_and_decode_jacobians_are_inverse_on_the_section() {
        for (name, z) in points() {
            check_identity(name, &z, weighted_jacobian::<Defaults, f64>(&z));
        }
    }

    negative_control!(
    encode_and_decode_jacobians_are_inverse_on_the_section,
    "the decode's Jacobian at another point (z_q0 moved by 0.5) is not the encode's inverse at this one",
    expected = "of (J_E·W⁻¹)·(W·J_D) is",
    {
        let (name, z) = points().swap_remove(2);
        let mut moved = z.z;
        moved[2] += 0.5;
        check_identity(
            name,
            &z,
            weighted_jacobian::<Defaults, f64>(&Latent::new(moved)),
        );
    }
);

    mod unweighted {
        use super::*;
        negative_control!(
        encode_and_decode_jacobians_are_inverse_on_the_section,
        "the decode's Jacobian with its position rows weighted twice is not the encode's inverse",
        expected = "of (J_E·W⁻¹)·(W·J_D) is",
        {
            let (name, z) = points().swap_remove(1);
            let mut dec = weighted_jacobian::<Defaults, f64>(&z);
            for col in dec.iter_mut() {
                for v in &mut col[3..9] {
                    *v *= 0.5;
                }
            }
            check_identity(name, &z, dec);
        }
    );
    }

    /// `k ≥ 1/σ_min(W·J_D(z))·(1 − slack)`, the lower bound at `D(z)`.
    fn check_lower_bound(name: &str, z: &Latent<f64>, k: f64) {
        let tangent = condition(weighted_jacobian::<Defaults, f64>(z));
        assert!(
        tangent.is_finite() && k >= tangent * (1.0 - slack()),
        "{name}: κ(D(z)) = {k:e} is below the section's tangent bound 1/σ_min(W·J_D) = {tangent:e}"
    );
    }

    #[test]
    fn kappa_is_at_least_the_tangent_bound() {
        for (name, z) in points() {
            let x = decode::decode::<Defaults, f64>(&z).ic;
            check_lower_bound(name, &z, kappa::<Defaults, f64>(&x));
        }
    }

    negative_control!(
        kappa_is_at_least_the_tangent_bound,
        "nine tenths of the tangent bound is below it",
        expected = "is below the section's tangent bound",
        {
            let (name, z) = points().swap_remove(0);
            let tangent = condition(weighted_jacobian::<Defaults, f64>(&z));
            check_lower_bound(name, &z, 0.9 * tangent);
        }
    );
}

/// `stick_breaking`'s inverse as dd_generation_root §3.9 writes it, without
/// cancellation against 1, read from that paragraph and not from the tree; and the clamp test that goes with it
/// (`encode::blocks`, "The clamp tests": "the test is the clamp's, bit for bit"; inverse-encode Part 3, "the inverse is by
/// construction lossy and *says so*"). Each test has its negative control.
///
/// - `stick_inverse_is_the_table`: §3.9, "That is the table's inverse [...] cancelled by hand": over the simplex, its
///   clamps included, the registry's inverse is `artanh(clamp(2v − 1, ±(1 − ε_μ)²)/(1 − ε_μ))`, `v = m₁ + m₂` and
///   `v = m₂/(m₁ + m₂)`, to the table form's own rounding. Control: the table at twice `ε_μ`, which only the clamps tell.
/// - `stick_inverse_corners`: §3.9, "at an exact corner [...] with the table's value", on the host, both floats.
///   Control: the table's value with the other clamp's sign.
/// - `stick_inverse_f32_trip`: §3.9, "`2v − 1` at a small `v` cancels against 1 the digits an `f32` mass rests on": at
///   `f32`, `forward ∘ inverse` gives each mass back to `DECODE_TOL`, relative, down to twice the clamp. Control: the
///   table's form at `f32`, whose loss is why the form changed.
/// - `stick_flag_is_the_clamp`: at `f32` and `f64`, a walk through each of the four clamps: the bit `SimplexClamp`
///   sets is what the inverse did. Control: the bit of the other control.
/// - `stick_flag_says_what_moved`: the same bit where `stick_flag_is_the_clamp` looks away, float by float through
///   each clamp's edge, at masses as they round, not summing to 1 and with the other control elsewhere: bit clear, `z` is
///   the unclamped `½ log(N(v)/N(w))`, to `z`'s own rounding; bit set, `z` is the clamped value, to the same. So what the
///   bit does not say moves nothing past rounding (inverse-encode Part 3, "*says so*"). Control: the table's arguments at
///   `f32`, the flag of review 5789050941.
/// - `stick_decode_dense`: the chart, on the grid of review 5785451098's finding: decoded at `f32`, every mass is §2.1's
///   to `DECODE_TOL`. Control: the masses a row further on.
///
/// **Values.** `ε_μ` is the register's; `DECODE_TOL` is parity_contract §4's relative IC/decode figure, as in
/// `narrowed_ratio_chart`, here also the width left out about each clamp, where "the clamp fired" cannot be read off
/// the output at `f32`. The walk's span, 5% about each clamp, and its 4,001 steps are test data, wider than `f32`'s spacing
/// at 1 (`6e-8`) over `ε_μ`. The table's rounding bound, 8 `ε_R`/`v`, is the conditioning of `artanh(2v − 1)`, about
/// `ε_R/4v`, with a margin of 32: no property of the tree under test.
mod stick_breaking_inverse {
    use kernel::chart::energy::Mapping;
    use kernel::chart::mixed::ZBeta;
    use kernel::chart::physical::MixedMassRatio;
    use kernel::chart::Chart;
    use kernel::encode::blocks::SimplexClamp;
    use kernel::generated::constants::ChartConstants;
    use kernel::generated::links::{
        Link, LinkParams, LinkReal, PeriodicBeta, Select, SigmoidAlpha, SigmoidQ, StickBreaking,
    };
    use validation::negative_control;

    /// The selection with `stick_breaking` on the mass block.
    type Links =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    type Stick = MixedMassRatio<ZBeta, Links, f64>;

    /// parity_contract §4, IC/decode, relative.
    const DECODE_TOL: f64 = 1.0e-5;

    fn eps_mu() -> f64 {
        <f64 as ChartConstants>::EPS_MU
    }

    /// The masses at the table's `s = m₁ + m₂` and `u = m₂/(m₁ + m₂)`, each limb without cancellation.
    fn masses(s: f64, u: f64, one_minus_s: f64, one_minus_u: f64) -> [f64; 3] {
        [one_minus_s, s * one_minus_u, s * u]
    }

    /// The `(v, 1 − v)` the tests walk: both ends log-spaced from `lo` up to the middle.
    fn grid(lo: f64, n: u32) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for k in 0..=n {
            let v = lo * (0.5 / lo).powf(f64::from(k) / f64::from(n));
            out.push((v, 1.0 - v));
            out.push((1.0 - v, v));
        }
        out
    }

    /// dd_generation_root §3.9's table: `artanh(clamp(2v − 1, ±c²)/c)`, `c = 1 − ε`, `2v − 1` written `v − w` with `w = 1 − v`
    /// so the reference itself keeps a small `v`'s digits, and `artanh` written from its `log`.
    fn table(v: f64, w: f64, eps: f64) -> f64 {
        let c = 1.0 - eps;
        let x = (v - w).clamp(-c * c, c * c) / c;
        0.5 * ((1.0 + x) / (1.0 - x)).ln()
    }

    fn check_table(eps: f64) {
        let p = grid(1.0e-9, 240);
        for &(s, one_minus_s) in &p {
            for &(u, one_minus_u) in &p {
                let m = masses(s, u, one_minus_s, one_minus_u);
                let z = <StickBreaking as Link<2, 3>>::inverse(m);
                let want = [table(s, one_minus_s, eps), table(u, one_minus_u, eps)];
                for k in 0..2 {
                    let v = [s.min(one_minus_s), u.min(one_minus_u)][k].max(eps);
                    let tol = 8.0 * f64::EPSILON / v;
                    assert!(
                    (z[k] - want[k]).abs() <= tol,
                    "z[{k}] = {} is not the table's {} at s = {s:e}, u = {u:e}, off by {:e}, past {tol:e} (table)",
                    z[k],
                    want[k],
                    z[k] - want[k]
                );
                }
            }
        }
    }

    #[test]
    fn stick_inverse_is_the_table() {
        check_table(eps_mu());
    }

    negative_control!(
    stick_inverse_is_the_table,
    "the table at twice the clamp differs from the registry's inverse only past its clamps, so the walk must reach them",
    expected = "(table)",
    check_table(2.0 * eps_mu())
);

    /// A float the tests run at, with its way to and from `f64`.
    trait Q: LinkReal + std::fmt::Debug {
        fn of(x: f64) -> Self;
        fn f(self) -> f64;
        fn spacing() -> f64;
        fn zero_and_one() -> (Self, Self);
    }

    impl Q for f64 {
        fn of(x: f64) -> f64 {
            x
        }
        fn f(self) -> f64 {
            self
        }
        fn spacing() -> f64 {
            f64::EPSILON
        }
        fn zero_and_one() -> (f64, f64) {
            (0.0, 1.0)
        }
    }

    impl Q for f32 {
        fn of(x: f64) -> f32 {
            x as f32
        }
        fn f(self) -> f64 {
            f64::from(self)
        }
        fn spacing() -> f64 {
            f64::from(f32::EPSILON)
        }
        fn zero_and_one() -> (f32, f32) {
            (0.0, 1.0)
        }
    }

    /// The clamped control's size, `artanh(1 − ε)`, at `R`'s own `ε_μ`, in `f64`: at `f32`, `1 − ε_μ` itself rounds by a
    /// hundredth of `ε_μ`, so that form cannot be the reference.
    fn saturated<R: Q>() -> f64 {
        let e = R::EPS_MU.f();
        0.5 * ((2.0 - e) / e).ln()
    }

    fn check_corners<R: Q>(sign: f64) {
        let (zero, one) = R::zero_and_one();
        let sat = saturated::<R>();
        for (m, want) in [
            ([one, zero, zero], [-sat, -sign * sat]),
            ([zero, one, zero], [sat, -sat]),
            ([zero, zero, one], [sat, sat]),
        ] {
            let z = <StickBreaking as Link<2, 3>>::inverse(m);
            for k in 0..2 {
                let off = (z[k].f() - want[k]).abs() / sat;
                assert!(
                    off <= 16.0 * R::spacing(),
                    "at the corner {m:?} z[{k}] = {:?} is not the table's {:?} (corner)",
                    z[k],
                    want[k]
                );
            }
        }
    }

    #[test]
    fn stick_inverse_corners() {
        check_corners::<f64>(1.0);
        check_corners::<f32>(1.0);
    }

    negative_control!(
        stick_inverse_corners,
        "0/0 at m₀ = 1 takes the clamp's low end, so the high end must fail there",
        expected = "(corner)",
        check_corners::<f64>(-1.0)
    );

    /// The relative miss of each mass through `inverse` and the forward at `f32`, over the simplex down to twice the clamp.
    fn worst_trip(inverse: impl Fn([f32; 3]) -> [f32; 2]) -> (f64, [f32; 3]) {
        let p = grid(2.0 * eps_mu(), 160);
        let mut worst = (0.0_f64, [0.0_f32; 3]);
        for &(s, one_minus_s) in &p {
            for &(u, one_minus_u) in &p {
                let wide = masses(s, u, one_minus_s, one_minus_u);
                let m = wide.map(|x| x as f32);
                let back = <StickBreaking as Link<2, 3>>::forward(inverse(m));
                for k in 0..3 {
                    let miss = ((f64::from(back[k]) - wide[k]) / wide[k]).abs();
                    if miss.is_nan() || miss > worst.0 {
                        worst = (miss, m);
                    }
                }
            }
        }
        worst
    }

    fn check_trip(inverse: impl Fn([f32; 3]) -> [f32; 2]) {
        let (miss, m) = worst_trip(inverse);
        assert!(
            miss <= DECODE_TOL,
            "a mass at {m:?} comes back off by {miss:e}, relative, past {DECODE_TOL:e} (trip)"
        );
    }

    /// The table's own form at `f32`, `2v − 1` and all.
    #[cfg(feature = "controls")]
    fn table_f32(m: [f32; 3]) -> [f32; 2] {
        let c = 1.0 - <f32 as ChartConstants>::EPS_MU;
        let cap = c * c;
        let z = |v: f32| ((2.0 * v - 1.0).clamp(-cap, cap) / c).atanh();
        let stick = m[1] + m[2];
        [z(stick), z(m[2] / stick)]
    }

    #[test]
    fn stick_inverse_f32_trip() {
        check_trip(<StickBreaking as Link<2, 3>>::inverse);
    }

    negative_control!(
        stick_inverse_f32_trip,
        "the table's own form at f32 cancels a small mass's digits against 1, so it must miss",
        expected = "(trip)",
        check_trip(table_f32)
    );

    /// Masses with control `k`'s `v` beside its clamp: `s` for control 0, `u` for control 1, from the small side, or, with
    /// the limbs swapped, from the large; the other control mid-range.
    fn beside<R: Q>(k: usize, large: bool, v: f64) -> [R; 3] {
        let (a, b) = if large { (1.0 - v, v) } else { (v, 1.0 - v) };
        let m = if k == 0 {
            masses(a, 0.5, b, 0.5)
        } else {
            masses(0.5, a, 0.5, b)
        };
        m.map(R::of)
    }

    /// A walk through each control's two clamps: each step's clamp bit against whether the inverse returned the clamped
    /// value. The bit read is control `k`'s, or with `other` the other control's.
    fn check_flag<R: Q>(other: bool) {
        let e = R::EPS_MU.f();
        let end = 0.5 * e * (2.0 - e);
        let sat = saturated::<R>();
        let (mut fired, mut short, mut wrong, mut first) = (0_u32, 0_u32, 0_u32, None);
        for k in 0..2_usize {
            for large in [false, true] {
                for step in -2000_i32..=2000 {
                    let d = f64::from(step) * 2.5e-5;
                    if d.abs() < DECODE_TOL {
                        continue;
                    }
                    let m = beside::<R>(k, large, end * (1.0 + d));
                    let z = <StickBreaking as Link<2, 3>>::inverse(m)[k].f();
                    let target = if large { sat } else { -sat };
                    let clamped = (z - target).abs() <= 2.0 * R::spacing() * sat;
                    let bit = 1_u32 << if other { 1 - k } else { k };
                    let flagged = <StickBreaking as SimplexClamp>::clamps(m) & bit != 0;
                    match clamped {
                        true => fired += 1,
                        false => short += 1,
                    }
                    if clamped != flagged {
                        wrong += 1;
                        first = first.or(Some((k, large, d, m, z)));
                    }
                }
            }
        }
        assert!(
            fired > 1000 && short > 1000,
            "the walk stays on one side of the clamp: {fired} past it, {short} short of it"
        );
        assert_eq!(
        wrong,
        0,
        "the bit is not the inverse's clamp on {wrong} of {} steps, first (control, large side, step, m, z) {first:?} \
         (flag)",
        fired + short
    );
    }

    #[test]
    fn stick_flag_is_the_clamp() {
        check_flag::<f64>(false);
        check_flag::<f32>(false);
    }

    negative_control!(
    stick_flag_is_the_clamp,
    "the other control's bit does not say this control clamped, so read in its place it must fail",
    expected = "(flag)",
    check_flag::<f64>(true)
);

    /// Masses with control `k`'s small limb the fraction `x` of its `t`, `k`'s `v` where not `large`, its `w` where `large`, as
    /// `R` rounds them: for control 0 `part` splits `m₁ + m₂`, for control 1 it is `m₁ + m₂`. The large limb is `nudge`
    /// spacings off, so the masses do not sum to 1.
    fn aimed<R: Q>(k: usize, large: bool, x: f64, part: f64, nudge: f64) -> [R; 3] {
        let big = (1.0 - x) * (1.0 + nudge * R::spacing());
        let (v, w) = if large { (big, x) } else { (x, big) };
        let m = if k == 0 {
            [w, v * part, v * (1.0 - part)]
        } else {
            [1.0 - part, part * w, part * v]
        };
        m.map(R::of)
    }

    /// dd_generation_root §3.9's `N(a) = 2a − ε_μ·t` of control `k`'s two limbs, in `f64` on the masses as held, so with no
    /// clamp and none of `R`'s rounding: `½ log(N(v)/N(w))`.
    fn unclamped<R: Q>(k: usize, m: [R; 3]) -> f64 {
        let [m0, m1, m2] = m.map(Q::f);
        let (v, w) = if k == 0 { (m1 + m2, m0) } else { (m2, m1) };
        let e = R::EPS_MU.f();
        let t = v + w;
        0.5 * ((2.0 * v - e * t) / (2.0 * w - e * t)).ln()
    }

    /// Each clamp's edge walked at `R`, float by float over `±4000` half-spacings, and wide over `±5%`: bit `k` of `flag`
    /// clear, control `k`'s `z` is [`unclamped`]; set, it is the clamped value. Each to `z`'s own rounding, 2 `ε_R·z` as in
    /// [`check_flag`]: no property of the tree under test.
    fn check_says<R: Q>(flag: impl Fn([R; 3]) -> u32) {
        let e = R::EPS_MU.f();
        let end = 0.5 * e * (2.0 - e);
        let sat = saturated::<R>();
        let tol = 2.0 * R::spacing() * sat;
        let fine = (-4000_i32..=4000).map(|j| f64::from(j) * 0.5 * R::spacing());
        let wide = (-2000_i32..=2000).map(|j| f64::from(j) * 2.5e-5);
        let walk: Vec<f64> = fine.chain(wide).collect();
        let (mut set, mut clear) = (0_u32, 0_u32);
        for k in 0..2_usize {
            for large in [false, true] {
                for part in [0.5, 0.25, 1.0e-3] {
                    for nudge in [-1.0, 0.0, 1.0] {
                        for &d in &walk {
                            let m = aimed::<R>(k, large, end * (1.0 + d), part, nudge);
                            let z = <StickBreaking as Link<2, 3>>::inverse(m)[k].f();
                            let bit = flag(m) & (1 << k) != 0;
                            let want = if !bit {
                                unclamped::<R>(k, m)
                            } else if large {
                                sat
                            } else {
                                -sat
                            };
                            assert!(
                            (z - want).abs() <= tol,
                            "control {k}, large side {large}, d = {d:e}, m = {m:?}: bit {bit}, z = {z:e} against \
                             {want:e}, off by {:e}, past {tol:e} (says)",
                            z - want
                        );
                            match bit {
                                true => set += 1,
                                false => clear += 1,
                            }
                        }
                    }
                }
            }
        }
        assert!(
            set > 10_000 && clear > 10_000,
            "the walk stays on one side of the edge: {set} set, {clear} clear"
        );
    }

    #[test]
    fn stick_flag_says_what_moved() {
        check_says::<f64>(<StickBreaking as SimplexClamp>::clamps);
        check_says::<f32>(<StickBreaking as SimplexClamp>::clamps);
    }

    /// The bit from the table's arguments, `2v − 1` against `±c²`, at `f32`.
    #[cfg(feature = "controls")]
    fn table_flag(m: [f32; 3]) -> u32 {
        let c = 1.0 - <f32 as ChartConstants>::EPS_MU;
        let cap = c * c;
        let out = |x: f32| !((x >= -cap) & (x <= cap));
        let stick = m[1] + m[2];
        u32::from(out(2.0 * stick - 1.0)) | (u32::from(out(2.0 * (m[2] / stick) - 1.0)) << 1)
    }

    negative_control!(
    stick_flag_says_what_moved,
    "the table's arguments at f32 leave a band of the clamp unflagged, where z moves with the bit clear, so it must fail",
    expected = "(says)",
    check_says::<f32>(table_flag)
);

    /// The grid of review 5785451098: controls on `[−8, 8]` at quarters, every ordered pair, 2 asks, 33 rows, decoded at `f32`
    /// on the chart narrowed to `f32`: each mass §2.1's, at the narrowed `m_c` and the row's ratio, to `DECODE_TOL`. Its two
    /// worst slices then, `(−7.25, −0.25)` on bodies `(0, 2)` and `(−6, −6)` on `(1, 2)`, are on the grid. `shift` reads the
    /// masses a row further on, so it must fail. Returns the charts decoded.
    fn check_dense(shift: f64) -> u32 {
        let params = LinkParams::<f64>::DEFAULT;
        let thin = LinkParams {
            mu_max: params.mu_max as f32,
            q_max: params.q_max as f32,
        };
        let mut charts = 0;
        for i in -32..=32 {
            for j in -32..=32 {
                let frozen = [
                    0.2,
                    -0.3,
                    0.1,
                    0.15,
                    -0.05,
                    0.25,
                    f64::from(i) * 0.25,
                    f64::from(j) * 0.25,
                ];
                for pair in [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]] {
                    for asked in [[0.5, 2.0], [1.0e-3, 1.0e3]] {
                        let Some(chart) =
                            Stick::new(frozen, [-1.0, 1.0], asked, pair, Mapping::Warped, &params)
                        else {
                            continue;
                        };
                        charts += 1;
                        let narrowed = chart.with_params(|x| x as f32);
                        let wide = narrowed.at_f64();
                        for row in 0..=32 {
                            let v = row as f32 / 32.0;
                            let got = narrowed.decode_params::<Links, f32>(0.5, v, &thin).ic.m;
                            let q = wide.ratio_at(f64::from(v) + shift);
                            let m_a = (1.0 - wide.held) / (1.0 + q);
                            let mut want = [wide.held; 3];
                            want[pair[0] as usize] = m_a;
                            want[pair[1] as usize] = q * m_a;
                            for k in 0..3 {
                                let miss = (f64::from(got[k]) - want[k]).abs() / want[k];
                                assert!(
                                miss <= DECODE_TOL,
                                "z ({i}/4, {j}/4), bodies {pair:?}, asked {asked:?}, row {v}: mass {k} is {} against \
                                 {}, off by {miss:e} (dense)",
                                got[k],
                                want[k]
                            );
                            }
                        }
                    }
                }
            }
        }
        charts
    }

    #[test]
    fn stick_decode_dense() {
        let charts = check_dense(0.0);
        assert!(charts >= 10_000, "only {charts} charts");
    }

    negative_control!(
        stick_decode_dense,
        "a row further on is another ratio, so held to it the decode must fail",
        expected = "(dense)",
        {
            let _ = check_dense(1.0 / 32.0);
        }
    );
}
