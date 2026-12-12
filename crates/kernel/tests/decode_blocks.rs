//! The decoder's first two blocks (`kernel::decode`; dd_decoder §3.1, §3.2, §5), each run at the f64 and the f32
//! instantiation natively, over the default selection and the `stick_breaking` mass link:
//! - `decode_latent_layout`: the latent type is 8 controls, config `z[0:2]`, momentum `z[2:6]`, mass `z[6:8]`.
//! - `decode_mass_equal_at_zero`, `decode_mass_burrau`, `decode_mass_sum`: `z_μ = 0` gives `(⅓, ⅓, ⅓)`; the Burrau
//!   point `μ₁ = log(b/c)`, `μ₂ = log(a/c)` gives `(c, b, a)/(a+b+c)`; `Σmᵢ = 1` on fuzzed `z`.
//! - `decode_m01_tiny_iff`, `decode_m01_tiny_boundary`, `decode_m01_tiny_reachable`, `decode_m01_tiny_measurement`:
//!   decoder test 4. The tag fires exactly on `M₀₁ < ε` over fuzzed `z_μ`, saturation included, and nowhere else in
//!   the mass block; tagged outputs are finite and kept; the fire branch is driven by mass inputs below ε and by
//!   `stick_breaking`'s corner; the reachable `M₀₁` range is the checked-in measurement, `fixtures/gates/m01_tiny/`.
//!   `decode_m01_tiny_contraction`: at `stick_breaking`'s bisected onset crossings, the tag reads the emitted masses'
//!   one rounded sum, which fusing `m₀ + t₇·t₁₃` would flip.
//! - `decode_config_golden`, `decode_config_sphere`: `z = 0` gives `α = π/4`, `β = π/2`, `‖ρ̃‖ = ‖λ̃‖`;
//!   `‖ρ̃‖² + ‖λ̃‖² = 1` and `ρ̃` on `+x` on fuzzed `z`.
//! - `decode_reconstruct_identities`, `decode_reconstruct_inverse`: `r₁ − r₀ = ρ`, total CoM `= 0` and
//!   `I = Σmᵢ‖rᵢ‖² = 1` on fuzzed `z`; decoder test 6, `(α, β, R̃ = 1)` recovered from the emitted `(m, rᵢ)` through
//!   §3.2's definitions.
//! - `decode_alpha_orientation`: decoder test 9.
//! - `units_dimensionless`: `G = 1`, and decoded ICs have total mass 1 and `I = 1`.
//!
//! **Tolerances** (calibrated, not given by the spec: the values here are proposed, with the measured residuals below
//! as their evidence). Each is a multiple of the precision's machine epsilon `eps` (2.2×10⁻¹⁶ at f64, 1.2×10⁻⁷ at
//! f32), the same multiple at both, over every `z` of the domain below, saturation included. Test 1's `Σmᵢ`, `CoM`
//! and `I` and test 6 are measured here; `Σpᵢ = 0` and test 8 belong to the momentum block and the invariant
//! construction, and are tested with them. Each test prints its worst residual, in units of `eps`, so the evidence
//! re-measures with `--nocapture`.
//!
//! The evidence, 200 runs at the fixed seeds `PROPTEST_RNG_SEED` = 1 … 200 (the fixed grid in each, and 256 fuzzed
//! `z`): each quantity's worst residual per run, as the range across runs, and the worst after 50, 100 and 200 runs.
//!
//! | quantity | f64: range, worst at 50/100/200 | f32: range, worst at 50/100/200 | proposed |
//! |---|---|---|---|
//! | test 1: \|Σmᵢ − 1\| | 1.50–2.00; 2.00/2.00/2.00 | 0.78–1.50; 1.50/1.50/1.50 | 4 |
//! | test 1: \|CoM\|/Σmᵢ‖rᵢ‖ | 0.98–1.08; 1.07/1.07/1.08 | 0.54–0.89; 0.82/0.89/0.89 | 4 |
//! | test 1: \|I − 1\| | 3.00–4.00; 4.00/4.00/4.00 | 2.78–4.00; 3.86/4.00/4.00 | 8 |
//! | r₁ − r₀ = ρ | 1.45–1.59; 1.57/1.57/1.59 | 0.84–1.40; 1.20/1.20/1.40 | 4 |
//! | test 6: \|R̃ − 1\| | 2.00–2.50; 2.50/2.50/2.50 | 1.39–2.12; 2.12/2.12/2.12 | 8 |
//! | test 6: \|Δα\| | 1.50–2.00; 1.50/2.00/2.00 | 1.25–1.33; 1.28/1.28/1.33 | 8 |
//! | test 6: sin α·\|Δβ\| | 0.71–2.00; 2.00/2.00/2.00 | 0.55–1.05; 0.84/0.94/1.05 | 8 |
//! | ‖ρ̃‖² + ‖λ̃‖² − 1 | 1.00–2.00; 2.00/2.00/2.00 | 1.55–1.55; 1.55/1.55/1.55 | 4 |
//! | Burrau masses | 0.50 (no fuzz) | 0.33 (no fuzz) | 4 |
//!
//! Re-measured by `for s in $(seq 1 200); do PROPTEST_RNG_SEED=$s cargo test -p kernel --test decode_blocks --
//! --nocapture; done`.

use std::cell::RefCell;
use std::path::Path;

use kernel::decode::config::{self, Config};
use kernel::decode::degenerate::Degenerate;
use kernel::decode::latent::Latent;
use kernel::decode::mass::{self, Masses};
use kernel::decode::units;
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::*;
use kernel::real::IeeeBits;
use proptest::prelude::*;
use validation::{negative_control, prop};

// ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

/// A precision the decoder is instantiated at, with conversions to and from f64 for the checks.
trait P: LinkReal + IeeeBits + Neighbours {
    fn of(x: f64) -> Self;
    fn f(self) -> f64;
    /// The machine epsilon, as f64.
    fn eps() -> f64;
}

impl P for f64 {
    fn of(x: f64) -> Self {
        x
    }
    fn f(self) -> f64 {
        self
    }
    fn eps() -> f64 {
        f64::EPSILON
    }
}

impl P for f32 {
    fn of(x: f64) -> Self {
        x as f32
    }
    fn f(self) -> f64 {
        self as f64
    }
    fn eps() -> f64 {
        f32::EPSILON as f64
    }
}

// ── The decoder under test ──────────────────────────────────────────────────────────────────────────────────────

/// The two blocks at one precision, behind function pointers, so a control runs the same check on a broken block.
struct Dec<R> {
    mass: fn([R; 2]) -> Masses<R>,
    from_masses: fn([R; 3]) -> Masses<R>,
    config: fn([R; 2], &Masses<R>) -> Config<R>,
}

impl<R> Clone for Dec<R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R> Copy for Dec<R> {}

/// The selection `S`'s blocks at `R`.
fn dec<S: Selection, R: P>() -> Dec<R> {
    Dec {
        mass: mass::decode::<S, R>,
        from_masses: mass::from_masses::<R>,
        config: config::decode::<S, R>,
    }
}

/// The default selection with the `stick_breaking` mass link.
type Stick =
    Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

/// Both mass links' decoders at `R`, named.
fn both<R: P>() -> [(&'static str, Dec<R>); 2] {
    [
        ("softmax_tanh", dec::<Defaults, R>()),
        ("stick_breaking", dec::<Stick, R>()),
    ]
}

// ── The domain ──────────────────────────────────────────────────────────────────────────────────────────────────

/// A control drawn from the centre, the transition into saturation, deep saturation, or anywhere up to 10³⁸ in
/// magnitude: every finite `z` is accepted, and the widest draws stay finite at f32.
fn control() -> impl Strategy<Value = f64> {
    prop_oneof![
        -2.0f64..=2.0,
        -20.0f64..=20.0,
        -60.0f64..=60.0,
        (any::<bool>(), 0.0f64..=38.0)
            .prop_map(|(neg, e)| if neg { -1.0 } else { 1.0 } * 10f64.powf(e)),
    ]
}

/// Fixed controls besides the fuzzed ones: the centre, the transition and saturation, at each sign.
const FIXED: [f64; 13] = [
    -1e38, -1e3, -40.0, -16.0, -8.0, -1.0, 0.0, 1.0, 8.0, 16.0, 40.0, 1e3, 1e38,
];

/// Every pair of fixed controls.
fn fixed_pairs() -> Vec<[f64; 2]> {
    FIXED
        .iter()
        .flat_map(|&a| FIXED.iter().map(move |&b| [a, b]))
        .collect()
}

/// The worst residual of each named quantity a check saw, in units of `eps`.
#[derive(Default)]
struct Worst(RefCell<Vec<(String, f64)>>);

impl Worst {
    fn see(&self, name: &str, v: f64) {
        let mut w = self.0.borrow_mut();
        match w.iter_mut().find(|(n, _)| n == name) {
            Some((_, x)) => *x = x.max(v),
            None => w.push((name.to_owned(), v)),
        }
    }
    fn print(&self, test: &str) {
        for (n, v) in self.0.borrow().iter() {
            eprintln!("{test}: worst {n} = {v:.3} eps");
        }
    }
}

/// Runs `check` at each fixed pair and on fuzzed pairs of mass controls and config controls together, at f64 and
/// f32.
fn over_z(check: impl Fn([f64; 2], [f64; 2])) {
    for zm in fixed_pairs() {
        for zc in [
            [0.0, 0.0],
            [-40.0, 40.0],
            [40.0, -40.0],
            [1e38, 1e38],
            [-1e38, -1e38],
        ] {
            check(zm, zc);
        }
    }
    for zc in fixed_pairs() {
        check([0.0, 0.0], zc);
        check([40.0, 40.0], zc);
    }
    let draws = ([control(), control()], [control(), control()]);
    prop::run(&draws, |(zm, zc)| {
        check(zm, zc);
        Ok(())
    });
}

fn at<R: P, const N: usize>(z: [f64; N]) -> [R; N] {
    z.map(R::of)
}

// ── The latent type ─────────────────────────────────────────────────────────────────────────────────────────────

/// The block accessors of a latent type.
struct Blocks {
    config: fn(&Latent<f64>) -> [f64; 2],
    momentum: fn(&Latent<f64>) -> [f64; 4],
    mass: fn(&Latent<f64>) -> [f64; 2],
}

/// The layout is 8 controls, `z[0:2]` config, `z[2:6]` momentum, `z[6:8]` mass (the registry's slots: α at 0, β at
/// 1, q0–q3 at 2–5, the mass control from 6).
fn check_layout(b: &Blocks) {
    assert_eq!(
        std::mem::size_of::<Latent<f32>>(),
        8 * 4,
        "the latent type is not 8 controls"
    );
    assert_eq!(
        std::mem::size_of::<Latent<f64>>(),
        8 * 8,
        "the latent type is not 8 controls"
    );
    let z = Latent::new([0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
    assert_eq!((b.config)(&z), [0.0, 1.0], "the config block is not z[0:2]");
    assert_eq!(
        (b.momentum)(&z),
        [2.0, 3.0, 4.0, 5.0],
        "the momentum block is not z[2:6]"
    );
    assert_eq!((b.mass)(&z), [6.0, 7.0], "the mass block is not z[6:8]");
}

#[test]
fn decode_latent_layout() {
    check_layout(&Blocks {
        config: Latent::config,
        momentum: Latent::momentum,
        mass: Latent::mass,
    });
}

negative_control!(
    decode_latent_layout,
    "a layout with the mass block first must fail",
    expected = "the mass block is not z[6:8]",
    check_layout(&Blocks {
        config: Latent::config,
        momentum: Latent::momentum,
        mass: |z| [z.z[0], z.z[1]],
    })
);

// ── D_mass ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// `z_μ = 0` gives `(⅓, ⅓, ⅓)` exactly at `R` (each `1/3` rounded once), untagged.
fn check_equal_at_zero<R: P>(d: Dec<R>) {
    let out = (d.mass)([R::zero(), R::zero()]);
    let third = R::one() / R::of(3.0);
    assert_eq!(
        out.m,
        [third; 3],
        "z_μ = 0 does not give equal masses at {}",
        R::NAME
    );
    assert_eq!(
        out.degenerate,
        None,
        "equal masses are tagged at {}",
        R::NAME
    );
}

#[test]
fn decode_mass_equal_at_zero() {
    check_equal_at_zero(dec::<Defaults, f64>());
    check_equal_at_zero(dec::<Defaults, f32>());
}

/// `softmax(1, μ₁, μ₂)`: the reference body's logit is 1, not 0.
#[cfg(feature = "controls")]
struct ReferenceOne;

#[cfg(feature = "controls")]
impl Link<2, 3> for ReferenceOne {
    const NAME: &'static str = "reference_one";
    type Codomain = Mass;
    fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
        let e = [
            R::one().exp(),
            (R::MU_MAX * v[0].tanh()).exp(),
            (R::MU_MAX * v[1].tanh()).exp(),
        ];
        let s = e[0] + e[1] + e[2];
        [e[0] / s, e[1] / s, e[2] / s]
    }
    fn inverse<R: LinkReal>(_: [R; 3]) -> [R; 2] {
        unreachable!()
    }
    fn log_det<R: LinkReal>(_: [R; 2]) -> R {
        unreachable!()
    }
}

#[cfg(feature = "controls")]
type WithMass<L> = Select<L, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

negative_control!(
    decode_mass_equal_at_zero,
    "a mass link whose reference logit is 1 must fail at z_μ = 0",
    expected = "z_μ = 0 does not give equal masses",
    check_equal_at_zero(dec::<WithMass<ReferenceOne>, f64>())
);

/// The Burrau tolerance on each mass, in `eps` (a calibrated value, beside the decoder tolerances; the masses'
/// round-off through `tanh`, `exp` and the normalisation, and `z`'s own rounding to `R`).
const BURRAU_EPS: f64 = 4.0;

/// The Burrau point of `(a, b, c)`: `μ₁ = log(b/c)`, `μ₂ = log(a/c)`, so `z_μk = artanh(μₖ/μ_max)`, gives masses
/// `(c, b, a)/(a+b+c)`, body 0 the reference.
fn check_burrau<R: P>(d: Dec<R>, worst: &Worst) {
    for (a, b, c) in [
        (3.0f64, 4.0f64, 5.0f64),
        (5.0, 4.0, 3.0),
        (1.0, 2.0, 3.0),
        (1.0, 1.0, 1.0),
        (10.0, 1.0, 2.0),
    ] {
        let mu_max = <f64 as ChartConstants>::MU_MAX;
        let z: [f64; 2] = [f64::ln(b / c) / mu_max, f64::ln(a / c) / mu_max].map(f64::atanh);
        let out = (d.mass)(at::<R, 2>(z));
        let want = [c, b, a].map(|x| x / (a + b + c));
        for (k, (got, want)) in out.m.iter().zip(want).enumerate() {
            let err = (got.f() - want).abs() / R::eps();
            worst.see(&format!("burrau m at {}", R::NAME), err);
            assert!(
                err <= BURRAU_EPS,
                "the Burrau point ({a}, {b}, {c}) gives m{k} = {} at {}, not {want}",
                got.f(),
                R::NAME,
            );
        }
    }
}

#[test]
fn decode_mass_burrau() {
    let worst = Worst::default();
    check_burrau(dec::<Defaults, f64>(), &worst);
    check_burrau(dec::<Defaults, f32>(), &worst);
    worst.print("decode_mass_burrau");
}

/// `softmax(μ₁, μ₂, 0)`: body 2 the reference, not body 0.
#[cfg(feature = "controls")]
struct ReferenceTwo;

#[cfg(feature = "controls")]
impl Link<2, 3> for ReferenceTwo {
    const NAME: &'static str = "reference_two";
    type Codomain = Mass;
    fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
        let e = [
            (R::MU_MAX * v[0].tanh()).exp(),
            (R::MU_MAX * v[1].tanh()).exp(),
            R::one(),
        ];
        let s = e[0] + e[1] + e[2];
        [e[0] / s, e[1] / s, e[2] / s]
    }
    fn inverse<R: LinkReal>(_: [R; 3]) -> [R; 2] {
        unreachable!()
    }
    fn log_det<R: LinkReal>(_: [R; 2]) -> R {
        unreachable!()
    }
}

negative_control!(
    decode_mass_burrau,
    "a mass link with body 2 the reference must fail at the Burrau point",
    expected = "the Burrau point",
    check_burrau(dec::<WithMass<ReferenceTwo>, f64>(), &Worst::default())
);

/// `Σmᵢ = 1` to [`SUM_EPS`], the proposed tolerance for test 1's mass identity.
const SUM_EPS: f64 = 4.0;

/// `Σmᵢ = 1` within [`SUM_EPS`] on every `z` of the domain, for each decoder of `decs`.
fn check_sum<R: P>(decs: &[(&str, Dec<R>)], worst: &Worst) {
    over_z(|zm, _| {
        for (name, d) in decs {
            let m = (d.mass)(at::<R, 2>(zm)).m;
            let err =
                (m[0].f() + m[1].f() + m[2].f() - units::total_mass::<f64>()).abs() / R::eps();
            worst.see(&format!("Σm − 1 at {}", R::NAME), err);
            assert!(
                err <= SUM_EPS,
                "{name} at z_μ = {zm:?}: Σm − 1 = {err} eps at {}",
                R::NAME
            );
        }
    });
}

#[test]
fn decode_mass_sum() {
    let worst = Worst::default();
    check_sum(&both::<f64>(), &worst);
    check_sum(&both::<f32>(), &worst);
    worst.print("decode_mass_sum");
}

/// `(1, e^μ₁, e^μ₂)/(1 + e^μ₁)`: the normalisation drops a term.
#[cfg(feature = "controls")]
struct DropsTerm;

#[cfg(feature = "controls")]
impl Link<2, 3> for DropsTerm {
    const NAME: &'static str = "drops_term";
    type Codomain = Mass;
    fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
        let e = [
            R::one(),
            (R::MU_MAX * v[0].tanh()).exp(),
            (R::MU_MAX * v[1].tanh()).exp(),
        ];
        let s = e[0] + e[1];
        [e[0] / s, e[1] / s, e[2] / s]
    }
    fn inverse<R: LinkReal>(_: [R; 3]) -> [R; 2] {
        unreachable!()
    }
    fn log_det<R: LinkReal>(_: [R; 2]) -> R {
        unreachable!()
    }
}

negative_control!(
    decode_mass_sum,
    "a mass link whose normalisation drops a term must fail Σm = 1",
    expected = "Σm − 1 =",
    check_sum(
        &[("drops_term", dec::<WithMass<DropsTerm>, f64>())],
        &Worst::default()
    )
);

// ── M01_TINY ────────────────────────────────────────────────────────────────────────────────────────────────────

/// The tag is `M01Tiny` exactly when `m₀ + m₁ < ε_M01`, `M₀₁` is that sum's bits, and the block's outputs, with the
/// config decoded from them, are finite: tagged, never NaN, never dropped.
fn check_tag<R: P>(name: &str, d: Dec<R>, out: Masses<R>, zc: [R; 2], at_z: &str) {
    let m01 = out.m[0] + out.m[1];
    assert_eq!(
        out.m01,
        m01,
        "{name} at {at_z}: M₀₁ is not m₀ + m₁ at {}",
        R::NAME
    );
    let want = if m01 < mass::m01_epsilon::<R>() {
        Some(Degenerate::M01Tiny)
    } else {
        None
    };
    assert_eq!(
        out.degenerate,
        want,
        "{name} at {at_z}: the tag is not exactly M₀₁ < ε at {} (M₀₁ = {:e})",
        R::NAME,
        m01.f()
    );
    let cfg = (d.config)(zc, &out);
    let finite = out.m.iter().all(|x| x.is_finite())
        && cfg.r.iter().flatten().all(|x| x.is_finite())
        && cfg.alpha.is_finite()
        && cfg.beta.is_finite();
    assert!(
        finite,
        "{name} at {at_z}: an output is not finite at {} ({out:?}, {cfg:?})",
        R::NAME
    );
}

/// Decoder test 4 over the domain: for each mass link, the tag is exactly `M₀₁ < ε` and the outputs finite.
fn check_iff<R: P>(decs: &[(&str, Dec<R>)]) {
    over_z(|zm, zc| {
        for (name, d) in decs {
            let out = (d.mass)(at::<R, 2>(zm));
            check_tag(name, *d, out, at::<R, 2>(zc), &format!("z_μ = {zm:?}"));
        }
    });
}

#[test]
fn decode_m01_tiny_iff() {
    check_iff(&both::<f64>());
    check_iff(&both::<f32>());
}

/// The tag decided against ε_w, not ε_M01.
#[cfg(feature = "controls")]
fn tag_at_eps_w<R: P>(m: [R; 3]) -> Masses<R> {
    let m01 = m[0] + m[1];
    Masses {
        m,
        m01,
        degenerate: (m01 < R::EPS_W).then_some(Degenerate::M01Tiny),
    }
}

negative_control!(
    decode_m01_tiny_iff,
    "a tag decided against ε_w must fail in stick_breaking's corner",
    expected = "the tag is not exactly M₀₁ < ε",
    check_iff(&[(
        "stick_breaking",
        Dec {
            mass: |z| tag_at_eps_w(<StickBreaking as Link<2, 3>>::forward::<f64>(z)),
            ..dec::<Stick, f64>()
        }
    )])
);

/// The fire boundary, on mass inputs set directly (a chart that sets masses, chart_reference §5.1): `M₀₁ = ε`
/// exactly and one float above do not fire; one float below, far below and `M₀₁ = 0` fire; every output finite but
/// the zero-mass pair's configuration, whose unweighting divides by the pair's mass.
fn check_boundary<R: P>(d: Dec<R>) {
    let eps = mass::m01_epsilon::<R>();
    let half = eps / R::of(2.0);
    let below = R::from_bits_below(eps);
    let above = R::from_bits_above(eps);
    let cases = [
        ("M₀₁ = ε", [half, half], None),
        ("M₀₁ one float above ε", [half, above - half], None),
        (
            "M₀₁ one float below ε",
            [half, below - half],
            Some(Degenerate::M01Tiny),
        ),
        (
            "M₀₁ = ε/1000",
            [eps / R::of(2000.0), eps / R::of(2000.0)],
            Some(Degenerate::M01Tiny),
        ),
    ];
    for (what, [m0, m1], want) in cases {
        let m = [m0, m1, R::one() - (m0 + m1)];
        let out = (d.from_masses)(m);
        assert_eq!(
            out.m01,
            m0 + m1,
            "{what}: M₀₁ is not m₀ + m₁ at {}",
            R::NAME
        );
        assert_eq!(
            out.degenerate,
            want,
            "{what}: the tag is wrong at {}",
            R::NAME
        );
        check_tag("from_masses", d, out, [R::zero(), R::zero()], what);
    }
    let zero = (d.from_masses)([R::zero(), R::zero(), R::one()]);
    assert_eq!(
        zero.degenerate,
        Some(Degenerate::M01Tiny),
        "M₀₁ = 0: the tag is wrong at {}",
        R::NAME
    );
    assert!(
        zero.m
            .iter()
            .chain(std::iter::once(&zero.m01))
            .all(|x| !x.is_nan()),
        "M₀₁ = 0: a mass output is NaN"
    );
}

/// Bit neighbours of a float.
trait Neighbours: Sized {
    fn from_bits_below(x: Self) -> Self;
    fn from_bits_above(x: Self) -> Self;
}

impl Neighbours for f64 {
    fn from_bits_below(x: f64) -> f64 {
        f64::from_bits(x.to_bits() - 1)
    }
    fn from_bits_above(x: f64) -> f64 {
        f64::from_bits(x.to_bits() + 1)
    }
}

impl Neighbours for f32 {
    fn from_bits_below(x: f32) -> f32 {
        f32::from_bits(x.to_bits() - 1)
    }
    fn from_bits_above(x: f32) -> f32 {
        f32::from_bits(x.to_bits() + 1)
    }
}

#[test]
fn decode_m01_tiny_boundary() {
    check_boundary(dec::<Defaults, f64>());
    check_boundary(dec::<Defaults, f32>());
}

/// The tag decided by `M₀₁ ≤ ε`, not `<`.
#[cfg(feature = "controls")]
fn tag_at_or_below<R: P>(m: [R; 3]) -> Masses<R> {
    let m01 = m[0] + m[1];
    Masses {
        m,
        m01,
        degenerate: (m01 <= mass::m01_epsilon::<R>()).then_some(Degenerate::M01Tiny),
    }
}

negative_control!(
    decode_m01_tiny_boundary,
    "a tag that fires at M₀₁ = ε must fail the boundary",
    expected = "M₀₁ = ε: the tag is wrong",
    check_boundary(Dec {
        from_masses: tag_at_or_below::<f64>,
        ..dec::<Defaults, f64>()
    })
);

/// The fire branch from finite `z`: `stick_breaking`'s saturated `m₂ → 1` corner fires at both precisions, and
/// `softmax_tanh`'s floor, the same corner, does not.
fn check_reachable<R: P>(stick: Dec<R>, softmax: Dec<R>) {
    for z in [[30.0, 30.0], [40.0, 1e3], [1e38, 1e38]] {
        let out = (stick.mass)(at::<R, 2>(z));
        assert_eq!(
            out.degenerate,
            Some(Degenerate::M01Tiny),
            "stick_breaking's corner z_μ = {z:?} does not fire at {} (M₀₁ = {:e})",
            R::NAME,
            out.m01.f()
        );
    }
    let floor = (softmax.mass)(at::<R, 2>([-40.0, 40.0]));
    assert_eq!(
        floor.degenerate,
        None,
        "softmax_tanh's floor fires at {}",
        R::NAME
    );
}

#[test]
fn decode_m01_tiny_reachable() {
    check_reachable(dec::<Stick, f64>(), dec::<Defaults, f64>());
    check_reachable(dec::<Stick, f32>(), dec::<Defaults, f32>());
}

negative_control!(
    decode_m01_tiny_reachable,
    "a tag decided against ε_w must not fire in stick_breaking's corner",
    expected = "does not fire",
    check_reachable(
        Dec {
            mass: |z| tag_at_eps_w(<StickBreaking as Link<2, 3>>::forward::<f64>(z)),
            ..dec::<Stick, f64>()
        },
        dec::<Defaults, f64>()
    )
);

/// The measurement file, relative to the workspace root.
const MEASUREMENT: &str = "fixtures/gates/m01_tiny/measurement.toml";

/// The ternary plot's interior buffer `ε_m` (chart_reference §4.5, its default).
const EPS_M: f64 = 1e-4;

/// The smallest `z` on the diagonal `z_μ1 = z_μ2 = z` in `[0, 40]` at which `stick_breaking` fires at `R`, to
/// 10⁻⁶, by bisection on the tag.
fn fire_onset<R: P>(d: Dec<R>) -> f64 {
    let fires = |z: f64| (d.mass)([R::of(z), R::of(z)]).degenerate.is_some();
    let (mut lo, mut hi) = (0.0, 40.0);
    assert!(
        !fires(lo) && fires(hi),
        "the onset is not bracketed at {}",
        R::NAME
    );
    while hi - lo > 1e-6 {
        let mid = 0.5 * (lo + hi);
        if fires(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

/// The M₀₁ range reachable at μ_max = 5, each value measured, as `(key, value, what)`.
fn measure() -> Vec<(&'static str, f64, &'static str)> {
    let (mu, eps_mu) = (f64::MU_MAX, f64::EPS_MU);
    let eps = mass::m01_epsilon::<f64>();
    let soft_exact = (1.0 + (-mu).exp()) / (1.0 + (-mu).exp() + mu.exp());
    let soft64 = mass::decode::<Defaults, f64>([-40.0, 40.0]).m01;
    let soft32 = mass::decode::<Defaults, f32>([-40.0, 40.0]).m01;
    let stick64 = mass::decode::<Stick, f64>([40.0, 40.0]).m01;
    let stick32 = mass::decode::<Stick, f32>([40.0, 40.0]).m01;
    let ternary = mass::from_masses::<f64>([EPS_M, EPS_M, 1.0 - 2.0 * EPS_M]).m01;
    vec![
        ("eps", eps, "the proposed ε: ε_M01"),
        (
            "softmax_tanh_floor_exact",
            soft_exact,
            "(1 + e^−μ_max)/(1 + e^−μ_max + e^μ_max)",
        ),
        (
            "softmax_tanh_floor_f64",
            soft64,
            "M₀₁ at z_μ = (−40, 40), f64",
        ),
        (
            "softmax_tanh_floor_f32",
            soft32 as f64,
            "M₀₁ at z_μ = (−40, 40), f32",
        ),
        (
            "stick_breaking_floor_exact",
            eps_mu - eps_mu * eps_mu / 4.0,
            "ε_μ − ε_μ²/4",
        ),
        (
            "stick_breaking_floor_f64",
            stick64,
            "M₀₁ at z_μ = (40, 40), f64",
        ),
        (
            "stick_breaking_floor_f32",
            stick32 as f64,
            "M₀₁ at z_μ = (40, 40), f32",
        ),
        (
            "eps_over_stick_breaking_floor",
            eps / stick32.max(stick64 as f32) as f64,
            "ε's margin above the corner's pile-up",
        ),
        (
            "ternary_floor_over_eps",
            ternary / eps,
            "the ternary floor's margin above ε",
        ),
        (
            "stick_breaking_onset_f64",
            fire_onset(dec::<Stick, f64>()),
            "first firing z on the diagonal, f64",
        ),
        (
            "stick_breaking_onset_f32",
            fire_onset(dec::<Stick, f32>()),
            "first firing z on the diagonal, f32",
        ),
        (
            "ternary_floor",
            ternary,
            "2ε_m, ε_m = 1e-4: the buffered vertex m₂ = 1",
        ),
    ]
}

/// The measurement file's text for `values`.
fn measurement_text(values: &[(&str, f64, &str)]) -> String {
    let mut s = String::from(
        "# The M01_TINY ε calibration's evidence (REQ-DEC-039; R-71): the M₀₁ range reachable at μ_max = 5.\n\
         # Measured by crates/kernel/tests/decode_blocks.rs, decode_m01_tiny_measurement; regenerate with\n\
         # PRIN_WRITE_M01_MEASUREMENT=1. Compared at a relative 1e-6. Each value is analytic, a saturated floor, or an\n\
         # onset where M₀₁ still changes with z at f32 resolution (ε sits in the gap above stick_breaking's floor), so\n\
         # a few ulps of a platform's exp or tanh move it by far less than that; at ε = ε_μ the f32 onset would not be\n\
         # (a 1-ulp tanhf moves it by 1.7%).\n",
    );
    for (k, v, what) in values {
        s.push_str(&format!("{k} = {v:e}  # {what}\n"));
    }
    s
}

/// Each key of `text` holds its measured value, within a relative 10⁻⁶.
fn check_measurement(text: &str, values: &[(&str, f64, &str)]) {
    for (k, v, _) in values {
        let line = text
            .lines()
            .find(|l| l.split('=').next().is_some_and(|key| key.trim() == *k))
            .unwrap_or_else(|| panic!("{MEASUREMENT}: no `{k}`"));
        let held: f64 = line
            .split('=')
            .nth(1)
            .and_then(|r| r.split('#').next())
            .map(str::trim)
            .and_then(|r| r.parse().ok())
            .unwrap_or_else(|| panic!("{MEASUREMENT}: `{k}` holds no number"));
        assert!(
            (held - v).abs() <= 1e-6 * v.abs(),
            "{MEASUREMENT}: `{k}` holds {held:e}, measured {v:e}"
        );
    }
}

#[test]
fn decode_m01_tiny_measurement() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(MEASUREMENT);
    let values = measure();
    if std::env::var_os("PRIN_WRITE_M01_MEASUREMENT").is_some() {
        std::fs::write(&path, measurement_text(&values)).expect("the measurement writes");
    }
    let text = std::fs::read_to_string(&path).expect("the measurement reads");
    check_measurement(&text, &values);
    for (k, v, _) in &values {
        eprintln!("decode_m01_tiny_measurement: {k} = {v:e}");
    }
}

negative_control!(
    decode_m01_tiny_measurement,
    "a measurement file holding a wrong floor must fail",
    expected = "holds 7e-3, measured",
    check_measurement(
        "softmax_tanh_floor_exact = 7e-3\n",
        &[("softmax_tanh_floor_exact", 6.7e-3, "")]
    )
);

/// `stick_breaking`'s forward in the generated op order (`kernel::generated::links`), stopped before its last
/// multiply: `(m₀, t₇, t₁₃)`, with `m₁ = t₇·t₁₃`.
fn stick_parts<R: P>(z: [R; 2]) -> (R, R, R) {
    let sigmoid = |x: R| R::one() / (R::one() + (-x).exponential());
    let t0 = R::LIT_3 * z[0];
    let t4 = R::LIT_1 * R::EPS_MU * z[0].hyperbolic_tangent();
    let t8 = R::LIT_3 * z[1];
    let t12 = R::LIT_1 * R::EPS_MU * z[1].hyperbolic_tangent();
    (sigmoid(-t0) + t4, sigmoid(t0) - t4, sigmoid(-t8) + t12)
}

/// The tag's branch input as the block forms it, `stick_breaking` selected.
fn block_m01<R: P>(z: [R; 2]) -> R {
    (dec::<Stick, R>().mass)(z).m01
}

/// The lines `z₁ ∈ [6.3, 20.3]` the onset crossings are bisected on.
const LINES: u32 = 20_000;

/// The onset crossings at `R`: on each of [`LINES`] lines `z₁ ∈ [6.3, 20.3]`, `z₀ ∈ [0, 30]` bisected at
/// `R` to the adjacent pair where `stick_breaking`'s emitted masses' one rounded sum crosses ε, where one rounding
/// decides the tag. Both points of every pair, `2·LINES` in all.
fn crossings<R: P>() -> Vec<[R; 2]> {
    let eps = mass::m01_epsilon::<R>();
    let mut out = Vec::with_capacity(2 * LINES as usize);
    for k in 0..LINES {
        let z1 = R::of(6.3 + 14.0 * f64::from(k) / f64::from(LINES));
        let sum_tag = |z0: R| {
            let m = <StickBreaking as Link<2, 3>>::forward([z0, z1]);
            m[0] + m[1] < eps
        };
        let (mut lo, mut hi) = (R::of(0.0), R::of(30.0));
        assert!(
            !sum_tag(lo) && sum_tag(hi),
            "no onset crossing on z₁ = {}",
            z1.f()
        );
        loop {
            let mid = (lo + hi) * R::of(0.5);
            if mid == lo || mid == hi {
                break;
            }
            if sum_tag(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        out.push([lo, z1]);
        out.push([hi, z1]);
    }
    out
}

/// The contraction exposure: written `m₀ + m₁`, `M₀₁` under `stick_breaking` reaches a shader compiler
/// inlined as `m₀ + t₇·t₁₃`, which a contracting backend may fuse to `fma(t₇, t₁₃, m₀)`. At every onset crossing
/// ([`crossings`]), `form`'s tag must be the emitted masses' one rounded sum's. The replica `stick_parts` is checked
/// against the generated forward bit for bit. Returns how many of the points the fused form flips: the hazard the
/// sample reaches.
fn check_contraction<R: P>(form: fn([R; 2]) -> R) -> usize {
    let eps = mass::m01_epsilon::<R>();
    let mut flips = 0;
    for z in crossings::<R>() {
        let (m0, t7, t13) = stick_parts(z);
        let m = <StickBreaking as Link<2, 3>>::forward(z);
        assert_eq!(
            [m[0], m[1]],
            [m0, t7 * t13],
            "the replica is not the generated forward at {z:?}"
        );
        let (sum, got) = (m[0] + m[1], form(z));
        flips += usize::from((t7.mul_add(t13, m0) < eps) != (sum < eps));
        assert_eq!(
            got < eps,
            sum < eps,
            "z_μ = {z:?} at {}: the tag reads M₀₁ = {:e}, the emitted masses' sum is {:e}: a contracting backend \
             flips the tag",
            R::NAME,
            got.f(),
            sum.f()
        );
    }
    flips
}

#[test]
fn decode_m01_tiny_contraction() {
    let f64_flips = check_contraction::<f64>(block_m01);
    let f32_flips = check_contraction::<f32>(block_m01);
    assert!(
        f64_flips > 0 && f32_flips > 0,
        "fusion flips no crossing ({f64_flips} at f64, {f32_flips} at f32): the sample misses the hazard"
    );
    eprintln!(
        "decode_m01_tiny_contraction: of {} crossing points, fusion would flip {f64_flips} at f64, {f32_flips} at f32",
        2 * LINES
    );
}

/// The branch input a backend contracting `m₀ + m₁` computes: `fma(t₇, t₁₃, m₀)`.
#[cfg(feature = "controls")]
fn contracted_m01(z: [f32; 2]) -> f32 {
    let (m0, t7, t13) = stick_parts(z);
    t7.mul_add(t13, m0)
}

negative_control!(
    decode_m01_tiny_contraction,
    "a tag whose M₀₁ a backend has contracted must flip at a crossing, ε unmoved",
    expected = "a contracting backend flips the tag",
    {
        check_contraction::<f32>(contracted_m01);
    }
);

/// The mass block's `M₀₁` and tag at the latent mass controls `z`, `stick_breaking` selected: the block under test.
fn block_masses<R: P>(z: [R; 2]) -> Masses<R> {
    (dec::<Stick, R>().mass)(z)
}

/// Decoder test 4 at the onset crossings: at every point of [`crossings`] at `R`, the block's
/// (`masses`) `M₀₁` is the emitted masses' one rounded sum `m₀ + m₁`, bit for bit, and its tag is that sum's
/// `M₀₁ < ε`. Returns how many points the fused form flips, evaluated as a backend that folds the `×1` of
/// `fma(m₁, 1, m₀)` and contracts the add evaluates it: `fma(t₇, t₁₃, m₀)`, fused (dd_decoder §3.1, "Its premise").
fn check_one_sum<R: P>(masses: fn([R; 2]) -> Masses<R>) -> usize {
    let eps = mass::m01_epsilon::<R>();
    let mut flips = 0;
    for z in crossings::<R>() {
        let m = <StickBreaking as Link<2, 3>>::forward(z);
        let sum = m[0] + m[1];
        let out = masses(z);
        assert_eq!(
            out.m01.f().to_bits(),
            sum.f().to_bits(),
            "z_μ = {z:?} at {}: M₀₁ = {:e} is not the emitted masses' one rounded sum {:e}",
            R::NAME,
            out.m01.f(),
            sum.f()
        );
        assert_eq!(
            out.degenerate,
            (sum < eps).then_some(Degenerate::M01Tiny),
            "z_μ = {z:?} at {}: the tag is not M₀₁ < ε",
            R::NAME
        );
        let (m0, t7, t13) = stick_parts(z);
        flips += usize::from((t7.mul_add(t13, m0) < eps) != (sum < eps));
    }
    flips
}

#[test]
fn decode_mass_m01_crossings() {
    let f64_flips = check_one_sum::<f64>(block_masses);
    let f32_flips = check_one_sum::<f32>(block_masses);
    assert!(
        f64_flips > 0 && f32_flips > 0,
        "the folded-and-fused fma(t₇, t₁₃, m₀) flips no crossing ({f64_flips} at f64, {f32_flips} at f32): the control \
         misses the hazard"
    );
    eprintln!(
        "decode_mass_m01_crossings: of {} crossing points, the folded-and-fused form flips {f64_flips} at f64, \
         {f32_flips} at f32; the block's M₀₁ is the one rounded sum at every one",
        2 * LINES
    );
}

/// The block with `M₀₁` formed as a folding, contracting backend forms the superseded `fma(m₁, 1, m₀)`:
/// `fma(t₇, t₁₃, m₀)`, its tag read from it.
#[cfg(feature = "controls")]
fn fused_masses(z: [f32; 2]) -> Masses<f32> {
    let (m0, t7, t13) = stick_parts(z);
    let m01 = t7.mul_add(t13, m0);
    Masses {
        m01,
        degenerate: (m01 < mass::m01_epsilon::<f32>()).then_some(Degenerate::M01Tiny),
        ..block_masses(z)
    }
}

negative_control!(
    decode_mass_m01_crossings,
    "a block whose M₀₁ is the folded-and-fused fma(t₇, t₁₃, m₀) must fail at a crossing",
    expected = "is not the emitted masses' one rounded sum",
    {
        check_one_sum::<f32>(fused_masses);
    }
);

/// A mass of exponent `e` (`2^e` up to `2^(e+1)`), `frac` of the way along its binade, at `R`; for `e` below `R`'s
/// least normal exponent, a subnormal or 0.
fn mass_at<R: P>(e: i32, frac: f64) -> R {
    R::of((1.0 + frac) * 2f64.powi(e))
}

/// `M₀₁`'s form on mass pairs set directly (the module note of `kernel::decode::mass`): the
/// block's `M₀₁` is `m₀ + m₁`, one rounding, bit for bit, and its tag `m₀ + m₁ < ε`, over pairs whose exponents span
/// `R`'s range down to its subnormals; pairs whose exponents differ by 59, 60, 61 and more (the alignment's cap); the
/// sum at a tie of round-half-even; and the sum at `ε` and one float either side of it.
fn check_form<R: P>(from_masses: fn([R; 3]) -> Masses<R>) {
    let eps = mass::m01_epsilon::<R>();
    let check = |m0: R, m1: R, what: &str| {
        let out = from_masses([m0, m1, R::one() - (m0 + m1)]);
        let sum = m0 + m1;
        assert_eq!(
            out.m01.f().to_bits(),
            sum.f().to_bits(),
            "{what} at {}: M₀₁ = {:e} for m = ({:e}, {:e}) is not m₀ + m₁ = {:e}",
            R::NAME,
            out.m01.f(),
            m0.f(),
            m1.f(),
            sum.f()
        );
        assert_eq!(
            out.degenerate,
            (sum < eps).then_some(Degenerate::M01Tiny),
            "{what} at {}: the tag for M₀₁ = {:e} is not M₀₁ < ε",
            R::NAME,
            sum.f()
        );
    };
    let ulp = R::eps();
    for gap in [0, 1, 23, 24, 52, 53, 54, 59, 60, 61, 62, 80, 120] {
        for (a, b) in [(0.0, 0.0), (0.5, 0.75), (0.999, 0.001)] {
            let big = mass_at::<R>(-1, a);
            let small = mass_at::<R>(-1 - gap, b);
            check(big, small, &format!("a gap of {gap}"));
            check(small, big, &format!("a gap of {gap}, swapped"));
        }
    }
    let half_ulp_tie = mass_at::<R>(-1, 0.0) * R::of(ulp / 2.0);
    check(R::of(0.5), half_ulp_tie, "a tie of round-half-even");
    check(
        R::of(0.5 + ulp / 2.0),
        half_ulp_tie,
        "a tie of round-half-even, odd",
    );
    let half = eps * R::of(0.5);
    check(half, half, "M₀₁ = ε");
    check(
        half,
        R::from_bits_below(eps) - half,
        "M₀₁ one float below ε",
    );
    check(
        half,
        R::from_bits_above(eps) - half,
        "M₀₁ one float above ε",
    );
    let least = R::min_positive_value();
    check(
        least * R::of(0.25),
        least * R::of(0.5),
        "two subnormal masses",
    );
    check(
        least * R::of(0.25),
        R::of(0.5),
        "a subnormal and a normal mass",
    );
    check(R::zero(), R::of(0.5), "a zero and a normal mass");
    let draw = ((-160i32..=0, 0.0f64..1.0), (-160i32..=0, 0.0f64..1.0));
    prop::run(&draw, |((e0, f0), (e1, f1))| {
        check(mass_at::<R>(e0, f0), mass_at::<R>(e1, f1), "a fuzzed pair");
        Ok(())
    });
}

#[test]
fn decode_mass_m01_form() {
    check_form(dec::<Defaults, f64>().from_masses);
    check_form(dec::<Defaults, f32>().from_masses);
}

/// The block on masses a flushing backend reads: each subnormal mass taken as 0.
#[cfg(feature = "controls")]
fn flushed_masses(m: [f32; 3]) -> Masses<f32> {
    let flush = |x: f32| if x.abs() < f32::MIN_POSITIVE { 0.0 } else { x };
    mass::from_masses(m.map(flush))
}

negative_control!(
    decode_mass_m01_form,
    "an M₀₁ formed from flushed subnormal masses must fail the one rounded sum",
    expected = "is not m₀ + m₁",
    check_form::<f32>(flushed_masses)
);

// ── D_cfg ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// The tolerance of `‖ρ̃‖ = ‖λ̃‖` at the golden IC and of `‖ρ̃‖² + ‖λ̃‖² = 1`, in `eps`.
const SPHERE_EPS: f64 = 4.0;

/// `z = 0`: `α = π/4` and `β = π/2` (`(π/2)·½`, and `0 + π̂/2` under the offset link `β = z_β + π/2`, each exact
/// at `R`), `‖ρ̃‖ = ‖λ̃‖`, `I = 1`.
fn check_golden<R: P>(d: Dec<R>) {
    let half = R::one() / R::of(2.0);
    let m = (d.mass)([R::zero(), R::zero()]);
    let c = (d.config)([R::zero(), R::zero()], &m);
    assert_eq!(
        c.alpha,
        R::LIT_6 * half,
        "z = 0: α is not π/4 at {}",
        R::NAME
    );
    assert_eq!(
        c.beta,
        R::PI_IMAGE * half,
        "z = 0: β is not π/2 at {}",
        R::NAME
    );
    let (nr, nl) = (norm(c.rho_t), norm(c.lambda_t));
    assert!(
        (nr - nl).abs() <= SPHERE_EPS * R::eps(),
        "z = 0: ‖ρ̃‖ = {nr} ≠ ‖λ̃‖ = {nl} at {}",
        R::NAME
    );
    assert!(
        (inertia(&m, &c) - 1.0).abs() <= INERTIA_EPS * R::eps(),
        "z = 0: I ≠ 1 at {}",
        R::NAME
    );
}

fn norm<R: P>(v: [R; 2]) -> f64 {
    v[0].f().hypot(v[1].f())
}

#[test]
fn decode_config_golden() {
    check_golden(dec::<Defaults, f64>());
    check_golden(dec::<Defaults, f32>());
}

/// α = π·σ(z_α), a width of π on the α control.
#[cfg(feature = "controls")]
struct WideAlpha;

#[cfg(feature = "controls")]
impl Link<1, 1> for WideAlpha {
    const NAME: &'static str = "wide_alpha";
    type Codomain = Alpha;
    fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
        [R::PI_IMAGE / (R::one() + (-v[0]).exp())]
    }
    fn inverse<R: LinkReal>(_: [R; 1]) -> [R; 1] {
        unreachable!()
    }
    fn log_det<R: LinkReal>(_: [R; 1]) -> R {
        unreachable!()
    }
}

negative_control!(
    decode_config_golden,
    "an α link of width π must fail the golden α",
    expected = "z = 0: α is not π/4",
    check_golden(dec::<
        Select<SoftmaxTanh, WideAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>,
        f64,
    >())
);

/// `‖ρ̃‖² + ‖λ̃‖² = 1` within [`SPHERE_EPS`], `ρ̃` exactly on the x axis, over the domain.
fn check_sphere<R: P>(hyper: fn(R, R) -> ([R; 2], [R; 2]), worst: &Worst) {
    over_z(|_, zc| {
        let (alpha, beta) = config::angles::<Defaults, R>(at::<R, 2>(zc));
        let (rt, lt) = hyper(alpha, beta);
        assert_eq!(
            rt[1],
            R::zero(),
            "z_cfg = {zc:?}: ρ̃ is off the x axis at {}",
            R::NAME
        );
        let err =
            (rt[0].f().powi(2) + lt[0].f().powi(2) + lt[1].f().powi(2) - 1.0).abs() / R::eps();
        worst.see(&format!("‖ρ̃‖² + ‖λ̃‖² − 1 at {}", R::NAME), err);
        assert!(
            err <= SPHERE_EPS,
            "z_cfg = {zc:?}: ‖ρ̃‖² + ‖λ̃‖² − 1 = {err} eps at {}",
            R::NAME
        );
    });
}

#[test]
fn decode_config_sphere() {
    let worst = Worst::default();
    check_sphere::<f64>(config::hyperspherical, &worst);
    check_sphere::<f32>(config::hyperspherical, &worst);
    worst.print("decode_config_sphere");
}

negative_control!(
    decode_config_sphere,
    "λ̃ without its sin α factor must fail the sphere",
    expected = "‖ρ̃‖² + ‖λ̃‖² − 1 =",
    check_sphere::<f64>(
        |a, b| ([a.cos(), 0.0], [b.cos(), b.sin()]),
        &Worst::default()
    )
);

// ── Reconstruction ──────────────────────────────────────────────────────────────────────────────────────────────

/// The proposed tolerances for test 1, in `eps`: the CoM relative to the size of its terms, `Σmᵢ‖rᵢ‖`; `I − 1`; and
/// `r₁ − r₀ = ρ` relative to the largest of `‖r₀‖`, `‖r₁‖` and `‖ρ‖`, the size of the subtraction's operands (near
/// `α = π/2`, `ρ → 0` while `r₀` and `r₁` stay near `r₀₁`, so the difference's round-off is relative to them).
const COM_EPS: f64 = 4.0;
const INERTIA_EPS: f64 = 8.0;
const RHO_EPS: f64 = 4.0;

fn inertia<R: P>(m: &Masses<R>, c: &Config<R>) -> f64 {
    (0..3)
        .map(|i| m.m[i].f() * (c.r[i][0].f().powi(2) + c.r[i][1].f().powi(2)))
        .sum()
}

/// `r₁ − r₀ = ρ`, CoM `= 0` and `I = 1` for the positions `r` and inner Jacobi vector `rho` reconstructed with masses
/// `m`.
fn check_positions<R: P>(at_z: &str, m: &Masses<R>, rho: [R; 2], r: [[R; 2]; 3], worst: &Worst) {
    let r = r.map(|ri| ri.map(P::f));
    let mm = m.m.map(P::f);
    let d01 = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let rho = rho.map(P::f);
    let scale = rho[0]
        .hypot(rho[1])
        .max(r[0][0].hypot(r[0][1]))
        .max(r[1][0].hypot(r[1][1]));
    let err = (d01[0] - rho[0]).hypot(d01[1] - rho[1]) / (scale * R::eps());
    worst.see(&format!("r₁ − r₀ vs ρ at {}", R::NAME), err);
    assert!(
        err <= RHO_EPS,
        "{at_z}: r₁ − r₀ − ρ = {err} eps of the operands"
    );
    let com = [0, 1].map(|k| (0..3).map(|i| mm[i] * r[i][k]).sum::<f64>());
    let size: f64 = (0..3).map(|i| mm[i] * r[i][0].hypot(r[i][1])).sum();
    let err = com[0].hypot(com[1]) / (size * R::eps());
    worst.see(&format!("CoM at {}", R::NAME), err);
    assert!(err <= COM_EPS, "{at_z}: the CoM is {err} eps of Σmᵢ‖rᵢ‖");
    let i: f64 = (0..3)
        .map(|k| mm[k] * (r[k][0].powi(2) + r[k][1].powi(2)))
        .sum();
    let err = (i - units::inertia::<f64>()).abs() / R::eps();
    worst.see(&format!("I − 1 at {}", R::NAME), err);
    assert!(err <= INERTIA_EPS, "{at_z}: I − 1 = {err} eps");
}

/// `v` rotated by 0.6 rad.
fn rotated<R: P>(v: [R; 2]) -> [R; 2] {
    let (s, c) = (R::of(0.6f64.sin()), R::of(0.6f64.cos()));
    [c * v[0] - s * v[1], s * v[0] + c * v[1]]
}

/// `r₁ − r₀ = ρ`, CoM `= 0` and `I = 1` over the domain, for each decoder of `decs`; and for the reconstruction itself
/// on `ρ̃, λ̃` rotated off the canonical frame, since §3.2's unweighting and reconstruction hold for any `ρ̃, λ̃`, and
/// the canonical `ρ̃_y = 0` would hide the y components' terms.
fn check_identities<R: P>(decs: &[(&str, Dec<R>)], worst: &Worst) {
    over_z(|zm, zc| {
        for (name, d) in decs {
            let m = (d.mass)(at::<R, 2>(zm));
            let c = (d.config)(at::<R, 2>(zc), &m);
            let at_z = format!("{name} at z_μ = {zm:?}, z_cfg = {zc:?}, {}", R::NAME);
            check_positions(&at_z, &m, c.rho, c.r, worst);
            let (rho, _, r) = config::reconstruct(&m, rotated(c.rho_t), rotated(c.lambda_t));
            check_positions(&format!("{at_z}, rotated"), &m, rho, r, worst);
        }
    });
}

#[test]
fn decode_reconstruct_identities() {
    let worst = Worst::default();
    check_identities(&both::<f64>(), &worst);
    check_identities(&both::<f32>(), &worst);
    worst.print("decode_reconstruct_identities");
}

/// The reconstruction with the inner pair's weights crossed: `r₀ = r₀₁ − (m₀/M₀₁)ρ`, `r₁ = r₀₁ + (m₁/M₀₁)ρ`.
#[cfg(feature = "controls")]
fn crossed<S: Selection>(z: [f64; 2], m: &Masses<f64>) -> Config<f64> {
    let mut c = config::decode::<S, f64>(z, m);
    let r01 = [-(m.m[2] * c.lambda[0]), -(m.m[2] * c.lambda[1])];
    let (w0, w1) = (m.m[0] / m.m01, m.m[1] / m.m01);
    c.r[0] = [r01[0] - w0 * c.rho[0], r01[1] - w0 * c.rho[1]];
    c.r[1] = [r01[0] + w1 * c.rho[0], r01[1] + w1 * c.rho[1]];
    c
}

negative_control!(
    decode_reconstruct_identities,
    "a reconstruction with the inner pair's weights crossed must fail the CoM",
    expected = "the CoM is",
    check_identities(
        &[(
            "crossed",
            Dec {
                config: crossed::<Defaults>,
                ..dec::<Defaults, f64>()
            }
        )],
        &Worst::default()
    )
);

/// The proposed tolerances for test 6, in `eps`: `|Δα|` and `|R̃ − 1|`, and `sin α·|Δβ|`, β's error as an arc on the
/// sphere (β is undefined at `α = 0`, where `λ̃ = 0`).
const INVERSE_EPS: f64 = 8.0;

/// Decoder test 6: from the emitted `(m, rᵢ)` alone, §3.2's definitions give back `ρ̃` on `+x`, `(α, β)` and `R̃ = 1`.
fn check_inverse<R: P>(decs: &[(&str, Dec<R>)], worst: &Worst) {
    over_z(|zm, zc| {
        for (name, d) in decs {
            let m = (d.mass)(at::<R, 2>(zm));
            let c = (d.config)(at::<R, 2>(zc), &m);
            let at_z = format!("{name} at z_μ = {zm:?}, z_cfg = {zc:?}, {}", R::NAME);
            let [m0, m1, m2] = m.m.map(P::f);
            let r = c.r.map(|ri| ri.map(P::f));
            let m01 = m0 + m1;
            let (mu_rho, mu_lambda) = (m0 * m1 / m01, m2 * m01);
            let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
            let r01 = [0, 1].map(|k| (m0 * r[0][k] + m1 * r[1][k]) / m01);
            let lambda = [r[2][0] - r01[0], r[2][1] - r01[1]];
            let rho_t = rho.map(|x| mu_rho.sqrt() * x);
            let lambda_t = lambda.map(|x| mu_lambda.sqrt() * x);
            let (nr, nl) = (rho_t[0].hypot(rho_t[1]), lambda_t[0].hypot(lambda_t[1]));
            let r_t = nr.hypot(nl);
            let alpha = nl.atan2(rho_t[0]);
            let beta = lambda_t[1].atan2(lambda_t[0]);
            let errs = [
                ("|R̃ − 1|", (r_t - 1.0).abs()),
                ("|ρ̃_y|", rho_t[1].abs()),
                ("|Δα|", (alpha - c.alpha.f()).abs()),
                ("sin α·|Δβ|", c.alpha.f().sin() * wrapped(beta, c.beta.f())),
            ];
            for (what, e) in errs {
                let e = e / R::eps();
                worst.see(&format!("{what} at {}", R::NAME), e);
                assert!(e <= INVERSE_EPS, "{at_z}: {what} = {e} eps");
            }
        }
    });
}

#[test]
fn decode_reconstruct_inverse() {
    let worst = Worst::default();
    check_inverse(&both::<f64>(), &worst);
    check_inverse(&both::<f32>(), &worst);
    worst.print("decode_reconstruct_inverse");
}

/// The angle between the recovered `β`, `atan2`'s in `(−π, π]`, and the decoder's `b`, wrapped into `[0, π]`: latent
/// `β` is periodic, `β = z_β + π/2` read modulo `2π`, so `b` may lie anywhere on the line, `±1e38` included, and the
/// difference is taken between the two points on the circle, `b` read through its own `cos` and `sin` as the decoder
/// reads it, never by subtracting `b` itself, whose size would swallow `atan2`'s value.
fn wrapped(recovered: f64, b: f64) -> f64 {
    let (sr, cr) = recovered.sin_cos();
    let (sb, cb) = b.sin_cos();
    (sr * cb - cr * sb).atan2(cr * cb + sr * sb).abs()
}

/// The reconstruction with body 2 reflected through the inner pair's CoM: `r₂ = −M₀₁λ`.
#[cfg(feature = "controls")]
fn reflected(z: [f64; 2], m: &Masses<f64>) -> Config<f64> {
    let mut c = config::decode::<Defaults, f64>(z, m);
    c.r[2] = [-(m.m01 * c.lambda[0]), -(m.m01 * c.lambda[1])];
    c
}

negative_control!(
    decode_reconstruct_inverse,
    "a reconstruction placing body 2 at −M₀₁λ must fail the inverse",
    expected = "|R̃ − 1| =",
    check_inverse(
        &[(
            "reflected",
            Dec {
                config: reflected,
                ..dec::<Defaults, f64>()
            }
        )],
        &Worst::default()
    )
);

// ── The α orientation ───────────────────────────────────────────────────────────────────────────────────────────

/// Decoder test 9 at each of a few mass points and β: as `z_α` rises from −12 to 12 at f64, −4 to 4 at f32 (α from
/// near 0 to near π/2, short of where `cos α` or `sin α` rounds to 1 at the precision), `‖r₁ − r₀‖` falls and `‖λ‖`
/// rises strictly, so `α → 0` has the largest inner-pair separation and the smallest
/// `‖λ‖`; and `‖ρ̃‖ − ‖λ̃‖` is positive below `α = π/4`, negative above it, and zero to round-off at it.
fn check_orientation<R: P>(d: Dec<R>) {
    let half_width = if R::eps() < 1e-10 { 48 } else { 16 };
    let grid: Vec<f64> = (-half_width..=half_width)
        .map(|k| f64::from(k) / 4.0)
        .collect();
    for zm in [[0.0, 0.0], [1.0, -0.5], [-2.0, 3.0]] {
        let m = (d.mass)(at::<R, 2>(zm));
        for zb in [-3.0, 0.0, 2.0] {
            let cs: Vec<Config<R>> = grid
                .iter()
                .map(|&za| (d.config)(at::<R, 2>([za, zb]), &m))
                .collect();
            let sep: Vec<f64> = cs
                .iter()
                .map(|c| norm([c.r[1][0] - c.r[0][0], c.r[1][1] - c.r[0][1]]))
                .collect();
            let lam: Vec<f64> = cs.iter().map(|c| norm(c.lambda)).collect();
            for k in 1..grid.len() {
                assert!(
                    sep[k] < sep[k - 1],
                    "z_μ = {zm:?}: ‖r₁ − r₀‖ does not fall from z_α = {} to {} at {}",
                    grid[k - 1],
                    grid[k],
                    R::NAME
                );
                assert!(
                    lam[k] > lam[k - 1],
                    "z_μ = {zm:?}: ‖λ‖ does not rise from z_α = {} to {} at {}",
                    grid[k - 1],
                    grid[k],
                    R::NAME
                );
            }
            for (za, c) in grid.iter().zip(&cs) {
                let diff = norm(c.rho_t) - norm(c.lambda_t);
                let ok = if *za < 0.0 {
                    diff > 0.0
                } else if *za > 0.0 {
                    diff < 0.0
                } else {
                    diff.abs() <= SPHERE_EPS * R::eps()
                };
                assert!(
                    ok,
                    "z_α = {za}: ‖ρ̃‖ − ‖λ̃‖ = {diff} does not cross at π/4 at {}",
                    R::NAME
                );
            }
        }
    }
}

#[test]
fn decode_alpha_orientation() {
    check_orientation(dec::<Defaults, f64>());
    check_orientation(dec::<Defaults, f32>());
}

/// The orientation gotcha itself: `ρ̃ = sin α·(1, 0)`, `λ̃ = cos α·(cos β, sin β)`.
#[cfg(feature = "controls")]
fn swapped(z: [f64; 2], m: &Masses<f64>) -> Config<f64> {
    let (alpha, beta) = config::angles::<Defaults, f64>(z);
    let rho_t = [alpha.sin(), 0.0];
    let lambda_t = [alpha.cos() * beta.cos(), alpha.cos() * beta.sin()];
    let (rho, lambda, r) = config::reconstruct(m, rho_t, lambda_t);
    Config {
        alpha,
        beta,
        rho_t,
        lambda_t,
        rho,
        lambda,
        r,
    }
}

negative_control!(
    decode_alpha_orientation,
    "a decode with ‖ρ̃‖ = sin α must fail the orientation",
    expected = "does not fall",
    check_orientation(Dec {
        config: swapped,
        ..dec::<Defaults, f64>()
    })
);

// ── Units ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// `G = 1`, and over a set of `z` the decoded ICs have `Σmᵢ = M = 1` and `I = 1` (test 1's tolerances).
fn check_units<R: P>(g: f64, d: Dec<R>) {
    assert_eq!(g, 1.0, "G = {g}, not 1");
    for zm in fixed_pairs() {
        let m = (d.mass)(at::<R, 2>(zm));
        let c = (d.config)(at::<R, 2>([0.5, -1.5]), &m);
        let total: f64 = m.m.iter().map(|x| x.f()).sum();
        assert!(
            (total - units::total_mass::<f64>()).abs() <= SUM_EPS * R::eps(),
            "z_μ = {zm:?}: the total mass is {total}, not 1, at {}",
            R::NAME
        );
        assert!(
            (inertia(&m, &c) - units::inertia::<f64>()).abs() <= INERTIA_EPS * R::eps(),
            "z_μ = {zm:?}: I is not 1 at {}",
            R::NAME
        );
    }
}

#[test]
fn units_dimensionless() {
    assert_eq!(units::g::<f32>(), 1.0, "G = 1 at f32");
    assert_eq!(units::total_mass::<f64>(), 1.0, "M = 1");
    assert_eq!(units::inertia::<f64>(), 1.0, "I = 1");
    check_units(units::g::<f64>(), dec::<Defaults, f64>());
    check_units(units::g::<f32>() as f64, dec::<Stick, f32>());
}

negative_control!(
    units_dimensionless,
    "G in SI units must fail",
    expected = "not 1",
    check_units(6.674e-11, dec::<Defaults, f64>())
);

/// `kernel::decode`'s latent type, `D_mass` and `D_cfg`, written from dd_decoder §3.1, §3.2 and §5, not
/// from the implementation. Each check runs at the f64 and the f32 instantiation natively, behind function pointers,
/// so each negative control runs the same check on a deliberately broken block.
///
/// - The latent type is exactly 8 controls, `z[0:2]` config, `z[2:6]` momentum, `z[6:8]` mass; the
///   config block's output does not depend on the masses' controls (dd_decoder §5 test 2) and is in the canonical
///   frame, `ρ̃` exactly on `+x`.
/// - The masses are `softmax(0, μ₁, μ₂)`, `μₖ = μ_max·tanh(z_μk)`, `μ_max = 5`, evaluated here in
///   f64 from the formula; `z_μ = 0` gives `(⅓, ⅓, ⅓)`; the Burrau masses 3, 4, 5 (and a second, unsymmetric
///   triple) give `(c, b, a)/(a+b+c)`; `Σmᵢ = 1`.
/// - The tag is `M01_TINY` exactly when `m₀ + m₁ < ε`, strict, over fuzzed
///   `z_μ` with saturation, over simplex points set directly (the ternary plot, the δm strip), and at `ε` and its
///   neighbours; tagged outputs keep the link's masses, finite, and their configuration decodes finite with `I = 1`;
///   `stick_breaking`'s `m₂ → 1` corner reaches the tag from finite `z`; `softmax_tanh` stays above its `M₀₁` floor.
///   ε is the chart constant `ε_M01` read from dd_decoder §3.1's text, never
///   from the block: the block's `m01_epsilon` must equal it, and every tag is checked against it. The corner's
///   pile-up `ε_μ − ε_μ²/4` (dd_generation_root §3.9) sits at least tenfold below ε and outside the f32 rounding band
///   (§3.1, "a tenfold margin at either precision"); on the diagonal the onset of the tag, at f64 and at f32, is where
///   §3.9's `stick_breaking` formula, evaluated here in f64, crosses ε, within that precision's rounding band
///   ([`K_SB`]); and over `z_μ ∈ [3, 20]²` the f64 and f32 blocks give the same tag wherever the formula's `M₀₁` lies
///   outside the f32 band.
/// - `α = (π/2)σ(z_α)`, `β = z_β + π/2` (the periodic link, an angle over the full circle, not the
///   retired link's `β = πσ(z_β)`), `ρ̃ = cos α·(1, 0)`, `λ̃ = sin α·(cos β, sin β)` against the formula in
///   f64; `z = 0` gives `α = π/4`, `β = π/2`, `‖ρ̃‖ = ‖λ̃‖`; `‖ρ̃‖² + ‖λ̃‖² = 1`; `α`'s range, `β` finite.
/// - Reconstruction: `r₁ − r₀ = ρ`, `r₂ − r₀₁ = λ`, CoM `= 0`, `I = 1`, and decoder test 6 (from the emitted `(m, rᵢ)`
///   alone, §3.2's definitions give back `α`, `β` and `R̃ = 1`), over link-produced and directly set masses.
/// - The `α` orientation: decoder test 9, over a fine `z_α` sweep at several mass points, skewed and tagged ones
///   included.
/// - Units: `G = 1`, `M = 1`, `I = 1`.
///
/// **Tolerances.** Test 1's `Σmᵢ`, CoM and `I` and test 6's are calibrated (proposed values, pending the M2
/// gate): `Σmᵢ − 1` within 4 eps, the CoM within 4 eps of `Σmᵢ‖rᵢ‖`, `I − 1` within 8 eps, and test 6's
/// `|R̃ − 1|`, `|Δα|`, `sin α·|Δβ|` and `|ρ̃_y|` within 8 eps, `eps` the precision's machine epsilon. The checks of
/// the formulae against an f64 evaluation have no calibration requirement: their bounds are the round-off of the
/// operations the formula names, each derived beside its constant, never fitted. The f32 behaviour at a saturated
/// `α` or `β` follows dd_decoder §3.2: the f32 images of `π/2` and `π` are generated rounded toward zero, so the
/// range is closed at the exact bounds. That exact-bound check is in `decode_ranges` (decode_join.rs), not here; the
/// ranges here are asserted closed against the precision's own `π/2` and `π` on the whole domain, which holds under
/// either constant, and open only on the interior.
mod latent_and_blocks {
    use std::fmt::Debug;

    use kernel::decode::config::{self, Config};
    use kernel::decode::degenerate::Degenerate;
    use kernel::decode::latent::Latent;
    use kernel::decode::mass::{self, Masses};
    use kernel::decode::units;
    use kernel::generated::links::{
        Defaults, Link, LinkReal, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    // ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

    trait Fp: LinkReal + Debug + kernel::real::IeeeBits {
        fn of(x: f64) -> Self;
        fn f(self) -> f64;
        /// The machine epsilon, as f64.
        const EPS: f64;
        /// The largest finite magnitude, as f64: the widest control the precision can hold.
        const MAX: f64;
        /// The next value below `self`.
        fn down(self) -> Self;
        /// The next value above `self`, for `self > 0`.
        fn up(self) -> Self;
    }

    impl Fp for f64 {
        fn of(x: f64) -> Self {
            x
        }
        fn f(self) -> f64 {
            self
        }
        const EPS: f64 = f64::EPSILON;
        const MAX: f64 = f64::MAX;
        fn down(self) -> Self {
            f64::from_bits(self.to_bits() - 1)
        }
        fn up(self) -> Self {
            f64::from_bits(self.to_bits() + 1)
        }
    }

    impl Fp for f32 {
        fn of(x: f64) -> Self {
            x as f32
        }
        fn f(self) -> f64 {
            self as f64
        }
        const EPS: f64 = f32::EPSILON as f64;
        const MAX: f64 = f32::MAX as f64;
        fn down(self) -> Self {
            f32::from_bits(self.to_bits() - 1)
        }
        fn up(self) -> Self {
            f32::from_bits(self.to_bits() + 1)
        }
    }

    // ── The proposed tolerances, in eps ─────────────────────────────────────────────────────────────────────────────

    /// Test 1, `Σmᵢ = 1`.
    const TOL_SUM: f64 = 4.0;
    /// Test 1, CoM `= 0`, relative to `Σmᵢ‖rᵢ‖`.
    const TOL_COM: f64 = 4.0;
    /// Test 1, `I = 1`.
    const TOL_I: f64 = 8.0;
    /// Test 6, the reconstruction inverse.
    const TOL_INV: f64 = 8.0;

    /// `μ_max`.
    const MU_MAX: f64 = 5.0;

    // ── The blocks under test ───────────────────────────────────────────────────────────────────────────────────────

    struct Blocks<R: 'static> {
        name: &'static str,
        mass: fn([R; 2]) -> Masses<R>,
        from_masses: fn([R; 3]) -> Masses<R>,
        config: fn([R; 2], &Masses<R>) -> Config<R>,
    }

    impl<R> Clone for Blocks<R> {
        fn clone(&self) -> Self {
            *self
        }
    }
    impl<R> Copy for Blocks<R> {}

    fn blocks<S: Selection, R: Fp>(name: &'static str) -> Blocks<R> {
        Blocks {
            name,
            mass: mass::decode::<S, R>,
            from_masses: mass::from_masses::<R>,
            config: config::decode::<S, R>,
        }
    }

    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    fn defaults<R: Fp>() -> Blocks<R> {
        blocks::<Defaults, R>("softmax_tanh")
    }

    fn stick<R: Fp>() -> Blocks<R> {
        blocks::<Stick, R>("stick_breaking")
    }

    // ── The domain: any finite z ────────────────────────────────────────────────────────────────────────────────────

    /// One control at precision `R`: the centre, the transition, saturation, and log-uniform magnitudes up to the
    /// precision's largest finite value. Drawn as `R`, so the f64 reference sees exactly the control the block saw.
    fn control<R: Fp>() -> BoxedStrategy<f64> {
        let top = R::MAX.log10();
        prop_oneof![
            -3.0f64..=3.0,
            -25.0f64..=25.0,
            (any::<bool>(), -3.0f64..=top)
                .prop_map(|(neg, e)| if neg { -1.0 } else { 1.0 } * 10f64.powf(e)),
            Just(R::MAX),
            Just(-R::MAX),
            Just(0.0),
        ]
        .prop_map(|x| R::of(x).f())
        .boxed()
    }

    /// A simplex point set directly (the ternary plot or the δm strip), each mass log-uniform from 10⁻¹² to 1 before
    /// normalisation, so tiny `M₀₁` on either side of ε is drawn often; each mass rounded to `R`, so `Σmᵢ = 1` to the
    /// rounding of three values, as a chart that sets masses delivers them.
    fn simplex<R: Fp>() -> BoxedStrategy<[f64; 3]> {
        [-12.0f64..=0.0, -12.0f64..=0.0, -12.0f64..=0.0]
            .prop_map(|e| {
                let w = e.map(|x| 10f64.powf(x));
                let s: f64 = w.iter().sum();
                w.map(|x| R::of(x / s).f())
            })
            .boxed()
    }

    /// `x ≤ t`, false for NaN.
    fn within(x: f64, t: f64) -> bool {
        x <= t
    }

    fn at<R: Fp, const N: usize>(z: [f64; N]) -> [R; N] {
        z.map(R::of)
    }

    fn fx<R: Fp, const N: usize>(v: [R; N]) -> [f64; N] {
        v.map(Fp::f)
    }

    /// Fixed controls at R: saturation and the centre at each sign.
    fn fixed<R: Fp>() -> Vec<f64> {
        [
            -R::MAX,
            -1e30,
            -100.0,
            -40.0,
            -12.0,
            -3.0,
            -0.5,
            0.0,
            0.5,
            3.0,
            12.0,
            40.0,
            100.0,
            1e30,
            R::MAX,
        ]
        .iter()
        .map(|&x| R::of(x).f())
        .collect()
    }

    fn fixed_pairs<R: Fp>() -> Vec<[f64; 2]> {
        let f = fixed::<R>();
        f.iter()
            .flat_map(|&a| f.iter().map(move |&b| [a, b]))
            .collect()
    }

    // ── The latent type ─────────────────────────────────────────────────────────────────────────────────────────────

    type Acc<const N: usize> = fn(&Latent<f64>) -> [f64; N];

    fn check_layout(config: Acc<2>, momentum: Acc<4>, mass: Acc<2>) {
        assert_eq!(
            std::mem::size_of::<Latent<f64>>(),
            8 * 8,
            "layout: Latent<f64> is not 8 controls"
        );
        assert_eq!(
            std::mem::size_of::<Latent<f32>>(),
            8 * 4,
            "layout: Latent<f32> is not 8 controls"
        );
        let z = [10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0];
        let l = Latent::new(z);
        let all: [f64; 8] = l.z;
        assert_eq!(all, z, "layout: Latent::new does not keep z in order");
        assert_eq!(
            config(&l),
            [10.0, 11.0],
            "layout: the config block is not z[0:2]"
        );
        assert_eq!(
            momentum(&l),
            [12.0, 13.0, 14.0, 15.0],
            "layout: the momentum block is not z[2:6]"
        );
        assert_eq!(
            mass(&l),
            [16.0, 17.0],
            "layout: the mass block is not z[6:8]"
        );
    }

    #[test]
    fn latent_layout() {
        check_layout(Latent::config, Latent::momentum, Latent::mass);
        let l = Latent::new([1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
        assert_eq!(
            (l.config(), l.momentum(), l.mass()),
            ([1.0, 2.0], [3.0, 4.0, 5.0, 6.0], [7.0, 8.0])
        );
    }

    negative_control!(
        latent_layout,
        "a layout with the mass block first must fail",
        expected = "layout: the config block is not z[0:2]",
        check_layout(
            |l| [l.z[2], l.z[3]],
            |l| [l.z[4], l.z[5], l.z[6], l.z[7]],
            |l| [l.z[0], l.z[1]]
        )
    );

    /// Decoder test 2 and the canonical frame: the config block's `α, β, ρ̃, λ̃` are bit-identical whatever the masses,
    /// and `ρ̃_y` is exactly 0 (rotation fixed by the decode, not by a control).
    fn check_factorised<R: Fp>(b: Blocks<R>) {
        let masses: Vec<Masses<R>> = [
            [0.0, 0.0],
            [3.0, -2.0],
            [-40.0, 40.0],
            [40.0, 40.0],
            [0.7, 0.1],
        ]
        .iter()
        .map(|&zm| (b.mass)(at::<R, 2>(zm)))
        .collect();
        for zc in fixed_pairs::<R>() {
            let base = (b.config)(at::<R, 2>(zc), &masses[0]);
            assert_eq!(
                base.rho_t[1],
                R::zero(),
                "{}: ρ̃ is off +x at z_cfg = {zc:?}",
                R::NAME
            );
            for m in &masses[1..] {
                let c = (b.config)(at::<R, 2>(zc), m);
                assert!(
                    c.alpha == base.alpha
                        && c.beta == base.beta
                        && c.rho_t == base.rho_t
                        && c.lambda_t == base.lambda_t,
                    "{}: the config block couples to the masses at z_cfg = {zc:?}, m = {:?}",
                    R::NAME,
                    m.m
                );
            }
        }
    }

    #[test]
    fn factorised() {
        check_factorised(defaults::<f64>());
        check_factorised(defaults::<f32>());
        check_factorised(stick::<f64>());
        check_factorised(stick::<f32>());
    }

    #[cfg(feature = "controls")]
    fn coupled(z: [f64; 2], m: &Masses<f64>) -> Config<f64> {
        let mut c = config::decode::<Defaults, f64>(z, m);
        c.alpha = c.alpha * 3.0 * m.m[0];
        c
    }

    negative_control!(
        factorised,
        "an α that depends on m₀ must fail",
        expected = "couples to the masses",
        check_factorised(Blocks {
            config: coupled,
            ..defaults::<f64>()
        })
    );

    // ── The mass block ──────────────────────────────────────────────────────────────────────────────────────────────

    /// `softmax(0, μ₁, μ₂)`, `μₖ = μ_max·tanh(zₖ)`, in f64.
    fn masses_ref(z: [f64; 2]) -> [f64; 3] {
        let e = z.map(|x| (MU_MAX * x.tanh()).exp());
        let s = 1.0 + e[0] + e[1];
        [1.0 / s, e[0] / s, e[1] / s]
    }

    /// Each mass's relative error bound, in eps: `tanh` within 1 ulp and the product `μ_max·t` rounded give
    /// `|δμ| ≤ 2μ_max·eps`; each `e^μ` then carries `|δμ| + eps` relative; a term over the sum of such terms at most
    /// doubles that; the add and the divide round twice more. `2(2μ_max + 1) + 2 = 4μ_max + 4`.
    const TOL_MASS_REL: f64 = 4.0 * MU_MAX + 4.0;

    fn check_mass_formula<R: Fp>(b: Blocks<R>, z: [f64; 2]) -> Result<(), String> {
        let out = (b.mass)(at::<R, 2>(z));
        let want = masses_ref(z);
        for (i, (mi, wi)) in out.m.iter().zip(want).enumerate() {
            let err = (mi.f() - wi).abs() / (wi * R::EPS);
            if !within(err, TOL_MASS_REL) {
                return Err(format!(
                "mass formula: m{i} = {:e} ≠ softmax(0, μ₁, μ₂) = {:e} ({err} eps) at z_μ = {z:?}, {}",
                mi.f(),
                wi,
                R::NAME
            ));
            }
        }
        let sum: f64 = out.m.iter().map(|x| x.f()).sum();
        if !within((sum - 1.0).abs(), TOL_SUM * R::EPS) {
            return Err(format!(
                "mass sum: Σm − 1 = {:e} at z_μ = {z:?}, {}",
                sum - 1.0,
                R::NAME
            ));
        }
        Ok(())
    }

    fn check_mass_all<R: Fp>(b: Blocks<R>) {
        for z in fixed_pairs::<R>() {
            check_mass_formula(b, z).unwrap();
        }
        prop::run(&[control::<R>(), control::<R>()], |z| {
            check_mass_formula(b, z).map_err(TestCaseError::fail)
        });
    }

    #[test]
    fn mass_formula() {
        check_mass_all(defaults::<f64>());
        check_mass_all(defaults::<f32>());
    }

    /// The IC Inspector's uncorrected `μ_max = 4`.
    #[cfg(feature = "controls")]
    struct MuMaxFour;

    #[cfg(feature = "controls")]
    impl Link<2, 3> for MuMaxFour {
        const NAME: &'static str = "mu_max_four";
        type Codomain = kernel::generated::links::Mass;
        fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
            let a = (R::LIT_5 * v[0].tanh()).exp();
            let b = (R::LIT_5 * v[1].tanh()).exp();
            let s = R::one() + a + b;
            [R::one() / s, a / s, b / s]
        }
        fn inverse<R: LinkReal>(_: [R; 3]) -> [R; 2] {
            unreachable!()
        }
        fn log_det<R: LinkReal>(_: [R; 2]) -> R {
            unreachable!()
        }
    }

    negative_control!(
        mass_formula,
        "a mass link at μ_max = 4 must fail the formula",
        expected = "mass formula",
        check_mass_all(blocks::<
            Select<MuMaxFour, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>,
            f64,
        >("mu_max_four"))
    );

    /// `z_μ = 0` gives `(⅓, ⅓, ⅓)`: each the correctly rounded third of a sum of three exact ones (`tanh 0 = 0`,
    /// `e⁰ = 1`), within one ulp of ⅓, `eps/2`.
    fn check_equal<R: Fp>(b: Blocks<R>) {
        let m = (b.mass)([R::zero(), R::zero()]);
        for (i, mi) in m.m.iter().enumerate() {
            assert!(
                (mi.f() - 1.0 / 3.0).abs() <= R::EPS / 2.0,
                "equal masses: m{i} = {:e} at z_μ = 0, {}",
                mi.f(),
                R::NAME
            );
        }
        assert!(m.degenerate.is_none(), "equal masses tagged at {}", R::NAME);
    }

    /// The Burrau point for masses `(a, b, c)`: `μ₁ = log(b/c)`, `μ₂ = log(a/c)`, so `zₖ = atanh(μₖ/μ_max)`, and the
    /// masses are `(c, b, a)/(a+b+c)`. Bound: [`TOL_MASS_REL`], plus the rounding of `z` to `R`, which moves `μ` by at
    /// most `μ_max·|z|·eps/2 < 2μ_max·eps` for these `|z| < 1`: `TOL_MASS_REL + 2μ_max`.
    fn check_burrau<R: Fp>(b: Blocks<R>) {
        for (a, bb, c) in [(3.0, 4.0, 5.0), (1.0, 2.0, 7.0), (5.0, 1.0, 1.0)] {
            let z = [
                (f64::ln(bb / c) / MU_MAX).atanh(),
                (f64::ln(a / c) / MU_MAX).atanh(),
            ];
            let m = (b.mass)(at::<R, 2>(z));
            let want = [c, bb, a].map(|x| x / (a + bb + c));
            for (i, (mi, wi)) in m.m.iter().zip(want).enumerate() {
                let err = (mi.f() - wi).abs() / (wi * R::EPS);
                assert!(
                    err <= TOL_MASS_REL + 2.0 * MU_MAX,
                    "Burrau ({a}, {bb}, {c}): m{i} = {} ≠ {} ({err} eps), {}",
                    mi.f(),
                    wi,
                    R::NAME
                );
            }
        }
    }

    #[test]
    fn mass_points() {
        check_equal(defaults::<f64>());
        check_equal(defaults::<f32>());
        check_burrau(defaults::<f64>());
        check_burrau(defaults::<f32>());
    }

    /// `softmax(μ₁, μ₂, 0)`: body 2 the reference.
    #[cfg(feature = "controls")]
    fn ref_two(z: [f64; 2]) -> Masses<f64> {
        let [m0, m1, m2] = kernel::generated::links::SoftmaxTanh::forward(z);
        mass::from_masses([m1, m2, m0])
    }

    negative_control!(
        mass_points,
        "a mass block with body 2 the softmax reference must fail the Burrau point",
        expected = "Burrau (3, 4, 5)",
        check_burrau(Blocks {
            mass: ref_two,
            ..defaults::<f64>()
        })
    );

    // ── M01_TINY ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// `ε_μ`.
    const EPS_MU: f64 = 1e-6;

    /// The `ε_M01` dd_decoder §3.1 states (provisional until the M2 gate): the number after
    /// "`ε_M01 = 10" in §3.1's text, its exponent in superscript digits.
    fn doc_eps_m01() -> f64 {
        static EPS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        *EPS.get_or_init(|| {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/design/principia_dd_decoder.md");
            let text = std::fs::read_to_string(&path).expect("dd_decoder reads");
            let start = text.find("### 3.1 Mass").expect("dd_decoder has §3.1");
            let end = start + text[start..].find("### 3.2").expect("dd_decoder has §3.2");
            parse_eps_m01(&text[start..end]).expect("§3.1 states `ε_M01 = 10ⁿ`")
        })
    }

    /// `10ⁿ` from the first "`ε_M01 = 10" followed by a superscript exponent in `section`.
    fn parse_eps_m01(section: &str) -> Option<f64> {
        const KEY: &str = "ε_M01 = 10";
        let at = section.find(KEY)? + KEY.len();
        let mut exp = String::new();
        for c in section[at..].chars() {
            let d = match c {
                '⁻' => '-',
                '⁰' => '0',
                '¹' => '1',
                '²' => '2',
                '³' => '3',
                '⁴' => '4',
                '⁵' => '5',
                '⁶' => '6',
                '⁷' => '7',
                '⁸' => '8',
                '⁹' => '9',
                _ => break,
            };
            exp.push(d);
        }
        let n: i32 = exp.parse().ok()?;
        Some(10f64.powi(n))
    }

    /// ε at `R`: §3.1's `ε_M01`, rounded to `R` as a compile-time constant is.
    fn eps_m01<R: Fp>() -> R {
        R::of(doc_eps_m01())
    }

    /// The block's threshold is §3.1's `ε_M01` at both precisions, not `ε_μ`.
    fn check_eps(doc: f64) {
        assert!(
            mass::m01_epsilon::<f64>() == doc && mass::m01_epsilon::<f32>() == doc as f32,
            "eps: the block's ε is {:e} (f64), {:e} (f32), not §3.1's ε_M01 = {doc:e}",
            mass::m01_epsilon::<f64>(),
            mass::m01_epsilon::<f32>()
        );
        assert!(doc != EPS_MU, "eps: §3.1's ε_M01 is ε_μ");
    }

    #[test]
    fn epsilon() {
        assert_eq!(parse_eps_m01("x `ε_M01 = 10⁻¹²`, y"), Some(1e-12));
        check_eps(doc_eps_m01());
    }

    negative_control!(
        epsilon,
        "the old ε = ε_μ is not §3.1's ε_M01",
        expected = "eps: the block's ε",
        check_eps(EPS_MU)
    );

    /// The tag is `Some(M01_TINY)` exactly when `m₀ + m₁ < ε`, and the masses are finite and on the simplex.
    fn check_tag<R: Fp>(out: &Masses<R>, at_z: &str) -> Result<(), String> {
        let m01 = out.m[0] + out.m[1];
        let want = if m01 < eps_m01::<R>() {
            Some(Degenerate::M01Tiny)
        } else {
            None
        };
        if out.degenerate != want {
            return Err(format!(
                "M01_TINY: tag {:?} with M₀₁ = {:e} against ε = {:e} at {at_z}, {}",
                out.degenerate,
                m01.f(),
                eps_m01::<R>().f(),
                R::NAME
            ));
        }
        if out.m.iter().any(|x| !x.is_finite()) || out.m01.f() != m01.f() {
            return Err(format!(
                "M01_TINY: the output is not kept: {out:?} at {at_z}, {}",
                R::NAME
            ));
        }
        Ok(())
    }

    /// A tagged output is kept and decodes: its configuration is finite and has `I = 1`.
    fn check_tagged_decodes<R: Fp>(b: Blocks<R>, m: &Masses<R>, at_z: &str) -> Result<(), String> {
        if m.degenerate.is_none() {
            return Ok(());
        }
        for zc in [[0.0, 0.0], [-3.0, 2.0], [5.0, -5.0]] {
            let c = (b.config)(at::<R, 2>(zc), m);
            let r = c.r.map(fx);
            if r.iter().flatten().any(|x| !x.is_finite()) {
                return Err(format!(
                    "M01_TINY: a tagged decode is not finite: {r:?} at {at_z}, {}",
                    R::NAME
                ));
            }
            let i: f64 = (0..3)
                .map(|k| m.m[k].f() * (r[k][0].powi(2) + r[k][1].powi(2)))
                .sum();
            if !within((i - 1.0).abs(), TOL_I * R::EPS) {
                return Err(format!(
                    "M01_TINY: a tagged decode has I − 1 = {:e} at {at_z}, {}",
                    i - 1.0,
                    R::NAME
                ));
            }
        }
        Ok(())
    }

    /// The link's own masses come out of the block unchanged: the tag adds, never alters.
    fn check_kept<S: Selection, R: Fp>(b: Blocks<R>, z: [f64; 2]) -> Result<(), String> {
        let out = (b.mass)(at::<R, 2>(z));
        let link = <S::MassLink as Link<2, 3>>::forward(at::<R, 2>(z));
        if fx(out.m) != fx(link) {
            return Err(format!(
                "M01_TINY: the block's masses {:?} are not the link's {link:?}",
                out.m
            ));
        }
        let at_z = format!("{} z_μ = {z:?}", b.name);
        check_tag(&out, &at_z)?;
        check_tagged_decodes(b, &out, &at_z)
    }

    fn check_m01<R: Fp>(b: Blocks<R>, sb: Blocks<R>) {
        // Fuzzed and fixed z_μ, both links, saturation included.
        for z in fixed_pairs::<R>() {
            check_kept::<Defaults, R>(b, z).unwrap();
            check_kept::<Stick, R>(sb, z).unwrap();
        }
        prop::run(&[control::<R>(), control::<R>()], |z| {
            check_kept::<Defaults, R>(b, z).map_err(TestCaseError::fail)?;
            check_kept::<Stick, R>(sb, z).map_err(TestCaseError::fail)
        });
        // Directly set simplex points, M₀₁ on both sides of ε.
        prop::run(&simplex::<R>(), |m| {
            let out = (b.from_masses)(at::<R, 3>(m));
            let at_z = format!("m = {m:?}");
            check_tag(&out, &at_z).map_err(TestCaseError::fail)?;
            check_tagged_decodes(b, &out, &at_z).map_err(TestCaseError::fail)
        });
        // The boundary: M₀₁ = ε does not fire (strict), the next value below does; well below fires; well above not.
        let e = eps_m01::<R>();
        let one = R::one();
        let tiny = (e - e.down()) / R::of(8.0);
        for (m, fires) in [
            // m₁ an eighth of ε's ulp, so m₀ + m₁ rounds to m₀: exactly ε, then the value just below it.
            ([e, tiny, one - e], false),
            ([e.down(), tiny, one - e], true),
            ([e / R::of(4.0), e / R::of(4.0), one - e / R::of(2.0)], true),
            ([e, e, one - e - e], false),
            ([R::of(1e-4), R::of(1e-4), R::of(1.0 - 2e-4)], false),
        ] {
            let out = (b.from_masses)(m);
            let at_z = format!("m = {:?}", fx(m));
            check_tag(&out, &at_z).unwrap();
            assert_eq!(
                out.degenerate.is_some(),
                fires,
                "M01_TINY: the boundary at {at_z}, {}",
                R::NAME
            );
            check_tagged_decodes(b, &out, &at_z).unwrap();
        }
    }

    #[test]
    fn tiny() {
        check_m01(defaults::<f64>(), stick::<f64>());
        check_m01(defaults::<f32>(), stick::<f32>());
    }

    /// A tag at `M₀₁ ≤ ε`, not `< ε`.
    #[cfg(feature = "controls")]
    fn at_or_below(m: [f64; 3]) -> Masses<f64> {
        let mut out = mass::from_masses(m);
        if out.m01 <= mass::m01_epsilon::<f64>() {
            out.degenerate = Some(Degenerate::M01Tiny);
        }
        out
    }

    negative_control!(
        tiny,
        "a tag firing at M₀₁ = ε must fail",
        expected = "M01_TINY: tag Some(M01Tiny)",
        check_m01(
            Blocks {
                from_masses: at_or_below,
                ..defaults::<f64>()
            },
            stick::<f64>()
        )
    );

    /// PIT-3, "check the measurement can fire": from finite `z`, `stick_breaking`'s `m₂ → 1` corner reaches the tag at
    /// both precisions; `softmax_tanh` keeps `M₀₁` at or above its floor `(1 + e^−μ_max)/(1 + e^−μ_max + e^μ_max)`
    /// (within [`TOL_MASS_REL`]) over the whole domain, so it never fires there while ε is below that floor.
    fn check_reach<R: Fp>(b: Blocks<R>, sb: Blocks<R>) {
        for z in [[40.0, 40.0], [100.0, 100.0], [R::MAX, R::MAX]] {
            let out = (sb.mass)(at::<R, 2>(z));
            assert_eq!(
                out.degenerate,
                Some(Degenerate::M01Tiny),
                "reach: stick_breaking's corner does not fire at z_μ = {z:?}, M₀₁ = {:e}, {}",
                out.m01.f(),
                R::NAME
            );
        }
        let floor = (1.0 + (-MU_MAX).exp()) / (1.0 + (-MU_MAX).exp() + MU_MAX.exp());
        assert!(
            floor > eps_m01::<R>().f(),
            "reach: ε is above softmax_tanh's floor"
        );
        let check = |z: [f64; 2]| -> Result<(), String> {
            let out = (b.mass)(at::<R, 2>(z));
            let m01 = out.m[0].f() + out.m[1].f();
            if m01 < floor * (1.0 - TOL_MASS_REL * R::EPS) || out.degenerate.is_some() {
                return Err(format!(
                    "reach: softmax_tanh M₀₁ = {m01:e} below its floor at z_μ = {z:?}, {}",
                    R::NAME
                ));
            }
            Ok(())
        };
        for z in fixed_pairs::<R>() {
            check(z).unwrap();
        }
        prop::run(&[control::<R>(), control::<R>()], |z| {
            check(z).map_err(TestCaseError::fail)
        });
    }

    #[test]
    fn tiny_reach() {
        check_reach(defaults::<f64>(), stick::<f64>());
        check_reach(defaults::<f32>(), stick::<f32>());
    }

    negative_control!(
        tiny_reach,
        "softmax_tanh in stick_breaking's place must fail to reach the tag",
        expected = "reach: stick_breaking's corner does not fire",
        check_reach(defaults::<f64>(), defaults::<f64>())
    );

    // ── ε_M01's margin, the onset, the two precisions ───────────────────────────────────────────────────────────────

    /// `stick_breaking`'s `M₀₁ = m₀ + m₁ = (1 − s) + s(1 − u)` from dd_generation_root §3.9's formula, in f64, with
    /// `1 − s` and `1 − u` in §3.9's stable forms `σ(−2z) + ½ε_μ·tanh z`: no cancellation, so its relative error is a
    /// few f64 eps, far inside every band below.
    fn sb_m01_ref(z: [f64; 2]) -> f64 {
        let one_minus = |x: f64| 1.0 / (1.0 + (2.0 * x).exp()) + 0.5 * EPS_MU * x.tanh();
        let (ns, nu) = (one_minus(z[0]), one_minus(z[1]));
        ns + (1.0 - ns) * nu
    }

    /// The relative error bound of `stick_breaking`'s emitted `M₀₁`, in the precision's eps, from §3.9's stable forms:
    /// `σ(−2z)` is an `exp`, an add and a divide (3), `½ε_μ·tanh z` a `tanh` and two products (3), their sum of two
    /// positive terms one more, so `1 − s` and `1 − u` carry 4; `s = 1 − (1 − s)` carries 4 too (its own form, likewise);
    /// the product `s(1 − u)` 4 + 4 + 1 = 9; the final add of two positive terms one more: 10. Doubled for the
    /// transcendentals' libm error, which may reach 2 ulp at f32 rather than 1: `K_SB = 20`.
    const K_SB: f64 = 20.0;

    /// The doc's margin: the corner's pile-up `ε_μ − ε_μ²/4` (§3.9, §3.1) lies at least tenfold below ε, so it fires
    /// "with a tenfold margin at either precision" (§3.1), and the gap between them is wider than the f32 band
    /// `K_SB·eps₃₂·ε`, so no f32 rounding decides a corner tag. At `ε = ε_μ` the pile-up sat 2.5×10⁻⁷ relative below ε,
    /// inside that band: the F1 split.
    fn check_margin(eps: f64) {
        let floor = EPS_MU - EPS_MU * EPS_MU / 4.0;
        assert!(
            10.0 * floor <= eps,
            "margin: the corner's pile-up {floor:e} is not tenfold below ε = {eps:e}"
        );
        assert!(
            (eps - floor) / eps > K_SB * f32::EPS,
            "margin: the corner's pile-up {floor:e} is inside ε = {eps:e}'s f32 band"
        );
        // ...and the floors that must not fire are above it (§3.1): softmax_tanh's and the ternary plot's 2ε_m.
        let softmax = (1.0 + (-MU_MAX).exp()) / (1.0 + (-MU_MAX).exp() + MU_MAX.exp());
        assert!(
            softmax > eps && 2e-4 > eps,
            "margin: a floor that must not fire is below ε = {eps:e}"
        );
    }

    #[test]
    fn margin() {
        check_margin(doc_eps_m01());
    }

    negative_control!(
        margin,
        "ε = ε_μ puts the corner's pile-up inside the band",
        expected = "margin: the corner's pile-up",
        check_margin(EPS_MU)
    );

    /// The tag a block gives at `z_μ`.
    type TagAt<R> = fn([R; 2]) -> bool;

    fn sb_tag<R: Fp>(z: [R; 2]) -> bool {
        (stick::<R>().mass)(z).degenerate == Some(Degenerate::M01Tiny)
    }

    /// `z*` on the diagonal where §3.9's `M₀₁(z, z)` crosses `eps`, by bisection in f64 (`M₀₁` falls with `z`).
    fn onset_ref(eps: f64) -> f64 {
        let (mut lo, mut hi) = (0.0f64, 40.0f64);
        assert!(sb_m01_ref([lo, lo]) > eps && sb_m01_ref([hi, hi]) < eps);
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if sb_m01_ref([mid, mid]) < eps {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    }

    /// The relative band around ε within which `R`'s rounding may decide a tag: the block's [`K_SB`]·eps plus the f64
    /// reference's own error, at most [`K_SB`] f64 eps.
    fn band<R: Fp>() -> f64 {
        K_SB * (R::EPS + f64::EPSILON)
    }

    /// On the diagonal, the tag's onset at `R` is the formula's: across every `R` value of `z` from `z* − w` to
    /// `z* + w`, `w` the band's width in `z` (from the formula's slope) plus two `R` ulps of `z`, the tag is `M₀₁ < ε`
    /// of §3.9's `M₀₁` wherever that lies outside the band; it is off at the window's bottom and on at its top, so the
    /// onset is inside it. The window is narrow because the slope is: the onset is where `M₀₁` still changes with `z`.
    fn check_onset<R: Fp>(tag: TagAt<R>, eps: f64) {
        let zs = onset_ref(eps);
        let h = 1e-4;
        let slope = (sb_m01_ref([zs + h, zs + h]) - sb_m01_ref([zs - h, zs - h])) / (2.0 * h);
        let ulp = R::of(zs).up().f() - R::of(zs).f();
        let w = band::<R>() * eps / slope.abs() + 2.0 * ulp;
        let (lo, hi) = (R::of(zs - w), R::of(zs + w));
        assert!(
            !tag([lo, lo]) && tag([hi, hi]),
            "onset: the tag at {} does not switch on within z* = {zs} ± {w:e} (ε = {eps:e})",
            R::NAME
        );
        let mut z = lo;
        let mut n = 0;
        while z.f() <= hi.f() {
            let m = sb_m01_ref([z.f(), z.f()]);
            if (m - eps).abs() > band::<R>() * eps {
                assert_eq!(
                    tag([z, z]),
                    m < eps,
                    "onset: at z = {:e}, {}, the formula's M₀₁ = {m:e} against ε = {eps:e}",
                    z.f(),
                    R::NAME
                );
            }
            z = z.up();
            n += 1;
            assert!(n < 1_000_000, "onset: the window is not narrow");
        }
    }

    #[test]
    fn onset() {
        check_onset::<f64>(sb_tag::<f64>, doc_eps_m01());
        check_onset::<f32>(sb_tag::<f32>, doc_eps_m01());
    }

    /// A tag at `M₀₁ < ε·(1 + 10⁻⁴)`: an onset moved by rounding-sized amounts many times over.
    #[cfg(feature = "controls")]
    fn sb_tag_shifted(z: [f32; 2]) -> bool {
        (stick::<f32>().mass)(z).m01.f() < doc_eps_m01() * (1.0 + 1e-4)
    }

    negative_control!(
        onset,
        "an f32 tag whose onset is not the formula's must fail",
        expected = "onset:",
        check_onset::<f32>(sb_tag_shifted, doc_eps_m01())
    );

    /// Over `z_μ ∈ [3, 20]²` (the corner's approach; fuzzed and on a grid), the f64 and f32 blocks give the same tag at
    /// the same (f32) input wherever §3.9's `M₀₁` there lies outside the f32 band around ε.
    fn check_precisions(t64: TagAt<f64>, t32: TagAt<f32>) {
        let eps = doc_eps_m01();
        let check = |z: [f64; 2]| -> Result<(), String> {
            let z32 = at::<f32, 2>(z);
            let z = fx(z32);
            let m = sb_m01_ref(z);
            if (m - eps).abs() <= band::<f32>() * eps {
                return Ok(());
            }
            let (a, b) = (t64(z), t32(z32));
            if a != b || a != (m < eps) {
                return Err(format!(
                "precisions: at z_μ = {z:?} the f64 tag is {a}, the f32 {b}; the formula's M₀₁ = {m:e} against ε = {eps:e}"
            ));
            }
            Ok(())
        };
        for i in 0..=17 * 32 {
            for j in 0..=17 * 32 {
                check([3.0 + i as f64 / 32.0, 3.0 + j as f64 / 32.0]).unwrap();
            }
        }
        prop::run(&[3.0f64..=20.0, 3.0f64..=20.0], |z| {
            check([z[0], z[1]]).map_err(TestCaseError::fail)
        });
    }

    #[test]
    fn precisions() {
        check_precisions(sb_tag::<f64>, sb_tag::<f32>);
    }

    /// An f32 tag at the old ε = ε_μ.
    #[cfg(feature = "controls")]
    fn sb_tag_eps_mu(z: [f32; 2]) -> bool {
        (stick::<f32>().mass)(z).m01 < EPS_MU as f32
    }

    negative_control!(
        precisions,
        "an f32 tag at ε_μ disagrees with f64's at ε_M01",
        expected = "precisions:",
        check_precisions(sb_tag::<f64>, sb_tag_eps_mu)
    );

    // ── The configuration block ─────────────────────────────────────────────────────────────────────────────────────

    fn sigma(x: f64) -> f64 {
        1.0 / (1.0 + (-x).exp())
    }

    /// `|Δα|` and `|Δβ|` against the f64 formula. `α`, in eps of its range: σ is `exp`, an add and a divide (its
    /// relative error at most 1 ulp + two roundings, 2 eps), times the rounded constant `π/2` and one more rounding
    /// (1 eps): 3 eps of the value, at most 3 eps of the range; 4 with a half-ulp of slack per step. Measured in absolute
    /// terms: where f32's `e^−z` overflows, σ is 0 against f64's 10⁻⁴⁴. `β`, the periodic link's `z_β + π/2`, has no
    /// range, so its measure is eps of `max(π, |β|)`: one add of the rounded constant, half an eps of `|β|` for the sum,
    /// the same for the f64 reference's own sum, and the constant's rounding, under an eps of `π/2` (f32's image of `π/2`
    /// is rounded toward zero): under 2, inside the same 4.
    const TOL_ANGLE: f64 = 4.0;

    /// `ρ̃, λ̃` against the formula at the block's own `(α, β)`: `cos`/`sin` within 1 ulp each, and one product, at most
    /// 2 eps on unit-bounded components.
    const TOL_TRIG: f64 = 2.0;

    fn check_cfg_formula<R: Fp>(b: Blocks<R>, zc: [f64; 2]) -> Result<(), String> {
        let m = (b.mass)([R::zero(), R::zero()]);
        let c = (b.config)(at::<R, 2>(zc), &m);
        let half_pi = std::f64::consts::FRAC_PI_2;
        let pi = std::f64::consts::PI;
        let (a, be) = (c.alpha.f(), c.beta.f());
        let ea = (a - half_pi * sigma(zc[0])).abs() / (half_pi * R::EPS);
        let eb = (be - (zc[1] + half_pi)).abs() / (pi.max(be.abs()) * R::EPS);
        if !(within(ea, TOL_ANGLE) && within(eb, TOL_ANGLE)) {
            return Err(format!(
            "config formula: (α, β) = ({a}, {be}) ≠ ((π/2)σ, z_β + π/2) by ({ea}, {eb}) eps at z_cfg = {zc:?}, {}",
            R::NAME
        ));
        }
        if c.rho_t[1] != R::zero() {
            return Err(format!(
                "config formula: ρ̃ is off +x at z_cfg = {zc:?}, {}",
                R::NAME
            ));
        }
        let want = [a.cos(), 0.0, a.sin() * be.cos(), a.sin() * be.sin()];
        let got = [
            c.rho_t[0].f(),
            c.rho_t[1].f(),
            c.lambda_t[0].f(),
            c.lambda_t[1].f(),
        ];
        for k in 0..4 {
            if !within((got[k] - want[k]).abs(), TOL_TRIG * R::EPS) {
                return Err(format!(
                "config formula: (ρ̃, λ̃) = {got:?} ≠ (cos α·(1,0), sin α·(cos β, sin β)) = {want:?} at z_cfg = {zc:?}, {}",
                R::NAME
            ));
            }
        }
        let i = got.iter().map(|x| x * x).sum::<f64>();
        if !within((i - 1.0).abs(), TOL_I * R::EPS) {
            return Err(format!(
                "config sphere: ‖ρ̃‖² + ‖λ̃‖² − 1 = {:e} at z_cfg = {zc:?}, {}",
                i - 1.0,
                R::NAME
            ));
        }
        // Ranges: α closed against the precision's own π/2 everywhere, open on the interior. β is a periodic angle with
        // no range to close: every finite z_β gives a finite β, the precision's largest control included.
        if !(within(-a, 0.0) && within(a, R::LIT_6.f()) && be.is_finite()) {
            return Err(format!(
                "config range: (α, β) = ({a}, {be}) at z_cfg = {zc:?}, {}",
                R::NAME
            ));
        }
        if zc[0].abs() <= 10.0 && !(a > 0.0 && a < half_pi) {
            return Err(format!(
                "config range: (α, β) = ({a}, {be}) not interior at z_cfg = {zc:?}, {}",
                R::NAME
            ));
        }
        Ok(())
    }

    fn check_cfg_all<R: Fp>(b: Blocks<R>) {
        for zc in fixed_pairs::<R>() {
            check_cfg_formula(b, zc).unwrap();
        }
        prop::run(&[control::<R>(), control::<R>()], |zc| {
            check_cfg_formula(b, zc).map_err(TestCaseError::fail)
        });
    }

    /// `z = 0`: `α = π/4`, `β = π/2`, `‖ρ̃‖ = ‖λ̃‖` (`cos π/4` against `sin π/4·1`, [`TOL_TRIG`] each).
    fn check_cfg_golden<R: Fp>(b: Blocks<R>) {
        let m = (b.mass)([R::zero(), R::zero()]);
        let c = (b.config)([R::zero(), R::zero()], &m);
        let q = std::f64::consts::FRAC_PI_4;
        assert!(
            (c.alpha.f() - q).abs() <= TOL_ANGLE * q * R::EPS,
            "golden: α = {} not π/4, {}",
            c.alpha.f(),
            R::NAME
        );
        assert!(
            (c.beta.f() - 2.0 * q).abs() <= TOL_ANGLE * 2.0 * q * R::EPS,
            "golden: β = {} not π/2, {}",
            c.beta.f(),
            R::NAME
        );
        let nr = c.rho_t[0].f().hypot(c.rho_t[1].f());
        let nl = c.lambda_t[0].f().hypot(c.lambda_t[1].f());
        assert!(
            (nr - nl).abs() <= 2.0 * TOL_TRIG * R::EPS,
            "golden: ‖ρ̃‖ = {nr} ≠ ‖λ̃‖ = {nl}, {}",
            R::NAME
        );
    }

    #[test]
    fn config_formula() {
        check_cfg_golden(defaults::<f64>());
        check_cfg_golden(defaults::<f32>());
        check_cfg_all(defaults::<f64>());
        check_cfg_all(defaults::<f32>());
    }

    /// β through the α link's half-width: β = (π/2)σ(z_β).
    #[cfg(feature = "controls")]
    struct NarrowBeta;

    #[cfg(feature = "controls")]
    impl Link<1, 1> for NarrowBeta {
        const NAME: &'static str = "narrow_beta";
        type Codomain = kernel::generated::links::Beta;
        fn forward<R: LinkReal>(v: [R; 1]) -> [R; 1] {
            SigmoidAlpha::forward(v)
        }
        fn inverse<R: LinkReal>(_: [R; 1]) -> [R; 1] {
            unreachable!()
        }
        fn log_det<R: LinkReal>(_: [R; 1]) -> R {
            unreachable!()
        }
    }

    negative_control!(
        config_formula,
        "β = (π/2)σ(z_β) must fail the formula",
        expected = "config formula: (α, β)",
        check_cfg_all(blocks::<
            Select<
                kernel::generated::links::SoftmaxTanh,
                SigmoidAlpha,
                NarrowBeta,
                SigmoidQ,
                SigmoidQ,
                SigmoidQ,
                SigmoidQ,
            >,
            f64,
        >("narrow_beta"))
    );

    // ── Reconstruction ──────────────────────────────────────────────────────────────────────────────────────────────

    fn norm(v: [f64; 2]) -> f64 {
        v[0].hypot(v[1])
    }

    /// `r₁ − r₀ = ρ` and `r₂ − r₀₁ = λ` (`r₀₁` the inner pair's CoM, recomputed here from `r₀, r₁`), each relative to the
    /// size of the operands the round-off is relative to: `‖r₀‖ + ‖r₁‖ + ‖ρ‖`, and `(m₀‖r₀‖ + m₁‖r₁‖)/M₀₁ + ‖r₂‖ + ‖λ‖`
    /// (near `α = 0`, `r₀` and `r₁` are large against their weighted mean). `r₀` and `r₁` are each `r₀₁ ∓ w·ρ`, a product,
    /// a weight `mₖ/M₀₁` and a sum, about 1.5 eps of those operands each, and `w₀ + w₁ = 1` to 1 eps; `2·1.5 + 1 = 4`.
    const TOL_JACOBI: f64 = 4.0;

    /// Test 1's identities and test 6 for the masses `m` and config controls `zc`.
    fn check_recon<R: Fp>(
        b: Blocks<R>,
        m: &Masses<R>,
        zc: [f64; 2],
        at_z: &str,
    ) -> Result<(), String> {
        let c = (b.config)(at::<R, 2>(zc), m);
        let at_z = format!("{at_z}, z_cfg = {zc:?}, {}", R::NAME);
        let mm = fx(m.m);
        let r = c.r.map(fx);
        if r.iter().flatten().any(|x| !x.is_finite()) {
            return Err(format!("reconstruct: non-finite positions {r:?} at {at_z}"));
        }
        let (rho, lambda) = (fx(c.rho), fx(c.lambda));
        let m01 = mm[0] + mm[1];
        let r01 = [0, 1].map(|k| (mm[0] * r[0][k] + mm[1] * r[1][k]) / m01);
        let d = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
        let e =
            norm([d[0] - rho[0], d[1] - rho[1]]) / ((norm(r[0]) + norm(r[1]) + norm(rho)) * R::EPS);
        if !within(e, TOL_JACOBI) {
            return Err(format!("reconstruct: r₁ − r₀ ≠ ρ by {e} eps at {at_z}"));
        }
        let d = [r[2][0] - r01[0], r[2][1] - r01[1]];
        let inner = (mm[0] * norm(r[0]) + mm[1] * norm(r[1])) / m01;
        let e = norm([d[0] - lambda[0], d[1] - lambda[1]])
            / ((inner + norm(r[2]) + norm(lambda)) * R::EPS);
        if !within(e, TOL_JACOBI) {
            return Err(format!("reconstruct: r₂ − r₀₁ ≠ λ by {e} eps at {at_z}"));
        }
        let com = [0, 1].map(|k| (0..3).map(|i| mm[i] * r[i][k]).sum::<f64>());
        let size: f64 = (0..3).map(|i| mm[i] * norm(r[i])).sum();
        let e = norm(com) / (size * R::EPS);
        if !within(e, TOL_COM) {
            return Err(format!(
                "reconstruct: CoM = {com:?}, {e} eps of Σmᵢ‖rᵢ‖ at {at_z}"
            ));
        }
        let i: f64 = (0..3)
            .map(|k| mm[k] * (r[k][0].powi(2) + r[k][1].powi(2)))
            .sum();
        if !within((i - 1.0).abs(), TOL_I * R::EPS) {
            return Err(format!("reconstruct: I − 1 = {:e} at {at_z}", i - 1.0));
        }
        // Test 6: §3.2's definitions on the emitted (m, rᵢ).
        let mu_rho = mm[0] * mm[1] / m01;
        let mu_lambda = mm[2] * m01;
        let rho_t = [r[1][0] - r[0][0], r[1][1] - r[0][1]].map(|x| mu_rho.sqrt() * x);
        let lambda_t = [r[2][0] - r01[0], r[2][1] - r01[1]].map(|x| mu_lambda.sqrt() * x);
        let r_t = norm(rho_t).hypot(norm(lambda_t));
        let alpha = norm(lambda_t).atan2(rho_t[0]);
        let beta = lambda_t[1].atan2(lambda_t[0]);
        // The angle between the recovered β, `atan2`'s in (−π, π], and the block's, on the circle: the block's β is
        // z_β + π/2 anywhere on the line, the precision's largest value included, so each is read through its own cos and
        // sin, as the decode reads it; subtracting the block's β itself would swallow `atan2`'s value.
        let (sr, cr) = beta.sin_cos();
        let (sb, cb) = c.beta.f().sin_cos();
        let db = (sr * cb - cr * sb).atan2(cr * cb + sr * sb).abs();
        for (what, v) in [
            ("|R̃ − 1|", (r_t - 1.0).abs()),
            ("|ρ̃_y|", rho_t[1].abs()),
            ("|Δα|", (alpha - c.alpha.f()).abs()),
            ("sin α·|Δβ|", c.alpha.f().sin() * db),
        ] {
            if !within(v, TOL_INV * R::EPS) {
                return Err(format!("inverse: {what} = {} eps at {at_z}", v / R::EPS));
            }
        }
        Ok(())
    }

    fn check_recon_all<R: Fp>(b: Blocks<R>) {
        let fixed_cfg = [
            [0.0, 0.0],
            [-12.0, 3.0],
            [12.0, -3.0],
            [-40.0, 40.0],
            [40.0, -40.0],
            [R::MAX, -R::MAX],
        ];
        for zm in fixed_pairs::<R>() {
            let m = (b.mass)(at::<R, 2>(zm));
            for zc in fixed_cfg {
                check_recon(
                    b,
                    &m,
                    zc.map(|x| R::of(x).f()),
                    &format!("{} z_μ = {zm:?}", b.name),
                )
                .unwrap();
            }
        }
        prop::run(
            &[
                control::<R>(),
                control::<R>(),
                control::<R>(),
                control::<R>(),
            ],
            |z| {
                let m = (b.mass)(at::<R, 2>([z[0], z[1]]));
                check_recon(
                    b,
                    &m,
                    [z[2], z[3]],
                    &format!("{} z_μ = {:?}", b.name, [z[0], z[1]]),
                )
                .map_err(TestCaseError::fail)
            },
        );
        // Directly set masses (the ternary plot, the δm strip), tagged ones included.
        prop::run(
            &(simplex::<R>(), [control::<R>(), control::<R>()]),
            |(m, zc)| {
                let out = (b.from_masses)(at::<R, 3>(m));
                check_recon(b, &out, zc, &format!("m = {m:?}")).map_err(TestCaseError::fail)
            },
        );
    }

    #[test]
    fn reconstruct() {
        check_recon_all(defaults::<f64>());
        check_recon_all(defaults::<f32>());
        check_recon_all(stick::<f64>());
        check_recon_all(stick::<f32>());
    }

    /// Body 2 and the inner pair's CoM with their weights swapped: `r₀₁ = −M₀₁λ`, `r₂ = m₂λ`.
    #[cfg(feature = "controls")]
    fn swapped_weights(z: [f64; 2], m: &Masses<f64>) -> Config<f64> {
        let mut c = config::decode::<Defaults, f64>(z, m);
        let l = c.lambda;
        let r01 = [-m.m01 * l[0], -m.m01 * l[1]];
        let (w0, w1) = (m.m[1] / m.m01, m.m[0] / m.m01);
        c.r = [
            [r01[0] - w0 * c.rho[0], r01[1] - w0 * c.rho[1]],
            [r01[0] + w1 * c.rho[0], r01[1] + w1 * c.rho[1]],
            [m.m[2] * l[0], m.m[2] * l[1]],
        ];
        c
    }

    negative_control!(
        reconstruct,
        "a reconstruction with r₀₁ = −M₀₁λ and r₂ = m₂λ must fail",
        expected = "reconstruct: CoM",
        check_recon_all(Blocks {
            config: swapped_weights,
            ..defaults::<f64>()
        })
    );

    // ── The α orientation ───────────────────────────────────────────────────────────────────────────────────────────

    /// Decoder test 9: over a `z_α` sweep (α from near 0 to near π/2, within the range where the precision still
    /// resolves a step in `cos α` and `sin α`), `‖r₁ − r₀‖` falls and `‖λ‖` rises strictly, so the largest separation and
    /// the smallest `‖λ‖` are at the smallest α; `‖ρ̃‖ > ‖λ̃‖` below `α = π/4` and `<` above it.
    fn check_orientation<R: Fp>(b: Blocks<R>) {
        let (lo, step) = if R::EPS < 1e-10 {
            (-10.0, 0.125)
        } else {
            (-5.0, 0.25)
        };
        let n = (2.0 * -lo / step) as usize;
        let grid: Vec<f64> = (0..=n).map(|k| lo + step * k as f64).collect();
        let mass_points: Vec<Masses<R>> = [
            [0.0, 0.0],
            [2.0, -1.0],
            [-1.5, 0.3],
            [40.0, -40.0],
            [40.0, 40.0],
        ]
        .iter()
        .map(|&zm| (b.mass)(at::<R, 2>(zm)))
        .chain(
            [
                [0.98, 0.01, 0.01],
                [1e-4, 1e-4, 1.0 - 2e-4],
                [0.2, 0.5, 0.3],
            ]
            .iter()
            .map(|&m| (b.from_masses)(at::<R, 3>(m))),
        )
        .collect();
        for m in &mass_points {
            for zb in [-2.0, 0.0, 1.0, 4.0] {
                let cs: Vec<Config<R>> = grid
                    .iter()
                    .map(|&za| (b.config)(at::<R, 2>([za, zb]), m))
                    .collect();
                let sep: Vec<f64> = cs
                    .iter()
                    .map(|c| norm([c.r[1][0].f() - c.r[0][0].f(), c.r[1][1].f() - c.r[0][1].f()]))
                    .collect();
                let lam: Vec<f64> = cs.iter().map(|c| norm(fx(c.lambda))).collect();
                for k in 1..grid.len() {
                    assert!(
                    sep[k] < sep[k - 1] && lam[k] > lam[k - 1],
                    "orientation: ‖r₁ − r₀‖ does not fall or ‖λ‖ does not rise from z_α = {} to {}, m = {:?}, {}",
                    grid[k - 1],
                    grid[k],
                    m.m,
                    R::NAME
                );
                }
                for (za, c) in grid.iter().zip(&cs) {
                    let diff = norm(fx(c.rho_t)) - norm(fx(c.lambda_t));
                    let ok = if *za < 0.0 {
                        diff > 0.0
                    } else if *za > 0.0 {
                        diff < 0.0
                    } else {
                        diff.abs() <= 2.0 * TOL_TRIG * R::EPS
                    };
                    assert!(
                        ok,
                        "orientation: ‖ρ̃‖ − ‖λ̃‖ = {diff} at z_α = {za}: no crossover at π/4, {}",
                        R::NAME
                    );
                }
            }
        }
    }

    #[test]
    fn alpha_orientation() {
        check_orientation(defaults::<f64>());
        check_orientation(defaults::<f32>());
    }

    /// The gotcha: `ρ̃ = sin α·(1, 0)`, `λ̃ = cos α·(cos β, sin β)`.
    #[cfg(feature = "controls")]
    fn gotcha(z: [f64; 2], m: &Masses<f64>) -> Config<f64> {
        let (a, be) = config::angles::<Defaults, f64>(z);
        let rho_t = [a.sin(), 0.0];
        let lambda_t = [a.cos() * be.cos(), a.cos() * be.sin()];
        let (rho, lambda, r) = config::reconstruct(m, rho_t, lambda_t);
        Config {
            alpha: a,
            beta: be,
            rho_t,
            lambda_t,
            rho,
            lambda,
            r,
        }
    }

    negative_control!(
        alpha_orientation,
        "‖ρ̃‖ = sin α must fail the orientation",
        expected = "orientation: ‖r₁ − r₀‖ does not fall",
        check_orientation(Blocks {
            config: gotcha,
            ..defaults::<f64>()
        })
    );

    // ── Units ───────────────────────────────────────────────────────────────────────────────────────────────────────

    fn check_units(g: f64, m: f64, i: f64) {
        assert!(
            g == 1.0 && m == 1.0 && i == 1.0,
            "units: (G, M, I) = ({g}, {m}, {i}), not (1, 1, 1)"
        );
    }

    #[test]
    fn units_are_dimensionless_g() {
        check_units(
            units::g::<f64>(),
            units::total_mass::<f64>(),
            units::inertia::<f64>(),
        );
        check_units(
            units::g::<f32>() as f64,
            units::total_mass::<f32>() as f64,
            units::inertia::<f32>() as f64,
        );
        // Decoded ICs carry M = 1 and I = 1: mass_formula and reconstruct assert both over the domain; here at
        // the golden IC, z = 0, at both precisions, for the record.
        let b = defaults::<f32>();
        let m = (b.mass)([0.0, 0.0]);
        check_recon(b, &m, [0.0, 0.0], "golden").unwrap();
        let b = defaults::<f64>();
        let m = (b.mass)([0.0, 0.0]);
        check_recon(b, &m, [0.0, 0.0], "golden").unwrap();
    }

    negative_control!(
        units_are_dimensionless_g,
        "G in SI units must fail",
        expected = "units: (G, M, I)",
        check_units(6.674e-11, 1.0, 1.0)
    );
}

/// Tests: the M01_TINY branch input is the one rounded sum `m₀ + m₁` (dd_decoder §3.1 "The branch
/// input"), bit for bit, at f64 and f32, whatever form the block computes it in.
///
/// §3.1 fixes `M₀₁` as "the one rounded sum of the emitted masses `m₀ + m₁`", compared strictly against `ε_M01`. The
/// oracle is independent of the block: at f64 the IEEE add `m₀ + m₁` (Rust never contracts it); at f32 the exact
/// f64 sum of the two f32 masses rounded once to f32, which equals the correctly rounded f32 sum because f64 carries
/// more than `2·24 + 2` bits, so the double rounding is innocuous (Figueroa, "When is double rounding innocuous?",
/// 1995). The inputs are chosen where a different form differs by one rounding: `m₁` below half an ulp of `m₀`,
/// round-half-even ties, subnormals, `ε` and its neighbours, simplex points set directly, and `stick_breaking`'s
/// bisected onset crossings, where one rounding decides the tag. Each control swaps in a form one rounding
/// away and must fail.
mod m01_sum {
    use kernel::decode::degenerate::Degenerate;
    use kernel::decode::mass::{self, Masses};
    use kernel::generated::links::{
        Defaults, Link, LinkReal, PeriodicBeta, Select, SigmoidAlpha, SigmoidQ, StickBreaking,
    };
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    trait Fp: LinkReal + std::fmt::Debug {
        fn of(x: f64) -> Self;
        fn bits(self) -> u64;
        /// The once-rounded sum `a + b` at this precision, computed independently of the block.
        fn oracle_sum(a: Self, b: Self) -> Self;
        fn down(self) -> Self;
        fn up(self) -> Self;
    }

    impl Fp for f64 {
        fn of(x: f64) -> Self {
            x
        }
        fn bits(self) -> u64 {
            self.to_bits()
        }
        fn oracle_sum(a: Self, b: Self) -> Self {
            a + b
        }
        fn down(self) -> Self {
            f64::from_bits(self.to_bits() - 1)
        }
        fn up(self) -> Self {
            f64::from_bits(self.to_bits() + 1)
        }
    }

    impl Fp for f32 {
        fn of(x: f64) -> Self {
            x as f32
        }
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
        fn oracle_sum(a: Self, b: Self) -> Self {
            (f64::from(a) + f64::from(b)) as f32
        }
        fn down(self) -> Self {
            f32::from_bits(self.to_bits() - 1)
        }
        fn up(self) -> Self {
            f32::from_bits(self.to_bits() + 1)
        }
    }

    /// `out` carries `M₀₁` bit-equal to the once-rounded `m₀ + m₁` of its own masses, and the tag is exactly
    /// `M₀₁ < ε`.
    fn check<R: Fp>(out: &Masses<R>, at: &str) -> Result<(), String> {
        let want = R::oracle_sum(out.m[0], out.m[1]);
        if out.m01.bits() != want.bits() {
            return Err(format!(
            "M₀₁ is not the one rounded sum at {at}, {}: {:?} (bits {:x}), m₀ + m₁ = {:?} (bits {:x})",
            R::NAME,
            out.m01,
            out.m01.bits(),
            want,
            want.bits()
        ));
        }
        let tag = (want < mass::m01_epsilon::<R>()).then_some(Degenerate::M01Tiny);
        if out.degenerate != tag {
            return Err(format!(
                "M₀₁ is not the one rounded sum at {at}, {}: tag {:?}, want {tag:?}",
                R::NAME,
                out.degenerate
            ));
        }
        Ok(())
    }

    /// Simplex points set directly, built where one rounding matters.
    fn edge_points<R: Fp>() -> Vec<[R; 3]> {
        let one = R::one();
        let eps = mass::m01_epsilon::<R>();
        let half = R::of(0.5);
        let mut v = Vec::new();
        for m0 in [
            eps,
            eps.down(),
            eps.up(),
            R::of(1e-4),
            R::of(0.25),
            R::of(1.0 / 3.0),
            half,
            R::of(0.75).down(),
        ] {
            // ulp(m0)'s half (a tie), a quarter, three quarters, and just above and below the half.
            let ulp = m0.up() - m0;
            for m1 in [
                ulp * half,
                ulp * R::of(0.25),
                ulp * R::of(0.75),
                (ulp * half).up(),
                (ulp * half).down(),
                ulp * R::of(1.5),
                ulp * R::of(2.5),
                R::zero(),
            ] {
                v.push([m0, m1, one - m0 - m1]);
                v.push([m1, m0, one - m0 - m1]);
                // the odd neighbour, so ties round both ways
                let m0o = m0.up();
                v.push([m0o, m1, one - m0o - m1]);
            }
        }
        // subnormal and zero masses
        let tiny = R::min_positive_value() * R::of(0.5);
        v.push([R::zero(), R::zero(), one]);
        v.push([tiny, tiny, one]);
        v.push([R::min_positive_value(), tiny, one]);
        v
    }

    /// The block's `M₀₁` for a mass form under test: `from_masses`, or a control's.
    fn check_sum<R: Fp>(form: fn([R; 3]) -> Masses<R>) {
        for m in edge_points::<R>() {
            check(&form(m), &format!("m = {m:?}")).unwrap();
        }
        let strat = (0.0..1.0f64, 0.0..1.0f64, -60i32..1);
        prop::run(&strat, |(a, b, e)| {
            // m₀ and m₁ on very different scales, so the sum is inexact
            let m0 = R::of(a);
            let m1 = R::of(b * 2f64.powi(e));
            let m = [m0, m1, R::one() - m0 - m1];
            check(&form(m), &format!("m = {m:?}")).map_err(TestCaseError::fail)
        });
    }

    #[test]
    fn one_rounded_sum() {
        check_sum::<f64>(mass::from_masses::<f64>);
        check_sum::<f32>(mass::from_masses::<f32>);
    }

    /// `M₀₁ = 1 − m₂`: the formula's value, not its one rounded sum.
    #[cfg(feature = "controls")]
    fn one_minus_m2(m: [f32; 3]) -> Masses<f32> {
        let m01 = 1.0 - m[2];
        Masses {
            m01,
            degenerate: (m01 < mass::m01_epsilon::<f32>()).then_some(Degenerate::M01Tiny),
            ..mass::from_masses(m)
        }
    }

    negative_control!(
        one_rounded_sum,
        "M₀₁ formed as 1 − m₂ must fail",
        expected = "M₀₁ is not the one rounded sum",
        check_sum::<f32>(one_minus_m2)
    );

    /// `M₀₁` one rounding off: the sum rounded toward zero where it is inexact.
    #[cfg(feature = "controls")]
    fn toward_zero(m: [f64; 3]) -> Masses<f64> {
        let s = m[0] + m[1];
        let (big, small) = if m[0] >= m[1] {
            (m[0], m[1])
        } else {
            (m[1], m[0])
        };
        let err = small - (s - big);
        let m01 = if err < 0.0 { s.down() } else { s };
        Masses {
            m01,
            degenerate: (m01 < mass::m01_epsilon::<f64>()).then_some(Degenerate::M01Tiny),
            ..mass::from_masses(m)
        }
    }

    negative_control!(
        one_rounded_sum_ulp,
        "M₀₁ one ulp off the rounded sum must fail",
        expected = "M₀₁ is not the one rounded sum",
        check_sum::<f64>(toward_zero)
    );

    /// At `stick_breaking`'s onset crossings, bisected in `z₀` on lines `z₁ ∈ [6.3, 20.3]`, the block's `M₀₁` is the
    /// once-rounded sum of its emitted masses, and its tag is that sum's. `m(z)` is the block under test.
    fn check_crossings<R: Fp>(block: fn([R; 2]) -> Masses<R>) {
        let eps = mass::m01_epsilon::<R>();
        let mut fired = 0usize;
        for k in 0..2000u32 {
            let z1 = R::of(6.3 + 14.0 * f64::from(k) / 2000.0);
            let below = |z0: R| {
                let m = <StickBreaking as Link<2, 3>>::forward([z0, z1]);
                R::oracle_sum(m[0], m[1]) < eps
            };
            let (mut lo, mut hi) = (R::zero(), R::of(30.0));
            assert!(!below(lo) && below(hi), "no crossing on z₁ = {z1:?}");
            loop {
                let mid = (lo + hi) * R::of(0.5);
                if mid == lo || mid == hi {
                    break;
                }
                if below(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            for z in [[lo, z1], [hi, z1]] {
                let out = block(z);
                assert_eq!(
                    out.m,
                    <StickBreaking as Link<2, 3>>::forward(z),
                    "the block's masses are not the link's"
                );
                check(&out, &format!("z_μ = {z:?}")).unwrap();
                fired += usize::from(out.degenerate.is_some());
            }
        }
        // PIT-3: every pair straddles ε, so half the points fire.
        assert_eq!(
            fired,
            2000,
            "the crossings do not straddle ε at {}",
            R::NAME
        );
    }

    #[test]
    fn crossings() {
        check_crossings::<f64>(mass::decode::<Stick, f64>);
        check_crossings::<f32>(mass::decode::<Stick, f32>);
        // the default link stays well above ε; the block still forms the same sum there
        for z in [[0.0f64, 0.0], [-40.0, 40.0], [40.0, -40.0], [3.0, 7.0]] {
            check(&mass::decode::<Defaults, f64>(z), &format!("{z:?}")).unwrap();
            let z32 = [z[0] as f32, z[1] as f32];
            check(&mass::decode::<Defaults, f32>(z32), &format!("{z:?}")).unwrap();
        }
    }

    /// The block with `M₀₁` read one ulp low wherever it is near ε: the tag flips at the crossings.
    #[cfg(feature = "controls")]
    fn low_at_crossing(z: [f32; 2]) -> Masses<f32> {
        let out = mass::decode::<Stick, f32>(z);
        let m01 = out.m01.down();
        Masses {
            m01,
            degenerate: (m01 < mass::m01_epsilon::<f32>()).then_some(Degenerate::M01Tiny),
            ..out
        }
    }

    negative_control!(
        crossings,
        "M₀₁ one ulp low at the crossings must fail",
        expected = "M₀₁ is not the one rounded sum",
        check_crossings::<f32>(low_at_crossing)
    );
}

/// Tests, written from the spec, not from the implementation: `M₀₁` is the one rounded sum `m₀ + m₁`.
///
/// - dd_decoder §3.1 "The branch input, rewritten": the mass block emits `DEGENERATE(M01_TINY)` iff
///   `M₀₁ < ε`, strict, `M₀₁` the one rounded sum of the emitted masses. Checked against an oracle independent of the
///   block (at f64 the IEEE add, which Rust never contracts; at f32 the f64 sum of the two f32 masses rounded once to
///   f32, innocuous double rounding since 53 ≥ 2·24 + 2): at `ε` itself and its neighbours, at sums whose exact value
///   lies on one side of `ε` and whose rounding lands on the other, at ties, and over exponent gaps well past the
///   form's cap of 60 (`strict_eps`, `sum_gaps`).
/// - The decoder's and the CPU/GPU parity check's control: at `stick_breaking`'s onset crossings, 20 000 lines
///   `z₁ ∈ [6.3, 20.3]`, bisected here on the oracle's tag, at f32 and f64, the block's `M₀₁` and tag are the
///   oracle's at every point, while the superseded `fma(m₁, 1, m₀)` with its `×1` folded and its add contracted,
///   `fma(t₇, t₁₃, m₀)` fused, gives a different tag at one point at least (`crossings_fused_flips`).
/// - Flushing or not (dd_decoder §3.1): a flushing backend emits a subnormal mass as 0; the block's tag on the flushed
///   masses is its tag on the kept ones, at f32 and f64 (`flush_keeps_tag`).
///
/// **Domain** (pitfalls §10): the mass block alone on the CPU, its inputs held fixed; no trajectory. The GPU half is
/// `engine`'s `decode_parity_m01_crossings`, which compares the GPU's tag with this
/// block's form on the GPU's own emitted masses; these tests pin that form to the independent oracle.
///
/// Each test has a registered negative control.
mod m01_rounded_sum {
    use kernel::decode::degenerate::Degenerate;
    use kernel::decode::mass::{self, Masses};
    use kernel::generated::links::{
        tanh_sat, Link, LinkReal, PeriodicBeta, Select, SigmoidAlpha, SigmoidQ, StickBreaking,
    };
    use kernel::real::{IeeeBits, Real};
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    trait Fp: LinkReal + IeeeBits + std::fmt::Debug {
        fn of(x: f64) -> Self;
        fn bits(self) -> u64;
        /// The once-rounded sum `a + b` at this precision, formed independently of the block.
        fn oracle_sum(a: Self, b: Self) -> Self;
        fn down(self) -> Self;
        fn up(self) -> Self;
        /// `self` as a flushing backend holds it: 0 if subnormal.
        fn ftz(self) -> Self;
        /// `fma(a, b, c)`, fused: one rounding.
        fn fused(a: Self, b: Self, c: Self) -> Self;
    }

    impl Fp for f64 {
        fn of(x: f64) -> Self {
            x
        }
        fn bits(self) -> u64 {
            self.to_bits()
        }
        fn oracle_sum(a: Self, b: Self) -> Self {
            a + b
        }
        fn down(self) -> Self {
            f64::from_bits(self.to_bits() - 1)
        }
        fn up(self) -> Self {
            f64::from_bits(self.to_bits() + 1)
        }
        fn ftz(self) -> Self {
            if self.is_subnormal() {
                0.0
            } else {
                self
            }
        }
        fn fused(a: Self, b: Self, c: Self) -> Self {
            a.mul_add(b, c)
        }
    }

    impl Fp for f32 {
        fn of(x: f64) -> Self {
            x as f32
        }
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
        fn oracle_sum(a: Self, b: Self) -> Self {
            (f64::from(a) + f64::from(b)) as f32
        }
        fn down(self) -> Self {
            f32::from_bits(self.to_bits() - 1)
        }
        fn up(self) -> Self {
            f32::from_bits(self.to_bits() + 1)
        }
        fn ftz(self) -> Self {
            if self.is_subnormal() {
                0.0
            } else {
                self
            }
        }
        fn fused(a: Self, b: Self, c: Self) -> Self {
            a.mul_add(b, c)
        }
    }

    /// A mass form under test: the block's `from_masses`, or a control's.
    type Form<R> = fn([R; 3]) -> Masses<R>;

    /// The oracle's tag for `m`: its once-rounded `m₀ + m₁` strictly below ε.
    fn oracle_tag<R: Fp>(m0: R, m1: R) -> Option<Degenerate> {
        (R::oracle_sum(m0, m1) < mass::m01_epsilon::<R>()).then_some(Degenerate::M01Tiny)
    }

    /// `form`'s `M₀₁` is the oracle's bit for bit and its tag the oracle's.
    fn check_point<R: Fp>(form: Form<R>, m0: R, m1: R) -> Result<(), String> {
        let out = form([m0, m1, R::one() - m0 - m1]);
        let want = R::oracle_sum(m0, m1);
        if out.m01.bits() != want.bits() {
            return Err(format!(
                "M₀₁ is not the one rounded sum at {}, m = ({m0:?}, {m1:?}): {:?}, want {want:?}",
                R::NAME,
                out.m01
            ));
        }
        if out.degenerate != oracle_tag(m0, m1) {
            return Err(format!(
                "the tag is not M₀₁ < ε at {}, m = ({m0:?}, {m1:?}), M₀₁ = {want:?}: {:?}",
                R::NAME,
                out.degenerate
            ));
        }
        Ok(())
    }

    // ── Strict `< ε`, on the rounded sum ────────────────────────────────────────────────────────────────────────────

    /// The `M01_TINY` tag at `ε` and around it, each pair in both orders: the rounded sum exactly `ε` (by several splits),
    /// one float below and above, an exact sum below `ε` that rounds up to it, one above that rounds down to it, and ties.
    /// Both tags are reached, and `M₀₁ = ε` is untagged by name.
    fn check_strict<R: Fp>(form: Form<R>) {
        let eps = mass::m01_epsilon::<R>();
        let half = R::of(0.5);
        let below = eps.down();
        let ulp_lo = eps - below;
        let ulp_hi = eps.up() - eps;
        let pairs = [
            (eps, R::zero()),
            (eps * half, eps * half),
            (below, ulp_lo),
            (eps * R::of(0.25), eps * R::of(0.75)),
            (below, R::zero()),
            (eps.up(), R::zero()),
            (below.down(), ulp_lo),
            // exact sum below ε, rounded up to ε: untagged, the tag reads the rounded sum
            (below, ulp_lo * R::of(0.75)),
            // exact sum below ε, rounded down: tagged
            (below, ulp_lo * R::of(0.25)),
            // exact sum above ε, rounded down to ε: untagged
            (eps, ulp_hi * R::of(0.25)),
            // ties, rounded to even either way
            (below, ulp_lo * half),
            (eps, ulp_hi * half),
            (below.down(), ulp_lo * half),
        ];
        let mut tagged = 0;
        for &(a, b) in &pairs {
            for (m0, m1) in [(a, b), (b, a)] {
                check_point(form, m0, m1).unwrap();
                let out = form([m0, m1, R::one() - m0 - m1]);
                if R::oracle_sum(m0, m1).bits() == eps.bits() {
                    assert_eq!(
                        out.degenerate,
                        None,
                        "M₀₁ = ε tagged at {}, m = ({m0:?}, {m1:?}): the tag must be strict",
                        R::NAME
                    );
                }
                tagged += usize::from(out.degenerate.is_some());
            }
        }
        assert!(
            tagged > 0 && tagged < 2 * pairs.len(),
            "the points reach one tag only at {}",
            R::NAME
        );
    }

    #[test]
    fn strict_eps() {
        check_strict::<f64>(mass::from_masses);
        check_strict::<f32>(mass::from_masses);
    }

    /// The block with its tag read as `M₀₁ ≤ ε`.
    #[cfg(feature = "controls")]
    fn at_or_below(m: [f32; 3]) -> Masses<f32> {
        let out = mass::from_masses(m);
        Masses {
            degenerate: (out.m01 <= mass::m01_epsilon::<f32>()).then_some(Degenerate::M01Tiny),
            ..out
        }
    }

    negative_control!(
        strict_eps,
        "a tag read as M₀₁ ≤ ε must fail at M₀₁ = ε",
        expected = "the tag is not M₀₁ < ε",
        check_strict::<f32>(at_or_below)
    );

    // ── The sum over exponent gaps past the cap ─────────────────────────────────────────────────────────────────────

    /// `M₀₁` over masses on very different scales, the smaller `2^0` to `2^−160` below the larger (past the
    /// form's alignment cap of 60, and into the subnormals at f32), and the larger from `ε`'s binade to 1: bit for bit the
    /// oracle's, and the tag its.
    fn check_gaps<R: Fp>(form: Form<R>) {
        let strat = (
            0.0..1.0f64,
            1.0..2.0f64,
            -17i32..0,
            0i32..161,
            any::<bool>(),
        );
        prop::run(&strat, |(a, b, e, gap, swap)| {
            let big = R::of((1.0 + a) * 2f64.powi(e));
            let small = R::of(b * 2f64.powi(e - gap));
            let (m0, m1) = if swap { (small, big) } else { (big, small) };
            check_point(form, m0, m1).map_err(TestCaseError::fail)
        });
    }

    #[test]
    fn sum_gaps() {
        check_gaps::<f64>(mass::from_masses);
        check_gaps::<f32>(mass::from_masses);
    }

    /// The block with `M₀₁` the sum truncated toward zero, as a form that drops the smaller term's low bits would give.
    #[cfg(feature = "controls")]
    fn truncated(m: [f64; 3]) -> Masses<f64> {
        let s = m[0] + m[1];
        let (big, small) = if m[0] >= m[1] {
            (m[0], m[1])
        } else {
            (m[1], m[0])
        };
        let m01 = if small - (s - big) < 0.0 { s.down() } else { s };
        Masses {
            m01,
            degenerate: (m01 < mass::m01_epsilon::<f64>()).then_some(Degenerate::M01Tiny),
            ..mass::from_masses(m)
        }
    }

    negative_control!(
        sum_gaps,
        "M₀₁ truncated toward zero must fail",
        expected = "M₀₁ is not the one rounded sum",
        check_gaps::<f64>(truncated)
    );

    // ── The onset crossings: the folded-and-fused control flips, the block does not ─────────────────────────────────

    /// The number of onset-crossing lines `z₁ ∈ [6.3, 20.3]`.
    const LINES: u32 = 20_000;

    /// `stick_breaking`'s forward, from `kernel::generated::links`' op order, up to its last multiply: `(m₀, t₇, t₁₃)`,
    /// `m₁ = t₇·t₁₃`. Checked against the link at every point it is used.
    fn last_step<R: Fp>(z: [R; 2]) -> (R, R, R) {
        let sigmoid = |x: R| R::one() / (R::one() + Real::exponential(-x));
        let t0 = R::LIT_3 * z[0];
        let t4 = R::LIT_1 * R::EPS_MU * tanh_sat(z[0]);
        let t8 = R::LIT_3 * z[1];
        let t12 = R::LIT_1 * R::EPS_MU * tanh_sat(z[1]);
        (sigmoid(-t0) + t4, sigmoid(t0) - t4, sigmoid(-t8) + t12)
    }

    /// The onset crossings at `R`: on each line `z₁ = 6.3 + 14k/LINES`, `z₀ ∈ [0, 30]` bisected to adjacent floats where
    /// the oracle's tag on the link's masses turns on. Both points of each pair.
    fn crossings<R: Fp>() -> Vec<[R; 2]> {
        let mut out = Vec::with_capacity(2 * LINES as usize);
        for k in 0..LINES {
            let z1 = R::of(6.3 + 14.0 * f64::from(k) / f64::from(LINES));
            let tag = |z0: R| {
                let m = <StickBreaking as Link<2, 3>>::forward([z0, z1]);
                oracle_tag(m[0], m[1]).is_some()
            };
            let (mut lo, mut hi) = (R::zero(), R::of(30.0));
            assert!(!tag(lo) && tag(hi), "no crossing on z₁ = {z1:?}");
            // bounded: each step halves the bracket, so a float's width is reached in under 1100 steps
            for _ in 0..1100 {
                let mid = (lo + hi) * R::of(0.5);
                if mid == lo || mid == hi {
                    break;
                }
                if tag(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            assert_eq!(lo.up().bits(), hi.bits(), "the bisection did not close");
            out.push([lo, z1]);
            out.push([hi, z1]);
        }
        out
    }

    /// At every crossing, `block`'s masses are the link's and its tag the oracle's; returns how many points the folded and
    /// fused `fma(t₇, t₁₃, m₀)` tags differently from the block.
    fn check_crossings<R: Fp>(block: fn([R; 2]) -> Masses<R>) -> usize {
        let eps = mass::m01_epsilon::<R>();
        let (mut flips, mut tagged) = (0, 0);
        let points = crossings::<R>();
        for &z in &points {
            let m = <StickBreaking as Link<2, 3>>::forward(z);
            let (m0, t7, t13) = last_step(z);
            assert_eq!(
                [m0.bits(), (t7 * t13).bits()],
                [m[0].bits(), m[1].bits()],
                "the last step is not the link's at {z:?}"
            );
            let out = block(z);
            assert_eq!(out.m, m, "the block's masses are not the link's at {z:?}");
            assert_eq!(
                out.degenerate,
                oracle_tag(m[0], m[1]),
                "the block's tag is not the one rounded sum's at {}, z_μ = {z:?}",
                R::NAME
            );
            tagged += usize::from(out.degenerate.is_some());
            let fused = R::fused(t7, t13, m0) < eps;
            flips += usize::from(fused != out.degenerate.is_some());
        }
        // PIT-3: each pair straddles ε
        assert_eq!(
            tagged,
            LINES as usize,
            "the crossings do not straddle ε at {}",
            R::NAME
        );
        flips
    }

    #[test]
    fn crossings_fused_flips() {
        let f64_flips = check_crossings::<f64>(mass::decode::<Stick, f64>);
        let f32_flips = check_crossings::<f32>(mass::decode::<Stick, f32>);
        eprintln!(
        "crossings_fused_flips: of {} points, fma(t₇, t₁₃, m₀) fused flips {f64_flips} at f64, {f32_flips} at \
         f32; the block flips none",
        2 * LINES
    );
        assert!(
        f64_flips > 0 && f32_flips > 0,
        "the folded-and-fused form flips no crossing ({f64_flips} at f64, {f32_flips} at f32): the control cannot fail"
    );
    }

    /// The block with `M₀₁` as a folding, contracting backend evaluates the superseded `fma(m₁, 1, m₀)`.
    #[cfg(feature = "controls")]
    fn folded_fused(z: [f32; 2]) -> Masses<f32> {
        let (m0, t7, t13) = last_step(z);
        let m01 = t7.mul_add(t13, m0);
        Masses {
            m01,
            degenerate: (m01 < mass::m01_epsilon::<f32>()).then_some(Degenerate::M01Tiny),
            ..mass::decode::<Stick, f32>(z)
        }
    }

    negative_control!(
        crossings_fused_flips,
        "a block whose M₀₁ is the folded-and-fused fma(t₇, t₁₃, m₀) must flip a crossing's tag",
        expected = "the block's tag is not the one rounded sum's",
        {
            check_crossings::<f32>(folded_fused);
        }
    );

    // ── Flushing or not ─────────────────────────────────────────────────────────────────────────────────────────────

    /// Flushing or not (dd_decoder §3.1): a flushing backend emits each subnormal mass as 0. On masses mixing zero,
    /// subnormal and normal values, at and around `ε`, `form`'s tag on the flushed masses is its tag on the kept ones, and
    /// on the kept ones it is the oracle's.
    fn check_flush<R: Fp>(form: Form<R>) {
        let eps = mass::m01_epsilon::<R>();
        let tiny = R::min_positive_value();
        let sub = [
            R::zero(),
            tiny * R::of(0.5),
            tiny * R::of(0.25),
            tiny.down(),
        ];
        let mut values: Vec<R> = sub.to_vec();
        values.extend([tiny, eps.down(), eps, eps.up(), R::of(0.25), R::of(1e-30)]);
        let mut subnormal_pairs = 0;
        for &m0 in &values {
            for &m1 in &values {
                let kept = form([m0, m1, R::one() - m0 - m1]).degenerate;
                let flushed = form([m0.ftz(), m1.ftz(), R::one() - m0 - m1]).degenerate;
                assert_eq!(
                    flushed,
                    kept,
                    "flushing moves the tag at {}, m = ({m0:?}, {m1:?})",
                    R::NAME
                );
                subnormal_pairs += usize::from(m0.ftz() != m0 || m1.ftz() != m1);
            }
        }
        for &m0 in &values {
            for &m1 in &values {
                check_point(form, m0, m1).unwrap();
            }
        }
        assert!(subnormal_pairs > 0, "no subnormal mass at {}", R::NAME);
    }

    #[test]
    fn flush_keeps_tag() {
        check_flush::<f64>(mass::from_masses);
        check_flush::<f32>(mass::from_masses);
    }

    /// A form with an intermediate a flush can zero: `M₀₁ = m₀·(1 + m₁/m₀)`, its tag read from it.
    #[cfg(feature = "controls")]
    fn ratio_form(m: [f32; 3]) -> Masses<f32> {
        let m01 = m[0] * (1.0 + m[1] / m[0]);
        Masses {
            degenerate: (m01 < mass::m01_epsilon::<f32>()).then_some(Degenerate::M01Tiny),
            ..mass::from_masses(m)
        }
    }

    negative_control!(
        flush_keeps_tag,
        "a form dividing by a mass a flush zeroes must move the tag",
        expected = "flushing moves the tag",
        check_flush::<f32>(ratio_form)
    );
}

/// The mass ladder: how small a mass the extreme-mass-ratio chart's decode and the Heggie × RK4 march are trusted to.
///
/// **Pass lines, written before the first run.** One rung is a pixel `(x, y) = (log₁₀ m₁/m₀, log₁₀ m₂/m₀)` of
/// [`MassRatio`] on its held start (the star, body 1 circular about it at the plane's unit separation, body 2 circular
/// at its own radius), decoded at f32 and at f64 from the same inputs, and marched one period of body 1's orbit under
/// Heggie × RK4 at `η = 0.01` with `Δ_sync` one sixteenth of the period (the separation-floor gate's `η` and a quantum
/// that lands sixteen times). Two families, each `k = 1..=8`: `one small` `(−k, 0)` (body 1 small, bodies 0 and 2
/// equal) and `both small` `(−k, −k)` (Bengochea's shape: two small bodies of one mass). Every axis is inside
/// `[−k, 0]`, so a pixel is never below the rung it names. A rung passes iff all of:
/// 1. the decode's 15 continuous values `(m, r, p)`, f32 against f64, are within **256 ulps** by the decode-f32-eps
///    gate's measure `|x₃₂ − x₆₄|/(ε₃₂·max(|x₆₄|, 1))`;
/// 2. the decoded masses read back the pixel: `|axes_of(m) − (x, y)| ≤ 64 ε·max(1, |x|)` at each precision;
/// 3. where the third body is a perturbation (`m_third/m₀ ≤ 1e-2`) the f64 march's phase advance of body 1 about body 0
///    over the period is `2π` to `1e-6 + 10·m_third/m₀`, the second term the third body's own pull, an upper bound
///    with margin, so the line is Kepler's and not the perturbation's; the f32 march's phase (same condition) is within **1e-4** of the
///    f64 march's, f32's own accuracy over about 600 steps at `η = 0.01`, measured at 8e-6 to 4e-5 on rungs 1 to 3
///    and not a function of the mass;
/// 4. the Cartesian energy's relative drift over the period is at most **1e-9** at f64 and **1e-5** at f32;
/// 5. the march ends `Marching` at both precisions, and Heggie's floor never engaged (`floored == 0`: no `S`, `|qᵢ|` or
///    `Rᵢ` was raised to `TINY`), the separation-floor gate's own reading.
///
/// Lines 1, 3's f32 clause, and every f32 reading of 2, 4 and 5 are f32's; the rest are f64's.
///
/// **The stated floors** are the lowest `log₁₀` ratios `limits()[0]` (f64's lines) and `limits_f32()[0]` (f32's lines) of
/// [`MassRatio`]: every rung down to the floor passes in both families and the next rung below it fails at least one
/// line, which is the control arm (a floor above a passing rung understates the trust, one at a failing rung
/// overstates it). The measured rung table is printed.
mod mass_ladder {
    use kernel::chart::mass_ratio::{axes_of, limits, limits_f32};
    use kernel::chart::{Chart, MassRatio};
    use kernel::decode::Decoded;
    use kernel::generated::links::Defaults;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::State;
    use kernel::regularisation::heggie::{self as hg, DEFAULT_TIME};
    use validation::az::{at, energy, positions, Quiet, Width};
    use validation::heggie::{hg_conditions, HgRecorder};
    use validation::negative_control;

    /// The held start the ladder runs on: body 2 at `(−½, 2)`, both small bodies circular.
    fn chart<P: Copy>(x: P, y: P, pos: [P; 2], one: P, zero: P) -> MassRatio<P> {
        MassRatio {
            pos,
            spin: [one, one],
            centre: [x, y],
            half: [zero, zero],
        }
    }

    /// One precision's rung: the decode and the march of the pixel `(x, y)`.
    struct Run {
        axes: [f64; 2],
        phase: f64,
        drift: f64,
        floored: u32,
        marching: bool,
    }

    fn state_of<R: Copy + Into<f64> + kernel::payload::PayloadReal>(d: &Decoded<R>) -> [f64; 15] {
        let mut v = [0.0; 15];
        for i in 0..3 {
            v[i] = d.ic.m[i].into();
            for c in 0..2 {
                v[3 + 2 * i + c] = d.ic.r[i][c].into();
                v[9 + 2 * i + c] = d.ic.p[i][c].into();
            }
        }
        v
    }

    /// The phase of body 1 about body 0, the angle of `r₁ − r₀`.
    fn angle(r: &[[f64; 2]; 3]) -> f64 {
        (r[1][1] - r[0][1]).atan2(r[1][0] - r[0][0])
    }

    fn march<R: Width + Copy>(s: State<R>, period: f64) -> (State<R>, u32, bool) {
        let mut params = hg_conditions::<R>(validation::az::FLOOR_ETA, period / 16.0, DEFAULT_TIME);
        params.delta_sync = at(period / 16.0);
        params.delta_ref = params.delta_sync;
        let mut watch = HgRecorder::default();
        let out = hg::march::<Rk4, R, Quiet, HgRecorder>(&s, 16, &params, &mut Quiet, &mut watch);
        (
            out.state,
            out.count.floored,
            out.count.end == kernel::regularisation::az::End::Marching,
        )
    }

    fn run<R>(d: &Decoded<R>, period: f64, phase0: f64) -> Run
    where
        R: Width + kernel::generated::links::LinkReal + kernel::payload::PayloadReal,
        R: Into<f64> + kernel::real::IeeeBits + Copy,
    {
        let s0 = State {
            m: d.ic.m,
            r: d.ic.r,
            p: d.ic.p,
        };
        let e0 = energy(&s0);
        let (end, floored, marching) = march::<R>(s0, period);
        // One period returns the angle to its start; the phase error is that wrapped difference.
        let advance = angle(&positions(&end)) - phase0;
        let turns = (advance / std::f64::consts::TAU).round();
        Run {
            axes: axes_of([d.ic.m[0].into(), d.ic.m[1].into(), d.ic.m[2].into()]),
            phase: advance - std::f64::consts::TAU * turns,
            drift: ((energy(&end) - e0) / e0).abs(),
            floored,
            marching,
        }
    }

    pub struct Rung {
        pub label: String,
        pub lines64: Vec<String>,
        pub lines32: Vec<String>,
        pub ulps: f64,
        pub phase64: f64,
        pub phase_gap: f64,
        pub drift64: f64,
        pub drift32: f64,
    }

    /// The rung `(x, y)` against the five lines; the failed lines are in `lines`.
    pub fn rung(label: &str, x: f64, y: f64) -> Rung {
        let (x32, y32) = (x as f32, y as f32);
        let c32 = chart(x32, y32, [-0.5f32, 2.0], 1.0f32, 0.0f32);
        let c64 = chart(f64::from(x32), f64::from(y32), [-0.5, 2.0], 1.0, 0.0);
        let d32 = c32.decode::<Defaults, f32>(0.5, 0.5);
        let d64 = c64.decode::<Defaults, f64>(0.5, 0.5);
        let (p32, p64) = (state_of(&d32), state_of(&d64));
        let ulps = p32
            .iter()
            .zip(&p64)
            .map(|(a, b)| (a - b).abs() / (f64::from(f32::EPSILON) * b.abs().max(1.0)))
            .fold(0.0, f64::max);
        let m: [f64; 3] = d64.ic.m;
        let d = ((d64.ic.r[1][0] - d64.ic.r[0][0]).powi(2)
            + (d64.ic.r[1][1] - d64.ic.r[0][1]).powi(2))
        .sqrt();
        let period = std::f64::consts::TAU * (d.powi(3) / (m[0] + m[1])).sqrt();
        let phase0 = angle(&d64.ic.r);
        let (r64, r32) = (
            run::<f64>(&d64, period, phase0),
            run::<f32>(&d32, period, phase0),
        );
        // Lines 1, the f32 half of 2, 3's f32 clause, 4's and 5's f32 reading are the f32 floor's; the rest the f64's.
        let (mut lines64, mut lines32) = (Vec::new(), Vec::new());
        if ulps > 256.0 {
            lines32.push(format!("1: decode f32 against f64 {ulps:.1} ulps"));
        }
        for (lines, name, r, eps) in [
            (&mut lines64, "f64", &r64, f64::EPSILON),
            (&mut lines32, "f32", &r32, f64::from(f32::EPSILON)),
        ] {
            let want = [x, y];
            let miss = r
                .axes
                .iter()
                .zip(want)
                .map(|(g, w)| (g - w).abs() / (64.0 * eps * w.abs().max(1.0)))
                .fold(0.0, f64::max);
            if miss > 1.0 {
                lines.push(format!(
                    "2: {name} axes read back {miss:.1} of their budget"
                ));
            }
            if !r.marching || r.floored != 0 {
                lines.push(format!(
                    "5: {name} march ended marching = {}, floored {}",
                    r.marching, r.floored
                ));
            }
        }
        let third = m[2] / m[0];
        let kepler = 1e-6 + 10.0 * third;
        if third <= 1e-2 && r64.phase.abs() > kepler {
            lines64.push(format!(
                "3: f64 phase {:.3e} against Kepler's {kepler:.1e}",
                r64.phase
            ));
        }
        let gap = (r32.phase - r64.phase).abs();
        if third <= 1e-2 && gap > 1e-4 {
            lines32.push(format!("3: f32 phase {gap:.3e} from f64's"));
        }
        if r64.drift > 1e-9 {
            lines64.push(format!("4: f64 energy drift {:.3e}", r64.drift));
        }
        if r32.drift > 1e-5 {
            lines32.push(format!("4: f32 energy drift {:.3e}", r32.drift));
        }
        Rung {
            label: label.to_owned(),
            lines64,
            lines32,
            ulps,
            phase64: r64.phase,
            phase_gap: gap,
            drift64: r64.drift,
            drift32: r32.drift,
        }
    }

    /// Every rung `k = 1..=8` of both families.
    pub fn ladder() -> Vec<(u32, Rung, Rung)> {
        (1..=8u32)
            .map(|k| {
                let k_f = f64::from(k);
                (
                    k,
                    rung("one small", -k_f, 0.0),
                    rung("both small", -k_f, -k_f),
                )
            })
            .collect()
    }

    /// The stated floor against the ladder: every rung down to `floor` passes and the next below fails.
    fn check_floor(
        ladder: &[(u32, Rung, Rung)],
        floor: f64,
        lines: fn(&Rung) -> &Vec<String>,
    ) -> Result<(), String> {
        let k_floor = (-floor).round() as u32;
        for (k, one, both) in ladder {
            for r in [one, both] {
                if *k <= k_floor && !lines(r).is_empty() {
                    return Err(format!(
                        "the stated floor 10^-{k_floor} fails at 10^-{k}, {}: {}",
                        r.label,
                        lines(r).join("; ")
                    ));
                }
            }
            if *k == k_floor + 1 && lines(one).is_empty() && lines(both).is_empty() {
                return Err(format!(
                    "the stated floor 10^-{k_floor} understates the trust: 10^-{k} passes every line"
                ));
            }
        }
        Ok(())
    }

    fn at_f64(r: &Rung) -> &Vec<String> {
        &r.lines64
    }

    fn at_f32(r: &Rung) -> &Vec<String> {
        &r.lines32
    }

    #[test]
    fn mass_ladder_floor() {
        let ladder = ladder();
        for (k, one, both) in &ladder {
            for r in [one, both] {
                eprintln!(
                    "mass_ladder 10^-{k} {:>10}: decode {:.1} ulps, f64 phase {:.2e}, f32-f64 phase {:.2e}, drift f64 {:.2e} f32 {:.2e}; {}",
                    r.label,
                    r.ulps,
                    r.phase64,
                    r.phase_gap,
                    r.drift64,
                    r.drift32,
                    [&r.lines64, &r.lines32]
                        .iter()
                        .map(|l| if l.is_empty() { "passes".to_owned() } else { l.join("; ") })
                        .collect::<Vec<_>>()
                        .join(" | f32: ")
                );
            }
        }
        check_floor(&ladder, limits()[0], at_f64).unwrap();
        check_floor(&ladder, limits_f32()[0], at_f32).unwrap();
    }

    negative_control!(
        mass_ladder_floor,
        "an f64 floor one decade past the measured one must fail",
        expected = "the stated floor",
        check_floor(&ladder(), limits()[0] - 1.0, at_f64).unwrap()
    );

    negative_control!(
        mass_ladder_floor_f32,
        "an f32 floor one decade past the measured one must fail",
        expected = "the stated floor",
        check_floor(&ladder(), limits_f32()[0] - 1.0, at_f32).unwrap()
    );
}
