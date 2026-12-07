//! Warps per axis and the pair maps (design `principia_chart_composition.md` § 4, § 5.1, § 12): `forward(inverse(x)) =
//! x` for each warp and each pair map, at f64 and f32; polar's period and its pole-crossing partner; the linear arm bit
//! for bit today's; a warp not offered on an energy-type axis refused. Every test is named `warps_and_pair_maps_…`, so
//! `cargo test -p kernel warps_and_pair_maps` runs them all, and each has its control.
//!
//! **The linear arm, bit for bit.** [`LINEAR_DIGESTS`] were recorded from the code before the warp word existed
//! (`PRINCIPIA_BLESS_WARP_DIGESTS=1` prints them): FNV-1a 64 over each probe's decoded state at f64 and f32, its
//! encode's chart coordinates, the `(z_μ1, α)` chart's uniform rows and a saved chart's words. The probe's `t` and the
//! ranges are not dyadic and `lo ≠ 0`, so a reordered linear expression, `lo·(1 − t) + hi·t`, moves a bit.

use kernel::chart::mixed::{Alpha, Beta, Mixed, PRhoX, ZQ1};
use kernel::chart::warp::{AxisWarp, WarpKind};
use kernel::chart::{Chart, Constraint, ValidationResult};
use kernel::decode::Ic;
use kernel::encode::by_kind::{ByKind, Coord};
use kernel::encode::encode;
use kernel::generated::links::Defaults;
use validation::negative_control;

/// The frozen controls: unequal masses, an interior configuration, nonzero momenta.
const FROZEN: [f64; 8] = [0.3, -0.4, 0.2, -0.5, 0.7, 0.1, 0.12, -0.08];

/// The probe's chart points: none dyadic, two past the unit square.
const PROBE: [(f64, f64); 6] = [
    (0.137, 0.291),
    (0.333, 0.777),
    (0.61, 0.05),
    (0.9071, 0.4429),
    (-0.21, 0.5),
    (0.4, 1.3),
];

/// FNV-1a 64.
#[derive(Clone, Copy)]
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn word(&mut self, w: u64) {
        for b in w.to_le_bytes() {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn f64(&mut self, x: f64) {
        self.word(x.to_bits());
    }
}

fn ic64(h: &mut Fnv, ic: &Ic<f64>) {
    for i in 0..3 {
        h.f64(ic.m[i]);
        for k in 0..2 {
            h.f64(ic.r[i][k]);
            h.f64(ic.p[i][k]);
        }
    }
}

fn coord(h: &mut Fnv, c: Coord<f64>) {
    match c {
        Coord::At(x) => h.f64(x),
        Coord::Annotation => h.word(1),
        Coord::Unplaced => h.word(2),
    }
}

fn validation(h: &mut Fnv, r: ValidationResult) {
    match r {
        ValidationResult::Valid => h.word(10),
        ValidationResult::Clamp { u, v, moved, .. } => {
            h.word(11);
            h.f64(u);
            h.f64(v);
            h.word(u64::from(moved[0]) | u64::from(moved[1]) << 1);
        }
        ValidationResult::Reject { failed } => {
            h.word(12);
            h.word(u64::from(failed == Constraint::AxisDomain));
        }
        _ => h.word(13),
    }
}

// ── Round trips: the criteria, written before the first run ─────────────────────────────────────────────────────────
//
// Each case draws its parameters and a point, and measures `forward(inverse(x)) − x` in units of the precision's
// epsilon times the case's scale. The criteria come from the rounding each formula does, not from a run:
//
// - linear, `t = (x − lo)/w`, `x′ = lo + w·t`, `w = hi − lo`: two roundings in `t`, two in `x′`, each at most
//   `eps·M`, `M = max(|lo|, |hi|)`: **`|x′ − x| ≤ 4·eps·M`**.
// - power, `s = (x − lo)/w`, `t = s^(1/γ)`, `x′ = lo + w·t^γ`: `s` to `2 eps`, each `pow` an ulp, `1/γ`'s rounding
//   `eps·|ln s|·s` (at most `eps/e` absolute), the `γ`-th power multiplying `t`'s relative error by `γ`; in `x` at most
//   `eps·(2M + w·s·(3 + γ) + 0.37·w)`, `w ≤ 2M`: **`|x′ − x| ≤ (10 + 2γ)·eps·M`**.
// - log, `t = ln(x/lo)/ln(hi/lo)`, `x′ = lo·(hi/lo)^t`: `x/lo` to `eps`, the two `ln`s and the division each a relative
//   `eps` on `t·ln(hi/lo)`, which `pow` turns into a relative error of the result times `|ln(x/lo)| ≤ |ln(hi/lo)|`:
//   **`|x′ − x| ≤ (4 + 4·|ln(hi/lo)|)·eps·|x|`**.
// - polar, `(a, b) → (r, ϕ) → (u, v) → (r′, ϕ′) → (a′, b′)`: `r` to a relative `eps` and back through the radius's
//   affine map (`4 eps·R`, `R = max(|r₀|, |r₁|)`), `ϕ` to an absolute `eps·Φ`, `Φ = max(|ϕ₀|, |ϕ₁|) + 2π`, the turn
//   into `[ϕ₀, ϕ₀ + 2π)` and the angle's affine map back (`4 eps·Φ`), `sin` and `cos` an ulp, the centre added (`eps·C`,
//   `C = max |c|`): **`‖(a′, b′) − (a, b)‖∞ ≤ 8·eps·(C + R·(1 + Φ))`**.
// - log-polar: polar's, with `ln(r/r₀)` and `r₀·e^τ` adding a relative `eps·(2 + |τ|)` to `r`, `T = max(|τ₀|, |τ₁|)`:
//   **`‖(a′, b′) − (a, b)‖∞ ≤ 8·eps·(C + R·(2 + Φ + T))`**, `R = r₀·e^{max τ}`.
// - affine: `(a, b)` itself, **bit for bit**.
// - polar's period and partner, `M(u, v + 2π/Δϕ)` and `M(partner(u, v))` against `M(u, v)`: the shifted `v` and the
//   partner's `−r` each a rounding at the shifted angle's scale, `sin` and `cos` taken at up to `Φ + π`:
//   **`‖Δ‖∞ ≤ 8·eps·(C + R·(2 + Φ + 2π))`**.
//
// The sample: [`DRAWS`] draws per case per precision, SplitMix64 from fixed seeds; the measured worst of each is
// printed (`--nocapture`) and reported on the pull request.

use kernel::chart::energy::{offered, Quantity as EnergyQuantity, Refused};
use kernel::chart::paired::{Affine, LogPolar, PairExtension, PairMap, Paired, Polar, Pole};
use kernel::chart::Float;
use kernel::real::Real;
use spirv_std::num_traits::FloatConst;
use validation::decode_f32_eps::SplitMix;
use validation::gauge::uniform;

/// Draws per case per precision.
const DRAWS: usize = 100_000;

/// The precision a case runs at.
trait Width: Real + Float + From<f32> + Into<f64> + core::fmt::Debug {
    const EPS: f64;
    fn of(x: f64) -> Self;
}

impl Width for f32 {
    const EPS: f64 = f32::EPSILON as f64;
    fn of(x: f64) -> f32 {
        x as f32
    }
}

impl Width for f64 {
    const EPS: f64 = f64::EPSILON;
    fn of(x: f64) -> f64 {
        x
    }
}

/// A named mutation of one inverse (§ 12: each fires on its own row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mutation {
    None,
    /// Linear: `(x − lo)/hi`, the width dropped.
    LinearOverHi,
    /// Power: `s^γ` for `s^(1/γ)`.
    PowerExponent,
    /// Log: `ln(x)/ln(hi/lo)`, `lo` dropped.
    LogDropsLo,
    /// Polar: `atan2(x, y)` for `atan2(y, x)`.
    PolarSwapped,
    /// Log-polar: `ln(r)` for `ln(r/r₀)`.
    LogPolarDropsR0,
    /// Affine: `(b, a)` for `(a, b)`.
    AffineSwapped,
}

/// The warp `w`'s inverse at `x` on `[lo, hi]`, the shipped one or its named mutation.
fn warp_inverse<R: Width>(w: AxisWarp<R>, range: [R; 2], x: R, m: Mutation) -> R {
    let [lo, hi] = range;
    match (w.kind, m) {
        (WarpKind::Linear, Mutation::LinearOverHi) => (x - lo) / hi,
        (WarpKind::Power, Mutation::PowerExponent) => ((x - lo) / (hi - lo)).power(w.gamma),
        (WarpKind::Log, Mutation::LogDropsLo) => x.logarithm() / (hi / lo).logarithm(),
        _ => w.position(range, x),
    }
}

/// The worst of one warp's round trip at `R` over [`DRAWS`], in units of its criterion; panics past 1.
fn warp_case<R: Width>(kind: WarpKind, seed: u64, m: Mutation) -> f64
where
    f64: From<R>,
{
    let mut rng = SplitMix::new(seed);
    let mut worst = 0.0f64;
    let mut worst_eps = 0.0f64;
    for _ in 0..DRAWS {
        let (lo, hi, gamma) = match kind {
            WarpKind::Log => {
                let lo = 10f64.powf(uniform(&mut rng, -3.0, 3.0));
                let mut hi = 10f64.powf(uniform(&mut rng, -3.0, 3.0));
                if (hi / lo).ln().abs() < 0.1 {
                    hi = lo * 2.0;
                }
                (lo, hi, 0.0)
            }
            _ => {
                let lo = uniform(&mut rng, -10.0, 10.0);
                let mut hi = uniform(&mut rng, -10.0, 10.0);
                if (hi - lo).abs() < 0.1 {
                    hi = lo + 1.0;
                }
                let mut g = uniform(&mut rng, 0.2, 5.0);
                if (g - 1.0).abs() < 0.05 {
                    g = 1.5;
                }
                (lo, hi, g)
            }
        };
        let range = [R::of(lo), R::of(hi)];
        let warp = match kind {
            WarpKind::Power => AxisWarp::power(R::of(gamma)).expect("γ > 0"),
            WarpKind::Log => AxisWarp::<R>::log(),
            _ => AxisWarp::<R>::linear(),
        };
        let s = R::of(uniform(&mut rng, 0.0, 1.0));
        // Off the forward's own grid: `lo + (hi − lo)·s` is a value the linear round trip returns exactly at f64.
        let x = range[0] * (R::one() - s) + range[1] * s;
        let back = warp.value(range, warp_inverse(warp, range, x, m));
        let e: f64 = (back - x).into().abs();
        let (lo, hi, x64): (f64, f64, f64) = (range[0].into(), range[1].into(), x.into());
        let big = lo.abs().max(hi.abs());
        let g: f64 = warp.gamma.into();
        let (bound, scale) = match kind {
            WarpKind::Power => ((10.0 + 2.0 * g) * R::EPS * big, R::EPS * big),
            WarpKind::Log => (
                (4.0 + 4.0 * (hi / lo).ln().abs()) * R::EPS * x64.abs(),
                R::EPS * x64.abs(),
            ),
            _ => (4.0 * R::EPS * big, R::EPS * big),
        };
        let ratio = if e.is_nan() { f64::INFINITY } else { e / bound };
        worst = worst.max(ratio);
        worst_eps = worst_eps.max(if e.is_nan() { f64::INFINITY } else { e / scale });
    }
    let under = if m == Mutation::None {
        String::new()
    } else {
        format!(", inverse mutated {m:?}")
    };
    println!(
        "{kind:?} at {}{under}: worst {worst:.3} of the criterion ({worst_eps:.2} eps of its scale)",
        core::any::type_name::<R>()
    );
    worst
}

fn check_warps(mutated: Mutation) {
    let cases = [
        (WarpKind::Linear, Mutation::LinearOverHi),
        (WarpKind::Power, Mutation::PowerExponent),
        (WarpKind::Log, Mutation::LogDropsLo),
    ];
    for (i, (kind, named)) in cases.into_iter().enumerate() {
        let m = if named == mutated {
            named
        } else {
            Mutation::None
        };
        let seed = 0x5741_5250 + i as u64;
        for worst in [
            warp_case::<f64>(kind, seed, m),
            warp_case::<f32>(kind, seed, m),
        ] {
            assert!(
                worst <= 1.0,
                "{kind:?}'s round trip off: {worst} of its criterion"
            );
        }
        // Each named mutation fires on its own warp (the shipped inverse being checked above).
        if mutated == Mutation::None {
            assert!(
                warp_case::<f64>(kind, seed, named) > 1.0,
                "{named:?} does not fire on {kind:?}"
            );
        }
    }
}

#[test]
fn warps_and_pair_maps_warp_round_trip() {
    check_warps(Mutation::None);
}

negative_control!(
    warps_and_pair_maps_warp_round_trip,
    "power's inverse mutated: s^γ for s^(1/γ)",
    expected = "round trip off",
    check_warps(Mutation::PowerExponent)
);

/// A pair-map case: the map and the scale of its criterion (the criteria above), at `R`.
struct PairCase<R> {
    name: &'static str,
    forward: Box<dyn Fn(R, R) -> [R; 2]>,
    inverse: Box<dyn Fn(R, R) -> [R; 2]>,
    bound: f64,
}

fn polar_draw(rng: &mut SplitMix, pole: Pole) -> Polar<f64> {
    let centre = [uniform(rng, -2.0, 2.0), uniform(rng, -2.0, 2.0)];
    let radius = match pole {
        Pole::Bounded => [uniform(rng, 0.0, 1.0), uniform(rng, 1.0, 3.0)],
        Pole::Crossing => [uniform(rng, -3.0, -0.5), uniform(rng, 0.5, 3.0)],
    };
    let p0 = uniform(rng, -core::f64::consts::PI, core::f64::consts::PI);
    let angle = [p0, p0 + uniform(rng, 0.5, core::f64::consts::TAU)];
    Polar {
        centre,
        radius,
        angle,
        pole,
    }
}

fn log_polar_draw(rng: &mut SplitMix) -> LogPolar<f64> {
    let p0 = uniform(rng, -core::f64::consts::PI, core::f64::consts::PI);
    LogPolar {
        centre: [uniform(rng, -2.0, 2.0), uniform(rng, -2.0, 2.0)],
        r0: uniform(rng, 0.1, 10.0),
        log_radius: [uniform(rng, -3.0, 0.0), uniform(rng, 0.5, 3.0)],
        angle: [p0, p0 + uniform(rng, 0.5, core::f64::consts::TAU)],
    }
}

fn polar_at<R: Width>(p: &Polar<f64>) -> Polar<R> {
    Polar {
        centre: p.centre.map(R::of),
        radius: p.radius.map(R::of),
        angle: p.angle.map(R::of),
        pole: p.pole,
    }
}

fn log_polar_at<R: Width>(p: &LogPolar<f64>) -> LogPolar<R> {
    LogPolar {
        centre: p.centre.map(R::of),
        r0: R::of(p.r0),
        log_radius: p.log_radius.map(R::of),
        angle: p.angle.map(R::of),
    }
}

fn max_abs(x: [f64; 2]) -> f64 {
    x[0].abs().max(x[1].abs())
}

/// `ϕ` in `[ϕ₀, ϕ₀ + 2π)` from `(x, y)` with the arguments swapped: polar's named mutation.
fn swapped_inverse<R: Width>(p: &Polar<R>, a: R, b: R) -> [R; 2] {
    let (x, y) = (a - p.centre[0], b - p.centre[1]);
    let r = x.hypotenuse(y);
    let tau = R::of(core::f64::consts::TAU);
    let phi = x.arctan2(y);
    let phi = phi - ((phi - p.angle[0]) / tau).floor() * tau;
    [
        (r - p.radius[0]) / (p.radius[1] - p.radius[0]),
        (phi - p.angle[0]) / (p.angle[1] - p.angle[0]),
    ]
}

/// A case of each map at `R`, drawn from `rng`, its inverse mutated where `m` names it.
fn pair_cases<R: Width + FloatConst>(rng: &mut SplitMix, m: Mutation) -> Vec<PairCase<R>>
where
    f64: From<R>,
{
    let eps = R::EPS;
    let mut out = Vec::new();
    for pole in [Pole::Bounded, Pole::Crossing] {
        let d = polar_draw(rng, pole);
        let p = polar_at::<R>(&d);
        let big_r = max_abs(d.radius);
        let phi = max_abs(d.angle) + core::f64::consts::TAU;
        out.push(PairCase {
            name: if pole == Pole::Bounded {
                "polar, bounded"
            } else {
                "polar, pole-crossing"
            },
            forward: Box::new(move |u, v| p.forward(u, v)),
            inverse: Box::new(move |a, b| {
                if m == Mutation::PolarSwapped {
                    swapped_inverse(&p, a, b)
                } else {
                    p.inverse(a, b)
                }
            }),
            bound: 8.0 * eps * (max_abs(d.centre) + big_r * (1.0 + phi)),
        });
    }
    let d = log_polar_draw(rng);
    let l = log_polar_at::<R>(&d);
    let big_r = d.r0 * d.log_radius[1].exp();
    let phi = max_abs(d.angle) + core::f64::consts::TAU;
    let t = max_abs(d.log_radius);
    out.push(PairCase {
        name: "log-polar",
        forward: Box::new(move |u, v| l.forward(u, v)),
        inverse: Box::new(move |a, b| {
            let [u, v] = l.inverse(a, b);
            if m == Mutation::LogPolarDropsR0 {
                let r = (a - l.centre[0]).hypotenuse(b - l.centre[1]);
                let tau = r.logarithm();
                [
                    (tau - l.log_radius[0]) / (l.log_radius[1] - l.log_radius[0]),
                    v,
                ]
            } else {
                [u, v]
            }
        }),
        bound: 8.0 * eps * (max_abs(d.centre) + big_r * (2.0 + phi + t)),
    });
    let affine = Affine::<R>::default();
    out.push(PairCase {
        name: "affine",
        forward: Box::new(move |u, v| affine.forward(u, v)),
        inverse: Box::new(move |a, b| {
            if m == Mutation::AffineSwapped {
                [b, a]
            } else {
                affine.inverse(a, b)
            }
        }),
        bound: 0.0,
    });
    out
}

/// The worst round trip of each pair map at `R` over [`DRAWS`] parameter draws, one point each, in units of its
/// criterion, by name.
fn pair_worst<R: Width + FloatConst>(seed: u64, m: Mutation) -> Vec<(&'static str, f64)>
where
    f64: From<R>,
{
    let mut rng = SplitMix::new(seed);
    let mut worst: Vec<(&'static str, f64, f64)> = Vec::new();
    for _ in 0..DRAWS {
        let (u, v) = (uniform(&mut rng, 0.0, 1.0), uniform(&mut rng, 0.0, 1.0));
        for case in pair_cases::<R>(&mut rng, m) {
            let [a, b] = (case.forward)(R::of(u), R::of(v));
            let [iu, iv] = (case.inverse)(a, b);
            let [a2, b2] = (case.forward)(iu, iv);
            let e = f64::from(a2 - a).abs().max(f64::from(b2 - b).abs());
            let ratio = if e.is_nan() {
                f64::INFINITY
            } else if case.bound == 0.0 {
                if a2.to_f64_bits() == a.to_f64_bits() && b2.to_f64_bits() == b.to_f64_bits() {
                    0.0
                } else {
                    f64::INFINITY
                }
            } else {
                e / case.bound
            };
            match worst.iter_mut().find(|w| w.0 == case.name) {
                Some(w) => {
                    w.1 = w.1.max(ratio);
                    w.2 = w.2.max(e / R::EPS);
                }
                None => worst.push((case.name, ratio, e / R::EPS)),
            }
        }
    }
    let under = if m == Mutation::None {
        String::new()
    } else {
        format!(", inverses mutated {m:?}")
    };
    for (name, ratio, eps) in &worst {
        println!(
            "{name} at {}{under}: worst {ratio:.3} of the criterion ({eps:.2} eps absolute)",
            core::any::type_name::<R>()
        );
    }
    worst.into_iter().map(|w| (w.0, w.1)).collect()
}

/// A value's bits, widened, for the affine case's bitwise comparison.
trait Bits {
    fn to_f64_bits(self) -> u64;
}
impl<R: Into<f64>> Bits for R {
    fn to_f64_bits(self) -> u64 {
        self.into().to_bits()
    }
}

fn check_pairs(mutated: Mutation) {
    let named = [
        ("polar, bounded", Mutation::PolarSwapped),
        ("polar, pole-crossing", Mutation::PolarSwapped),
        ("log-polar", Mutation::LogPolarDropsR0),
        ("affine", Mutation::AffineSwapped),
    ];
    let seed = 0x5041_4952;
    for (name, worst) in pair_worst::<f64>(seed, mutated)
        .into_iter()
        .chain(pair_worst::<f32>(seed, mutated))
    {
        assert!(
            worst <= 1.0,
            "{name}'s round trip off: {worst} of its criterion"
        );
    }
    if mutated == Mutation::None {
        for m in [
            Mutation::PolarSwapped,
            Mutation::LogPolarDropsR0,
            Mutation::AffineSwapped,
        ] {
            let fired = pair_worst::<f64>(seed, m);
            for (name, n) in named {
                if n == m {
                    let w = fired
                        .iter()
                        .find(|w| w.0 == name)
                        .expect("each case runs")
                        .1;
                    assert!(w > 1.0, "{m:?} does not fire on {name}");
                }
            }
        }
    }
}

#[test]
fn warps_and_pair_maps_pair_round_trip() {
    check_pairs(Mutation::None);
}

negative_control!(
    warps_and_pair_maps_pair_round_trip,
    "polar's inverse mutated: atan2's arguments swapped",
    expected = "round trip off",
    check_pairs(Mutation::PolarSwapped)
);

/// Polar's period and its pole-crossing partner at f64 and f32: `M(u, v + period)` and `M(partner(u, v))` are
/// `M(u, v)` within the criterion above; the declared extensions. `partner` is the shipped one, or, for the control,
/// `(−r, ϕ)` with the turn by `π` dropped.
fn check_period_partner(drop_turn: bool) {
    let mut rng = SplitMix::new(0x504f_4c45);
    let mut worst = [0.0f64; 2];
    for _ in 0..DRAWS {
        let d = polar_draw(&mut rng, Pole::Crossing);
        assert_eq!(
            d.extensions(),
            [PairExtension::PoleCrossing, PairExtension::Periodic]
        );
        assert_eq!(
            polar_draw(&mut rng, Pole::Bounded).extensions(),
            [PairExtension::Bounded, PairExtension::Periodic]
        );
        let (u, v) = (uniform(&mut rng, 0.0, 1.0), uniform(&mut rng, 0.0, 1.0));
        let [pu, pv] = if drop_turn {
            [d.partner(u, v)[0], v]
        } else {
            d.partner(u, v)
        };
        let shifted = v + d.v_period();
        for (i, eps) in [f64::EPSILON, f32::EPSILON as f64].into_iter().enumerate() {
            let bound = 8.0
                * eps
                * (max_abs(d.centre)
                    + max_abs(d.radius) * (2.0 + max_abs(d.angle) + 2.0 * core::f64::consts::TAU));
            let e = |x: [f64; 2], y: [f64; 2]| (x[0] - y[0]).abs().max((x[1] - y[1]).abs());
            let (at, period, partner) = if i == 0 {
                (d.forward(u, v), d.forward(u, shifted), d.forward(pu, pv))
            } else {
                let p = polar_at::<f32>(&d);
                let w = |x: [f32; 2]| x.map(f64::from);
                (
                    w(p.forward(u as f32, v as f32)),
                    w(p.forward(u as f32, shifted as f32)),
                    w(p.forward(pu as f32, pv as f32)),
                )
            };
            worst[i] = worst[i]
                .max(e(period, at) / bound)
                .max(e(partner, at) / bound);
        }
    }
    println!(
        "polar's period and partner: worst {:.3} at f64, {:.3} at f32 of the criterion",
        worst[0], worst[1]
    );
    for w in worst {
        assert!(
            w <= 1.0,
            "polar's period or partner is not the same point: {w} of the criterion"
        );
    }
}

#[test]
fn warps_and_pair_maps_period_partner() {
    check_period_partner(false);
}

negative_control!(
    warps_and_pair_maps_period_partner,
    "the partner without its turn by π",
    expected = "not the same point",
    check_period_partner(true)
);

/// Power and log refused on every energy-type quantity by name, linear offered on every quantity with a warp written;
/// `accept` is the rule checked, the shipped [`offered`] or, for the control, one that reads only whether a warp is
/// written.
fn check_offered(accept: fn(EnergyQuantity, WarpKind) -> Result<(), Refused>) {
    for q in EnergyQuantity::ALL {
        for kind in [WarpKind::Linear, WarpKind::Power, WarpKind::Log] {
            let got = accept(q, kind);
            let want = if q == EnergyQuantity::PE {
                Err(Refused::NoWarpWritten(q))
            } else if kind != WarpKind::Linear && q.energy_type() {
                Err(Refused::WarpNotOffered(q, kind))
            } else {
                Ok(())
            };
            assert_eq!(
                got, want,
                "{kind:?} on {q:?}: accepted on an energy-type axis or refused wrongly"
            );
        }
    }
    // A warp's own domain: log on a range not positive, and power at γ ≤ 0, have no chart.
    let chart = Mixed::<ZQ1, Beta, f64>::new(FROZEN, [-1.0, 1.0], [0.4, 2.6]);
    assert!(chart
        .with_warps(AxisWarp::log(), AxisWarp::linear())
        .is_none());
    assert!(chart
        .with_warps(AxisWarp::linear(), AxisWarp::log())
        .is_some());
    assert!(AxisWarp::power(0.0f64).is_none() && AxisWarp::power(-1.0f64).is_none());
    assert!(AxisWarp::power(f64::NAN).is_none() && AxisWarp::power(2.0f64).is_some());
}

#[test]
fn warps_and_pair_maps_energy_refused() {
    check_offered(offered);
}

negative_control!(
    warps_and_pair_maps_energy_refused,
    "the rule reading only whether a warp is written: power accepted on E",
    expected = "accepted on an energy-type axis",
    check_offered(|q, _| kernel::chart::energy::written(q))
);

/// A pair map one ulp off the identity in `u`, the affine arm's control.
#[cfg(feature = "controls")]
#[derive(Clone, Copy)]
struct OneUlp;

#[cfg(feature = "controls")]
impl PairMap for OneUlp {
    type Param = f64;
    fn name(&self) -> &'static str {
        "one ulp"
    }
    fn extensions(&self) -> [PairExtension; 2] {
        [PairExtension::Affine; 2]
    }
    fn forward<R: Real + Float + From<f64>>(&self, u: R, v: R) -> [R; 2] {
        [u + u * R::epsilon(), v]
    }
    fn inverse<R: Real + Float + From<f64>>(&self, a: R, b: R) -> [R; 2] {
        [a, b]
    }
    fn area<R: Real + Float + From<f64>>(&self, _u: R, _v: R) -> R {
        R::one()
    }
    fn bound(&self, u: f64, v: f64) -> [f64; 2] {
        [u, v]
    }
}

/// `Paired<C, M>` decodes, validates and encodes as the chart itself, bit for bit, over [`PROBE`].
fn check_affine_bitwise<M: PairMap<Param = f64>>(pair: M) {
    let chart = Mixed::<Alpha, PRhoX, f64>::new(FROZEN, [0.31, 1.23], [-0.83, 0.91]);
    let paired = Paired::new(chart, pair);
    for &(u, v) in &PROBE {
        let (mut a, mut b) = (Fnv::new(), Fnv::new());
        ic64(&mut a, &Chart::decode::<Defaults, f64>(&chart, u, v).ic);
        ic64(&mut b, &Chart::decode::<Defaults, f64>(&paired, u, v).ic);
        validation(&mut a, chart.validate(u, v));
        validation(&mut b, paired.validate(u, v));
        let e = encode::<Defaults, f64>(&Chart::decode::<Defaults, f64>(&chart, u, v).ic);
        for (x, y) in ByKind::coords::<Defaults, f64>(&chart, &e)
            .into_iter()
            .zip(ByKind::coords::<Defaults, f64>(&paired, &e))
        {
            coord(&mut a, x);
            coord(&mut b, y);
        }
        assert_eq!(
            a.0, b.0,
            "the affine pair map is not the chart's own at ({u}, {v})"
        );
    }
}

#[test]
fn warps_and_pair_maps_affine_bitwise() {
    check_affine_bitwise(Affine::<f64>::default());
}

negative_control!(
    warps_and_pair_maps_affine_bitwise,
    "a pair map one ulp off the identity",
    expected = "not the chart's own",
    check_affine_bitwise(OneUlp)
);

/// The warped mass ratio's range over drawn slices and asks, past the seed file's fixed grid
/// (chart_reference §2.1: "Warped, `q(t) = q₀·(q₁/q₀)^t`, geometric, over `[q₀, q₁]`: the part of the asked range the
/// link realises at `m_c` and at its active parameters. A chart decoded at `f32` holds `m_c` narrowed to `f32` [...] so
/// the range is the part realised at `m_c` both as held and as narrowed, and where those share no ratio [...] the chart
/// is not offered"). Written from that paragraph, with the realised set scanned by an oracle of the test's own; each
/// test has its negative control.
/// Drawn: mass controls uniform on `[−12, 12]²` (a third of them on `[−7, −4]²`, where a held mass lies near 1), every
/// ordered body pair, under `softmax_tanh` at `μ_max` drawn over its allowed range and under `stick_breaking`. Asks, for
/// each slice: a sliver about one scanned realised ratio, 0.002 wide in `ln q`; a range holding one end of the scanned
/// realised part; the ends `0` and `1e300`.
///
/// - `any_ask_offered`: an ask holding any ratio the oracle finds realised, at the held `m_c` and at it narrowed, is
///   offered, and its range holds each such ratio and stays in the ask, whatever the ask's width and the interval's.
///   Control: a build that gives up on an unrealised centre.
/// - `any_ask_every_row`: every chart offered holds on each of 65 rows, at `f64` and narrowed to `f32`: the row
///   validates, the decoded masses are positive, finite and sum to 1 at the chart's own precision, and the `f64` masses
///   are §2.1's at the held `m_c` to within `ε_μ`, relative. Control: a range past the realised part's ends.
/// - `any_ask_saturated_link`: the same every-row check on controls past the links' saturation, `±20`, `±40`, `±100`
///   and `±1000`, where a held mass can round to 1 and its two small masses to 0: a zero mass is no system, §2.1's
///   masses being positive. Control: a range past the realised part's ends.
///
/// **Values.** `ε_μ` is the register's link clamp (§2.1, reused as the round trip's tolerance); `ε_μ/4` is this file's
/// margin for "well inside"; `0.02` in `ln q` and `±30` are the oracle's scan: step, and reach past any ratio a link at
/// its allowed parameters realises. Every slice, range and seed is test data. The sum at `f32` is held to `ε_μ`, the
/// link's own clamp.
mod ratio_range_over_asks {
    use kernel::chart::energy::Mapping;
    use kernel::chart::mixed::ZBeta;
    use kernel::chart::physical::MixedMassRatio;
    use kernel::chart::{Chart, ValidationResult};
    use kernel::generated::constants::ChartConstants;
    use kernel::generated::links::{
        Defaults, Link, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    use validation::{negative_control, tunables};

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    type Ratio<S> = MixedMassRatio<ZBeta, S, f64>;

    const PAIRS: [[u32; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];
    /// Slices drawn per link and parameter.
    const DRAWS: u32 = 240;

    fn eps_mu() -> f64 {
        <f64 as ChartConstants>::EPS_MU
    }

    /// A small generator of the test's own, so a failure names its draw.
    struct Draw(u64);

    impl Draw {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1_u64 << 53) as f64
        }

        fn on(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.next()
        }
    }

    fn slice(z6: f64, z7: f64) -> [f64; 8] {
        [0.2, -0.3, 0.1, 0.15, -0.05, 0.25, z6, z7]
    }

    /// §2.1's masses for the ratio `q` at the held `m_c`.
    fn masses(pair: [u32; 2], held: f64, q: f64) -> [f64; 3] {
        let m_a = (1.0 - held) / (1.0 + q);
        let mut m = [held; 3];
        m[pair[0] as usize] = m_a;
        m[pair[1] as usize] = q * m_a;
        m
    }

    /// §2.1's round trip at `q` and this held mass, each mass and the ratio to within `eps`, relative. Every mass must be
    /// positive: a comparison, so a NaN fails it.
    fn trip<S: Selection>(
        pair: [u32; 2],
        held: f64,
        q: f64,
        eps: f64,
        p: &LinkParams<f64>,
    ) -> bool {
        let m = masses(pair, held, q);
        let back = <S::MassLink as Link<2, 3>>::forward_at(
            <S::MassLink as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        let ratio = back[pair[1] as usize] / back[pair[0] as usize];
        m.iter().all(|&m| m > 0.0)
            && back.iter().zip(m).all(|(&x, m)| (x - m).abs() <= eps * m)
            && (ratio - q).abs() <= eps * q
    }

    /// The oracle: realised well inside `ε_μ` at the held mass and at it narrowed.
    fn realised<S: Selection>(pair: [u32; 2], held: f64, q: f64, p: &LinkParams<f64>) -> bool {
        let eps = 0.25 * eps_mu();
        trip::<S>(pair, held, q, eps, p) && trip::<S>(pair, f64::from(held as f32), q, eps, p)
    }

    /// Every scanned ratio the oracle finds realised, in `ln q` order.
    fn found<S: Selection>(pair: [u32; 2], held: f64, p: &LinkParams<f64>) -> Vec<f64> {
        (0..=3000)
            .map(|i| (-30.0 + 0.02 * f64::from(i)).exp())
            .filter(|&q| realised::<S>(pair, held, q, p))
            .collect()
    }

    /// How a check gets its chart.
    #[derive(Clone, Copy)]
    struct Build {
        /// Refused where the centre is not realised.
        give_up: bool,
        /// The range's ends scaled by these, drawn linearly.
        ends: Option<[f64; 2]>,
    }

    /// The chart's own build.
    const CHART: Build = Build {
        give_up: false,
        ends: None,
    };

    fn build<S: Selection>(
        how: Build,
        z: [f64; 8],
        pair: [u32; 2],
        asked: [f64; 2],
        p: &LinkParams<f64>,
    ) -> Option<Ratio<S>> {
        let new = |range, mapping| Ratio::<S>::new(z, [-1.0, 1.0], range, pair, mapping, p);
        let chart = new(asked, Mapping::Warped)?;
        if how.give_up {
            let m = <S::MassLink as Link<2, 3>>::forward_at([z[6], z[7]], p);
            let centre = m[pair[1] as usize] / m[pair[0] as usize];
            if !trip::<S>(pair, chart.held, centre, 0.5 * eps_mu(), p) {
                return None;
            }
        }
        match how.ends {
            Some([a, b]) => new([a * chart.ratio[0], b * chart.ratio[1]], Mapping::Linear),
            None => Some(chart),
        }
    }

    /// The asks that hold some of `seen`, the scan's realised ratios, ascending.
    fn holding(seen: &[f64], d: &mut Draw) -> Vec<[f64; 2]> {
        let (first, last) = (seen[0], seen[seen.len() - 1]);
        let some = seen[(d.next() * seen.len() as f64) as usize % seen.len()];
        vec![
            [some * (-0.001_f64).exp(), some * 0.001_f64.exp()],
            [first * d.on(1e-20, 0.5), first * 1.0001],
            [last * 0.9999, last * d.on(2.0, 1e20)],
            [0.0, some],
            [some, 1.0e300],
            [0.0, 1.0e300],
            [first * 1e-10, last * 1e10],
        ]
    }

    /// `f` at each drawn slice of link `S` with its held mass and realised scan.
    fn drawn<S: Selection>(
        p: &LinkParams<f64>,
        seed: u64,
        mut f: impl FnMut([f64; 8], [u32; 2], f64, &[f64], &mut Draw),
    ) {
        let mut d = Draw(seed);
        for i in 0..DRAWS {
            let z = if i % 3 == 0 {
                slice(d.on(-7.0, -4.0), d.on(-7.0, -4.0))
            } else {
                slice(d.on(-12.0, 12.0), d.on(-12.0, 12.0))
            };
            let pair = PAIRS[i as usize % PAIRS.len()];
            let held = Ratio::<S>::new(z, [-1.0, 1.0], [1.0, 2.0], pair, Mapping::Linear, p)
                .expect("a linear chart")
                .held;
            let seen = found::<S>(pair, held, p);
            f(z, pair, held, &seen, &mut d);
        }
    }

    fn params(seed: u64) -> Vec<LinkParams<f64>> {
        let mu = tunables()
            .iter()
            .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
            .expect("μ_max's allowed range");
        let mut d = Draw(seed);
        let mut drawn: Vec<f64> = (0..3).map(|_| d.on(mu.lo, mu.hi)).collect();
        drawn.extend([mu.lo, mu.hi]);
        drawn
            .into_iter()
            .map(|mu_max| LinkParams {
                mu_max,
                ..LinkParams::DEFAULT
            })
            .collect()
    }

    fn offered_arm<S: Selection>(how: Build, p: &LinkParams<f64>, seed: u64) -> usize {
        let mut tried = 0;
        drawn::<S>(p, seed, |z, pair, _, seen, d| {
            if seen.is_empty() {
                return;
            }
            for asked in holding(seen, d) {
                let inside = || seen.iter().filter(|&&q| asked[0] <= q && q <= asked[1]);
                if inside().next().is_none() {
                    continue;
                }
                tried += 1;
                let at = format!(
                    "μ_max {}, z ({}, {}), bodies {pair:?}, asked {asked:?}",
                    p.mu_max, z[6], z[7]
                );
                let chart = build::<S>(how, z, pair, asked, p)
                    .unwrap_or_else(|| panic!("{at}: refused, though the scan finds it realised"));
                let [q0, q1] = chart.ratio;
                assert!(
                    asked[0] <= q0 && q1 <= asked[1],
                    "{at}: [{q0}, {q1}] leaves the ask"
                );
                for &q in inside() {
                    assert!(
                        q0 <= q && q <= q1,
                        "{at}: the realised q = {q} is outside [{q0}, {q1}]"
                    );
                }
            }
        });
        tried
    }

    fn check_offered(how: Build) {
        let mut tried = offered_arm::<Stick>(how, &LinkParams::DEFAULT, 0x9E37_79B9_7F4A_7C15);
        for p in params(0x0123_4567_89AB_CDEF) {
            tried += offered_arm::<Defaults>(how, &p, 0xC2B2_AE3D_27D4_EB4F);
        }
        assert!(tried >= 1000, "only {tried} asks tried");
    }

    #[test]
    fn any_ask_offered() {
        check_offered(CHART);
    }

    negative_control!(
    any_ask_offered,
    "a build that gives up on an unrealised centre refuses asks the link realises, so it must fail",
    expected = "refused, though the scan",
    check_offered(Build {
        give_up: true,
        ends: None
    })
);

    /// Each row of `chart` at the link `S`: validated, at `f64` and narrowed, and its masses a system of the slice.
    fn rows<S: Selection>(chart: &Ratio<S>, at: &str, p: &LinkParams<f64>) {
        let pair = chart.bodies;
        let narrowed = chart.with_params(|x| x as f32);
        let thin = LinkParams {
            mu_max: p.mu_max as f32,
            q_max: p.q_max as f32,
        };
        for j in 0..=64 {
            let v = f64::from(j) / 64.0;
            let q = chart.ratio_at::<f64>(v);
            let got = chart.decode_params::<S, f64>(0.5, v, p).ic.m;
            let want = masses(pair, chart.held, q);
            assert!(
            chart.validate_params(0.5, v, p) == ValidationResult::Valid
                && want.iter().all(|&m| m > 0.0)
                && got
                    .iter()
                    .zip(want)
                    .all(|(&g, w)| (g - w).abs() <= eps_mu() * w),
            "{at}: at f64 the row {v}, q = {q}, is no system of the slice: {got:?} against {want:?}"
        );
            assert!(
                narrowed.validate_params(0.5, v, p) == ValidationResult::Valid,
                "{at}: at f32 the row {v} does not validate"
            );
            let wide = narrowed.decode_params::<S, f32>(0.5, v as f32, &thin).ic.m;
            let sum: f64 = wide.iter().map(|&m| f64::from(m)).sum();
            assert!(
                wide.iter().all(|&m| m.is_finite() && m > 0.0) && (sum - 1.0).abs() <= eps_mu(),
                "{at}: at f32 the row {v} decodes the masses {wide:?}"
            );
        }
    }

    fn row_arm<S: Selection>(how: Build, p: &LinkParams<f64>, seed: u64) -> usize {
        let mut charts = 0;
        drawn::<S>(p, seed, |z, pair, _, seen, d| {
            if seen.is_empty() {
                return;
            }
            for asked in holding(seen, d) {
                let at = format!(
                    "μ_max {}, z ({}, {}), bodies {pair:?}, asked {asked:?}",
                    p.mu_max, z[6], z[7]
                );
                if let Some(chart) = build::<S>(how, z, pair, asked, p) {
                    rows(&chart, &at, p);
                    charts += 1;
                }
            }
        });
        charts
    }

    fn check_rows(how: Build) {
        let mut charts = row_arm::<Stick>(how, &LinkParams::DEFAULT, 0xDEAD_BEEF_0BAD_F00D);
        for p in params(0xFEED_FACE_CAFE_BEEF) {
            charts += row_arm::<Defaults>(how, &p, 0x0F1E_2D3C_4B5A_6978);
        }
        assert!(charts >= 1000, "only {charts} charts drawn");
    }

    #[test]
    fn any_ask_every_row() {
        check_rows(CHART);
    }

    negative_control!(
    any_ask_every_row,
    "a range past the realised part's ends draws ratios the link does not realise, so it must fail",
    expected = "is no system of the slice",
    check_rows(Build {
        give_up: false,
        ends: Some([0.9, 1.1])
    })
);

    /// Each chart's rows at the extreme controls.
    fn saturated_arm<S: Selection>(how: Build, p: &LinkParams<f64>) -> usize {
        const EXTREME: [f64; 11] = [
            -1000.0, -100.0, -40.0, -20.0, -12.0, 0.0, 12.0, 20.0, 40.0, 100.0, 1000.0,
        ];
        let mut charts = 0;
        for z6 in EXTREME {
            for z7 in EXTREME {
                for pair in PAIRS {
                    for asked in [
                        [0.0, 1.0e300],
                        [1.0e-3, 1.0e3],
                        [1.0e-30, 1.0],
                        [1.0, 1.0e30],
                    ] {
                        let at = format!(
                            "μ_max {}, z ({z6}, {z7}), bodies {pair:?}, asked {asked:?}",
                            p.mu_max
                        );
                        if let Some(chart) = build::<S>(how, slice(z6, z7), pair, asked, p) {
                            rows(&chart, &at, p);
                            charts += 1;
                        }
                    }
                }
            }
        }
        charts
    }

    fn check_saturated(how: Build) {
        let mut charts = saturated_arm::<Stick>(how, &LinkParams::DEFAULT);
        for p in params(0x1357_9BDF_0246_8ACE) {
            charts += saturated_arm::<Defaults>(how, &p);
        }
        assert!(charts > 0, "no chart drawn");
    }

    #[test]
    fn any_ask_saturated_link() {
        check_saturated(CHART);
    }

    negative_control!(
    any_ask_saturated_link,
    "a range past the realised part's ends draws ratios the link does not realise, so it must fail",
    expected = "is no system of the slice",
    check_saturated(Build {
        give_up: false,
        ends: Some([0.9, 1.1])
    })
);
}

/// Realised mass ratios: a mass ratio is realised only with the third body's mass at its held value
/// (chart_reference §2.1: "A ratio is realised when the link's inverse followed by its forward returns
/// its masses `(m_a, m_b, m_c)`, `m_c` at its held value, each to within `ε_μ`, relative"). Written from that
/// paragraph, not from the implementation; each test has its negative control.
///
/// The slices are a grid of mass controls `{−3, −1, 0, 1, 3}²` beside a fixed `z_β` slice, every ordered body pair,
/// under `softmax_tanh` at both ends of `μ_max`'s allowed range (`validation::tunables`) and at its default, and under
/// `stick_breaking`. On some of them the logit that sets `m_c` saturates before the ratio's does (for `softmax_tanh`
/// and bodies `(0, 1)`, `ln(m₂/m₀) = ln(m_c·(1 + q)/(1 − m_c))` reaches the clamp before `ln q` does when `m_c > ½`),
/// so the round trip keeps the ratio and moves `m_c`; the controls show the grid contains such slices.
///
/// - `held_realised_implies_held`: on a grid of `q = 10^{k/50}`, `k ∈ [−300, 300]`, every `q` that
///   [`MixedMassRatio::realised`] accepts round-trips to `m_c` at the held value, and the ratio `q`, to within `ε_μ`.
///   Control: the ratio-only round trip, blind to `m_c`, in `realised`'s place.
/// - `held_realised_each_mass`: on that grid, every `q` it accepts returns each of `(m_a, m_b, m_c)` to within
///   `ε_μ`, relative. Control: the round trip that reads the ratio and `m_c` but not the two swept masses, which a slice
///   with `m_c` near 1 fools: the ratio and `m_c` hold while `m_a` sits on the link's floor.
/// - `held_realised_not_over_refused`: on that grid, every `q` whose ratio and every mass come back inside `ε_μ/16`
///   is accepted. Control: `realised` narrowed to `q ≥ 1`.
/// - `held_warped_every_pixel`: every pixel of the warped chart validates and decodes `m_c` at the held value and
///   the ratio `q(t)`. Control: the range a ratio-only realisation would give, drawn over the same pixels.
/// - `held_linear_refuses`: on the linear option over the asked range, every pixel that validates decodes `m_c` at
///   the held value and the ratio `q(t)`. Control: the pixels gated by the ratio's round trip alone.
///
/// **Values.** `ε_μ` is the register's link clamp (§2.1, reused as the round trip's tolerance); `ε_μ/16` is this
/// file's margin for "well inside". Every slice, range and grid here is test data.
mod realised_ratios {
    use kernel::chart::energy::Mapping;
    use kernel::chart::mixed::ZBeta;
    use kernel::chart::physical::MixedMassRatio;
    use kernel::chart::{Chart, ValidationResult};
    use kernel::generated::constants::ChartConstants;
    use kernel::generated::links::{
        Defaults, Link, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    use validation::{negative_control, tunables};

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    fn eps_mu() -> f64 {
        <f64 as ChartConstants>::EPS_MU
    }

    /// The ordered body pairs `(a, b)`, `q = m_b/m_a`.
    const PAIRS: [[u32; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];
    /// The mass controls of each slice, per coordinate.
    const MASS: [f64; 5] = [-3.0, -1.0, 0.0, 1.0, 3.0];
    /// The asked ranges.
    const ASKED: [[f64; 2]; 2] = [[0.05, 20.0], [1e-4, 1e4]];

    /// The slice centre with the mass controls `(z6, z7)`.
    fn slice(z6: f64, z7: f64) -> [f64; 8] {
        [0.2, -0.3, 0.1, 0.15, -0.05, 0.25, z6, z7]
    }

    /// The `softmax_tanh` parameter sets: `μ_max` at its allowed range's ends and at its default.
    fn softmax_params() -> Vec<LinkParams<f64>> {
        let mu = tunables()
            .iter()
            .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
            .expect("μ_max's allowed range");
        [mu.lo, LinkParams::DEFAULT.mu_max, mu.hi]
            .into_iter()
            .map(|mu_max| LinkParams {
                mu_max,
                ..LinkParams::DEFAULT
            })
            .collect()
    }

    /// §2.1's masses for the ratio `q` at the held `m_c`: `m_a = (1 − m_c)/(1 + q)`, `m_b = q·m_a`, `m_c` the held.
    fn masses(pair: [u32; 2], held: f64, q: f64) -> [f64; 3] {
        let m_a = (1.0 - held) / (1.0 + q);
        let mut m = [held; 3];
        m[pair[0] as usize] = m_a;
        m[pair[1] as usize] = q * m_a;
        m
    }

    fn third(pair: [u32; 2]) -> usize {
        (3 - pair[0] - pair[1]) as usize
    }

    /// The round trip's errors at `q`.
    struct Trip {
        /// The ratio's, relative.
        ratio: f64,
        /// `m_c`'s, relative to the held value.
        m_c: f64,
        /// The sum's.
        sum: f64,
        /// The largest of the three masses' (`m_c`'s among them), relative; `NaN` if any is.
        worst: f64,
        /// Whether every mass came back positive.
        positive: bool,
    }

    /// The round trip's errors at `q`.
    fn round_trip<S: Selection>(pair: [u32; 2], held: f64, q: f64, p: &LinkParams<f64>) -> Trip {
        let m = masses(pair, held, q);
        let back = <S::MassLink as Link<2, 3>>::forward_at(
            <S::MassLink as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        let ratio = back[pair[1] as usize] / back[pair[0] as usize];
        Trip {
            ratio: (ratio - q).abs() / q,
            m_c: (back[third(pair)] - held).abs() / held,
            sum: (back.iter().sum::<f64>() - 1.0).abs(),
            worst: back
                .iter()
                .zip(m)
                .map(|(&x, m)| (x - m).abs() / m)
                .fold(0.0, |w: f64, e| if e > w || e.is_nan() { e } else { w }),
            positive: back.iter().all(|&x| x > 0.0),
        }
    }

    /// The ratio-only realisation, blind to `m_c` (the controls' predicate).
    fn ratio_only<S: Selection>(
        pair: [u32; 2],
        held: f64,
        q: f64,
        eps: f64,
        p: &LinkParams<f64>,
    ) -> bool {
        if !(q.is_finite() && q > 0.0) {
            return false;
        }
        let t = round_trip::<S>(pair, held, q, p);
        t.positive && t.ratio <= eps && t.sum <= eps
    }

    /// Every `(slice, pair, p)` under `S`, with the linear chart over `[0.05, 20]` (for its `held`).
    fn each<S: Selection>(p: &LinkParams<f64>, mut f: impl FnMut([f64; 8], [u32; 2], f64)) {
        for z6 in MASS {
            for z7 in MASS {
                for pair in PAIRS {
                    let z = slice(z6, z7);
                    let chart = MixedMassRatio::<ZBeta, S, f64>::new(
                        z,
                        [-1.0, 1.0],
                        [0.05, 20.0],
                        pair,
                        Mapping::Linear,
                        p,
                    )
                    .expect("a linear chart");
                    f(z, pair, chart.held);
                }
            }
        }
    }

    // ── realised(q) means m_c at the held value ─────────────────────────────────────────────────────────────────────────

    /// What a check takes in `realised`'s place: from `realised`'s answer, `q` and the round trip, whether `q` is accepted.
    type Gate = fn(bool, f64, &Trip) -> bool;

    /// `realised` itself.
    const REALISED: Gate = |yes, _, _| yes;

    /// One point of the grid, with its gate's answer.
    struct Point {
        link: &'static str,
        mu_max: f64,
        z: [f64; 8],
        pair: [u32; 2],
        held: f64,
        q: f64,
        yes: bool,
        trip: Trip,
    }

    impl Point {
        /// The slice, for a failure's message.
        fn at(&self) -> String {
            format!(
                "{} at μ_max = {}, mass controls ({}, {}), bodies {:?}",
                self.link, self.mu_max, self.z[6], self.z[7], self.pair
            )
        }
    }

    fn walk_arm<S: Selection>(
        link: &'static str,
        p: &LinkParams<f64>,
        gate: Gate,
        f: &mut impl FnMut(&Point),
    ) {
        each::<S>(p, |z, pair, held| {
            let chart = MixedMassRatio::<ZBeta, S, f64>::new(
                z,
                [-1.0, 1.0],
                [0.05, 20.0],
                pair,
                Mapping::Linear,
                p,
            )
            .expect("a linear chart");
            for k in -300..=300 {
                let q = 10f64.powf(f64::from(k) / 50.0);
                let trip = round_trip::<S>(pair, held, q, p);
                f(&Point {
                    link,
                    mu_max: p.mu_max,
                    z,
                    pair,
                    held,
                    q,
                    yes: gate(chart.realised(q, p), q, &trip),
                    trip,
                });
            }
        });
    }

    /// `f` at every grid point of every slice, under each link and parameter set.
    fn walk(gate: Gate, mut f: impl FnMut(&Point)) {
        for p in softmax_params() {
            walk_arm::<Defaults>("softmax_tanh", &p, gate, &mut f);
        }
        walk_arm::<Stick>("stick_breaking", &LinkParams::DEFAULT, gate, &mut f);
    }

    fn check_realised(gate: Gate) {
        let eps = eps_mu();
        let mut accepted = 0;
        walk(gate, |pt| {
            if pt.yes {
                accepted += 1;
                let t = &pt.trip;
                assert!(
                t.positive && t.ratio <= eps && t.sum <= eps && t.m_c <= eps,
                "{}: realised q = {}, but its round trip moves m_c off the held {} by {} relative (ratio error {})",
                pt.at(),
                pt.q,
                pt.held,
                t.m_c,
                t.ratio
            );
            }
        });
        assert!(accepted > 0, "no ratio realised anywhere");
    }

    #[test]
    fn held_realised_implies_held() {
        check_realised(REALISED);
    }

    negative_control!(
    held_realised_implies_held,
    "the ratio-only round trip in realised's place accepts ratios past the m_c logit's clamp, so it must fail",
    expected = "but its round trip moves m_c off the held",
    check_realised(|_, _, t| t.positive && t.ratio <= eps_mu() && t.sum <= eps_mu())
);

    fn check_each_mass(gate: Gate) {
        let eps = eps_mu();
        let mut accepted = 0;
        walk(gate, |pt| {
            if pt.yes {
                accepted += 1;
                assert!(
                pt.trip.worst <= eps,
                "{}: realised q = {}, but its round trip moves a mass by {} relative (m_c by {}, the ratio by {})",
                pt.at(),
                pt.q,
                pt.trip.worst,
                pt.trip.m_c,
                pt.trip.ratio
            );
            }
        });
        assert!(accepted > 0, "no ratio realised anywhere");
    }

    #[test]
    fn held_realised_each_mass() {
        check_each_mass(REALISED);
    }

    negative_control!(
    held_realised_each_mass,
    "the round trip that reads the ratio and m_c but not the swept masses accepts ratios whose m_a sits on the link's \
     floor, so it must fail",
    expected = "but its round trip moves a mass by",
    check_each_mass(|_, _, t| {
        let eps = eps_mu();
        t.positive && t.ratio <= eps && t.sum <= eps && t.m_c <= eps
    })
);

    fn check_not_over_refused(gate: Gate) {
        let well_inside = eps_mu() / 16.0;
        let mut refused = 0;
        walk(gate, |pt| {
            if !pt.yes {
                refused += 1;
                let t = &pt.trip;
                assert!(
                !(t.positive
                    && t.ratio <= well_inside
                    && t.sum <= well_inside
                    && t.worst <= well_inside),
                "{}: q = {} refused, its round trip well inside ε_μ (each mass to {}, the ratio to {})",
                pt.at(),
                pt.q,
                t.worst,
                t.ratio
            );
            }
        });
        assert!(refused > 0, "no ratio refused anywhere");
    }

    #[test]
    fn held_realised_not_over_refused() {
        check_not_over_refused(REALISED);
    }

    negative_control!(
    held_realised_not_over_refused,
    "realised narrowed to q ≥ 1 refuses ratios whose round trip is well inside ε_μ, so it must fail",
    expected = "refused, its round trip well inside",
    check_not_over_refused(|yes, q, _| yes && q >= 1.0)
);

    // ── The warped chart: every pixel at the held m_c ───────────────────────────────────────────────────────────────────

    /// The end of the ratio-only realised range from `from` toward `toward`, by bisection in `ln q` (the control's range).
    fn ratio_only_edge<S: Selection>(
        pair: [u32; 2],
        held: f64,
        from: f64,
        toward: f64,
        p: &LinkParams<f64>,
    ) -> f64 {
        let eps = 0.5 * eps_mu();
        if ratio_only::<S>(pair, held, toward, eps, p) {
            return toward;
        }
        let (mut ok, mut bad) = (from.ln(), toward.ln());
        for _ in 0..64 {
            let mid = 0.5 * (ok + bad);
            if ratio_only::<S>(pair, held, mid.exp(), eps, p) {
                ok = mid;
            } else {
                bad = mid;
            }
        }
        ok.exp()
    }

    /// The pixels `(u, v)`: five columns (the ratio does not depend on `u`) by 65 rows over `[0, 1]`.
    fn pixels() -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for i in 0..5 {
            for j in 0..65 {
                out.push([f64::from(i) / 4.0, f64::from(j) / 64.0]);
            }
        }
        out
    }

    /// Every pixel of `chart` validates and decodes `m_c` at the held value and the ratio `q(v)`, to within `ε_μ`.
    fn check_pixels<S: Selection>(
        link: &str,
        chart: &MixedMassRatio<ZBeta, S, f64>,
        p: &LinkParams<f64>,
        z: [f64; 8],
    ) {
        let eps = eps_mu();
        let pair = chart.bodies;
        for [u, v] in pixels() {
            let m = chart.decode_params::<S, f64>(u, v, p).ic.m;
            let q = chart.ratio_at::<f64>(v);
            let ratio = m[pair[1] as usize] / m[pair[0] as usize];
            let c = (m[third(pair)] - chart.held).abs() / chart.held;
            assert!(
            c <= eps,
            "{link} at μ_max = {}, mass controls ({}, {}), bodies {pair:?}: the pixel ({u}, {v}) at q = {q} decodes \
             m_c = {}, off the held {} by {c}",
            p.mu_max,
            z[6],
            z[7],
            m[third(pair)],
            chart.held
        );
            assert!(
            (ratio - q).abs() <= eps * q && chart.validate_params(u, v, p) == ValidationResult::Valid,
            "{link} at μ_max = {}, mass controls ({}, {}), bodies {pair:?}: the pixel ({u}, {v}) decodes the ratio \
             {ratio}, not {q}, or does not validate",
            p.mu_max,
            z[6],
            z[7]
        );
        }
    }

    fn check_warped_arm<S: Selection>(link: &str, p: &LinkParams<f64>, blind: bool) -> usize {
        let mut built = 0;
        each::<S>(p, |z, pair, held| {
            for asked in ASKED {
                let chart = if blind {
                    // The range a ratio-only realisation gives from the centre's ratio, drawn over the same pixels.
                    let m = <S::MassLink as Link<2, 3>>::forward_at([z[6], z[7]], p);
                    let centre = m[pair[1] as usize] / m[pair[0] as usize];
                    let lo = ratio_only_edge::<S>(pair, held, centre, asked[0], p);
                    let hi = ratio_only_edge::<S>(pair, held, centre, asked[1], p);
                    if lo >= hi {
                        continue;
                    }
                    MixedMassRatio::<ZBeta, S, f64>::new(
                        z,
                        [-1.0, 1.0],
                        [lo, hi],
                        pair,
                        Mapping::Linear,
                        p,
                    )
                } else {
                    MixedMassRatio::<ZBeta, S, f64>::new(
                        z,
                        [-1.0, 1.0],
                        asked,
                        pair,
                        Mapping::Warped,
                        p,
                    )
                };
                if let Some(chart) = chart {
                    built += 1;
                    check_pixels(link, &chart, p, z);
                }
            }
        });
        built
    }

    fn check_warped(blind: bool) {
        let mut built = 0;
        for p in softmax_params() {
            built += check_warped_arm::<Defaults>("softmax_tanh", &p, blind);
        }
        built += check_warped_arm::<Stick>("stick_breaking", &LinkParams::DEFAULT, blind);
        // The grid's slices nearly all realise some part of the asked range; a warp that built none would test nothing.
        assert!(built >= 1000, "only {built} warped charts built");
    }

    #[test]
    fn held_warped_every_pixel() {
        check_warped(false);
    }

    negative_control!(
    held_warped_every_pixel,
    "the range a ratio-only realisation gives reaches past the m_c logit's clamp, its pixels decoding m_c off the \
     held value, so it must fail",
    expected = "off the held",
    check_warped(true)
);

    // ── The linear option: a pixel that validates is at the held m_c ───────────────────────────────────────────────────

    fn check_linear_arm<S: Selection>(
        link: &str,
        p: &LinkParams<f64>,
        blind: bool,
    ) -> (usize, usize) {
        let eps = eps_mu();
        let (mut taken, mut refused) = (0, 0);
        each::<S>(p, |z, pair, held| {
            for asked in ASKED {
                let chart = MixedMassRatio::<ZBeta, S, f64>::new(
                    z,
                    [-1.0, 1.0],
                    asked,
                    pair,
                    Mapping::Linear,
                    p,
                )
                .expect("a linear chart");
                for j in 0..65 {
                    let v = f64::from(j) / 64.0;
                    let u = 0.5;
                    let q = chart.ratio_at::<f64>(v);
                    let gate = if blind {
                        ratio_only::<S>(pair, held, q, eps, p)
                    } else {
                        chart.validate_params(u, v, p) == ValidationResult::Valid
                    };
                    if !gate {
                        refused += 1;
                        continue;
                    }
                    taken += 1;
                    let m = chart.decode_params::<S, f64>(u, v, p).ic.m;
                    let ratio = m[pair[1] as usize] / m[pair[0] as usize];
                    let c = (m[third(pair)] - held).abs() / held;
                    assert!(
                    c <= eps && (ratio - q).abs() <= eps * q,
                    "{link} at μ_max = {}, mass controls ({}, {}), bodies {pair:?}: the linear pixel at q = {q} is \
                     taken, decoding m_c = {} against the held {held} ({c} relative), ratio {ratio}",
                    p.mu_max,
                    z[6],
                    z[7],
                    m[third(pair)]
                );
                }
            }
        });
        (taken, refused)
    }

    fn check_linear(blind: bool) {
        let (mut taken, mut refused) = (0, 0);
        for p in softmax_params() {
            let (t, r) = check_linear_arm::<Defaults>("softmax_tanh", &p, blind);
            taken += t;
            refused += r;
        }
        let (t, r) = check_linear_arm::<Stick>("stick_breaking", &LinkParams::DEFAULT, blind);
        taken += t;
        refused += r;
        assert!(
            taken > 0 && refused > 0,
            "{taken} pixels taken, {refused} refused: the grid exercises one side only"
        );
    }

    #[test]
    fn held_linear_refuses() {
        check_linear(false);
    }

    negative_control!(
    held_linear_refuses,
    "pixels gated by the ratio's round trip alone include ratios whose round trip moves m_c, so it must fail",
    expected = "is taken, decoding m_c",
    check_linear(true)
);
}

/// Tests: a NaN mass on the mass-ratio chart, at the pixel and over every body pair
/// (chart_reference §2.1: "every pixel's masses are positive and sum to 1"; "A pixel whose ratio is at or below 0, or
/// is not realised, is not a system"). Written from that paragraph. A NaN compares false
/// with everything, so a test of "positive" or "within `ε_μ`" that drops it would pass one.
///
/// - `nan_mass_no_warped_chart`: a NaN in either mass control, or in both, offers no warped chart, under either link
///   and for every ordered pair, whichever masses the NaN reaches: the third body's held mass, or only the other two
///   (`stick_breaking`'s second control leaves `m₀` a number). Control: finite controls, which are offered.
/// - `nan_mass_linear_rows_not_a_system`: under the linear option the chart keeps its fixed range and a NaN held
///   mass makes every row, inside the square and past it, not a system: refused, never moved onto a row that passes.
///   Control: a held mass that is a number, whose rows pass.
///
/// **Values.** The ask `[1e-3, 1e3]` holds `q = 1` and the realised part of each finite slice used; the slices and rows
/// are test data; no tolerance is read here.
mod nan_mass {
    use kernel::chart::energy::Mapping;
    use kernel::chart::mixed::ZBeta;
    use kernel::chart::physical::MixedMassRatio;
    use kernel::chart::{Chart, ValidationResult};
    use kernel::generated::links::{
        Defaults, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    use validation::negative_control;

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    type Ratio<S> = MixedMassRatio<ZBeta, S, f64>;

    const PAIRS: [[u32; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];
    const ASKED: [f64; 2] = [1.0e-3, 1.0e3];

    fn slice(z: [f64; 2]) -> [f64; 8] {
        [0.2, -0.3, 0.1, 0.15, -0.05, 0.25, z[0], z[1]]
    }

    fn chart<S: Selection>(z: [f64; 2], pair: [u32; 2], mapping: Mapping) -> Option<Ratio<S>> {
        Ratio::<S>::new(
            slice(z),
            [-1.0, 1.0],
            ASKED,
            pair,
            mapping,
            &LinkParams::DEFAULT,
        )
    }

    fn no_warped_arm<S: Selection>(link: &str, controls: &[[f64; 2]]) {
        for &z in controls {
            for pair in PAIRS {
                assert!(
                    chart::<S>(z, pair, Mapping::Warped).is_none(),
                    "{link} offers a warped chart at z {z:?}, bodies {pair:?}"
                );
            }
        }
    }

    fn check_no_warped(controls: &[[f64; 2]]) {
        no_warped_arm::<Defaults>("softmax_tanh", controls);
        no_warped_arm::<Stick>("stick_breaking", controls);
    }

    #[test]
    fn nan_mass_no_warped_chart() {
        check_no_warped(&[
            [f64::NAN, 0.3],
            [0.3, f64::NAN],
            [f64::NAN, f64::NAN],
            [-f64::NAN, 0.3],
        ]);
    }

    negative_control!(
    nan_mass_no_warped_chart,
    "the same refusal asked of finite controls must fail, so the check can see an offered chart",
    expected = "offers a warped chart",
    check_no_warped(&[[0.0, 0.0]])
);

    /// Each row of a linear chart at `z`, inside the square and past both of its edges, refused, for each of `pairs`.
    fn linear_arm<S: Selection>(link: &str, z: [f64; 2], pairs: &[[u32; 2]]) {
        for &pair in pairs {
            let built =
                chart::<S>(z, pair, Mapping::Linear).expect("the linear option keeps its chart");
            for j in -8..=72 {
                let v = f64::from(j) / 64.0;
                assert!(
                    matches!(
                        built.validate_params(0.5, v, &LinkParams::DEFAULT),
                        ValidationResult::Reject { .. }
                    ),
                    "{link}, z {z:?}, bodies {pair:?}: the row {v} is passed"
                );
            }
        }
    }

    /// A NaN held mass under each link: `softmax_tanh`'s NaN reaches every mass, `stick_breaking`'s first control too, and
    /// its second control reaches the held mass of every pair but `(1, 2)` and `(2, 1)`, which hold `m₀`.
    fn check_linear(z: [f64; 2]) {
        linear_arm::<Defaults>("softmax_tanh", z, &PAIRS);
        linear_arm::<Stick>("stick_breaking", z, &PAIRS);
    }

    #[test]
    fn nan_mass_linear_rows_not_a_system() {
        check_linear([f64::NAN, 0.3]);
        check_linear([f64::NAN, f64::NAN]);
        linear_arm::<Defaults>("softmax_tanh", [0.3, f64::NAN], &PAIRS);
        linear_arm::<Stick>(
            "stick_breaking",
            [0.3, f64::NAN],
            &[[0, 1], [1, 0], [0, 2], [2, 0]],
        );
    }

    negative_control!(
        nan_mass_linear_rows_not_a_system,
        "a held mass that is a number has rows the link realises, so refusing them all must fail",
        expected = "is passed",
        check_linear([0.0, 0.0])
    );
}

/// The warped mass ratio's chart narrowed to `f32`, pixel by pixel, and the two searches `new` runs
/// brought to their ends (chart_reference §2.1: "every pixel of `[0,1]²` is feasible"; "A chart decoded at `f32` holds
/// `m_c` narrowed to `f32` [...] so the range is the part realised at `m_c` both as held and as narrowed"). Written from
/// that paragraph, not from the search; each test has its negative control.
///
/// - `narrowed_held_near_one`: the slice `softmax_tanh`, `μ_max = 10`, mass controls `(0, 3)`, bodies `(0, 1)`, asked
///   `[0.5, 2]`, where the held mass rounds to `0.99990463` and the two small masses move by `2.8e-4`, relative: every
///   pixel of its narrowed chart is valid and decodes at `f32` the masses §2.1 writes
///   at the narrowed `m_c`. Controls: the range found at the held mass as held alone, whose top row the narrowed chart
///   refuses; and the masses at the held mass as held, which the `f32` decode does not give.
/// - `narrowed_every_pixel`: the same over a family of slices, both links, every ordered pair, `μ_max` over its
///   allowed range, with the rows packed against both ends of `t`, where the range's edge is, down to single `f32`s.
///   Slices where the narrowing moves the small masses by more than `ε_μ/4` are counted, so the family cannot lose them.
///   `μ_max` includes values `f32` rounds by nearly half a spacing. Control: the range found as held alone.
/// - `narrowed_decode_softmax` and `narrowed_decode_stick`: on that family the `f32` decode gives the masses §2.1
///   writes, each to `DECODE_TOL`, relative, not only some masses that are positive and sum to 1: a pixel that validates
///   and decodes another system is no pixel of the chart. Controls: for `softmax_tanh`, the masses at the held mass as
///   held, which the `f32` decode does not give; for `stick_breaking`, the decode through the table's own form at `f32`,
///   `2v − 1` and all, which cancels the digits of a small mass against 1 and is the system this test is here to refuse.
/// - `searches_end`: `new` returns on every ask that drives the searches to their ends, with no count of steps to
///   stop them (the doubles' own spacing does): the widest asks, asks about `q = 1` adjacent in doubles, asks out of
///   reach, with centres the link does not realise. Whatever it returns lies in the ask. Control: a stand-in search whose
///   closing test cannot fire, which the watchdog stops.
/// - `searches_end_on_nothing_realised`: an ask out of reach ends in a refusal. Control: asks in reach at the same
///   centres, which `new` answers, so the refusal is not what `new` does at those centres whatever is asked.
///
/// **Values.** `ε_μ` is the register's link clamp (§2.1), the sum held to it as `ratio_range_over_asks` holds it;
/// `DECODE_TOL` is parity_contract §4's relative IC/decode figure, for an `f32` decode against the `f64` formula;
/// `ε_μ/4` is this file's line for "the narrowing bites"; the watchdog's 120 s is far past any build here, a fraction of
/// a second. `μ_max` stays inside its allowed range, capped at 10. Every slice, ask and row is test data.
mod narrowed_ratio_chart {
    use std::panic::resume_unwind;
    #[cfg(feature = "controls")]
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
    #[cfg(feature = "controls")]
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use kernel::chart::energy::Mapping;
    use kernel::chart::mixed::ZBeta;
    use kernel::chart::physical::MixedMassRatio;
    use kernel::chart::{Chart, ValidationResult};
    use kernel::generated::constants::ChartConstants;
    use kernel::generated::links::{
        Defaults, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    #[cfg(feature = "controls")]
    use kernel::generated::links::{Link, LinkReal, Mass};
    use validation::{negative_control, tunables};

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    type Ratio<S> = MixedMassRatio<ZBeta, S, f64>;

    const PAIRS: [[u32; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];

    /// parity_contract §4, IC/decode, relative.
    const DECODE_TOL: f64 = 1.0e-5;

    fn eps_mu() -> f64 {
        <f64 as ChartConstants>::EPS_MU
    }

    fn slice(z6: f64, z7: f64) -> [f64; 8] {
        [0.2, -0.3, 0.1, 0.15, -0.05, 0.25, z6, z7]
    }

    fn mu(mu_max: f64) -> LinkParams<f64> {
        LinkParams {
            mu_max,
            ..LinkParams::DEFAULT
        }
    }

    fn warped<S: Selection>(
        z: [f64; 2],
        pair: [u32; 2],
        asked: [f64; 2],
        p: &LinkParams<f64>,
    ) -> Option<Ratio<S>> {
        Ratio::<S>::new(
            slice(z[0], z[1]),
            [-1.0, 1.0],
            asked,
            pair,
            Mapping::Warped,
            p,
        )
    }

    /// §2.1's round trip at `q`, at the held mass as held, each mass and the ratio to within `ε_μ/2`: the test's own, reading
    /// the link and no search.
    #[cfg(feature = "controls")]
    fn trip<S: Selection>(pair: [u32; 2], held: f64, q: f64, p: &LinkParams<f64>) -> bool {
        let m_a = (1.0 - held) / (1.0 + q);
        let mut m = [held; 3];
        m[pair[0] as usize] = m_a;
        m[pair[1] as usize] = q * m_a;
        let back = <S::MassLink as Link<2, 3>>::forward_at(
            <S::MassLink as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        let ratio = back[pair[1] as usize] / back[pair[0] as usize];
        let eps = 0.5 * eps_mu();
        back.iter().zip(m).all(|(&x, m)| (x - m).abs() <= eps * m) && (ratio - q).abs() <= eps * q
    }

    /// How a check takes the chart's range.
    #[derive(Clone, Copy)]
    enum Range {
        /// The range `new` found.
        Built,
        /// Outward to the ask, the held mass as held alone: what a range blind to the narrowing gives.
        #[cfg(feature = "controls")]
        AsHeld,
    }

    /// `chart`'s range as `new` found it: without the controls, the only way a check takes it.
    #[cfg(not(feature = "controls"))]
    fn ranged<S: Selection>(
        chart: Ratio<S>,
        _how: Range,
        _asked: [f64; 2],
        _p: &LinkParams<f64>,
    ) -> Ratio<S> {
        chart
    }

    /// `chart`'s range taken as `how` says, `asked` being what it was built on.
    #[cfg(feature = "controls")]
    fn ranged<S: Selection>(
        mut chart: Ratio<S>,
        how: Range,
        asked: [f64; 2],
        p: &LinkParams<f64>,
    ) -> Ratio<S> {
        if let Range::AsHeld = how {
            chart.ratio = [0, 1].map(|i| {
                let (mut ok, mut bad) = (chart.ratio[i].ln(), asked[i].max(f64::MIN_POSITIVE).ln());
                for _ in 0..128 {
                    let mid = 0.5 * (ok + bad);
                    if trip::<S>(chart.bodies, chart.held, mid.exp(), p) {
                        ok = mid;
                    } else {
                        bad = mid;
                    }
                }
                ok.exp()
            });
        }
        chart
    }

    /// The held mass a check holds the `f32` decode to.
    #[derive(Clone, Copy)]
    enum Target {
        /// None: the decoded masses are not compared with §2.1's.
        Unread,
        /// As narrowed, which an `f32` decode holds (§2.1).
        Narrowed,
        /// As held, which it does not.
        #[cfg(feature = "controls")]
        AsHeld,
    }

    /// §2.1's masses at the ratio `q`, the held mass `held`.
    fn masses(pair: [u32; 2], held: f64, q: f64) -> [f64; 3] {
        let m_a = (1.0 - held) / (1.0 + q);
        let mut m = [held; 3];
        m[pair[0] as usize] = m_a;
        m[pair[1] as usize] = q * m_a;
        m
    }

    /// The rows: 257 across the square, and at each end the floats up to sixteen spacings of `f32` in from it, where the
    /// range's edge is.
    fn rows() -> Vec<f32> {
        let spacing = f32::EPSILON / 2.0;
        let mut all: Vec<f32> = (0..=256).map(|j| j as f32 / 256.0).collect();
        all.extend((1..=16).map(|k| 1.0 - k as f32 * spacing));
        all.extend((1..=16).map(|k| k as f32 * spacing));
        all.push(f32::MIN_POSITIVE);
        all
    }

    /// Every pixel of `chart` narrowed to `f32`: valid in every column at the active parameters `p` (§2.1 narrows `m_c`, not
    /// them), and its masses at `f32`, on `p` as `f32` reads it, a system, the one §2.1 writes at the `target` held mass.
    fn pixels<S: Selection>(chart: &Ratio<S>, at: &str, target: Target, p: &LinkParams<f64>) {
        let narrowed = chart.with_params(|x| x as f32);
        let thin = LinkParams {
            mu_max: p.mu_max as f32,
            q_max: p.q_max as f32,
        };
        let wide = narrowed.at_f64();
        let held = match target {
            Target::Unread => None,
            Target::Narrowed => Some(wide.held),
            #[cfg(feature = "controls")]
            Target::AsHeld => Some(chart.held),
        };
        for v in rows() {
            for u in [0.0_f32, 0.25, 0.5, 1.0] {
                let got = narrowed.validate_params(f64::from(u), f64::from(v), p);
                assert!(
                    got == ValidationResult::Valid,
                    "{at}: the in-square pixel ({u}, {v}) of {:?} is refused on f32: {got:?}",
                    chart.ratio
                );
            }
            let m = narrowed.decode_params::<S, f32>(0.5, v, &thin).ic.m;
            let sum: f64 = m.iter().map(|&m| f64::from(m)).sum();
            assert!(
                m.iter().all(|&m| m.is_finite() && m > 0.0) && (sum - 1.0).abs() <= eps_mu(),
                "{at}: at f32 the row {v} decodes the masses {m:?}"
            );
            if let Some(held) = held {
                let want = masses(chart.bodies, held, wide.ratio_at(f64::from(v)));
                assert!(
                    m.iter()
                        .zip(want)
                        .all(|(&m, w)| (f64::from(m) - w).abs() <= DECODE_TOL * w),
                    "{at}: at f32 the row {v} is no system of the slice: {m:?} against {want:?}"
                );
            }
        }
    }

    fn check_near_one(how: Range, target: Target) {
        let p = mu(10.0);
        let asked = [0.5, 2.0];
        let chart = warped::<Defaults>([0.0, 3.0], [0, 1], asked, &p).expect("the chart");
        let moved = (f64::from(chart.held as f32) - chart.held).abs() / (1.0 - chart.held);
        assert!(
            moved > 100.0 * eps_mu(),
            "the slice lost what it is here for: the narrowing moves the small masses by {moved}"
        );
        pixels(
            &ranged(chart, how, asked, &p),
            "μ_max 10, z (0, 3), bodies (0, 1)",
            target,
            &p,
        );
    }

    #[test]
    fn narrowed_held_near_one() {
        check_near_one(Range::Built, Target::Narrowed);
    }

    negative_control!(
    narrowed_held_near_one,
    "a range found at the held mass as held alone reaches ratios the narrowed mass does not realise, so it must fail",
    expected = "is refused on f32",
    check_near_one(Range::AsHeld, Target::Narrowed)
);

    #[test]
    fn narrowed_decode_holds_narrowed_mass() {
        check_near_one(Range::Built, Target::Narrowed);
    }

    negative_control!(
    narrowed_decode_holds_narrowed_mass,
    "the f32 decode holds the mass as narrowed, so held to the mass as held it must fail, though every pixel validates",
    expected = "is no system of the slice",
    check_near_one(Range::Built, Target::AsHeld)
);

    /// The family at the link `S`: `(charts, charts the narrowing bites)`.
    fn family<S: Selection>(how: Range, target: Target, p: &LinkParams<f64>) -> (u32, u32) {
        const CONTROLS: [f64; 13] = [
            -6.0, -4.0, -3.0, -2.0, -1.0, -0.5, 0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0,
        ];
        const ASKS: [[f64; 2]; 3] = [[0.5, 2.0], [1.0e-3, 1.0e3], [0.0, 1.0e300]];
        let (mut charts, mut bites) = (0, 0);
        let mut turn = 0_u32;
        for z6 in CONTROLS {
            for z7 in CONTROLS {
                for pair in PAIRS {
                    for asked in ASKS {
                        let Some(chart) = warped::<S>([z6, z7], pair, asked, p) else {
                            continue;
                        };
                        let shift = (f64::from(chart.held as f32) - chart.held).abs();
                        let bitten = shift / (1.0 - chart.held) > 0.25 * eps_mu();
                        turn += 1;
                        if !bitten && !turn.is_multiple_of(29) {
                            continue;
                        }
                        let at = format!(
                            "μ_max {}, z ({z6}, {z7}), bodies {pair:?}, asked {asked:?}, held {}",
                            p.mu_max, chart.held
                        );
                        pixels(&ranged(chart, how, asked, p), &at, target, p);
                        charts += 1;
                        bites += u32::from(bitten);
                    }
                }
            }
        }
        (charts, bites)
    }

    /// `μ_max` over its allowed range, with two values `f32` rounds by nearly half a spacing, up and down, which the `f32`
    /// decode reads narrowed.
    fn mu_maxes() -> Vec<f64> {
        let range = tunables()
            .iter()
            .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
            .expect("μ_max's allowed range");
        let half = 4.0 * f64::from(f32::EPSILON);
        vec![
            range.lo,
            range.default,
            0.5 * (range.lo + range.hi),
            range.hi,
            9.0 + 0.999 * half,
            9.0 + 1.001 * half,
        ]
    }

    fn check_every_pixel(how: Range) {
        let (mut charts, mut bites) = family::<Stick>(how, Target::Unread, &LinkParams::DEFAULT);
        for mu_max in mu_maxes() {
            let (c, b) = family::<Defaults>(how, Target::Unread, &mu(mu_max));
            charts += c;
            bites += b;
        }
        assert!(
            charts >= 500 && bites >= 100,
            "only {charts} charts, {bites} of them bitten by the narrowing"
        );
    }

    #[test]
    fn narrowed_every_pixel() {
        check_every_pixel(Range::Built);
    }

    negative_control!(
    narrowed_every_pixel,
    "a range found at the held mass as held alone reaches ratios the narrowed mass does not realise, so it must fail",
    expected = "is refused on f32",
    check_every_pixel(Range::AsHeld)
);

    #[test]
    fn narrowed_decode_softmax() {
        for mu_max in mu_maxes() {
            family::<Defaults>(Range::Built, Target::Narrowed, &mu(mu_max));
        }
    }

    negative_control!(
    narrowed_decode_softmax,
    "the f32 decode holds the mass as narrowed, so held to the mass as held the family must fail, though it validates",
    expected = "is no system of the slice",
    for mu_max in mu_maxes() {
        family::<Defaults>(Range::Built, Target::AsHeld, &mu(mu_max));
    }
);

    #[test]
    fn narrowed_decode_stick() {
        family::<Stick>(Range::Built, Target::Narrowed, &LinkParams::DEFAULT);
    }

    /// `stick_breaking` with the table's own inverse, `artanh(clamp(2v − 1, ±c²)/c)`, at the float it runs at: the form
    /// dd_generation_root §3.9 gave up, which at `f32` cancels a small mass's digits against 1.
    #[cfg(feature = "controls")]
    struct TableStick;

    #[cfg(feature = "controls")]
    impl Link<2, 3> for TableStick {
        const NAME: &'static str = "stick_breaking";
        type Codomain = Mass;

        fn forward<R: LinkReal>(v: [R; 2]) -> [R; 3] {
            <StickBreaking as Link<2, 3>>::forward(v)
        }

        fn inverse<R: LinkReal>(m: [R; 3]) -> [R; 2] {
            let one = R::one();
            let two = one + one;
            let c = one - R::EPS_MU;
            let cap = c * c;
            let z = |v: R| {
                let x = (two * v - one).max(-cap).min(cap) / c;
                ((one + x) / (one - x)).ln() / two
            };
            let stick = m[1] + m[2];
            [z(stick), z(m[2] / stick)]
        }

        fn log_det<R: LinkReal>(v: [R; 2]) -> R {
            <StickBreaking as Link<2, 3>>::log_det(v)
        }
    }

    #[cfg(feature = "controls")]
    type TableLinks =
        Select<TableStick, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    negative_control!(
    narrowed_decode_stick,
    "the table's own form at f32 loses a small mass's digits, so the chart built on it must decode another system",
    expected = "is no system of the slice",
    {
        family::<TableLinks>(Range::Built, Target::Narrowed, &LinkParams::DEFAULT);
    }
);

    // ── The searches' ends ───────────────────────────────────────────────────────────────────────────────────────────────

    /// Runs `work` on a thread of its own, which ticks at each step; panics where no tick comes within `limit`, and passes a
    /// panic of `work` on.
    fn watched(limit: Duration, work: impl FnOnce(Sender<()>) + Send + 'static) {
        let (tick, ticks) = channel();
        let worker = thread::spawn(move || work(tick));
        loop {
            match ticks.recv_timeout(limit) {
                Ok(()) => {}
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => panic!("the search did not end within {limit:?}"),
            }
        }
        if let Err(panic) = worker.join() {
            resume_unwind(panic);
        }
    }

    /// The asks that bring the two searches to their ends.
    fn hard_asks() -> Vec<[f64; 2]> {
        let up = |x: f64, n: u32| (0..n).fold(x, |x, _| x.next_up());
        let down = |x: f64, n: u32| (0..n).fold(x, |x, _| x.next_down());
        vec![
            [0.0, f64::MAX],
            [f64::MIN, f64::MAX],
            [f64::MIN_POSITIVE, f64::MAX],
            [5e-324, f64::MAX],
            [1.0e300, f64::MAX],
            [f64::MAX.next_down(), f64::MAX],
            [1.0e-300, 1.0e-299],
            [5e-324, 1.0e-320],
            [-2.0, -1.0],
            [-1.0, 0.0],
            [down(1.0, 1), 1.0],
            [1.0, up(1.0, 1)],
            [down(1.0, 1), up(1.0, 1)],
            [down(1.0, 2), up(1.0, 1)],
            [down(1.0, 9), up(1.0, 9)],
            [1.0, 1.0 + 1.0e-15],
            [1.0 - 1.0e-15, 1.0],
            [up(2.0, 1), up(2.0, 2)],
            [down(100.0, 3), 100.0],
        ]
    }

    /// One build on each hard ask at the link `S`: whatever it returns lies in the ask, with `q₀ < q₁`.
    fn build_each<S: Selection>(tick: &Sender<()>, p: &LinkParams<f64>) {
        const CENTRES: [[f64; 2]; 9] = [
            [0.0, 0.0],
            [0.0, 3.0],
            [10.0, 0.0],
            [-20.0, 0.0],
            [0.0, 20.0],
            [-1.925, 10.0],
            [40.0, 40.0],
            [-1000.0, 1000.0],
            [1000.0, -1000.0],
        ];
        for z in CENTRES {
            for pair in PAIRS {
                for asked in hard_asks() {
                    if let Some(chart) = warped::<S>(z, pair, asked, p) {
                        let [q0, q1] = chart.ratio;
                        assert!(
                            asked[0] <= q0 && q0 < q1 && q1 <= asked[1],
                            "z {z:?}, bodies {pair:?}, asked {asked:?}: the range [{q0}, {q1}]"
                        );
                    }
                    tick.send(()).expect("the watchdog");
                }
            }
        }
    }

    #[test]
    fn searches_end() {
        let range = tunables()
            .iter()
            .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
            .expect("μ_max's allowed range");
        let (lo, default, hi) = (range.lo, range.default, range.hi);
        watched(Duration::from_secs(120), move |tick| {
            build_each::<Stick>(&tick, &LinkParams::DEFAULT);
            for mu_max in [lo, default, hi] {
                build_each::<Defaults>(&tick, &mu(mu_max));
            }
        });
    }

    /// Every ask of `asks` refused at each centre: `softmax_tanh` reaches `|ln q|` at most `2·μ_max`, so an ask out of reach is
    /// refused, which takes `seed` through every step to its closing test where the centre is not realised
    /// (`z = (10, 0)` at `μ_max = 5`) and answers `None`.
    fn check_nothing_realised(asks: [[f64; 2]; 2]) {
        watched(Duration::from_secs(120), move |tick| {
            let p = LinkParams::DEFAULT;
            for z in [[10.0, 0.0], [0.0, 20.0], [40.0, 40.0], [1000.0, -1000.0]] {
                for pair in PAIRS {
                    for asked in asks {
                        assert!(
                            warped::<Defaults>(z, pair, asked, &p).is_none(),
                            "z {z:?}, bodies {pair:?}: a chart over {asked:?}"
                        );
                        tick.send(()).expect("the watchdog");
                    }
                }
            }
        });
    }

    #[test]
    fn searches_end_on_nothing_realised() {
        check_nothing_realised([[1.0e300, f64::MAX], [f64::MIN_POSITIVE, 1.0e-300]]);
    }

    negative_control!(
    searches_end_on_nothing_realised,
    "asks in reach have a realised part at these centres, so a test that held them refused must fail",
    expected = "a chart over",
    check_nothing_realised([[0.5, 2.0], [1.0e-3, 1.0e3]])
);

    /// A trisection whose closing test cannot fire: `<=` for `<`, so it holds at `lo = hi`, the bracket no longer moving.
    #[cfg(feature = "controls")]
    fn never_closes(stop: &AtomicBool) {
        let (mut lo, hi) = (1.0_f64, 1.0_f64);
        while !stop.load(Ordering::Relaxed) {
            let third = (hi - lo) / 3.0;
            let near = lo + third;
            if !(lo <= near && hi - third <= hi) {
                return;
            }
            lo = near;
        }
    }

    negative_control!(
    searches_end,
    "a search that does not end must fail the watchdog, or the test could not tell a hang from an end",
    expected = "did not end",
    {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        struct Stop(Arc<AtomicBool>);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let _stop = Stop(stop);
        watched(Duration::from_secs(1), move |_tick| never_closes(&flag));
    }
);
}

/// The sign of the mass ratio (chart_reference §2.1, "A pixel whose ratio is at or below 0, or is not
/// realised, is not a system"; `MixedMassRatio::realised`, "`q` positive and finite"). Written from those statements. A
/// relative miss divides by the mass, so at a mass below 0 it comes out negative and "within `ε_μ`" holds of anything:
/// the round trip alone cannot refuse such a ratio when the link returns the other masses in tolerance, which it can
/// just below `q = 0`.
/// - `ratio_not_positive_or_not_finite_is_not_realised`: under either link, for every ordered pair, across held
///   masses and `μ_max` over its registered range, no ratio at or below 0 and none infinite or NaN is realised.
///   Control: the bare round trip, each mass within `ε_μ` of the relative miss, which takes such a ratio.
/// - `ratio_not_positive_is_no_pixel`: the same through the chart: a linear row at such a ratio is not a system, and
///   the warped range of an ask that reaches below 0 starts above 0. Control: a positive row, which passes.
///
/// **Values.** The ratios, slices and `μ_max` of 1, 5 and 10 are test data, the last two the default and the registered
/// top; the one tolerance read is `ε_μ`, in the control.
mod ratio_sign {
    use kernel::chart::energy::Mapping;
    use kernel::chart::mixed::ZBeta;
    use kernel::chart::physical::{ratio_masses, MixedMassRatio};
    use kernel::chart::{Chart, ValidationResult};
    use kernel::generated::links::{
        Defaults, Link, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    use validation::negative_control;

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    type Ratio<S> = MixedMassRatio<ZBeta, S, f64>;

    /// A realisation test, the chart's own or a control's.
    type Realised<'a, S> = &'a dyn Fn(&Ratio<S>, f64, &LinkParams<f64>) -> bool;

    const PAIRS: [[u32; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];
    const HELD: [f64; 7] = [1.0e-4, 1.0e-3, 0.1, 1.0 / 3.0, 0.9, 0.999, 0.9999];
    const MU_MAX: [f64; 3] = [1.0, 5.0, 10.0];
    const ASKED: [f64; 2] = [0.5, 2.0];

    /// Finite ratios at or below 0, from either zero out past `q = −1`, where `m_a` turns negative.
    const NOT_POSITIVE: [f64; 15] = [
        -0.0,
        0.0,
        -5.0e-324,
        -f64::MIN_POSITIVE,
        -1.0e-300,
        -1.0e-12,
        -1.0e-9,
        -1.0e-7,
        -1.0e-3,
        -0.5,
        -1.0,
        -2.0,
        -1.0e9,
        -1.0e300,
        -f64::MAX,
    ];

    const NOT_FINITE: [f64; 3] = [f64::INFINITY, f64::NEG_INFINITY, f64::NAN];

    /// `z₀` holding the mass `held` on the third body of `pair`, the other two equal.
    fn frozen<S: Selection>(pair: [u32; 2], held: f64, p: &LinkParams<f64>) -> [f64; 8] {
        let [z6, z7] = <S::MassLink as Link<2, 3>>::inverse_at(ratio_masses(pair, held, 1.0), p);
        [0.2, -0.3, 0.1, 0.15, -0.05, 0.25, z6, z7]
    }

    fn chart<S: Selection>(
        pair: [u32; 2],
        held: f64,
        asked: [f64; 2],
        mapping: Mapping,
        p: &LinkParams<f64>,
    ) -> Option<Ratio<S>> {
        Ratio::<S>::new(
            frozen::<S>(pair, held, p),
            [-1.0, 1.0],
            asked,
            pair,
            mapping,
            p,
        )
    }

    /// Each `(μ_max, pair, held)` of the grid.
    fn each_slice(mut visit: impl FnMut(&LinkParams<f64>, [u32; 2], f64)) {
        for mu_max in MU_MAX {
            let p = LinkParams {
                mu_max,
                ..LinkParams::DEFAULT
            };
            for pair in PAIRS {
                for held in HELD {
                    visit(&p, pair, held);
                }
            }
        }
    }

    fn realised_arm<S: Selection>(link: &str, realised: Realised<S>) {
        each_slice(|p, pair, held| {
            let built =
                chart::<S>(pair, held, ASKED, Mapping::Linear, p).expect("the linear chart");
            for q in NOT_POSITIVE.into_iter().chain(NOT_FINITE) {
                assert!(
                    !realised(&built, q, p),
                    "{link}, μ_max {}, bodies {pair:?}, held {held}: q = {q:?} is realised",
                    p.mu_max
                );
            }
        });
        let p = LinkParams::DEFAULT;
        let centre = chart::<S>([0, 1], 1.0 / 3.0, ASKED, Mapping::Linear, &p).expect("the chart");
        assert!(
            realised(&centre, 1.0, &p),
            "{link}: the centre's q = 1 is not realised"
        );
    }

    /// The round trip with no test of the ratio's own sign: each of the masses, and the ratio, within `ε_μ` of its relative
    /// miss, written as `(x − m).abs() / m`.
    #[cfg(feature = "controls")]
    fn round_trip_alone<S: Selection>(chart: &Ratio<S>, q: f64, p: &LinkParams<f64>) -> bool {
        let m = ratio_masses(chart.bodies, chart.held, q);
        let z = <S::MassLink as Link<2, 3>>::inverse_at(m, p);
        let back = <S::MassLink as Link<2, 3>>::forward_at(z, p);
        let within = |x: f64, m: f64| {
            (x - m).abs() / m <= <f64 as kernel::generated::constants::ChartConstants>::EPS_MU
        };
        within(kernel::chart::physical::ratio_of(chart.bodies, back), q)
            && back.iter().zip(m).all(|(&x, m)| within(x, m))
    }

    #[test]
    fn ratio_not_positive_or_not_finite_is_not_realised() {
        realised_arm::<Defaults>("softmax_tanh", &|c, q, p| c.realised(q, p));
        realised_arm::<Stick>("stick_breaking", &|c, q, p| c.realised(q, p));
    }

    negative_control!(
    ratio_not_positive_or_not_finite_is_not_realised,
    "the bare round trip reads a negative miss at a mass at or below 0 as in tolerance, so it takes such a ratio",
    expected = "is realised",
    {
        realised_arm::<Stick>("stick_breaking", &|c, q, p| round_trip_alone(c, q, p));
    }
);

    fn pixel_arm<S: Selection>(link: &str, ratios: &[f64]) {
        each_slice(|p, pair, held| {
            for &q in ratios {
                let asked = [q, ASKED[1]];
                let built =
                    chart::<S>(pair, held, asked, Mapping::Linear, p).expect("the linear chart");
                assert!(
                matches!(
                    built.validate_params(0.5, 0.0, p),
                    ValidationResult::Reject { .. }
                ),
                "{link}, μ_max {}, bodies {pair:?}, held {held}: the row of q = {q:?} is passed",
                p.mu_max
            );
                if let Some(warped) = chart::<S>(pair, held, asked, Mapping::Warped, p) {
                    assert!(
                    warped.ratio[0] > 0.0,
                    "{link}, μ_max {}, bodies {pair:?}, held {held}: the warped range of {asked:?} \
                     starts at {:?}",
                    p.mu_max,
                    warped.ratio[0]
                );
                }
            }
        });
    }

    fn check_pixels(ratios: &[f64]) {
        pixel_arm::<Defaults>("softmax_tanh", ratios);
        pixel_arm::<Stick>("stick_breaking", ratios);
    }

    #[test]
    fn ratio_not_positive_is_no_pixel() {
        check_pixels(&NOT_POSITIVE);
    }

    negative_control!(
        ratio_not_positive_is_no_pixel,
        "a positive row the link realises, so asking that it be refused must fail",
        expected = "is passed",
        check_pixels(&[1.0])
    );
}

/// The warped mass ratio's range when the slice centre's own ratio is not
/// realised (chart_reference §2.1: "Warped, `q(t) = q₀·(q₁/q₀)^t`, geometric, over `[q₀, q₁]`: the part of the asked range
/// the link realises at `m_c` and at its active parameters", "A ratio is realised when the link's inverse followed by
/// its forward returns its masses `(m_a, m_b, m_c)`, `m_c` at its held value, each to within `ε_μ`, relative"). Written
/// from that paragraph, the realised set scanned by an oracle of the test's own; each test has its negative control.
///
/// The slices reach the clamps: mass controls `{±10, ±4, ±1.5, 0}²` beside a fixed `z_β` slice, every ordered body
/// pair, under `softmax_tanh` at both ends of `μ_max`'s allowed range and at its default, and under `stick_breaking`,
/// so many centres are not realised.
///
/// - `seed_offers_a_realised_range`: an asked range holding a realised interval at least 0.2 wide in `ln q` has a
///   chart. Control: a build that gives up on an unrealised centre. A narrower interval is not asserted: a chart over
///   it is of no use, and a chart may be refused (no chart offers an axis whose warp is not written).
/// - `seed_range_is_the_realised_part`: a ratio of the asked range the oracle finds realised is inside the warped
///   chart's `[q₀, q₁]`, and `[q₀, q₁]` lies inside the asked range. Control: a range cut short.
/// - `seed_every_pixel`: each of 65 rows validates and decodes the three masses of `q(t)` at the held `m_c`, each to
///   within `ε_μ`, relative. Control: a range past the realised part's ends.
/// - `seed_asked_end_at_zero` and `seed_asked_end_far_out`: moving an asked end out where the link realises
///   nothing, to 0 (`energy_axes_mass_ratio_saturated_centre`'s own input) or to `1e300` (`new` takes every finite end),
///   leaves the realised part as it was, so a chart over at least 0.2 in `ln q` stays offered, over the same range to
///   within `1e-3`, relative. Control: a build that gives up on an unrealised centre.
///
/// **Values.** `ε_μ` is the register's link clamp (§2.1, reused as the round trip's tolerance); `ε_μ/4` is this file's
/// margin for "well inside"; `0.05` in `ln q` is the oracle's scan step. Every slice and range is test data.
mod unrealised_centre {
    use kernel::chart::energy::Mapping;
    use kernel::chart::mixed::ZBeta;
    use kernel::chart::physical::MixedMassRatio;
    use kernel::chart::{Chart, ValidationResult};
    use kernel::generated::constants::ChartConstants;
    use kernel::generated::links::{
        Defaults, Link, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    use validation::{negative_control, tunables};

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    fn eps_mu() -> f64 {
        <f64 as ChartConstants>::EPS_MU
    }

    const PAIRS: [[u32; 2]; 6] = [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]];
    const MASS: [f64; 7] = [-10.0, -4.0, -1.5, 0.0, 1.5, 4.0, 10.0];
    const ASKED: [[f64; 2]; 5] = [
        [0.05, 20.0],
        [1e-4, 1e4],
        [1.0, 1000.0],
        [1e-6, 1e-2],
        [1e-3, 1e3],
    ];

    fn slice(z6: f64, z7: f64) -> [f64; 8] {
        [0.2, -0.3, 0.1, 0.15, -0.05, 0.25, z6, z7]
    }

    /// §2.1's masses for the ratio `q` at the held `m_c`.
    fn masses(pair: [u32; 2], held: f64, q: f64) -> [f64; 3] {
        let m_a = (1.0 - held) / (1.0 + q);
        let mut m = [held; 3];
        m[pair[0] as usize] = m_a;
        m[pair[1] as usize] = q * m_a;
        m
    }

    /// Each of `got` within `eps`, relative, of `want`.
    fn each_within(got: [f64; 3], want: [f64; 3], eps: f64) -> bool {
        got.iter().zip(want).all(|(&g, w)| (g - w).abs() <= eps * w)
    }

    /// The oracle: §2.1's round trip at `q`, to within `eps`, the ratio read as well.
    fn realised<S: Selection>(
        pair: [u32; 2],
        held: f64,
        q: f64,
        eps: f64,
        p: &LinkParams<f64>,
    ) -> bool {
        let m = masses(pair, held, q);
        let back = <S::MassLink as Link<2, 3>>::forward_at(
            <S::MassLink as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        let ratio = back[pair[1] as usize] / back[pair[0] as usize];
        each_within(back, m, eps) && (ratio - q).abs() <= eps * q
    }

    /// The ratios even in `ln q` over `[lo, hi]`, step at most 0.05.
    fn scan(lo: f64, hi: f64) -> impl Iterator<Item = f64> {
        let (a, b) = (lo.ln(), hi.ln());
        let n = ((b - a) / 0.05).ceil() as u32;
        (0..=n).map(move |i| {
            (a + (b - a) * f64::from(i) / f64::from(n))
                .exp()
                .clamp(lo, hi)
        })
    }

    /// How a check gets its chart: the chart's own warped build, or a control's.
    #[derive(Clone, Copy)]
    struct Build {
        /// Refused where the centre is not realised.
        give_up: bool,
        /// The range's ends scaled by these, drawn linearly.
        ends: Option<[f64; 2]>,
    }

    /// The chart's own build.
    const CHART: Build = Build {
        give_up: false,
        ends: None,
    };

    type Ratio<S> = MixedMassRatio<ZBeta, S, f64>;

    fn build<S: Selection>(
        how: Build,
        z: [f64; 8],
        pair: [u32; 2],
        asked: [f64; 2],
        p: &LinkParams<f64>,
    ) -> Option<Ratio<S>> {
        let new = |range, mapping| Ratio::<S>::new(z, [-1.0, 1.0], range, pair, mapping, p);
        let chart = new(asked, Mapping::Warped)?;
        if how.give_up {
            let m = <S::MassLink as Link<2, 3>>::forward_at([z[6], z[7]], p);
            let centre = m[pair[1] as usize] / m[pair[0] as usize];
            if !realised::<S>(pair, chart.held, centre, 0.5 * eps_mu(), p) {
                return None;
            }
        }
        match how.ends {
            Some([a, b]) => new([a * chart.ratio[0], b * chart.ratio[1]], Mapping::Linear),
            None => Some(chart),
        }
    }

    /// `f` at every slice, pair and asked range under `S`, given the held mass.
    fn slices<S: Selection>(
        p: &LinkParams<f64>,
        mut f: impl FnMut([f64; 8], [u32; 2], [f64; 2], f64),
    ) {
        for z6 in MASS {
            for z7 in MASS {
                let z = slice(z6, z7);
                for pair in PAIRS {
                    let held =
                        Ratio::<S>::new(z, [-1.0, 1.0], [1.0, 2.0], pair, Mapping::Linear, p)
                            .expect("a linear chart")
                            .held;
                    for asked in ASKED {
                        f(z, pair, asked, held);
                    }
                }
            }
        }
    }

    /// The scanned ratios of `asked` the oracle finds realised, well inside `ε_μ`.
    fn found<S: Selection>(
        pair: [u32; 2],
        held: f64,
        asked: [f64; 2],
        p: &LinkParams<f64>,
    ) -> Vec<f64> {
        scan(asked[0], asked[1])
            .filter(|&q| realised::<S>(pair, held, q, 0.25 * eps_mu(), p))
            .collect()
    }

    /// Whether the centre of the slice `z` is not realised.
    fn saturated<S: Selection>(
        z: [f64; 8],
        pair: [u32; 2],
        held: f64,
        p: &LinkParams<f64>,
    ) -> bool {
        let m = <S::MassLink as Link<2, 3>>::forward_at([z[6], z[7]], p);
        let centre = m[pair[1] as usize] / m[pair[0] as usize];
        !realised::<S>(pair, held, centre, 0.5 * eps_mu(), p)
    }

    fn offers_arm<S: Selection>(how: Build, p: &LinkParams<f64>) -> usize {
        let mut seeded = 0;
        slices::<S>(p, |z, pair, asked, held| {
            let found = found::<S>(pair, held, asked, p);
            if found.len() < 5 {
                return;
            }
            assert!(
            build::<S>(how, z, pair, asked, p).is_some(),
            "μ_max {}, z ({}, {}), bodies {pair:?}, asked {asked:?}: refused though {} scanned ratios are realised, \
             from {}",
            p.mu_max,
            z[6],
            z[7],
            found.len(),
            found[0]
        );
            seeded += usize::from(saturated::<S>(z, pair, held, p));
        });
        seeded
    }

    fn range_arm<S: Selection>(how: Build, p: &LinkParams<f64>) -> usize {
        let mut seeded = 0;
        slices::<S>(p, |z, pair, asked, held| {
            let Some(chart) = build::<S>(how, z, pair, asked, p) else {
                return;
            };
            let at = format!(
                "μ_max {}, z ({}, {}), bodies {pair:?}, asked {asked:?}",
                p.mu_max, z[6], z[7]
            );
            let [q0, q1] = chart.ratio;
            for q in found::<S>(pair, held, asked, p) {
                assert!(
                    q0 <= q && q <= q1,
                    "{at}: the realised q = {q} is outside the range [{q0}, {q1}]"
                );
            }
            assert!(
                asked[0] <= q0 && q1 <= asked[1],
                "{at}: the range [{q0}, {q1}] leaves the asked range"
            );
            seeded += usize::from(saturated::<S>(z, pair, held, p));
        });
        seeded
    }

    /// A chart of `asked` over at least 0.2 in `ln q`, its end `out` moved out where the range stops short of it (that end
    /// the link's edge, so moving it changes nothing), to `far`.
    fn far_arm<S: Selection>(how: Build, p: &LinkParams<f64>, out: usize, far: f64) -> usize {
        let mut seeded = 0;
        slices::<S>(p, |z, pair, asked, held| {
            let Some(chart) = build::<S>(CHART, z, pair, asked, p) else {
                return;
            };
            let [q0, q1] = chart.ratio;
            if (q1 / q0).ln() < 0.2 || chart.ratio[out] == asked[out] {
                return;
            }
            let mut moved = asked;
            moved[out] = far;
            let Some(wide) = build::<S>(how, z, pair, moved, p) else {
                panic!(
                "μ_max {}, z ({}, {}), bodies {pair:?}: asked {asked:?} is offered, over [{q0}, {q1}], and asked \
                 {moved:?} is refused",
                p.mu_max, z[6], z[7]
            );
            };
            let same = wide
                .ratio
                .iter()
                .zip([q0, q1])
                .all(|(got, want)| (got - want).abs() <= 1.0e-3 * want);
            assert!(
            same,
            "μ_max {}, z ({}, {}), bodies {pair:?}: asked {moved:?} draws {:?}, not [{q0}, {q1}]",
            p.mu_max, z[6], z[7], wide.ratio
        );
            seeded += usize::from(saturated::<S>(z, pair, held, p));
        });
        seeded
    }

    fn zero_arm<S: Selection>(how: Build, p: &LinkParams<f64>) -> usize {
        far_arm::<S>(how, p, 0, 0.0)
    }

    fn top_arm<S: Selection>(how: Build, p: &LinkParams<f64>) -> usize {
        far_arm::<S>(how, p, 1, 1.0e300)
    }

    fn softmax_params() -> Vec<LinkParams<f64>> {
        let mu = tunables()
            .iter()
            .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
            .expect("μ_max's allowed range");
        [mu.lo, LinkParams::DEFAULT.mu_max, mu.hi]
            .into_iter()
            .map(|mu_max| LinkParams {
                mu_max,
                ..LinkParams::DEFAULT
            })
            .collect()
    }

    /// Every link and parameter set through `arm`, its count of charts from an unrealised centre at least 100, so the
    /// grid reaches the seed.
    macro_rules! every_link {
        ($arm:ident, $how:expr) => {{
            let mut seeded = $arm::<Stick>($how, &LinkParams::DEFAULT);
            for p in softmax_params() {
                seeded += $arm::<Defaults>($how, &p);
            }
            assert!(
                seeded >= 100,
                "only {seeded} charts from an unrealised centre"
            );
        }};
    }

    fn check_offers(how: Build) {
        every_link!(offers_arm, how);
    }

    #[test]
    fn seed_offers_a_realised_range() {
        check_offers(CHART);
    }

    negative_control!(
    seed_offers_a_realised_range,
    "a build that gives up on an unrealised centre refuses ranges the link realises, so it must fail",
    expected = "refused though",
    check_offers(Build {
        give_up: true,
        ends: None
    })
);

    fn check_range(how: Build) {
        every_link!(range_arm, how);
    }

    #[test]
    fn seed_range_is_the_realised_part() {
        check_range(CHART);
    }

    negative_control!(
        seed_range_is_the_realised_part,
        "a range cut short leaves realised ratios out, so it must fail",
        expected = "is outside the range",
        check_range(Build {
            give_up: false,
            ends: Some([1.0, 0.9])
        })
    );

    fn check_zero(how: Build) {
        every_link!(zero_arm, how);
    }

    #[test]
    fn seed_asked_end_at_zero() {
        check_zero(CHART);
    }

    negative_control!(
        seed_asked_end_at_zero,
        "a build that gives up on an unrealised centre refuses the moved range, so it must fail",
        expected = "is refused",
        check_zero(Build {
            give_up: true,
            ends: None
        })
    );

    fn check_top(how: Build) {
        every_link!(top_arm, how);
    }

    #[test]
    fn seed_asked_end_far_out() {
        check_top(CHART);
    }

    negative_control!(
        seed_asked_end_far_out,
        "a build that gives up on an unrealised centre refuses the moved range, so it must fail",
        expected = "is refused",
        check_top(Build {
            give_up: true,
            ends: None
        })
    );

    fn pixels_arm<S: Selection>(how: Build, p: &LinkParams<f64>) -> usize {
        let eps = eps_mu();
        let mut drawn = 0;
        slices::<S>(p, |z, pair, asked, held| {
            let Some(chart) = build::<S>(how, z, pair, asked, p) else {
                return;
            };
            for j in 0..=64 {
                let v = f64::from(j) / 64.0;
                let q = chart.ratio_at::<f64>(v);
                let got = chart.decode_params::<S, f64>(0.5, v, p).ic.m;
                assert!(
                chart.validate_params(0.5, v, p) == ValidationResult::Valid
                    && each_within(got, masses(pair, held, q), eps),
                "μ_max {}, z ({}, {}), bodies {pair:?}, asked {asked:?}: the row {v} at q = {q} is not a system of the \
                 slice, masses {got:?}",
                p.mu_max,
                z[6],
                z[7]
            );
                drawn += 1;
            }
        });
        drawn
    }

    fn check_pixels(how: Build) {
        let mut drawn = pixels_arm::<Stick>(how, &LinkParams::DEFAULT);
        for p in softmax_params() {
            drawn += pixels_arm::<Defaults>(how, &p);
        }
        assert!(drawn > 0, "no pixel drawn");
    }

    #[test]
    fn seed_every_pixel() {
        check_pixels(CHART);
    }

    negative_control!(
    seed_every_pixel,
    "a range past the realised part's ends draws ratios the link does not realise, so it must fail",
    expected = "is not a system of the",
    check_pixels(Build {
        give_up: false,
        ends: Some([0.9, 1.1])
    })
);
}
