//! Physical-quantity axes warped by default, a linear mapping an option per axis, the warp per pixel
//! (chart_reference §2.1, §5.4; `kernel::chart::energy`, `kernel::chart::physical`):
//! - `energy_axes_warped_*`: every chart with an energy-type axis validates every pixel of a 65 × 65 grid over
//!   `[0,1]²`, its decode feasible; the existing charts are bitwise their own under the default mapping; a lone `E`
//!   axis decodes `E = U + K_max·t^γ_K`; the warp's `t` axis continues past `t = 1` and is bounded below `t = 0`, its
//!   `s` axis bounded, and the area statistics count it so; a mass-ratio axis keeps every pixel's masses positive and
//!   summing to 1.
//! - `energy_axis_linear_option_*`: under the linear option `(L_z, E)`'s corners past the parabola are not a system,
//!   never integrated, never warned; the row `t = 1`, the point `(½, 0)` and `L_z = 0` on the column `s = ½` agree
//!   with the warp; the area statistics count those pixels forbidden; a mass-ratio axis's non-positive ratio is not a
//!   system.
//! - `energy_warp_per_pixel_*`: `(L_z, K)` and `(L_z, E)` tilted into a mass logit and into a shape
//!   control validate every pixel, at its own `U`, `I` and masses; untilted, bitwise the chart's.
//! - `pe_axis_*`: no chart offers `PE`.
//! - `physical_axis_warps_*`: the virial ratio and the mass ratio warp as chart_reference §2.1 writes,
//!   the mass ratio under `stick_breaking` and under `softmax_tanh` at both ends of `μ_max`'s range.
//!
//! `K_max` and `γ_K` are the invariant-chart warp's proposed defaults, `validation::{K_MAX, GAMMA_K}`. Each test
//! registers its negative control.

use kernel::chart::energy::{
    count, decode_rule, decoder_bug_warning, extension, written, Count, ExtensionType, Mapped,
    Mapping, Quantity, Refused, Rule, Sides,
};
use kernel::chart::hidden::{Hidden, Shift, Tiltable};
use kernel::chart::invariant::{self, Invariant};
use kernel::chart::mixed::{Alpha, Quantity as _, ZAlpha, ZBeta, ZMu1};
use kernel::chart::physical::ratio_masses;
use kernel::chart::physical::{
    ratio_of, AxisE, AxisK, AxisKE, AxisLz, AxisVirial, EnergyAxis, MixedEnergy, MixedMassRatio,
};
use kernel::chart::{
    Burrau, BurrauThetaK, BurrauThetaLz, Chart, ChartDecode, Constraint, InvariantLE, InvariantLK,
    ValidationResult,
};
use kernel::decode::invariant::{infeasible, Outcome};
use kernel::decode::{mass, Decoded, Degenerate, Latent};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::{
    Defaults, Link, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
    SoftmaxTanh, StickBreaking,
};
use validation::{negative_control, tunables, GAMMA_K, K_MAX};

/// The grid side: 65 × 65 points `i/64` over `[0,1]²`, its edges included.
const N: u32 = 65;
/// `|K(p) − K*|` in units of `eps·K*`, at most (dd_decoder test 8's tolerance, proposed;
/// `chart_invariant.rs`).
const TOL_K: f64 = 8.0;
/// `|L_z(p) − L_z|` in units of `eps·(|L_z| + √(2K*))`, at most (dd_decoder test 8's tolerance, proposed).
const TOL_L: f64 = 4.0;
/// A mass ratio's decode against its axis value, relative: the realisation's `ε_μ`, the link clamp
/// (chart_decoder_contract § "Three hard requirements on any registered link", item 2; `MixedMassRatio::realised`).
const RATIO_TOL: f64 = 1e-6;

/// The selection with `stick_breaking` on the mass block.
type Stick =
    Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

fn k_max() -> f64 {
    K_MAX.number()
}

fn gamma_k() -> f64 {
    GAMMA_K.number()
}

/// The 65 × 65 grid over `[lo, hi]²`, edges included.
fn grid(lo: f64, hi: f64) -> Vec<[f64; 2]> {
    let at = |i: u32| lo + (hi - lo) * f64::from(i) / f64::from(N - 1);
    (0..N)
        .flat_map(|j| (0..N).map(move |i| [at(i), at(j)]))
        .collect()
}

/// The decode's bits, as the Debug form of every float.
fn bits(d: &Decoded<f64>) -> String {
    format!("{d:?}")
}

/// `L_z(p) = Σ (xᵢ p_yᵢ − yᵢ p_xᵢ)` and `K(p) = Σ |pᵢ|²/2mᵢ` of a decode.
fn lz_k(d: &Decoded<f64>) -> (f64, f64) {
    let ic = &d.ic;
    let lz = (0..3)
        .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
        .sum();
    let k = (0..3)
        .map(|i| (ic.p[i][0].powi(2) + ic.p[i][1].powi(2)) / (2.0 * ic.m[i]))
        .sum();
    (lz, k)
}

fn invariant() -> Invariant<f64> {
    Invariant {
        z_cfg: [0.3, -0.5],
        z_mass: [0.7, -0.4],
        k_max: k_max(),
        gamma_k: gamma_k(),
    }
}

/// The slice centre `z₀` of the mixed charts.
const Z0: [f64; 8] = [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 0.7, -0.4];

/// A lone energy-type axis beside `α` on `[0.2, 1.3]`, held value `held`, under `mapping`.
fn lone<Q: EnergyAxis>(held: f64, mapping: Mapping) -> MixedEnergy<Alpha, Q, Defaults, f64> {
    MixedEnergy::new(Z0, [0.2, 1.3], k_max(), gamma_k(), held, mapping)
}

// ── Every pixel of [0,1]² a system ────────────────────────────────────────────────────────────────────────────────────

/// Every point of the 65 × 65 grid over `[0,1]²` validates and decodes to a system: `at(u, v)` gives `validate`'s
/// result and the decode's `DEGENERATE` tag.
fn check_every_pixel(name: &str, at: impl Fn(f64, f64) -> (ValidationResult, Option<Degenerate>)) {
    for [u, v] in grid(0.0, 1.0) {
        let (valid, tag) = at(u, v);
        assert!(
            valid == ValidationResult::Valid && tag.is_none(),
            "pixel ({u}, {v}) of {name} is not a system: {valid:?}, {tag:?}"
        );
    }
}

/// `chart`'s check and decode tag at `(u, v)`.
fn system<C: Chart<Param = f64>>(
    chart: &C,
) -> impl Fn(f64, f64) -> (ValidationResult, Option<Degenerate>) + '_ {
    move |u, v| {
        (
            chart.validate(u, v),
            chart.decode::<Defaults, f64>(u, v).degenerate,
        )
    }
}

#[test]
fn energy_axes_warped_every_pixel() {
    let inv = invariant();
    check_every_pixel("(L_z, E)", system(&InvariantLE(inv)));
    check_every_pixel("(L_z, K)", system(&InvariantLK(inv)));
    let burrau = Burrau {
        nu_range: [1.0 / 32.0, 31.0 / 32.0],
        k_max: k_max(),
        gamma_k: gamma_k(),
    };
    check_every_pixel("(ν, K)", system(&burrau));
    let theta = [0.1, core::f64::consts::FRAC_PI_4];
    let theta_k = BurrauThetaK {
        theta_range: theta,
        k_max: k_max(),
        gamma_k: gamma_k(),
    };
    check_every_pixel("Φ_θ,K", system(&theta_k));
    let theta_lz = BurrauThetaLz {
        theta_range: theta,
        k: k_max(),
        lz_fraction: 1.0,
    };
    check_every_pixel("Φ_θ,L_z", system(&theta_lz));
    check_every_pixel("α × E", system(&lone::<AxisE>(0.0, Mapping::Warped)));
    check_every_pixel("α × K", system(&lone::<AxisK>(0.0, Mapping::Warped)));
    check_every_pixel("α × KE", system(&lone::<AxisKE>(0.0, Mapping::Warped)));
    check_every_pixel("α × L_z", system(&lone::<AxisLz>(k_max(), Mapping::Warped)));
    check_every_pixel(
        "α × L_z, K = 0",
        system(&lone::<AxisLz>(0.0, Mapping::Warped)),
    );
    let mass_e: MixedEnergy<ZBeta, AxisE, Defaults, f64> =
        MixedEnergy::new(Z0, [-2.0, 2.0], k_max(), gamma_k(), 0.0, Mapping::Warped);
    check_every_pixel("z_β × E", system(&mass_e));
    let mu_e: MixedEnergy<ZMu1, AxisE, Defaults, f64> =
        MixedEnergy::new(Z0, [-2.0, 2.0], k_max(), gamma_k(), 0.0, Mapping::Warped);
    check_every_pixel("z_μ1 × E", system(&mu_e));
}

negative_control!(
    energy_axes_warped_every_pixel,
    "a lone E axis mapped linearly onto [U₀, U₀ + K_max] leaves the pixels whose own U lies above E not a system, so it \
     must fail",
    expected = "is not a system",
    check_every_pixel("α × E, linear", system(&lone::<AxisE>(0.0, Mapping::Linear)))
);

/// A lone `L_z` axis's line of the warp at the held `K`, its `L_max` taken at `k_line`: the warp's when `k_line` is the
/// held `K`.
fn lone_lz_line(k_line: f64) -> impl Fn(f64, f64) -> (ValidationResult, Option<Degenerate>) {
    let chart = lone::<AxisLz>(k_max(), Mapping::Warped);
    move |u, v| {
        let mut z = Z0;
        z[0] = Alpha::control_at::<Defaults, f64>(0.2 + 1.1 * u, &LinkParams::DEFAULT);
        let rule = Rule {
            k0: k_max(),
            weight: 0.0,
            bottom_weight: 0.0,
            u_ref: 0.0,
            s2: 0.0,
            lz: (v + v - 1.0) * invariant::l_max(k_line),
            lz_on_warp: false,
        };
        let (d, _) = decode_rule::<Defaults, f64>(rule, &Latent::new(z), &LinkParams::DEFAULT);
        (chart.validate(u, v), d.degenerate)
    }
}

#[test]
fn energy_axes_warped_held_k() {
    check_every_pixel("α × L_z's line", lone_lz_line(k_max()));
}

negative_control!(
    energy_axes_warped_held_k,
    "an L_z line whose L_max is taken at a K above the held one puts its edge pixels outside the feasible region, so \
     it must fail",
    expected = "is not a system",
    check_every_pixel("α × L_z's line, wrong K", lone_lz_line(2.0 * k_max()))
);

/// A lone `L_z` axis decodes its line of the warp at the held `K`: `K(p) = K` and `L_z(p) = (2t − 1)·L_max(K)`, each
/// within dd_decoder test 8's tolerances, at every pixel of the grid; `line(t)` is the line's `2t − 1` as the check
/// reads it.
fn check_lone_lz(line: fn(f64) -> f64) {
    let held = k_max();
    let chart = lone::<AxisLz>(held, Mapping::Warped);
    let eps = f64::EPSILON;
    let l_max = invariant::l_max(held);
    for [u, v] in grid(0.0, 1.0) {
        let (lz, k) = lz_k(&chart.decode::<Defaults, f64>(u, v));
        let want = line(v) * l_max;
        assert!(
            (k - held).abs() <= TOL_K * eps * held && (lz - want).abs() <= TOL_L * eps * l_max,
            "the lone L_z axis at ({u}, {v}) decodes L_z = {lz}, K = {k}, not (2t − 1)·L_max(K) = {want} at K = {held}"
        );
    }
}

#[test]
fn energy_axes_warped_lone_lz() {
    check_lone_lz(|t| t + t - 1.0);
}

negative_control!(
    energy_axes_warped_lone_lz,
    "the line read as 1 − 2t, L_z's sign flipped, must fail",
    expected = "not (2t − 1)·L_max(K)",
    check_lone_lz(|t| 1.0 - t - t)
);

/// The default mapping is the chart's own, bit for bit: decode, `map` and `validate` over the grid and past it.
fn check_own<C, W>(name: &str, chart: &C, mapped: &W)
where
    C: ChartDecode<Param = f64>,
    W: ChartDecode<Param = f64>,
{
    for [u, v] in grid(-0.5, 1.5) {
        assert!(
            bits(&mapped.decode::<Defaults, f64>(u, v))
                == bits(&chart.decode::<Defaults, f64>(u, v))
                && bits(&mapped.decode_at::<Defaults, f64>(u, v))
                    == bits(&chart.decode_at::<Defaults, f64>(u, v))
                && format!("{:?}", mapped.map::<f64>(u, v))
                    == format!("{:?}", chart.map::<f64>(u, v))
                && mapped.validate(u, v) == chart.validate(u, v),
            "{name} at ({u}, {v}) is not bitwise its own chart"
        );
    }
}

fn mapped_all(mapping: Mapping) -> [Mapping; 2] {
    [mapping, mapping]
}

#[test]
fn energy_axes_warped_bitwise_own() {
    let inv = invariant();
    let warped = mapped_all(Mapping::Warped);
    check_own(
        "(L_z, E)",
        &InvariantLE(inv),
        &Mapped::<_, Defaults>::new(InvariantLE(inv), warped),
    );
    check_own(
        "(L_z, K)",
        &InvariantLK(inv),
        &Mapped::<_, Defaults>::new(InvariantLK(inv), warped),
    );
    let burrau = Burrau {
        nu_range: [0.2, 0.9],
        k_max: k_max(),
        gamma_k: gamma_k(),
    };
    check_own(
        "(ν, K)",
        &burrau,
        &Mapped::<_, Defaults>::new(burrau, warped),
    );
    let theta_k = BurrauThetaK {
        theta_range: [0.1, 0.7],
        k_max: k_max(),
        gamma_k: gamma_k(),
    };
    check_own(
        "Φ_θ,K",
        &theta_k,
        &Mapped::<_, Defaults>::new(theta_k, warped),
    );
}

negative_control!(
    energy_axes_warped_bitwise_own,
    "a chart under the linear option is not the warped chart, so it must fail",
    expected = "is not bitwise its own chart",
    {
        let inv = invariant();
        let linear =
            Mapped::<_, Defaults>::new(InvariantLK(inv), [Mapping::Warped, Mapping::Linear]);
        check_own("(L_z, K)", &InvariantLK(inv), &linear);
    }
);

/// A mapped chart is its chart and its mappings, and no more: equal where both are, unequal where either differs, and
/// its debug form names both.
fn check_mapped_value(other: Invariant<f64>) {
    let inv = invariant();
    let at = |i: Invariant<f64>, m: [Mapping; 2]| Mapped::<_, Defaults>::new(InvariantLK(i), m);
    let warped = mapped_all(Mapping::Warped);
    let linear = [Mapping::Warped, Mapping::Linear];
    assert!(
        at(inv, linear) == at(inv, linear)
            && at(inv, linear) != at(inv, warped)
            && at(inv, linear) != at(other, linear),
        "a mapped chart's equality is not its chart's and its mappings'"
    );
    let text = format!("{:?}", at(inv, linear));
    assert!(
        text.starts_with("Mapped {")
            && text.contains(&format!("{:?}", InvariantLK(inv)))
            && text.contains("[Warped, Linear]"),
        "the debug form {text}"
    );
}

#[test]
fn energy_axis_linear_option_mapped_value() {
    check_mapped_value(off_placeholders());
}

negative_control!(
    energy_axis_linear_option_mapped_value,
    "the same chart read as another must fail",
    expected = "is not its chart's and its mappings'",
    check_mapped_value(invariant())
);

/// The warp's rule (`invariant_rule` through `decode_rule`) is the invariant chart's own decode, bit for bit, over the
/// grid, on `inv`: the rule's machinery adds nothing to the warp. `through_e` forms `K*` as `(U + K(t)) − U` (the
/// control), rounding off the chart's `K* = K(t)`.
fn check_rule(inv: Invariant<f64>, through_e: bool) {
    let u_pot = kernel::chart::energy::centre_potential::<Defaults, f64>(
        &inv.controls(),
        &LinkParams::DEFAULT,
    );
    for [u, v] in grid(0.0, 1.0) {
        for energy in [false, true] {
            let mut rule = kernel::chart::energy::invariant_rule(
                &inv,
                mapped_all(Mapping::Warped),
                energy,
                0.0,
                u,
                v,
            );
            if through_e {
                rule.k0 = (u_pot + rule.k0) - u_pot;
            }
            let (d, _) = decode_rule::<Defaults, f64>(rule, &inv.frozen(), &LinkParams::DEFAULT);
            let own = InvariantLK(inv).decode::<Defaults, f64>(u, v);
            assert!(
                bits(&d) == bits(&own),
                "the warp's rule at ({u}, {v}) is not the chart's decode"
            );
        }
    }
}

/// An invariant chart off the placeholders, `K_max = 0.3`, `γ_K = 1.5`, whose `K(t)` is not a short dyadic.
fn off_placeholders() -> Invariant<f64> {
    Invariant {
        k_max: 0.3,
        gamma_k: 1.5,
        ..invariant()
    }
}

#[test]
fn energy_axes_warped_rule_is_the_warp() {
    check_rule(invariant(), false);
    check_rule(off_placeholders(), false);
}

negative_control!(
    energy_axes_warped_rule_is_the_warp,
    "a rule reading the potential on the warp (E = U + K(t) then K* = E − U) rounds off the chart's K*, so it must fail",
    expected = "is not the chart's decode",
    check_rule(off_placeholders(), true)
);

/// A lone `E` axis decodes `E = U + K_max·t^γ_K`, `U` the pixel's own potential (which varies along `α`): `K(p)` is
/// `K_max·t^γ_K` and `L_z(p)` the held 0, each within dd_decoder test 8's tolerances.
fn check_lone_e(chart: &MixedEnergy<Alpha, AxisE, Defaults, f64>) {
    let eps = f64::EPSILON;
    let mut potentials = Vec::new();
    for [u, v] in grid(0.0, 1.0) {
        let d = chart.decode::<Defaults, f64>(u, v);
        let (lz, k) = lz_k(&d);
        let want = k_max() * v.powf(gamma_k());
        let e = d.descriptor.V_0 + want;
        assert!(
            (k - want).abs() <= TOL_K * eps * want.max(f64::MIN_POSITIVE) + f64::MIN_POSITIVE
                && lz.abs() <= TOL_L * eps * (2.0 * want).sqrt().max(f64::MIN_POSITIVE)
                && (d.descriptor.V_0 + d.descriptor.K_0 - e).abs() <= 1e-12 * (1.0 + e.abs()),
            "the lone E axis at ({u}, {v}) does not decode E = U + K_max·t^γ_K: K = {k}, want {want}, L_z = {lz}"
        );
        potentials.push(d.descriptor.V_0);
    }
    let spread = potentials.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
        - potentials.iter().cloned().fold(f64::INFINITY, f64::min);
    assert!(
        spread > 1e-3,
        "the lone E axis's U does not vary across the window"
    );
}

#[test]
fn energy_axes_warped_lone_e() {
    check_lone_e(&lone::<AxisE>(0.0, Mapping::Warped));
}

negative_control!(
    energy_axes_warped_lone_e,
    "E mapped linearly from the centre's U puts K* = E − U off K_max·t^γ_K, so it must fail",
    expected = "does not decode E = U + K_max·t^γ_K",
    check_lone_e(&lone::<AxisE>(0.0, Mapping::Linear))
);

/// A lone `E` axis under the linear option decodes `E = U₀ + K_max·t`, `U₀` the slice centre's potential, wherever
/// `validate` takes the pixel: `K* = E − U` at the pixel's own `U`, which varies along `α`, so the decoded `K` is not
/// `K_max·t` there.
fn check_linear_lone_e(chart: &MixedEnergy<Alpha, AxisE, Defaults, f64>) {
    let u0 = kernel::chart::energy::centre_potential::<Defaults, f64>(
        &chart.frozen,
        &LinkParams::DEFAULT,
    );
    let (mut valid, mut off) = (0, 0);
    for [u, v] in grid(0.0, 1.0) {
        if chart.validate(u, v) != ValidationResult::Valid {
            continue;
        }
        valid += 1;
        let d = chart.decode::<Defaults, f64>(u, v);
        let e = d.descriptor.V_0 + d.descriptor.K_0;
        let want = u0 + k_max() * v;
        assert!(
            (e - want).abs() <= 1e-12 * (1.0 + want.abs()),
            "the linear E axis at ({u}, {v}) decodes E = {e}, not U₀ + K_max·t = {want}"
        );
        off += u32::from((d.descriptor.K_0 - k_max() * v).abs() > 1e-6);
    }
    assert!(
        valid > 0 && off > 0,
        "{valid} valid pixels, {off} with K* ≠ K_max·t"
    );
}

#[test]
fn energy_axis_linear_option_lone_e() {
    check_linear_lone_e(&lone::<AxisE>(0.0, Mapping::Linear));
}

negative_control!(
    energy_axis_linear_option_lone_e,
    "the warped E axis decodes U + K_max·t^γ_K, not U₀ + K_max·t, so it must fail",
    expected = "not U₀ + K_max·t",
    check_linear_lone_e(&lone::<AxisE>(0.0, Mapping::Warped))
);

/// A lone `K` axis beside `α`.
type LoneK = MixedEnergy<Alpha, AxisK, Defaults, f64>;
/// A mass-ratio axis beside `z_α`.
type RatioAlpha = MixedMassRatio<ZAlpha, Defaults, f64>;

/// A physical-quantity mixed-axis chart is its parameters and no more: equal where every one is, unequal where any
/// one differs; its debug form names the chart.
fn check_physical_values(differ: bool) {
    let e = lone::<AxisK>(0.0, Mapping::Warped);
    let edit = |f: &dyn Fn(&mut LoneK)| {
        let mut c = e;
        f(&mut c);
        c
    };
    let changed = [
        edit(&|c| c.frozen = [0.0; 8]),
        edit(&|c| c.a_range = [0.0, 1.0]),
        edit(&|c| c.top = 2.0),
        edit(&|c| c.bottom = 0.5),
        edit(&|c| c.gamma_k = 1.0),
        edit(&|c| c.held = 0.5),
        edit(&|c| c.mapping = Mapping::Linear),
    ];
    for c in changed {
        let copy = c;
        assert!(
            (c != e) == differ && c == copy,
            "a lone K chart's equality is not its parameters': {c:?}"
        );
    }
    let r = ratio_chart([0.1, 10.0], Mapping::Warped);
    let edit = |f: &dyn Fn(&mut RatioAlpha)| {
        let mut c = r;
        f(&mut c);
        c
    };
    let changed = [
        edit(&|c| c.frozen = [0.0; 8]),
        edit(&|c| c.a_range = [0.0, 1.0]),
        edit(&|c| c.ratio = [0.2, 5.0]),
        edit(&|c| c.bodies = [1, 2]),
        edit(&|c| c.held = 0.25),
        edit(&|c| c.mapping = Mapping::Linear),
    ];
    for c in changed {
        let copy = c;
        assert!(
            (c != r) == differ && c == copy,
            "a mass-ratio chart's equality is not its parameters': {c:?}"
        );
    }
    let (te, tr) = (format!("{e:?}"), format!("{r:?}"));
    assert!(
        te.starts_with("MixedEnergy {")
            && te.contains("held: 0.0")
            && tr.starts_with("MixedMassRatio {")
            && tr.contains("bodies: [0, 1]"),
        "the debug forms {te} and {tr}"
    );
}

#[test]
fn physical_axis_warps_values() {
    check_physical_values(true);
}

negative_control!(
    physical_axis_warps_values,
    "charts that differ in one parameter read as equal must fail",
    expected = "equality is not its parameters'",
    check_physical_values(false)
);

/// A lone physical axis's check over `[−¼, 1¼]²`: the vertical axis clamped past each bounded
/// side, as its declared types say, the horizontal `α` clamped to its domain; a point that moved is `Clamp`, naming
/// `α`'s domain where `α` moved and `vertical` otherwise, onto a system; a warped chart refuses nothing in the window, a
/// linear one only points whose construction fails. A non-finite coordinate is refused, naming its axis.
fn check_past<Q: EnergyAxis>(chart: &MixedEnergy<Alpha, Q, Defaults, f64>, vertical: Constraint) {
    let name = format!("α × {:?} {:?}", Q::QUANTITY, chart.mapping);
    let p = LinkParams::DEFAULT;
    let feasible = |u, v| chart.decode_from(chart.frozen, u, v, &p).1 != Outcome::Infeasible;
    let sides = chart.extension();
    let bounded = |t| t == ExtensionType::Bounded;
    let warped = chart.mapping == Mapping::Warped;
    let (mut across, mut up) = (0, 0);
    for [u, v] in grid(-0.25, 1.25) {
        let mut cv = v;
        if bounded(sides.below) {
            cv = cv.max(0.0);
        }
        if bounded(sides.above) {
            cv = cv.min(1.0);
        }
        match chart.validate(u, v) {
            ValidationResult::Valid => assert!(
                cv == v && feasible(u, v),
                "{name}: ({u}, {v}) is valid past a bounded side, or not a system"
            ),
            ValidationResult::Clamp {
                u: cu,
                v: got,
                moved,
                failed,
            } => {
                assert!(
                    got == cv
                        && moved == [cu != u, cv != v]
                        && (cu, cv) != (u, v)
                        && feasible(cu, cv)
                        && failed
                            == if cu != u {
                                Constraint::AxisDomain
                            } else {
                                vertical
                            },
                    "{name}: ({u}, {v}) is clamped to ({cu}, {got}), {moved:?}, naming {failed:?}"
                );
                across += u32::from(cu != u);
                up += u32::from(cv != v);
            }
            ValidationResult::Reject { failed } => assert!(
                !warped && failed == Constraint::KAboveLzBound,
                "{name}: ({u}, {v}) is refused, naming {failed:?}"
            ),
            other => panic!("{name}: ({u}, {v}) gives {other:?}"),
        }
    }
    let clamps_up = bounded(sides.below) || bounded(sides.above);
    assert!(
        across > 0 && (up > 0) == clamps_up,
        "{name}: {across} clamped across, {up} up"
    );
    for (u, v, failed) in [
        (f64::NAN, 0.5, Constraint::AxisDomain),
        (f64::NEG_INFINITY, f64::NAN, Constraint::AxisDomain),
        (0.5, f64::NAN, vertical),
        (0.5, f64::INFINITY, vertical),
    ] {
        assert_eq!(
            chart.validate(u, v),
            ValidationResult::Reject { failed },
            "{name}: ({u}, {v})"
        );
    }
}

/// [`check_past`] on each lone axis under each mapping, `lz` the constraint read for the `L_z` axis.
fn check_lone_past(lz: Constraint) {
    let k = Constraint::KNonNegative;
    for mapping in [Mapping::Warped, Mapping::Linear] {
        check_past(&lone::<AxisK>(0.0, mapping), k);
        check_past(&lone::<AxisE>(0.0, mapping), k);
        check_past(&lone::<AxisVirial>(0.0, mapping), k);
        check_past(&lone::<AxisLz>(k_max(), mapping), lz);
    }
    let mass: MixedEnergy<ZMu1, AxisK, Defaults, f64> =
        MixedEnergy::new(Z0, [-2.0, 2.0], k_max(), gamma_k(), 0.0, Mapping::Warped);
    let alpha = lone::<AxisK>(0.0, Mapping::Warped);
    assert!(
        mass.forbids_energy_normalisation()
            && alpha.forbids_energy_normalisation()
            && mass.requires_per_pixel_mass()
            && !alpha.requires_per_pixel_mass(),
        "the lone K charts' flags"
    );
}

#[test]
fn energy_axes_warped_past_edges() {
    check_lone_past(Constraint::KAboveLzBound);
}

negative_control!(
    energy_axes_warped_past_edges,
    "an L_z axis read as naming K ≥ 0 where it is clamped must fail",
    expected = "naming",
    check_lone_past(Constraint::KNonNegative)
);

// ── The t axis continues past t = 1, bounded below t = 0; s bounded ───────────────────────────────────────────────────

/// The `t` axis declared `sides` against what its formula `k(t)` decodes past each edge: past an affine side every
/// pixel is a system the square does not draw, `K` finite and above `K_max` (past `t = 1`) or outside `[0, K_max]`
/// (below `t = 0`); past a bounded side `validate(t)` refuses it.
fn check_t_sides(name: &str, sides: Sides, k: impl Fn(f64) -> f64, valid: impl Fn(f64) -> bool) {
    for i in 1..=32 {
        let past = f64::from(i) / 64.0;
        for (t, side) in [(1.0 + past, sides.above), (-past, sides.below)] {
            let kt = k(t);
            match side {
                ExtensionType::Affine => assert!(
                    kt.is_finite() && !(0.0..=k_max()).contains(&kt) && kt >= 0.0 && valid(t),
                    "{name} past its affine side at t = {t} decodes K = {kt}: not a system, or one the square draws"
                ),
                _ => assert!(!valid(t), "{name} past its bounded side at t = {t} is a system"),
            }
        }
    }
}

/// The warp's sides on `(L_z, K)`, `(L_z, E)` and `(ν, K)` at the warp's `γ_K = gamma`: declared types, the `t > 1`
/// side decoding `K = K_max·t^γ_K` and validating, the `s` axis refused past either edge. `below` overrides the `t`
/// axis's declared below side (the control).
fn check_r508(gamma: f64, below: Option<ExtensionType>) {
    let inv = Invariant {
        gamma_k: gamma,
        ..invariant()
    };
    let le = Mapped::<_, Defaults>::new(InvariantLE(inv), mapped_all(Mapping::Warped));
    let lk = Mapped::<_, Defaults>::new(InvariantLK(inv), mapped_all(Mapping::Warped));
    let burrau = Mapped::<_, Defaults>::new(
        Burrau {
            nu_range: [0.2, 0.9],
            k_max: k_max(),
            gamma_k: gamma,
        },
        mapped_all(Mapping::Warped),
    );
    let t_sides = Sides {
        below: ExtensionType::Bounded,
        above: ExtensionType::Affine,
    };
    for sides in [le.extension(), lk.extension(), burrau.extension()] {
        assert_eq!(
            sides[1], t_sides,
            "the warp's t axis is not bounded below 0 and affine past 1"
        );
    }
    assert_eq!(
        le.extension()[0],
        Sides::both(ExtensionType::Bounded),
        "the warp's s axis is not bounded"
    );
    let declared = Sides {
        below: below.unwrap_or(t_sides.below),
        ..t_sides
    };
    let k_of = |d: Decoded<f64>| lz_k(&d).1;
    check_t_sides(
        "(L_z, K)",
        declared,
        |t| k_of(lk.decode::<Defaults, f64>(0.5, t)),
        |t| lk.validate(0.5, t) == ValidationResult::Valid,
    );
    check_t_sides(
        "(L_z, E)",
        declared,
        |t| k_of(le.decode::<Defaults, f64>(0.25, t)),
        |t| le.validate(0.25, t) == ValidationResult::Valid,
    );
    check_t_sides(
        "(ν, K)",
        declared,
        |t| k_of(burrau.decode::<Defaults, f64>(0.5, t)),
        |t| burrau.validate(0.5, t) == ValidationResult::Valid,
    );
    for [u, t] in grid(0.0, 1.0) {
        let v = 1.5 * t;
        let (_, k) = lz_k(&lk.decode::<Defaults, f64>(u, v));
        let want = k_max() * v.powf(gamma);
        assert!(
            (k - want).abs() <= TOL_K * f64::EPSILON * want + f64::MIN_POSITIVE
                && lk.validate(u, v) == ValidationResult::Valid
                && le.validate(u, v) == ValidationResult::Valid,
            "(L_z, K) at ({u}, {v}) is not the warp's formula continued"
        );
        for s in [-u / 8.0 - 1e-9, 1.0 + u / 8.0 + 1e-9] {
            assert!(
                lk.validate(s, v) != ValidationResult::Valid
                    && le.validate(s, v) != ValidationResult::Valid,
                "the s axis past its edge at ({s}, {v}) is a system"
            );
        }
    }
}

/// The area statistics' count through the warp's types on `(L_z, E)`, at each edge and just past it: `s` past
/// either edge and `t < 0` are the domain's end, `t > 1` is counted, a system or forbidden by `validate`, and the edges
/// themselves are inside; a periodic or pole-crossing side alone is not counted, and a bounded one beside it wins.
fn check_warped_count(sides: [Sides; 2]) {
    let past = 1e-9;
    let cases = [
        ([0.5, 0.0], true, Count::System),
        ([0.0, 1.0], true, Count::System),
        ([1.0, 0.5], false, Count::Forbidden),
        ([0.5, -past], true, Count::DomainEnd),
        ([-past, 0.5], true, Count::DomainEnd),
        ([1.0 + past, 0.5], true, Count::DomainEnd),
        ([0.5, 1.0 + past], true, Count::System),
        ([0.5, 1.25], false, Count::Forbidden),
    ];
    for (at, valid, want) in cases {
        assert_eq!(
            count(sides, at, valid),
            want,
            "the warp's count at {at:?}, valid {valid}"
        );
    }
    let periodic = Sides::both(ExtensionType::Periodic);
    let pole = Sides::both(ExtensionType::PoleCrossing);
    let affine = Sides::both(ExtensionType::Affine);
    for (types, want) in [
        ([periodic, affine], Count::NotCounted),
        ([affine, pole], Count::NotCounted),
        ([periodic, sides[0]], Count::DomainEnd),
    ] {
        assert_eq!(
            count(types, [1.5, 1.5], true),
            want,
            "the count past {types:?}"
        );
    }
}

#[test]
fn energy_axes_warped_count() {
    let le = Mapped::<_, Defaults>::new(InvariantLE(invariant()), mapped_all(Mapping::Warped));
    check_warped_count(le.extension());
}

negative_control!(
    energy_axes_warped_count,
    "the linear option's types count the pixels past s's edges, so the warp's count must fail on them",
    expected = "the warp's count at",
    {
        let le = Mapped::<_, Defaults>::new(InvariantLE(invariant()), mapped_all(Mapping::Linear));
        check_warped_count(le.extension());
    }
);

#[test]
fn energy_axes_warped_t_continues() {
    check_r508(gamma_k(), None);
}

negative_control!(
    energy_axes_warped_t_continues,
    "the t axis declared affine below t = 0 at the even γ_K = 2 draws the t > 0 side's systems again (the fold), so it \
     must fail",
    expected = "past its affine side",
    check_r508(2.0, Some(ExtensionType::Affine))
);

#[test]
fn energy_axes_warped_t_continues_non_integer() {
    check_r508(1.5, None);
}

negative_control!(
    energy_axes_warped_t_continues_non_integer,
    "the t axis declared affine below t = 0 at a non-integer γ_K decodes no real K there, so it must fail",
    expected = "past its affine side",
    check_r508(1.5, Some(ExtensionType::Affine))
);

// ── The mass ratio through the mass link ──────────────────────────────────────────────────────────────────────────────

/// Every pixel of the grid over `[lo, hi]²` decodes masses positive and summing to 1, `masses(u, v)` the decoded masses.
fn check_simplex(name: &str, lo: f64, hi: f64, masses: impl Fn(f64, f64) -> [f64; 3]) {
    for [u, v] in grid(lo, hi) {
        let m = masses(u, v);
        assert!(
            m.iter().all(|&x| x > 0.0) && (m.iter().sum::<f64>() - 1.0).abs() <= 4.0 * f64::EPSILON,
            "{name} at ({u}, {v}) has masses {m:?}, not positive or not summing to 1"
        );
    }
}

fn ratio_chart(asked: [f64; 2], mapping: Mapping) -> MixedMassRatio<ZAlpha, Defaults, f64> {
    MixedMassRatio::new(
        Z0,
        [-2.0, 2.0],
        asked,
        [0, 1],
        mapping,
        &LinkParams::DEFAULT,
    )
    .expect("a ratio range")
}

#[test]
fn energy_axes_warped_mass_ratio() {
    for mapping in [Mapping::Warped, Mapping::Linear] {
        let chart = ratio_chart([0.25, 4.0], mapping);
        check_simplex("the mass-ratio axis", -0.5, 1.5, |u, v| {
            chart.decode::<Defaults, f64>(u, v).ic.m
        });
    }
}

negative_control!(
    energy_axes_warped_mass_ratio,
    "masses set from a ratio range reaching below 0 directly, not through the link, go negative, so it must fail",
    expected = "not positive or not summing to 1",
    {
        let chart = ratio_chart([-0.5, 4.0], Mapping::Linear);
        check_simplex("the ratio's masses", 0.0, 1.0, |_, v| ratio_masses([0, 1], chart.held, chart.ratio_at(v)));
    }
);

// ── The linear option ─────────────────────────────────────────────────────────────────────────────────────────────────

/// On `(L_z, E)` under the linear option: a pixel is not a system exactly where `|L_z| > √(2I(E − U))`, there are
/// some (the parabola's corners), each is never integrated (its decode `DEGENERATE(INVARIANT_INFEASIBLE)`,
/// `decode_failed`) and none warns; `decode` gives the decode the classification reads.
fn check_linear_corners(decode: impl Fn(f64, f64) -> Decoded<f64>) {
    let inv = invariant();
    let chart = Mapped::<_, Defaults>::new(InvariantLE(inv), mapped_all(Mapping::Linear));
    let lin = invariant::l_max(k_max());
    let mut blank = 0;
    for [u, v] in grid(0.0, 1.0) {
        let (k, lz) = (k_max() * v, (u + u - 1.0) * lin);
        let outside = infeasible(1.0, k, lz);
        let valid = chart.validate(u, v) == ValidationResult::Valid;
        assert!(
            valid != outside,
            "({u}, {v}) is classified against the parabola wrongly"
        );
        if outside {
            blank += 1;
            assert!(
                decode(u, v).degenerate == Some(Degenerate::InvariantInfeasible),
                "the corner pixel ({u}, {v}) is integrated"
            );
        }
    }
    assert!(blank > 0, "the linear option leaves no corner");
    assert!(
        !decoder_bug_warning(&chart.mapping),
        "a linear chart's corners warn"
    );
    assert!(
        decoder_bug_warning(&mapped_all(Mapping::Warped)),
        "a warped chart warns of nothing"
    );
}

/// How far past a projected `s` the parabola's outside must begin: `10⁻⁹`, a hair, as `s`'s ulps near the edge are
/// finer than `L_z`'s.
const OFF_EDGE: f64 = 1e-9;

/// How a mapped invariant chart's check reads at each point: `validate`, the construction's verdict at a point, and
/// whether its `L_z` axis is warped, with the constraints its own chart names below `t = 0` and past the parabola.
struct Projection<'a> {
    name: &'a str,
    validate: &'a dyn Fn(f64, f64) -> ValidationResult,
    feasible: &'a dyn Fn(f64, f64) -> bool,
    warped_s: bool,
    low: Constraint,
    wide: Constraint,
}

/// Over `[−¼, 1¼]²`, the check of a mapped invariant chart with a linear axis: a valid point is feasible; any
/// other is projected to `t = max(t, 0)` and, past the parabola, a warped `L_z` clamped to `s`'s edge and a linear one
/// moved to a feasible `s` on its own side on the parabola, [`OFF_EDGE`] further out infeasible (at `t = 0`, `K = 0`,
/// that is `½`); the constraint named is `low` where `t` moved, else `wide`. A non-finite coordinate is refused,
/// naming its axis.
fn check_projection(c: &Projection) {
    let name = c.name;
    let (mut moved, mut valid) = (0, 0);
    for [u, v] in grid(-0.25, 1.25) {
        match (c.validate)(u, v) {
            ValidationResult::Valid => {
                valid += 1;
                assert!(
                    v >= 0.0 && (!c.warped_s || (0.0..=1.0).contains(&u)) && (c.feasible)(u, v),
                    "{name}: ({u}, {v}) is valid and not a system"
                );
            }
            ValidationResult::Project { u: s, v: t, failed } => {
                assert!(
                    t == v.max(0.0) && (s, t) != (u, v) && (c.feasible)(s, t),
                    "{name}: ({u}, {v}) is projected to ({s}, {t}), not a system on the edge"
                );
                assert_eq!(
                    failed,
                    if t != v { c.low } else { c.wide },
                    "{name}: the constraint ({u}, {v}) names"
                );
                if c.warped_s {
                    assert_eq!(s, u.clamp(0.0, 1.0), "{name}: s at ({u}, {v})");
                } else if s != u {
                    moved += 1;
                    let out = if u > 0.5 { s + OFF_EDGE } else { s - OFF_EDGE };
                    assert!(
                        (s - 0.5) * (u - 0.5) >= 0.0 && !(c.feasible)(out, t),
                        "{name}: ({u}, {v}) moves to {s}, not the nearest feasible s"
                    );
                }
            }
            other => panic!("{name}: ({u}, {v}) gives {other:?}"),
        }
    }
    assert!(
        valid > 0 && (c.warped_s || moved > 0),
        "{name}: {valid} valid, {moved} moved"
    );
    for (u, v, failed) in [
        (f64::NAN, 0.5, c.wide),
        (f64::INFINITY, 0.5, c.wide),
        (0.5, f64::NAN, c.low),
        (0.5, f64::NEG_INFINITY, c.low),
    ] {
        assert_eq!(
            (c.validate)(u, v),
            ValidationResult::Reject { failed },
            "{name}: ({u}, {v})"
        );
    }
}

/// [`check_projection`] on `(L_z, K)` and `(L_z, E)` under each mapping with a linear axis, `check` wrapping each
/// chart's `validate`.
fn check_projections(check: fn(ValidationResult) -> ValidationResult) {
    let inv = invariant();
    let z = inv.frozen();
    let p = LinkParams::DEFAULT;
    let linear_s = [Mapping::Linear, Mapping::Warped];
    let linear_t = [Mapping::Warped, Mapping::Linear];
    for mapping in [mapped_all(Mapping::Linear), linear_s, linear_t] {
        let warped_s = mapping[0] == Mapping::Warped;
        let lk = Mapped::<_, Defaults>::new(InvariantLK(inv), mapping);
        check_projection(&Projection {
            name: &format!("(L_z, K) {mapping:?}"),
            validate: &|u, v| check(lk.validate(u, v)),
            feasible: &|s, t| lk.decode_from(s, t, &z, &p).1 != Outcome::Infeasible,
            warped_s,
            low: Constraint::KNonNegative,
            wide: Constraint::KAboveLzBound,
        });
        let le = Mapped::<_, Defaults>::new(InvariantLE(inv), mapping);
        check_projection(&Projection {
            name: &format!("(L_z, E) {mapping:?}"),
            validate: &|u, v| check(le.validate(u, v)),
            feasible: &|s, t| le.decode_from(s, t, &z, &p).1 != Outcome::Infeasible,
            warped_s,
            low: Constraint::LzEParabola,
            wide: Constraint::LzEParabola,
        });
    }
}

/// The check as the chart gives it.
fn as_given(r: ValidationResult) -> ValidationResult {
    r
}

#[test]
fn energy_axis_linear_option_projection() {
    check_projections(as_given);
}

negative_control!(
    energy_axis_linear_option_projection,
    "a check that projects a refused linear L_z 10⁻⁶ inside the parabola lands off it, so it must fail",
    expected = "not the nearest feasible s",
    check_projections(|r| match r {
        ValidationResult::Project { u: s, v, failed } if s != 0.5 => ValidationResult::Project {
            u: if s > 0.5 { s - 1e-6 } else { s + 1e-6 },
            v,
            failed,
        },
        other => other,
    })
);

#[test]
fn energy_axis_linear_option_corners() {
    let chart = Mapped::<_, Defaults>::new(InvariantLE(invariant()), mapped_all(Mapping::Linear));
    check_linear_corners(|u, v| chart.decode::<Defaults, f64>(u, v));
}

negative_control!(
    energy_axis_linear_option_corners,
    "corner pixels decoded as the warp's feasible states would be integrated, so it must fail",
    expected = "is integrated",
    {
        let warped = InvariantLE(invariant());
        check_linear_corners(|u, v| warped.decode::<Defaults, f64>(u, v));
    }
);

/// The pixels both mappings share, untilted: the row `t = 1` and the point `(½, 0)` decode to the same
/// state, bit for bit, and the column `s = ½` has `L_z = 0` under both; `extra` adds points the check asserts equal
/// too (the control's centre).
fn check_shared(extra: &[[f64; 2]]) {
    let inv = invariant();
    for (energy, name) in [(true, "(L_z, E)"), (false, "(L_z, K)")] {
        let decode = |mapping: Mapping, u: f64, v: f64| {
            if energy {
                Mapped::<_, Defaults>::new(InvariantLE(inv), mapped_all(mapping))
                    .decode::<Defaults, f64>(u, v)
            } else {
                Mapped::<_, Defaults>::new(InvariantLK(inv), mapped_all(mapping))
                    .decode::<Defaults, f64>(u, v)
            }
        };
        let row = (0..N).map(|i| [f64::from(i) / f64::from(N - 1), 1.0]);
        for [u, v] in row.chain([[0.5, 0.0]]).chain(extra.iter().copied()) {
            assert!(
                bits(&decode(Mapping::Warped, u, v)) == bits(&decode(Mapping::Linear, u, v)),
                "{name} at ({u}, {v}) differs between the mappings"
            );
        }
        for j in 0..N {
            let v = f64::from(j) / f64::from(N - 1);
            for mapping in [Mapping::Warped, Mapping::Linear] {
                let (lz, k) = lz_k(&decode(mapping, 0.5, v));
                assert!(
                    lz.abs() <= TOL_L * f64::EPSILON * (2.0 * k).sqrt().max(f64::MIN_POSITIVE),
                    "{name} on the column s = ½ at t = {v} has L_z = {lz}"
                );
            }
        }
    }
}

#[test]
fn energy_axis_linear_option_shared() {
    check_shared(&[]);
}

negative_control!(
    energy_axis_linear_option_shared,
    "the centre (½, ½) decodes K_max·2^(−γ_K) warped and K_max/2 linear, equal only at γ_K = 1, so asserting it equal \
     must fail",
    expected = "differs between the mappings",
    check_shared(&[[0.5, 0.5]])
);

/// The area statistics' count over the window `[−¼, 1¼]²` of `(L_z, E)` under the linear option, through `sides`:
/// every pixel is counted (both axes affine) and exactly those `validate` refuses are forbidden.
fn check_linear_count(sides: [Sides; 2]) {
    let chart = Mapped::<_, Defaults>::new(InvariantLE(invariant()), mapped_all(Mapping::Linear));
    let (mut forbidden, mut refused, mut total) = (0, 0, 0);
    for [u, v] in grid(-0.25, 1.25) {
        let valid = chart.validate(u, v) == ValidationResult::Valid;
        refused += u32::from(!valid);
        match count(sides, [u, v], valid) {
            Count::Forbidden => {
                forbidden += 1;
                total += 1;
            }
            Count::System => total += 1,
            Count::DomainEnd | Count::NotCounted => {}
        }
    }
    assert!(
        forbidden == refused && total == N * N && forbidden > 0,
        "R-408's count of the linear chart is not B1's: {forbidden} forbidden of {total}, {refused} refused"
    );
}

#[test]
fn energy_axis_linear_option_count() {
    let chart = Mapped::<_, Defaults>::new(InvariantLE(invariant()), mapped_all(Mapping::Linear));
    assert_eq!(chart.extension(), [Sides::both(ExtensionType::Affine); 2]);
    check_linear_count(chart.extension());
}

negative_control!(
    energy_axis_linear_option_count,
    "the warp's types on the linear chart make its pixels past the edges the domain's end, out of the count, so it must \
     fail",
    expected = "is not B1's",
    {
        let warped = Mapped::<_, Defaults>::new(InvariantLE(invariant()), mapped_all(Mapping::Warped));
        check_linear_count(warped.extension());
    }
);

/// The linear option on the Burrau `(ν, K)` chart: `K = K_max·v`, every pixel a system, `v < 0` refused.
#[test]
fn energy_axis_linear_option_burrau() {
    let burrau = Burrau {
        nu_range: [0.2, 0.9],
        k_max: k_max(),
        gamma_k: gamma_k(),
    };
    let chart = Mapped::<_, Defaults>::new(burrau, [Mapping::Warped, Mapping::Linear]);
    check_burrau_linear(&chart, |v| k_max() * v);
}

/// Every pixel of the grid a system with `K(p) = want(v)`, and `v < 0` not.
fn check_burrau_linear<C: Chart<Param = f64>>(chart: &C, want: impl Fn(f64) -> f64) {
    for [u, v] in grid(0.0, 1.0) {
        let (_, k) = lz_k(&chart.decode::<Defaults, f64>(u, v));
        assert!(
            chart.validate(u, v) == ValidationResult::Valid
                && (k - want(v)).abs() <= TOL_K * f64::EPSILON * want(v) + f64::MIN_POSITIVE,
            "the linear K axis at ({u}, {v}) decodes K = {k}, not K_max·v"
        );
    }
    assert!(
        chart.validate(0.5, -0.25) != ValidationResult::Valid,
        "K < 0 is a system"
    );
}

negative_control!(
    energy_axis_linear_option_burrau,
    "the warped (ν, K) chart decodes K_max·v^γ_K, not K_max·v, so it must fail",
    expected = "not K_max·v",
    {
        let burrau = Burrau {
            nu_range: [0.2, 0.9],
            k_max: k_max(),
            gamma_k: gamma_k(),
        };
        check_burrau_linear(&burrau, |v| k_max() * v);
    }
);

// ── The warp per pixel under a tilt ───────────────────────────────────────────────────────────────────────────────────

/// The hidden coordinates a tilt may target on the physical-quantity mixed-axis charts: every control but
/// the other axis's and the physical axis's block, the momenta for an energy axis, the masses for the mass ratio; a
/// slice sets one only where it is hidden. `momenta` and `masses` are the blocks the check reads as written.
fn check_hidden(momenta: [u32; 4], masses: [u32; 2]) {
    let e = lone::<AxisK>(0.0, Mapping::Warped);
    let r = ratio_chart([0.1, 10.0], Mapping::Warped);
    let alpha = Alpha::COORDINATE as u32;
    let z_alpha = ZAlpha::COORDINATE as u32;
    for k in 0..9 {
        let want_e = k < 8 && k != alpha && !momenta.contains(&k);
        let want_r = k < 8 && k != z_alpha && !masses.contains(&k);
        assert!(
            e.hidden(k) == want_e && r.hidden(k) == want_r,
            "control {k} is hidden {} on the lone K chart and {} on the ratio chart",
            e.hidden(k),
            r.hidden(k)
        );
        assert_eq!(
            e.sliced(k, 0.25).map(|c| c.frozen[k as usize]),
            want_e.then_some(0.25),
            "the lone K chart sliced at control {k}"
        );
        assert_eq!(
            r.sliced(k, 0.25).map(|c| c.frozen[k as usize]),
            want_r.then_some(0.25),
            "the ratio chart sliced at control {k}"
        );
    }
}

#[test]
fn energy_warp_per_pixel_hidden() {
    check_hidden([2, 3, 4, 5], [6, 7]);
}

negative_control!(
    energy_warp_per_pixel_hidden,
    "a check that reads the masses as written by the lone K chart must fail",
    expected = "is hidden",
    check_hidden([2, 3, 4, 6], [6, 7])
);

/// A mapped `(L_z, K)` chart's check at a tilt's `(a, b)`, a mass logit shifted: `want` at each point,
/// under each mapping with one axis linear. A warped axis is refused past its bounded side, naming its constraint;
/// past a linear one the construction's exact test decides; a non-finite coordinate names the axis it is on.
fn check_shifted(want: &[([Mapping; 2], [f64; 2], Option<Constraint>)]) {
    let lk = |m| Mapped::<_, Defaults>::new(InvariantLK(invariant()), m);
    let shift = Shift::one(6, 0.1);
    for &(mapping, [a, b], failed) in want {
        let got = lk(mapping).validate_shifted(a, b, &shift, &LinkParams::DEFAULT);
        let want = failed.map_or(ValidationResult::Valid, |failed| ValidationResult::Reject {
            failed,
        });
        assert_eq!(got, want, "{mapping:?} at ({a}, {b})");
    }
}

/// The shifted check's cases: `(mapping, (a, b), the constraint refused or none)`.
const SHIFTED: [([Mapping; 2], [f64; 2], Option<Constraint>); 13] = {
    let (lin, war) = (Mapping::Linear, Mapping::Warped);
    let (low, wide) = (
        Some(Constraint::KNonNegative),
        Some(Constraint::KAboveLzBound),
    );
    [
        ([lin, war], [0.5, -0.1], low),
        ([lin, war], [0.5, 0.0], None),
        ([lin, war], [0.5, 0.5], None),
        ([lin, war], [1.2, 1.5], None),
        ([lin, war], [1.2, 0.5], wide),
        ([lin, war], [f64::NAN, 0.5], wide),
        ([lin, war], [0.5, f64::NAN], low),
        ([war, lin], [0.5, -0.1], wide),
        ([war, lin], [0.5, 0.5], None),
        ([war, lin], [1.0, 0.5], None),
        ([war, lin], [1.2, 0.5], wide),
        ([war, lin], [-0.2, 0.5], wide),
        ([war, lin], [f64::INFINITY, f64::NAN], low),
    ]
};

#[test]
fn energy_warp_per_pixel_shifted_check() {
    check_shifted(&SHIFTED);
}

negative_control!(
    energy_warp_per_pixel_shifted_check,
    "a linear K below t = 0 read as the warp's bounded side, refused by K ≥ 0, must fail",
    expected = "at (0.5, -0.1)",
    check_shifted(&[(
        [Mapping::Warped, Mapping::Linear],
        [0.5, -0.1],
        Some(Constraint::KNonNegative)
    )])
);

// ── PE, the virial ratio and the mass ratio ───────────────────────────────────────────────────────────────────────────

/// No chart offers `PE` (`written` refuses it, and its extension with it); every other quantity is written.
fn check_pe(written: impl Fn(Quantity) -> Result<(), Refused>) {
    for q in Quantity::ALL {
        let offered = written(q).is_ok();
        assert!(
            offered == (q != Quantity::PE),
            "{q:?} is offered: {offered}"
        );
        if q == Quantity::PE {
            assert_eq!(
                written(q),
                Err(Refused::NoWarpWritten(Quantity::PE)),
                "PE is offered"
            );
        }
    }
    for m in [Mapping::Warped, Mapping::Linear] {
        assert!(
            extension(Quantity::PE, m).is_err(),
            "PE has an extension type"
        );
    }
}

#[test]
fn pe_axis_refused() {
    check_pe(written);
    let energy_axes = [
        AxisE::QUANTITY,
        AxisK::QUANTITY,
        AxisKE::QUANTITY,
        AxisLz::QUANTITY,
        AxisVirial::QUANTITY,
    ];
    assert!(
        energy_axes.iter().all(|q| written(*q).is_ok()),
        "a chart offers an axis with no warp written"
    );
    assert!(Quantity::PE.energy_type() && !Quantity::VirialRatio.energy_type());
}

negative_control!(
    pe_axis_refused,
    "an axis mapped with no written warp is accepted, so it must fail",
    expected = "is offered",
    check_pe(|_| Ok(()))
);

/// The virial-ratio axis beside `α` on the asked range `asked`, its held `L_z = 0`, under `mapping`.
fn virial(
    asked: [f64; 2],
    mapping: Mapping,
) -> Option<MixedEnergy<Alpha, AxisVirial, Defaults, f64>> {
    MixedEnergy::virial(Z0, [0.2, 1.3], asked, gamma_k(), 0.0, mapping)
}

/// The virial ratio over its own asked range `[Q_lo, Q_hi]` (chart_reference §2.1): warped, every pixel of
/// `[0,1]²` validates and decodes `2K/|U| = Q₀ + (Q_hi − Q₀)·t^γ_K`, `Q₀ = max(Q_lo, 0)`, a range reaching below 0
/// decoding as its feasible part, bit for bit; linear, `Q_lo + (Q_hi − Q_lo)·t`, its pixels with `Q < 0` refused and
/// `Q = 0` a system; a range not increasing and finite, or warped with `Q_hi ≤ 0`, builds no chart. `want` gives the
/// ratio the test expects at `(asked, mapping, t)`: the section's, or the control's.
fn check_virial_range(want: fn([f64; 2], Mapping, f64) -> f64) {
    for (asked, mapping) in [
        ([0.2, 1.5], Mapping::Warped),
        ([-0.5, 1.5], Mapping::Warped),
        ([0.2, 1.5], Mapping::Linear),
        ([-0.5, 1.5], Mapping::Linear),
    ] {
        let chart = virial(asked, mapping).expect("a virial range");
        assert_eq!(
            chart.extension(),
            sides_of(mapping),
            "the virial axis's extension type"
        );
        for [u, v] in grid(0.0, 1.0) {
            let q = want(asked, mapping, v);
            let d = chart.decode::<Defaults, f64>(u, v);
            let valid = chart.validate(u, v);
            if q < 0.0 {
                assert_eq!(
                    valid,
                    ValidationResult::Reject {
                        failed: Constraint::KAboveLzBound
                    },
                    "the virial pixel ({u}, {v}) at Q = {q} < 0 is a system"
                );
                continue;
            }
            let (_, k) = lz_k(&d);
            let ratio = 2.0 * k / d.descriptor.V_0.abs();
            assert!(
                valid == ValidationResult::Valid
                    && d.degenerate.is_none()
                    && (ratio - q).abs() <= 1e-12 * (1.0 + q),
                "the virial axis on {asked:?} {mapping:?} at ({u}, {v}) decodes 2K/|U| = {ratio}, not {q}"
            );
        }
    }
    // A range reaching below 0, warped, is its feasible part's: [−0.5, 1.5] is [0, 1.5], MixedEnergy::new's.
    let below = virial([-0.5, 1.5], Mapping::Warped).expect("a virial range");
    let from_zero = lone_virial(1.5);
    for [u, v] in grid(-0.25, 1.25) {
        assert_eq!(
            bits(&below.decode::<Defaults, f64>(u, v)),
            bits(&from_zero.decode::<Defaults, f64>(u, v)),
            "[−0.5, 1.5] warped is not [0, 1.5] at ({u}, {v})"
        );
    }
    let linear = virial([-0.5, 1.5], Mapping::Linear).expect("a virial range");
    assert_eq!(
        linear.validate(0.5, 0.25),
        ValidationResult::Valid,
        "Q = 0 is not a system"
    );
    for (asked, mapping, builds) in [
        ([1.0, 1.0], Mapping::Linear, false),
        ([1.0, 0.5], Mapping::Linear, false),
        ([f64::NAN, 1.0], Mapping::Linear, false),
        ([0.0, f64::INFINITY], Mapping::Linear, false),
        ([f64::NEG_INFINITY, 1.0], Mapping::Warped, false),
        ([-1.0, 0.0], Mapping::Warped, false),
        ([-1.0, 0.0], Mapping::Linear, true),
        ([-1.0, f64::MIN_POSITIVE], Mapping::Warped, true),
    ] {
        assert_eq!(
            virial(asked, mapping).is_some(),
            builds,
            "the virial range {asked:?} {mapping:?}"
        );
    }
}

/// The extension type of a virial axis under `mapping` (chart_reference §2.1).
fn sides_of(mapping: Mapping) -> Sides {
    match mapping {
        Mapping::Warped => Sides::both(ExtensionType::Bounded),
        Mapping::Linear => Sides::both(ExtensionType::Affine),
    }
}

/// A virial axis beside `α` from [`MixedEnergy::new`], its range `[0, top]`.
fn lone_virial(top: f64) -> MixedEnergy<Alpha, AxisVirial, Defaults, f64> {
    MixedEnergy::new(Z0, [0.2, 1.3], top, gamma_k(), 0.0, Mapping::Warped)
}

/// The ratio §2.1 writes at `t` on the asked range `[lo, hi]`.
fn virial_want([lo, hi]: [f64; 2], mapping: Mapping, t: f64) -> f64 {
    match mapping {
        Mapping::Warped => {
            let q0 = lo.max(0.0);
            q0 + (hi - q0) * t.powf(gamma_k())
        }
        Mapping::Linear => lo + (hi - lo) * t,
    }
}

#[test]
fn physical_axis_warps_virial_range() {
    check_virial_range(virial_want);
}

negative_control!(
    physical_axis_warps_virial_range,
    "the range fixed at [0, Q_hi], its bottom dropped, is not the asked range's axis, so it must fail",
    expected = "decodes 2K/|U|",
    check_virial_range(|[_, hi], mapping, t| virial_want([0.0, hi], mapping, t))
);

// ── A warped `t` axis at a held `L_z ≠ 0`: the floor ────────────────────────────────────────────────────────────────

/// The held values of the floor's tests, either sign, a tiny one and one past `K_max`'s own `L_max`.
const HELD_LZ: [f64; 6] = [0.3, -0.3, 1.0e-300, 0.1, 1.7, 40.0];

/// `n` values of `|L_z|` across `10^−12` to `10^4`, from a fixed generator, for the floor's rounding: `l²/2` lands on
/// both sides of its float.
fn held_values(n: u32) -> Vec<f64> {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let unit = (state >> 11) as f64 / (1u64 << 53) as f64;
            10f64.powf(-12.0 + 16.0 * unit)
        })
        .collect()
}

/// `floor` is the least float the exact test finds feasible at each `L_z`, whichever way `l²/2` rounded, and some of
/// them rounded below.
fn check_floor_least(floor: fn(f64) -> f64) {
    let mut raised = 0;
    for l in held_values(4096) {
        let k = floor(l);
        assert!(
            !infeasible(1.0, k, l),
            "the floor at L_z = {l} rounds below L_z²/2"
        );
        assert!(
            infeasible(1.0, invariant::WarpReal::below(k), l),
            "the floor at L_z = {l} is not the least feasible float"
        );
        raised += usize::from(k != l * l / 2.0);
    }
    assert!(raised > 0, "no L_z rounded below: the sweep tests nothing");
}

#[test]
fn energy_axes_warped_floor_rounding() {
    check_floor_least(invariant::k_floor);
}

negative_control!(
    energy_axes_warped_floor_rounding,
    "the rounded L_z²/2 alone, not raised, falls below the exact bound on about half the sweep",
    expected = "rounds below L_z²/2",
    check_floor_least(|l| l * l / 2.0)
);

/// `floor`'s edges at f64: 0 at `±0`, either sign alike, and the least normal float where `l²/2` is below it.
fn check_floor_edges(floor: fn(f64) -> f64) {
    assert_eq!(floor(0.0).to_bits(), 0, "the floor at +0");
    assert_eq!(floor(-0.0).to_bits(), 0, "the floor at −0");
    let least = f64::MIN_POSITIVE;
    assert_eq!(floor(1.0e-300), least, "the floor where l² underflows");
    assert_eq!(floor(-1.0e-300), least, "the floor where l² underflows");
    assert_eq!(floor(5.0e-324), least, "the floor of a subnormal spin");
}

/// The floor's edges at both precisions, and the step up's own, which leaves `+∞` and NaN where they are.
#[test]
fn energy_axes_warped_floor_edges() {
    use invariant::{k_floor, WarpReal};
    check_floor_edges(k_floor);
    assert_eq!(k_floor(0.0_f32).to_bits(), 0);
    assert_eq!(k_floor(-0.0_f32).to_bits(), 0);
    assert_eq!(k_floor(1.0e-30_f32), f32::MIN_POSITIVE);
    assert_eq!(0.0_f64.above().to_bits(), 1);
    assert_eq!(0.0_f32.above().to_bits(), 1);
    assert_eq!(1.0_f64.above(), 1.0 + f64::EPSILON);
    assert_eq!(1.0_f32.above(), 1.0 + f32::EPSILON);
    assert_eq!(f64::MAX.above(), f64::INFINITY);
    assert_eq!(f32::MAX.above(), f32::INFINITY);
    assert_eq!(f64::INFINITY.above(), f64::INFINITY);
    assert_eq!(f32::INFINITY.above(), f32::INFINITY);
    assert!(f64::NAN.above().is_nan() && f32::NAN.above().is_nan());
}

negative_control!(
    energy_axes_warped_floor_edges,
    "the rounded l²/2 alone leaves an underflowed spin's bottom row at K* = 0, below any spin",
    expected = "the floor where l² underflows",
    check_floor_edges(|l| l * l / 2.0)
);

/// `x` as a backend that flushes subnormal results leaves it.
fn flushed(x: f64) -> f64 {
    if x.is_subnormal() {
        0.0
    } else {
        x
    }
}

/// [`flushed`] at f32.
fn flushed32(x: f32) -> f32 {
    if x.is_subnormal() {
        0.0
    } else {
        x
    }
}

/// Under an emulated flush of the sum and of its terms, `floor` keeps the bottom row and the row above it feasible, and
/// is normal or 0, for a tiny spin at both precisions (the determinism note's rule 6).
fn check_floor_flushed(floor: fn(f64) -> f64, floor32: fn(f32) -> f32) {
    for l in [1.0e-160, -1.0e-170, 1.0e-200, 1.0e-300, 2.0e-310] {
        let k = floor(l);
        assert!(k.is_normal(), "the floor at L_z = {l} is subnormal: {k}");
        for line in [0.0, 1.0e-320] {
            let sum = flushed(flushed(k) + flushed(line));
            assert!(!infeasible(1.0, sum, l), "flushed, L_z = {l} blanks");
        }
    }
    for l in [1.0e-20_f32, -1.0e-22, 1.0e-30, 1.0e-38, 1.0e-42] {
        let k = floor32(l);
        assert!(k.is_normal(), "the floor at L_z = {l} is subnormal: {k}");
        for line in [0.0, 1.0e-42] {
            let sum = flushed32(flushed32(k) + flushed32(line));
            assert!(!infeasible(1.0, sum, l), "flushed, L_z = {l} blanks");
        }
    }
}

#[test]
fn energy_axes_warped_floor_flushed() {
    check_floor_flushed(invariant::k_floor, invariant::k_floor);
}

negative_control!(
    energy_axes_warped_floor_flushed,
    "a floor stepped up from the rounded l²/2, subnormal for a tiny spin, flushes to 0 and blanks the bottom row",
    expected = "is subnormal",
    check_floor_flushed(
        |l| invariant::WarpReal::above(l * l / 2.0),
        |l| invariant::WarpReal::above(l * l / 2.0)
    )
);

/// Every pixel of a warped lone `Q` axis at every held `L_z` is a system at that `L_z`, under `mapping`: the bottom row
/// included, with the rounding at the floor (the sweep's values at `u = ½`, `t = 0`, on the whole grid for
/// [`HELD_LZ`]).
fn check_held_axis<Q: EnergyAxis>(mapping: Mapping) {
    for held in HELD_LZ {
        check_every_pixel(
            &format!("{:?} at L_z = {held}", Q::QUANTITY),
            system(&lone::<Q>(held, mapping)),
        );
    }
    for held in held_values(256) {
        let chart = lone::<Q>(held, mapping);
        assert!(
            chart.validate(0.5, 0.0) == ValidationResult::Valid,
            "the bottom row of {:?} at L_z = {held} is not a system",
            Q::QUANTITY
        );
    }
}

fn check_held_axes(mapping: Mapping) {
    check_held_axis::<AxisK>(mapping);
    check_held_axis::<AxisKE>(mapping);
    check_held_axis::<AxisE>(mapping);
    check_held_axis::<AxisVirial>(mapping);
}

#[test]
fn energy_axes_warped_held_lz_every_pixel() {
    check_held_axes(Mapping::Warped);
}

negative_control!(
    energy_axes_warped_held_lz_every_pixel,
    "the linear option at the same held L_z adds no floor, so its low pixels are not systems",
    expected = "is not a system",
    check_held_axes(Mapping::Linear)
);

/// Each warped lone axis decodes `K* = floor(held) + line` and the held `L_z`; `E` reads `U + K*` at the pixel's own `U`
/// and the virial ratio `Q(t)·|U|/2` above the floor; past the top row `K*` goes on and exceeds `K_max`. `floor` is the
/// floor the test expects.
fn check_held_targets(floor: fn(f64) -> f64) {
    fn axis<Q: EnergyAxis>(held: f64, floor: f64, line: &dyn Fn(f64, f64) -> f64) {
        let chart = lone::<Q>(held, Mapping::Warped);
        for [u, t] in grid(0.0, 1.0) {
            let d = chart.decode::<Defaults, f64>(u, t);
            let (lz, k) = lz_k(&d);
            let u_pot = kernel::decode::descriptor::potential(&d.ic);
            let want = floor + line(t, u_pot);
            let eps = f64::EPSILON;
            assert!(
                (k - want).abs() <= TOL_K * eps * want.max(f64::MIN_POSITIVE)
                    && (lz - held).abs() <= TOL_L * eps * (held.abs() + (2.0 * want).sqrt()),
                "{:?} at L_z = {held}, ({u}, {t}): K = {k}, L_z = {lz}, not K* = {want}",
                Q::QUANTITY
            );
        }
    }
    let (top, g) = (k_max(), gamma_k());
    for held in [0.3, -0.3, 1.7] {
        let f = floor(held);
        let kinetic = move |t: f64, _: f64| top * t.powf(g);
        axis::<AxisK>(held, f, &kinetic);
        axis::<AxisKE>(held, f, &kinetic);
        axis::<AxisE>(held, f, &kinetic);
        axis::<AxisVirial>(held, f, &move |t, u| top * t.powf(g) * u.abs() / 2.0);
    }
}

#[test]
fn energy_axes_warped_held_lz_targets() {
    check_held_targets(|l| l * l / 2.0);
}

negative_control!(
    energy_axes_warped_held_lz_targets,
    "the unfloored line K_max·t^γ is the warp of a held L_z = 0 only",
    expected = "not K* =",
    check_held_targets(|_| 0.0)
);

/// The bottom row under `mapping`, at the precision `$r`, across the sweep's held values: the construction feasible on
/// every axis's pixel, the chart built at that precision.
macro_rules! check_bottom_row {
    ($r:ty, $axis:ty, $mapping:expr) => {
        for l in held_values(1024) {
            let frozen = Z0.map(|z| z as $r);
            let chart: MixedEnergy<Alpha, $axis, Defaults, $r> = MixedEnergy::new(
                frozen,
                [0.2, 1.3],
                k_max() as $r,
                gamma_k() as $r,
                l as $r,
                $mapping,
            );
            let (_, outcome) = chart.decode_from(frozen, 0.5, 0.0, &LinkParams::DEFAULT);
            assert!(
                outcome == Outcome::Feasible,
                "the bottom row at L_z = {l} is {outcome:?}"
            );
        }
    };
}

/// The bottom row, `t = 0`, is a system at both precisions on every warped axis.
fn check_bottom_rows(mapping: Mapping) {
    check_bottom_row!(f64, AxisK, mapping);
    check_bottom_row!(f64, AxisKE, mapping);
    check_bottom_row!(f64, AxisE, mapping);
    check_bottom_row!(f64, AxisVirial, mapping);
    check_bottom_row!(f32, AxisK, mapping);
    check_bottom_row!(f32, AxisKE, mapping);
    check_bottom_row!(f32, AxisE, mapping);
    check_bottom_row!(f32, AxisVirial, mapping);
}

#[test]
fn energy_axes_warped_bottom_row() {
    check_bottom_rows(Mapping::Warped);
}

negative_control!(
    energy_axes_warped_bottom_row,
    "the linear option's row t = 0 is K* = 0, below any spin, so it must fail",
    expected = "the bottom row at L_z",
    check_bottom_rows(Mapping::Linear)
);

/// Past the square: below `t = 0` a warped `t` axis clamps to the floor, past `t = 1` it continues on `K`, `KE` and
/// `E`, and the virial ratio is bounded past both edges.
fn check_held_sides(held: f64, want: fn(f64) -> f64) {
    let moved = |v: f64| ValidationResult::Clamp {
        u: 0.5,
        v,
        moved: [false, true],
        failed: Constraint::KNonNegative,
    };
    let k = lone::<AxisK>(held, Mapping::Warped);
    assert_eq!(k.validate(0.5, -0.25), moved(0.0), "t < 0, K");
    assert_eq!(k.validate(0.5, 1.25), ValidationResult::Valid, "t > 1, K");
    let q = lone::<AxisVirial>(held, Mapping::Warped);
    assert_eq!(q.validate(0.5, -0.25), moved(0.0), "t < 0, virial");
    assert_eq!(q.validate(0.5, 1.25), moved(1.0), "t > 1, virial");
    let floor = lz_k(&k.decode::<Defaults, f64>(0.5, 0.0)).1;
    assert!(
        (floor - want(held)).abs() <= TOL_K * f64::EPSILON * floor,
        "the clamp's t = 0 reads K = {floor}, not the floor"
    );
}

#[test]
fn energy_axes_warped_held_lz_sides() {
    check_held_sides(0.3, |l| l * l / 2.0);
    check_held_sides(-1.7, |l| l * l / 2.0);
}

negative_control!(
    energy_axes_warped_held_lz_sides,
    "a clamp read at K = 0 is the unfloored warp's, so it must fail",
    expected = "not the floor",
    check_held_sides(0.3, |_| 0.0)
);

/// A warped axis at a held `L_z ≠ 0` stays a system under a tilt into a mass logit and `z_β`: the pixel's own
/// `U` and masses move, the floor, at `I = 1`, does not.
fn check_held_tilted(mapping: Mapping) {
    let chart = lone::<AxisE>(0.3, mapping);
    let shift = Shift::pair(6, 0.4, 1, 0.3, true);
    for [u, t] in grid(0.0, 1.0) {
        let valid = chart.validate_shifted(u, t, &shift, &LinkParams::DEFAULT);
        assert!(
            valid == ValidationResult::Valid,
            "({u}, {t}) tilted is not a system: {valid:?}"
        );
    }
}

#[test]
fn energy_axes_warped_held_lz_tilted() {
    check_held_tilted(Mapping::Warped);
}

negative_control!(
    energy_axes_warped_held_lz_tilted,
    "the linear option under the same tilt keeps its fixed values, so its low pixels are not systems",
    expected = "tilted is not a system",
    check_held_tilted(Mapping::Linear)
);

/// The saturation across the overflow band, `l²` past the greatest float, `l²/2` finite up to `√2` above it, and past
/// it, at f64: the floor leaves the construction finite and §2.2's exact test labels the pixel. An `L_z` with no finite
/// square takes no rigid rotation, whose `L_z·r` nothing bounds there, so the momenta are 0; `validate` refuses the chart
/// ([`check_unrepresentable`]). `held` maps each `L_z` (the control).
fn check_floor_saturates(held: fn(f64) -> f64) {
    for l in [
        1.35e154, 1.6e154, 1.89e154, -1.6e154, 2.0e154, 1.0e200, 1.0e300,
    ] {
        let l = held(l);
        let rule = Rule {
            k0: invariant::k_floor(l),
            weight: 0.0,
            bottom_weight: 0.0,
            u_ref: 0.0,
            s2: 0.0,
            lz: l,
            lz_on_warp: false,
        };
        let (d, outcome) =
            decode_rule::<Defaults, f64>(rule, &Latent::new(Z0), &LinkParams::DEFAULT);
        assert!(
            d.ic.p.iter().flatten().all(|x| x.is_finite()),
            "L_z = {l} decodes momenta that are not finite: {:?}",
            d.ic.p
        );
        assert!(
            outcome == Outcome::Infeasible,
            "L_z = {l} is labelled {outcome:?}"
        );
    }
}

#[test]
fn energy_axes_warped_floor_saturates() {
    check_floor_saturates(|l| l);
}

negative_control!(
    energy_axes_warped_floor_saturates,
    "an L_z with a finite square has its floor, a system, so it must fail",
    expected = "is labelled",
    check_floor_saturates(|l| l * 1.0e-10)
);

/// The same band at f32, on each warped axis: finite momenta, the label, and `validate` agreeing at the chart's own
/// precision, the band below it a system.
fn check_floor_saturates_f32(held: fn(f32) -> f32) {
    fn axis<Q: EnergyAxis>(held: f32) {
        let frozen = Z0.map(|z| z as f32);
        let chart: MixedEnergy<Alpha, Q, Defaults, f32> = MixedEnergy::new(
            frozen,
            [0.2, 1.3],
            k_max() as f32,
            gamma_k() as f32,
            held,
            Mapping::Warped,
        );
        let (d, outcome) = chart.decode_from(frozen, 0.5, 0.0, &LinkParams::DEFAULT);
        assert!(
            d.ic.p.iter().flatten().all(|x| x.is_finite()) && outcome == Outcome::Infeasible,
            "{:?} at the f32 L_z = {held}: {outcome:?}, {:?}",
            Q::QUANTITY,
            d.ic.p
        );
        assert_eq!(
            chart.validate(0.5, 0.0),
            ValidationResult::Reject {
                failed: Constraint::KAboveLzBound
            },
            "{:?} at the f32 L_z = {held}: validate disagrees with the decode",
            Q::QUANTITY
        );
    }
    for l in [1.9e19_f32, 2.0e19, 2.6e19, -2.0e19, 1.0e30] {
        axis::<AxisK>(held(l));
        axis::<AxisKE>(held(l));
        axis::<AxisE>(held(l));
        axis::<AxisVirial>(held(l));
    }
}

#[test]
fn energy_axes_warped_floor_saturates_f32() {
    check_floor_saturates_f32(|l| l);
}

negative_control!(
    energy_axes_warped_floor_saturates_f32,
    "a held L_z inside f32's range has its floor, feasible, so it must fail",
    expected = "at the f32 L_z",
    check_floor_saturates_f32(|l| l * 1.0e-3)
);

/// An f32 chart just inside the band is a system at f32, and `validate` agrees; an `L_z` axis's held `K` reads no floor,
/// and the linear option's `K*` alone decides, each at the same held value.
fn check_floor_fits(held: f32) {
    fn chart<Q: EnergyAxis>(held: f32, mapping: Mapping) -> MixedEnergy<Alpha, Q, Defaults, f32> {
        MixedEnergy::new(
            Z0.map(|z| z as f32),
            [0.2, 1.3],
            k_max() as f32,
            gamma_k() as f32,
            held,
            mapping,
        )
    }
    assert_eq!(
        chart::<AxisK>(held, Mapping::Warped).validate(0.5, 0.0),
        ValidationResult::Valid,
        "the warped axis at the f32 L_z = {held} is not a system"
    );
    assert_eq!(
        chart::<AxisLz>(2.0e19, Mapping::Warped).validate(0.5, 0.5),
        ValidationResult::Valid,
        "an L_z axis's held K reads no floor"
    );
    assert_eq!(
        chart::<AxisK>(1.0e10, Mapping::Linear).validate(0.5, 1.0),
        ValidationResult::Reject {
            failed: Constraint::KAboveLzBound
        },
        "the linear option's K* decides"
    );
}

#[test]
fn energy_axes_warped_floor_fits_f32() {
    check_floor_fits(1.8e19);
}

negative_control!(
    energy_axes_warped_floor_fits_f32,
    "a held value past f32's band has no floor at f32, so its validate must refuse it",
    expected = "is not a system",
    check_floor_fits(2.0e19)
);

/// A held value with no floor, or none at all, is refused at every point: never a system, never a panic.
fn check_unrepresentable(held: f64) {
    for [u, v] in grid(0.0, 1.0) {
        assert_eq!(
            lone::<AxisK>(held, Mapping::Warped).validate(u, v),
            ValidationResult::Reject {
                failed: Constraint::KAboveLzBound
            },
            "the warped axis at L_z = {held}: ({u}, {v}) is not refused"
        );
    }
}

#[test]
fn energy_axes_warped_held_lz_unrepresentable() {
    check_unrepresentable(f64::NAN);
    check_unrepresentable(f64::INFINITY);
    check_unrepresentable(1.0e200);
    check_unrepresentable(-1.0e200);
    check_unrepresentable(1.0e308);
}

negative_control!(
    energy_axes_warped_held_lz_unrepresentable,
    "a finite spin with a representable floor is a system at every pixel",
    expected = "is not refused",
    check_unrepresentable(0.3)
);

/// The linear option at a held `L_z ≠ 0` keeps its fixed values: `K* = K_max·t`, no floor, the
/// row `t = 0` not a system (blank) and the top row one, on `K`, `KE`, `E` and, at a held `L_z` its top row
/// clears, the virial ratio; `mapping` is the chart's. A warped `L_z` axis is as it was: `K` the held value, no floor added.
fn check_linear_held(mapping: Mapping) {
    fn axis<Q: EnergyAxis>(held: f64, mapping: Mapping) {
        let chart = lone::<Q>(held, mapping);
        assert_eq!(
            chart.validate(0.5, 0.0),
            ValidationResult::Reject {
                failed: Constraint::KAboveLzBound
            },
            "{:?} linear: the row t = 0 is a system",
            Q::QUANTITY
        );
        assert_eq!(
            chart.validate(0.5, 1.0),
            ValidationResult::Valid,
            "{:?} linear: the top row is not a system",
            Q::QUANTITY
        );
    }
    axis::<AxisK>(0.3, mapping);
    axis::<AxisKE>(0.3, mapping);
    axis::<AxisE>(0.3, mapping);
    axis::<AxisVirial>(0.05, mapping);
    let lz = lone::<AxisLz>(0.3, Mapping::Warped);
    let (_, k) = lz_k(&lz.decode::<Defaults, f64>(0.5, 0.75));
    assert!(
        (k - 0.3).abs() <= TOL_K * f64::EPSILON * 0.3,
        "a warped L_z axis's K = {k} is not the held 0.3"
    );
}

#[test]
fn energy_axis_linear_option_held_lz_blanks() {
    check_linear_held(Mapping::Linear);
}

negative_control!(
    energy_axis_linear_option_held_lz_blanks,
    "the warped axis at the same held L_z has the floor, so its row t = 0 is a system",
    expected = "the row t = 0 is a system",
    check_linear_held(Mapping::Warped)
);

/// The mass-ratio chart of the tests below.
type RatioChart = MixedMassRatio<Alpha, Defaults, f64>;

/// A realisation test, the chart's own or a control's.
type Realised<'a> = &'a dyn Fn(&RatioChart, f64, &LinkParams<f64>) -> bool;

/// The chart of Codex's two inputs on PR #387: `softmax_tanh` at `μ_max`, the mass controls `z`, bodies `(0, 1)`, over
/// `asked`.
fn ratio_slice(
    z: [f64; 2],
    asked: [f64; 2],
    mapping: Mapping,
    p: &LinkParams<f64>,
) -> Option<RatioChart> {
    let frozen = [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, z[0], z[1]];
    MixedMassRatio::new(frozen, [0.2, 1.3], asked, [0, 1], mapping, p)
}

/// The held mass near 1 (chart_reference §2.1, "each to within `ε_μ`, relative"): `q = 1.12` at `μ_max = 10` keeps the
/// held mass and the ratio and moves both swept masses by about 0.9%, so it is not realised, while a ratio the link does
/// reach is. `realised` is the test applied.
fn check_each_mass(realised: Realised) {
    let p = LinkParams {
        mu_max: 10.0,
        ..LinkParams::DEFAULT
    };
    let chart = ratio_slice([0.0, 3.0], [0.5, 2.0], Mapping::Linear, &p).expect("the chart");
    assert!(
        !realised(&chart, 1.12, &p),
        "q = 1.12 is realised though its swept masses miss by about 0.9%"
    );
    assert!(
        realised(&chart, 1.0, &p),
        "the centre's q = 1 is not realised"
    );
}

#[test]
fn energy_axes_mass_ratio_each_mass() {
    check_each_mass(&|chart, q, p| chart.realised(q, p));
}

negative_control!(
    energy_axes_mass_ratio_each_mass,
    "the held mass, the sum and the ratio alone pass q = 1.12, whose swept masses are off by 0.9%",
    expected = "is realised though",
    check_each_mass(&|chart, q, p| {
        let eps = 1.0e-6;
        let m = ratio_masses(chart.bodies, chart.held, q);
        let back = <SoftmaxTanh as Link<2, 3>>::forward_at(
            <SoftmaxTanh as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        (back[2] - chart.held).abs() <= eps * chart.held
            && (back[1] / back[0] - q).abs() <= eps * q
            && (back.iter().sum::<f64>() - 1.0).abs() <= eps
    })
);

/// Each mass within `ε_μ` does not bound the ratio within it: the two swept masses can each miss by most of `ε_μ`,
/// opposite ways. So past the last ratio the realisation test takes, near the link's reach at `μ_max = 5`, there are
/// ratios with every mass in tolerance that `realised` still refuses, found by bisection on the masses alone.
fn check_ratio_binds(realised: Realised) {
    let p = LinkParams::DEFAULT;
    let chart = ratio_slice([0.0, 0.0], [0.5, 2.0], Mapping::Linear, &p).expect("the chart");
    let each = |q: f64| {
        let m = ratio_masses(chart.bodies, chart.held, q);
        let back = <SoftmaxTanh as Link<2, 3>>::forward_at(
            <SoftmaxTanh as Link<2, 3>>::inverse_at(m, &p),
            &p,
        );
        back.iter()
            .zip(m)
            .all(|(&x, m)| (x - m).abs() <= 1.0e-6 * m)
    };
    let (mut ok, mut bad) = (1.0_f64, 1000.0_f64);
    assert!(each(ok) && !each(bad), "the masses' edge is not bracketed");
    for _ in 0..64 {
        let mid = (ok * bad).sqrt();
        if each(mid) {
            ok = mid;
        } else {
            bad = mid;
        }
    }
    assert!(
        !realised(&chart, ok, &p),
        "q = {ok}, every mass in tolerance, its ratio off by more than ε_μ, is realised"
    );
}

#[test]
fn energy_axes_mass_ratio_ratio_binds() {
    check_ratio_binds(&|chart, q, p| chart.realised(q, p));
}

negative_control!(
    energy_axes_mass_ratio_ratio_binds,
    "a test of the masses alone takes the ratio at its edge",
    expected = "is realised",
    check_ratio_binds(&|_, _, _| true)
);

/// A saturated centre: at the mass controls `(10, 0)` the centre's ratio, about 148.4, fails the inverse's clamp, but
/// the asked ratios below it are realised, so the warped range is theirs: `want` is `[q₀, q₁]`, each to within `1e-3`,
/// relative, and every pixel is a system. `asked` wholly past the clamp finds no seed, and no chart.
fn check_saturated_centre(asked: [f64; 2], want: [f64; 2]) {
    let p = LinkParams::DEFAULT;
    let chart = ratio_slice([10.0, 0.0], asked, Mapping::Warped, &p).expect("no chart");
    for (got, want) in chart.ratio.iter().zip(want) {
        assert!(
            (got - want).abs() <= 1.0e-3 * want,
            "the range {:?} is not {want:?}",
            chart.ratio
        );
    }
    check_every_pixel("a saturated centre", system(&chart));
}

#[test]
fn energy_axes_mass_ratio_saturated_centre() {
    check_saturated_centre([1.0, 100.0], [1.0, 100.0]);
    check_saturated_centre([1.0, 1000.0], [1.0, 148.413]);
    assert!(
        ratio_slice(
            [10.0, 0.0],
            [200.0, 1000.0],
            Mapping::Warped,
            &LinkParams::DEFAULT
        )
        .is_none(),
        "a range wholly past the clamp is offered"
    );
    for (bodies, want) in [([1, 0], [0.006738, 0.010871]), ([0, 1], [91.99, 148.41])] {
        let narrow = RatioChart::new(
            [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 10.0, -1.5],
            [0.2, 1.3],
            [1.0e-3, 1.0e3],
            bodies,
            Mapping::Warped,
            &LinkParams::DEFAULT,
        )
        .expect("an interval away from 1 and the centre finds its seed");
        for (got, want) in narrow.ratio.iter().zip(want) {
            assert!(
                (got - want).abs() <= 1.0e-3 * want,
                "the interval away from 1 is {:?}, not {want}",
                narrow.ratio
            );
        }
        check_every_pixel("a narrow range", system(&narrow));
    }
    assert!(
        ratio_slice(
            [10.0, 0.0],
            [0.0, 100.0],
            Mapping::Warped,
            &LinkParams::DEFAULT
        )
        .is_some(),
        "an asked end at 0 finds no seed"
    );
}

negative_control!(
    energy_axes_mass_ratio_saturated_centre,
    "a range wholly past the clamp has no chart",
    expected = "no chart",
    check_saturated_centre([200.0, 1000.0], [200.0, 1000.0])
);

/// A warped mass-ratio range: at the mass controls `z`, bodies, asked range, parameters; the chart's own or a control's.
type RatioRange<'a> =
    &'a dyn Fn([f64; 2], [u32; 2], [f64; 2], &LinkParams<f64>) -> Option<[f64; 2]>;

/// `ratio_slice` at any bodies.
fn bodies_slice(
    z: [f64; 2],
    bodies: [u32; 2],
    asked: [f64; 2],
    mapping: Mapping,
    p: &LinkParams<f64>,
) -> Option<RatioChart> {
    let frozen = [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, z[0], z[1]];
    MixedMassRatio::new(frozen, [0.2, 1.3], asked, bodies, mapping, p)
}

/// The asked range's width decides nothing (chart_reference §2.1, "the part of the asked range the link realises"): the
/// saturated slice `(10, −1.5)`, realised on `[91.99, 148.41]`, keeps that range under every ask holding it, and across
/// the links' slices, narrow realised parts among them, a wider ask keeps what a narrower one finds.
fn check_ask_width(range: RatioRange) {
    let p = LinkParams::DEFAULT;
    for asked in [
        [1.0e-3, 1.0e3],
        [1.0e-30, 1.0e30],
        [1.0e-100, 1.0e100],
        [1.0e-300, 1.0e300],
        [0.0, 1000.0],
        [0.0, 200.0],
    ] {
        let got = range([10.0, -1.5], [0, 1], asked, &p)
            .unwrap_or_else(|| panic!("the ask {asked:?} refuses the chart"));
        for (got, want) in got.iter().zip([91.99, 148.41]) {
            assert!(
                (got - want).abs() <= 1.0e-3 * want,
                "the ask {asked:?} gives {got}, not {want}"
            );
        }
    }
    let mut narrow = 0;
    for mu_max in [2.0, 5.0, 10.0] {
        let p = LinkParams { mu_max, ..p };
        for bodies in [[0, 1], [1, 0], [0, 2], [2, 0], [1, 2], [2, 1]] {
            for z in [
                [10.0, 6.0],
                [6.0, 10.0],
                [10.0, -1.5],
                [-10.0, -10.0],
                [10.0, 10.0],
                [-10.0, 3.0],
                [3.0, -10.0],
            ] {
                let Some(base) = range(z, bodies, [1.0e-3, 1.0e3], &p) else {
                    continue;
                };
                narrow += usize::from(base[1] / base[0] < 1.01);
                for asked in [[0.0, 1.0e3], [1.0e-3, 1.0e300], [0.0, 1.0e300]] {
                    let got = range(z, bodies, asked, &p).unwrap_or_else(|| {
                        panic!("{z:?} {bodies:?}: the ask {asked:?} refuses what [1e-3, 1e3] finds")
                    });
                    assert!(
                        got[0] <= base[0] * (1.0 + 1.0e-6) && got[1] >= base[1] * (1.0 - 1.0e-6),
                        "{z:?} {bodies:?}: the ask {asked:?} gives {got:?}, less than {base:?}"
                    );
                }
            }
        }
    }
    assert!(narrow > 0, "no slice with a narrow realised part was tried");
}

#[test]
fn energy_axes_mass_ratio_ask_width() {
    check_ask_width(&|z, bodies, asked, p| {
        bodies_slice(z, bodies, asked, Mapping::Warped, p).map(|chart| chart.ratio)
    });
}

negative_control!(
    energy_axes_mass_ratio_ask_width,
    "a grid of 257 points even in ln q over the ask steps over the realised part once the ask is wide",
    expected = "refuses the chart",
    check_ask_width(&|z, bodies, asked, p| {
        let chart = bodies_slice(z, bodies, asked, Mapping::Linear, p)?;
        let (lo, hi) = (asked[0].max(f64::MIN_POSITIVE).ln(), asked[1].ln());
        (0..=256)
            .map(|i| (lo + (hi - lo) * f64::from(i) / 256.0).exp())
            .any(|q| chart.realised(q, p))
            .then(|| bodies_slice(z, bodies, asked, Mapping::Warped, p).map(|chart| chart.ratio))
            .flatten()
    })
);

/// A NaN is no mass (chart_reference §2.1, each mass "to within `ε_μ`"): wherever a NaN reaches a mass the chart reads,
/// that mass is not realised, and warped, a NaN mass at `z₀` offers no chart. A NaN `μ_max` reaches `softmax_tanh` alone,
/// `stick_breaking` reading no parameter. `stick_breaking` at `z = (0, NaN)`, bodies `(1, 2)`, holds a finite `m_0 = 0.5`
/// and writes both NaN controls over, so its linear rows are real systems: realised, while the warped chart is refused.
/// `realised` is the test applied.
fn check_nan(realised: Realised) {
    let p = LinkParams::DEFAULT;
    let asked = [1.0e-3, 1.0e3];
    let bodies = [1, 2];
    let (held_nan, mu_nan) = (
        [f64::NAN, 0.0],
        LinkParams {
            mu_max: f64::NAN,
            ..p
        },
    );
    let chart = bodies_slice(held_nan, bodies, asked, Mapping::Linear, &p).expect("the chart");
    assert!(
        !realised(&chart, 1.0, &p),
        "a NaN held mass is realised at q = 1"
    );
    let chart =
        bodies_slice([0.0, 0.0], bodies, asked, Mapping::Linear, &mu_nan).expect("the chart");
    assert!(
        !realised(&chart, 1.0, &mu_nan),
        "a NaN μ_max is realised at q = 1"
    );
    assert!(
        bodies_slice(held_nan, bodies, asked, Mapping::Warped, &p).is_none(),
        "softmax_tanh offers a chart at a NaN mass control"
    );
    assert!(
        bodies_slice([0.0, 0.0], [0, 1], asked, Mapping::Warped, &mu_nan).is_none(),
        "a chart is offered at a NaN μ_max"
    );
    let frozen = [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 0.0, f64::NAN];
    assert!(
        MixedMassRatio::<Alpha, Stick, f64>::new(
            frozen,
            [0.2, 1.3],
            asked,
            bodies,
            Mapping::Warped,
            &p
        )
        .is_none(),
        "stick_breaking offers a chart at a NaN mass control"
    );
    let chart = MixedMassRatio::<Alpha, Stick, f64>::new(
        frozen,
        [0.2, 1.3],
        asked,
        bodies,
        Mapping::Linear,
        &p,
    )
    .expect("the chart");
    assert!(
        chart.held == 0.5 && chart.realised(1.0, &p),
        "a linear row at a finite held mass and a NaN swept control is not realised"
    );
    let frozen = [0.3, -0.5, 0.2, -0.1, 0.15, 0.05, 0.0, 0.0];
    assert!(
        MixedMassRatio::<Alpha, Stick, f64>::new(
            frozen,
            [0.2, 1.3],
            asked,
            bodies,
            Mapping::Warped,
            &mu_nan
        )
        .is_some(),
        "stick_breaking reads no μ_max, yet a NaN one refuses its chart"
    );
}

#[test]
fn energy_axes_mass_ratio_nan() {
    check_nan(&|chart, q, p| chart.realised(q, p));
}

negative_control!(
    energy_axes_mass_ratio_nan,
    "f64::max drops a NaN limb, so the round trip's misses alone pass a NaN held mass",
    expected = "a NaN held mass is realised",
    check_nan(&|chart, q, p| {
        let m = ratio_masses(chart.bodies, chart.held, q);
        let back = <SoftmaxTanh as Link<2, 3>>::forward_at(
            <SoftmaxTanh as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        let each = back
            .iter()
            .zip(m)
            .fold(0.0, |worst: f64, (&x, m)| worst.max((x - m).abs() / m));
        each.max((ratio_of(chart.bodies, back) - q).abs() / q) <= 1.0e-6
    })
);

/// The range a chart `new` built is drawn over, at the asked range and parameters, its own or a control's.
type NarrowedRange<'a> = &'a dyn Fn(&RatioChart, [f64; 2], &LinkParams<f64>) -> [f64; 2];

/// `q = −1` is no ratio (chart_reference §2.1): its masses are infinite, so only the held mass's test can read a number,
/// and at the mass controls `(−7.2543, −7.2543)`, `atanh(1 − ε_μ)`, the clamps of the inverse return that held mass.
fn check_minus_one(realised: Realised) {
    let p = LinkParams::DEFAULT;
    let z = -(1.0_f64 - 1.0e-6).atanh();
    let chart = ratio_slice([z, z], [0.5, 2.0], Mapping::Linear, &p).expect("the chart");
    assert!(
        !realised(&chart, -1.0, &p),
        "q = -1, a mass ratio that does not exist, is realised"
    );
}

#[test]
fn energy_axes_mass_ratio_minus_one() {
    check_minus_one(&|chart, q, p| chart.realised(q, p));
}

negative_control!(
    energy_axes_mass_ratio_minus_one,
    "the round trip's relative misses, with no test that q is positive, are NaN on the infinite masses and pass q = -1",
    expected = "does not exist",
    check_minus_one(&|chart, q, p| {
        let m = ratio_masses(chart.bodies, chart.held, q);
        let back = <SoftmaxTanh as Link<2, 3>>::forward_at(
            <SoftmaxTanh as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        let each = back
            .iter()
            .zip(m)
            .fold(0.0, |worst: f64, (&x, m)| worst.max((x - m).abs() / m));
        each.max((ratio_of(chart.bodies, back) - q).abs() / q) <= 1.0e-6
    })
);

/// The range at the held mass as held, without its narrowing: outward from `chart`'s range to `asked`, by bisection in
/// `ln q`, each test at `ε_μ/2`.
#[cfg(feature = "controls")]
fn range_as_held(chart: &RatioChart, asked: [f64; 2], p: &LinkParams<f64>) -> [f64; 2] {
    let inside = |q: f64| {
        let m = ratio_masses(chart.bodies, chart.held, q);
        let back = <SoftmaxTanh as Link<2, 3>>::forward_at(
            <SoftmaxTanh as Link<2, 3>>::inverse_at(m, p),
            p,
        );
        back.iter()
            .zip(m)
            .all(|(&x, m)| (x - m).abs() <= 0.5e-6 * m)
            && (ratio_of(chart.bodies, back) - q).abs() <= 0.5e-6 * q
    };
    [0, 1].map(|i| {
        let (mut ok, mut bad) = (chart.ratio[i].ln(), asked[i].ln());
        for _ in 0..64 {
            let mid = 0.5 * (ok + bad);
            if inside(mid.exp()) {
                ok = mid;
            } else {
                bad = mid;
            }
        }
        ok.exp()
    })
}

/// A chart narrowed to `f32` holds its pixels at a held mass near 1: on slices with `m_c` above 0.95,
/// `softmax_tanh` at `μ_max = 5`, every one of 257 rows is realised on the chart as `with_params` narrows it. `range`
/// is the range taken from the chart `new` builds, its own or a control's.
fn check_narrowed(range: NarrowedRange) {
    let p = LinkParams::DEFAULT;
    let asked = [1.0e-3, 1.0e3];
    let mut held_high = 0;
    for bodies in [[2, 1], [1, 2]] {
        for i in 0..=24 {
            for j in 0..=24 {
                let z = [-6.0 + 0.1 * f64::from(i), -6.0 + 0.1 * f64::from(j)];
                let Some(mut chart) = bodies_slice(z, bodies, asked, Mapping::Warped, &p) else {
                    continue;
                };
                if chart.held <= 0.95 {
                    continue;
                }
                held_high += 1;
                chart.ratio = range(&chart, asked, &p);
                let narrowed = chart.with_params(|x| x as f32).at_f64();
                for row in 0..=256 {
                    let q = narrowed.ratio_at(f64::from(row) / 256.0);
                    assert!(
                        narrowed.realised(q, &p),
                        "{z:?} {bodies:?}, held {}: row {row} of {:?}, q = {q}, is refused on f32",
                        chart.held,
                        chart.ratio
                    );
                }
            }
        }
    }
    assert!(held_high > 100, "{held_high} charts held a mass above 0.95");
}

#[test]
fn energy_axes_mass_ratio_narrowed() {
    check_narrowed(&|chart, _, _| chart.ratio);
}

negative_control!(
    energy_axes_mass_ratio_narrowed,
    "a range found at the held mass as held alone reaches ratios the narrowed held mass does not realise",
    expected = "refused on f32",
    check_narrowed(&|chart, asked, p| range_as_held(chart, asked, p))
);

/// How a mass-ratio arm forms its mass controls: the chart's own (its link's inverse at the ratio's masses), or the
/// control's formula written for softmax_tanh at `μ_max = 5` alone, `m_i/m₀ = exp(5·tanh z_i)` solved for `z_i`.
#[derive(Clone, Copy, PartialEq)]
enum Formula {
    Own,
    #[cfg(feature = "controls")]
    Softmax5,
}

/// The mass-ratio axis on `[0.05, 20]` of each body pair, under `stick_breaking` and under `softmax_tanh` at both ends
/// of `μ_max`'s declared range (`validation::tunables`) and at its default: every pixel of `[0,1]²` validates and
/// decodes masses positive, summing to 1, with the ratio `q(t)` and the third body's mass at the held `m_c`.
fn check_mass_ratio(formula: Formula) {
    let range = tunables()
        .iter()
        .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
        .expect("μ_max's range");
    for pair in [[0, 1], [0, 2], [1, 2], [2, 0]] {
        check_ratio_arm::<Stick>("stick_breaking", pair, &LinkParams::DEFAULT, formula);
        for mu_max in [range.lo, range.default, range.hi] {
            let p = LinkParams {
                mu_max,
                ..LinkParams::DEFAULT
            };
            check_ratio_arm::<Defaults>("softmax_tanh", pair, &p, formula);
        }
    }
}

/// The third body of the pair `(a, b)`, whose mass a mass-ratio axis holds.
fn third([a, b]: [u32; 2]) -> usize {
    (3 - a - b) as usize
}

/// One arm of [`check_mass_ratio`] under the selection `S` at `p`, the decoded `m_c` at the held value too.
fn check_ratio_arm<S: Selection>(
    link: &str,
    pair: [u32; 2],
    p: &LinkParams<f64>,
    formula: Formula,
) {
    let chart = MixedMassRatio::<ZBeta, S, f64>::new(
        Z0,
        [-2.0, 2.0],
        [0.05, 20.0],
        pair,
        Mapping::Warped,
        p,
    )
    .expect("a realised range");
    for [u, v] in grid(0.0, 1.0) {
        let q = chart.ratio_at(v);
        let z = match formula {
            Formula::Own => {
                let z = chart.controls_from(Z0, u, v, p);
                [z[6], z[7]]
            }
            #[cfg(feature = "controls")]
            Formula::Softmax5 => {
                let m = ratio_masses(pair, chart.held, q);
                let z = |i: usize| ((m[i] / m[0]).ln() / 5.0).atanh();
                [z(1), z(2)]
            }
        };
        let m = <S::MassLink as Link<2, 3>>::forward_at(z, p);
        let ratio = ratio_of(pair, m);
        let m_c = m[third(pair)];
        assert!(
            chart.validate_params(u, v, p) == ValidationResult::Valid
                && m.iter().all(|&x| x > 0.0)
                && (m.iter().sum::<f64>() - 1.0).abs() <= 4.0 * f64::EPSILON
                && (ratio - q).abs() <= RATIO_TOL * q
                && (m_c - chart.held).abs() <= RATIO_TOL * chart.held,
            "the mass ratio {pair:?} under {link} at μ_max = {} at ({u}, {v}) decodes {ratio} and m_c = {m_c}, not {q} \
             and the held {}",
            p.mu_max,
            chart.held
        );
    }
}

#[test]
fn physical_axis_warps_mass_ratio() {
    check_mass_ratio(Formula::Own);
    let chart = ratio_chart([0.25, 4.0], Mapping::Warped);
    assert_eq!(chart.extension(), Sides::both(ExtensionType::Bounded));
    let decoded = chart.decode::<Defaults, f64>(0.3, 0.6);
    let q = chart.ratio_at(0.6);
    assert!(
        (ratio_of([0, 1], decoded.ic.m) - q).abs() <= RATIO_TOL * q,
        "the chart's decode is not its ratio"
    );
}

negative_control!(
    physical_axis_warps_mass_ratio,
    "a mass-ratio warp written for softmax_tanh at μ_max = 5 alone decodes another ratio under stick_breaking or at an \
     end of μ_max's range, so it must fail",
    expected = "decodes",
    check_mass_ratio(Formula::Softmax5)
);

/// The mass ratio's formula, read off the chart's own range `[q₀, q₁]`: warped `q₀·(q₁/q₀)^t`, geometric, its
/// midpoint `√(q₀q₁)`; linear `q₀ + (q₁ − q₀)·t`, its midpoint the mean. `warped` names which the check reads.
fn check_ratio_formula(chart: &MixedMassRatio<ZAlpha, Defaults, f64>, warped: bool) {
    let [q0, q1] = chart.ratio;
    let mid = if warped {
        (q0 * q1).sqrt()
    } else {
        0.5 * (q0 + q1)
    };
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * b;
    assert!(
        close(chart.ratio_at(0.0), q0)
            && close(chart.ratio_at(1.0), q1)
            && close(chart.ratio_at(0.5), mid),
        "the ratio's formula on [{q0}, {q1}]: {}, {}, {}",
        chart.ratio_at(0.0),
        chart.ratio_at(0.5),
        chart.ratio_at(1.0)
    );
}

#[test]
fn physical_axis_warps_ratio_formula() {
    check_ratio_formula(&ratio_chart([0.25, 4.0], Mapping::Warped), true);
    check_ratio_formula(&ratio_chart([0.25, 4.0], Mapping::Linear), false);
}

negative_control!(
    physical_axis_warps_ratio_formula,
    "the warped ratio read as linear must fail",
    expected = "the ratio's formula",
    check_ratio_formula(&ratio_chart([0.25, 4.0], Mapping::Warped), false)
);

/// Warped, a mass-ratio chart asked for more than the link reaches at `μ_max` keeps the part it realises: both ends
/// realised, and `growth` past either one not; asked for a range wholly past the reach, there is no chart.
fn check_reach(growth: f64) {
    let range = tunables()
        .iter()
        .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
        .expect("μ_max's range");
    let p = LinkParams {
        mu_max: range.lo,
        ..LinkParams::DEFAULT
    };
    let at = |asked| {
        MixedMassRatio::<ZAlpha, Defaults, f64>::new(
            Z0,
            [-2.0, 2.0],
            asked,
            [0, 1],
            Mapping::Warped,
            &p,
        )
    };
    let chart = at([1e-3, 1e3]).expect("a realised part");
    let [q0, q1] = chart.ratio;
    assert!(
        1e-3 < q0 && q1 < 1e3 && chart.realised(q0, &p) && chart.realised(q1, &p),
        "the reach [{q0}, {q1}] at μ_max = {} is not realised",
        p.mu_max
    );
    assert!(
        !chart.realised(q0 / growth, &p) && !chart.realised(q1 * growth, &p),
        "the reach [{q0}, {q1}] at μ_max = {} stops short of the link's",
        p.mu_max
    );
    assert!(
        at([1e4, 1e5]).is_none() && at([1e-5, 1e-4]).is_none(),
        "a range past the reach gives a chart"
    );
}

#[test]
fn physical_axis_warps_ratio_reach() {
    check_reach(1.0 + 10.0 * <f64 as ChartConstants>::EPS_MU);
}

negative_control!(
    physical_axis_warps_ratio_reach,
    "a ratio 10⁻⁹ past the reach, inside ε_μ, is realised, so it must fail",
    expected = "stops short",
    check_reach(1.0 + 1e-9)
);

/// A mass-ratio chart's check over `[−¼, 1¼]²`: warped, `t` clamped to `[0, 1]`; linear, a ratio
/// the link does not realise, or at or below 0, refused; `α` clamped to its domain; a point that moved is `Clamp` onto a
/// realised ratio, naming the axis domain. A non-finite coordinate is refused.
fn check_ratio_past(mapping: Mapping, clamps_up: bool) {
    let p = LinkParams::DEFAULT;
    let chart = MixedMassRatio::<Alpha, Defaults, f64>::new(
        Z0,
        [0.2, 1.3],
        [0.05, 20.0],
        [0, 1],
        mapping,
        &p,
    )
    .expect("a chart");
    let (mut across, mut up) = (0, 0);
    for [u, v] in grid(-0.25, 1.25) {
        let cv = if clamps_up { v.clamp(0.0, 1.0) } else { v };
        match chart.validate(u, v) {
            ValidationResult::Valid => assert!(
                cv == v && chart.realised(chart.ratio_at(v), &p),
                "{mapping:?}: ({u}, {v}) is valid past the ratio's edge, or unrealised"
            ),
            ValidationResult::Clamp {
                u: cu,
                v: got,
                moved,
                failed,
            } => {
                assert!(
                    got == cv
                        && moved == [cu != u, cv != v]
                        && (cu, cv) != (u, v)
                        && failed == Constraint::AxisDomain
                        && chart.realised(chart.ratio_at(cv), &p),
                    "{mapping:?}: ({u}, {v}) is clamped to ({cu}, {got}), {moved:?}"
                );
                across += u32::from(cu != u);
                up += u32::from(cv != v);
            }
            ValidationResult::Reject { failed } => assert!(
                !clamps_up
                    && failed == Constraint::AxisDomain
                    && !chart.realised(chart.ratio_at(v), &p),
                "{mapping:?}: ({u}, {v}) is refused"
            ),
            other => panic!("{mapping:?}: ({u}, {v}) gives {other:?}"),
        }
    }
    assert!(
        across > 0 && (up > 0) == clamps_up,
        "{mapping:?}: {across} across, {up} up"
    );
    for [u, v] in [[f64::NAN, 0.5], [0.5, f64::NAN], [0.5, f64::INFINITY]] {
        assert_eq!(
            chart.validate(u, v),
            ValidationResult::Reject {
                failed: Constraint::AxisDomain
            },
            "{mapping:?}: ({u}, {v})"
        );
    }
    assert!(
        chart.requires_per_pixel_mass(),
        "the ratio chart's masses are per pixel"
    );
}

#[test]
fn physical_axis_warps_ratio_past_edges() {
    check_ratio_past(Mapping::Warped, true);
    check_ratio_past(Mapping::Linear, false);
}

negative_control!(
    physical_axis_warps_ratio_past_edges,
    "the linear ratio read as clamped past its edges must fail",
    expected = "Linear",
    check_ratio_past(Mapping::Linear, true)
);

/// `held` is the third body's mass at the centre under the chart's link.
#[test]
fn physical_axis_warps_mass_ratio_held() {
    let chart = ratio_chart([0.25, 4.0], Mapping::Warped);
    let m = mass::decode::<Defaults, f64>([Z0[6], Z0[7]]).m;
    assert_eq!(
        chart.held, m[2],
        "the held mass is not the third body's at z₀"
    );
    assert!(MixedMassRatio::<ZAlpha, Defaults, f64>::new(
        Z0,
        [-2.0, 2.0],
        [4.0, 0.25],
        [0, 1],
        Mapping::Warped,
        &LinkParams::DEFAULT
    )
    .is_none());
    assert!(MixedMassRatio::<ZAlpha, Defaults, f64>::new(
        Z0,
        [-2.0, 2.0],
        [0.25, 4.0],
        [1, 1],
        Mapping::Warped,
        &LinkParams::DEFAULT
    )
    .is_none());
}

negative_control!(
    physical_axis_warps_mass_ratio_held,
    "the first body's mass is not the held third's, so it must fail",
    expected = "is not the third body's",
    {
        let chart = ratio_chart([0.25, 4.0], Mapping::Warped);
        let m = mass::decode::<Defaults, f64>([Z0[6], Z0[7]]).m;
        assert_eq!(
            chart.held, m[0],
            "the held mass is not the third body's at z₀"
        );
    }
);

// ── Fix round 2: a ratio is realised only at the held m_c (chart_reference §2.1) ─────────────────────────────────────────

/// A slice whose mass logit for `m_c` saturates before the ratio's does: `mass` the frozen mass controls, `pair` the
/// bodies, `mu_max` the link's parameter, `asked` the asked range.
struct Saturating {
    mass: [f64; 2],
    pair: [u32; 2],
    mu_max: f64,
    asked: [f64; 2],
    /// A ratio past the `m_c` logit's clamp, which the link's round trip keeps.
    past: f64,
}

/// Codex's input (`μ_max = 1`, mass controls `(0, 3)`, bodies `(0, 1)`), the same at the default `μ_max = 5`, where
/// the `m_c` logit clamps at the range's top, and mass controls `(0, −3)` at `μ_max = 5`, where it clamps at its bottom
/// with `m_c` small.
const SATURATING: [Saturating; 3] = [
    Saturating {
        mass: [0.0, 3.0],
        pair: [0, 1],
        mu_max: 1.0,
        asked: [0.5, 4.0],
        past: 2.0,
    },
    Saturating {
        mass: [0.0, 3.0],
        pair: [0, 1],
        mu_max: 5.0,
        asked: [0.5, 20.0],
        past: 2.0,
    },
    Saturating {
        mass: [0.0, -3.0],
        pair: [0, 1],
        mu_max: 5.0,
        asked: [0.05, 2.0],
        past: 0.875,
    },
];

/// The slice centre `Z0` with the mass controls `mass`.
fn with_mass(mass: [f64; 2]) -> [f64; 8] {
    let mut z = Z0;
    z[6] = mass[0];
    z[7] = mass[1];
    z
}

/// The mass-ratio chart under `S` at `p` at the slice centre `Z0` with the mass controls `mass`.
fn saturating_chart<S: Selection>(
    mass: [f64; 2],
    pair: [u32; 2],
    asked: [f64; 2],
    mapping: Mapping,
    p: &LinkParams<f64>,
) -> Option<MixedMassRatio<ZBeta, S, f64>> {
    MixedMassRatio::<ZBeta, S, f64>::new(with_mass(mass), [-2.0, 2.0], asked, pair, mapping, p)
}

fn mu(mu_max: f64) -> LinkParams<f64> {
    LinkParams {
        mu_max,
        ..LinkParams::DEFAULT
    }
}

/// The predicate without the held mass's test: the round trip's masses positive, summing to 1 and with ratio `q`, to
/// within `ε_μ`, relative (the negative controls' predicate).
fn ratio_only<S: Selection>(
    chart: &MixedMassRatio<ZBeta, S, f64>,
    q: f64,
    p: &LinkParams<f64>,
) -> bool {
    let m = ratio_masses(chart.bodies, chart.held, q);
    let link = <S::MassLink as Link<2, 3>>::inverse_at(m, p);
    let back = <S::MassLink as Link<2, 3>>::forward_at(link, p);
    let sum: f64 = back.iter().sum();
    back.iter().all(|&x| x > 0.0)
        && (sum - 1.0).abs() <= RATIO_TOL
        && (ratio_of(chart.bodies, back) - q).abs() <= RATIO_TOL * q
}

/// The predicate the chart's check applies: `realised` where `own`, else [`ratio_only`].
fn predicate<S: Selection>(
    own: bool,
) -> impl Fn(&MixedMassRatio<ZBeta, S, f64>, f64, &LinkParams<f64>) -> bool {
    move |chart, q, p| {
        if own {
            chart.realised(q, p)
        } else {
            ratio_only(chart, q, p)
        }
    }
}

/// A ratio past the `m_c` logit's clamp is not realised where the round trip moves `m_c`: under `softmax_tanh` on
/// [`SATURATING`] (`q = 2` on the first two, 0.875 below the bottom's clamp on the third), and under `stick_breaking`,
/// `q = 2`, with the held mass the reference body's at mass controls `(8, 0)`, `m₀ ≈ 6·10⁻⁷`, whose first coordinate
/// the inverse clamps (bodies `(1, 2)`). The linear chart refuses its pixel at that ratio, and `stick_breaking`'s
/// warped chart, realising no ratio at that `m_c`, is none.
fn check_held_refused(own: bool) {
    let refused = |name: &str, realised: bool, q: f64, m: [f64; 3], held: f64| {
        assert!(
            !realised,
            "{name} realises q = {q}, its round trip at {m:?} moving m_c off the held {held}"
        );
    };
    for s in &SATURATING {
        let p = mu(s.mu_max);
        let chart = saturating_chart::<Defaults>(s.mass, s.pair, s.asked, Mapping::Warped, &p)
            .expect("a realised range");
        let m = ratio_masses(s.pair, chart.held, s.past);
        let back = <SoftmaxTanh as Link<2, 3>>::forward_at(SoftmaxTanh::inverse_at(m, &p), &p);
        assert!(
            (ratio_of(s.pair, back) - s.past).abs() <= RATIO_TOL * s.past,
            "the round trip does not keep the ratio {}",
            s.past
        );
        refused(
            &format!(
                "softmax_tanh at μ_max = {}, mass controls {:?}",
                s.mu_max, s.mass
            ),
            predicate::<Defaults>(own)(&chart, s.past, &p),
            s.past,
            back,
            chart.held,
        );
        let around = [0.5 * s.past, 1.5 * s.past];
        let linear = saturating_chart::<Defaults>(s.mass, s.pair, around, Mapping::Linear, &p)
            .expect("a linear chart");
        assert_eq!(linear.ratio_at(0.5), s.past);
        assert!(
            matches!(
                linear.validate_params(0.5, 0.5, &p),
                ValidationResult::Reject { .. }
            ),
            "the linear chart takes q = {} at μ_max = {}, mass controls {:?}",
            s.past,
            s.mu_max,
            s.mass
        );
    }
    let p = LinkParams::DEFAULT;
    let stick = |mapping| saturating_chart::<Stick>([8.0, 0.0], [1, 2], [1.0, 3.0], mapping, &p);
    assert!(
        stick(Mapping::Warped).is_none(),
        "stick_breaking's warped chart realises a ratio"
    );
    let linear = stick(Mapping::Linear).expect("a linear chart");
    let m = ratio_masses([1, 2], linear.held, 2.0);
    let back = <StickBreaking as Link<2, 3>>::forward_at(StickBreaking::inverse_at(m, &p), &p);
    refused(
        "stick_breaking at mass controls (8, 0)",
        predicate::<Stick>(own)(&linear, 2.0, &p),
        2.0,
        back,
        linear.held,
    );
    assert_eq!(linear.ratio_at(0.5), 2.0);
    assert!(
        matches!(
            linear.validate_params(0.5, 0.5, &p),
            ValidationResult::Reject { .. }
        ),
        "stick_breaking's linear chart takes q = 2"
    );
}

#[test]
fn physical_axis_warps_mass_ratio_held_refused() {
    check_held_refused(true);
}

negative_control!(
    physical_axis_warps_mass_ratio_held_refused,
    "the ratio-only predicate, which never compares m_c with the held mass, admits q = 2, so it must fail",
    expected = "realises q =",
    check_held_refused(false)
);

/// The warped range's end where the `m_c` logit clamps: bodies `(0, 1)` under `softmax_tanh`,
/// `ln(m_c/m₀) = ln(m_c·(1 + q)/(1 − m_c))` reaches `±(1 − ε_μ)·μ_max` at `q* = e^{±(1 − ε_μ)μ_max}·(1 − m_c)/m_c − 1`,
/// the top on [`SATURATING`]'s first two, the bottom on its third, the other end the asked one, the end past `q*` by
/// no more than `ε_μ` over the round trip's slope there, `m_c` at whichever of the held value and its `f32` narrowing
/// binds, the range being the part realised at both (chart_reference §2.1). `at_ratio` names the
/// formula the check expects instead: the end where the ratio's own logit `ln q` clamps, `e^{±(1 − ε_μ)μ_max}`, or the
/// asked end, what a predicate blind to `m_c` gives.
fn check_held_edge(at_ratio: bool) {
    let eps = <f64 as ChartConstants>::EPS_MU;
    for (k, s) in SATURATING.iter().enumerate() {
        let p = mu(s.mu_max);
        let chart = saturating_chart::<Defaults>(s.mass, s.pair, s.asked, Mapping::Warped, &p)
            .expect("a realised range");
        let up = k < 2;
        let narrowed = f64::from(chart.held as f32);
        let h = if up {
            chart.held.max(narrowed)
        } else {
            chart.held.min(narrowed)
        };
        let sign = if up { 1.0 } else { -1.0 };
        let clamp = (sign * (1.0 - eps) * s.mu_max).exp();
        let want = if at_ratio {
            if up {
                clamp.min(s.asked[1])
            } else {
                clamp.max(s.asked[0])
            }
        } else {
            clamp * (1.0 - h) / h - 1.0
        };
        let [lo, hi] = chart.ratio;
        let (end, other, asked) = if up {
            (hi, lo, s.asked[0])
        } else {
            (lo, hi, s.asked[1])
        };
        // Past q*, the round trip's m_c moves as d ln m_c/d ln q = −(1 − m_c)·q/(1 + q), so the bisection's end, where
        // m_c's error reaches ε_μ/2, lies past q* by about ε_μ/2 over that slope: at most ε_μ over it, relative.
        let slope = (1.0 - h) * want / (1.0 + want);
        let past = if up {
            end / want - 1.0
        } else {
            want / end - 1.0
        };
        assert!(
            (-1e-9..=eps / slope).contains(&past) && other == asked,
            "the range [{lo}, {hi}] at μ_max = {}, mass controls {:?}: its end {end} is not at {want}",
            s.mu_max,
            s.mass
        );
    }
}

#[test]
fn physical_axis_warps_mass_ratio_held_edge() {
    check_held_edge(false);
}

negative_control!(
    physical_axis_warps_mass_ratio_held_edge,
    "the range's end at the ratio logit's clamp, or the asked end, is where a predicate blind to m_c puts it, so it \
     must fail",
    expected = "is not at",
    check_held_edge(true)
);

/// Every pixel of `[0,1]²` on [`SATURATING`]'s warped charts decodes the third body's mass at the held `m_c`, to within
/// `ε_μ`, relative; `chart` builds the chart from the slice, its mass controls and `μ_max`.
fn check_held_pixels(
    chart: impl Fn(&Saturating, &LinkParams<f64>) -> MixedMassRatio<ZBeta, Defaults, f64>,
) {
    for s in &SATURATING {
        let p = mu(s.mu_max);
        let chart = chart(s, &p);
        for [u, v] in grid(0.0, 1.0) {
            let m_c = chart.decode_params::<Defaults, f64>(u, v, &p).ic.m[third(s.pair)];
            assert!(
                (m_c - chart.held).abs() <= RATIO_TOL * chart.held,
                "μ_max = {}, mass controls {:?}: the pixel ({u}, {v}) at q = {} decodes m_c = {m_c}, not the held {}",
                s.mu_max,
                s.mass,
                chart.ratio_at(v),
                chart.held
            );
        }
    }
}

#[test]
fn physical_axis_warps_mass_ratio_held_pixels() {
    check_held_pixels(|s, p| {
        saturating_chart(s.mass, s.pair, s.asked, Mapping::Warped, p).expect("a realised range")
    });
}

negative_control!(
    physical_axis_warps_mass_ratio_held_pixels,
    "the linear chart over the asked range draws ratios past the m_c logit's clamp, whose decode moves m_c, so it must \
     fail",
    expected = "not the held",
    check_held_pixels(|s, p| {
        saturating_chart(s.mass, s.pair, s.asked, Mapping::Linear, p).expect("a linear chart")
    })
);

/// The ratios `realised(chart, q)` takes on the grid `q = 10^{k/100}`, `k ∈ [−600, 600]`, are one run, not empty, on
/// [`SATURATING`] and `Z0` at each body pair under `softmax_tanh` at both ends of `μ_max`'s range and its default, and
/// under `stick_breaking`: the realised set is one interval in `ln q`, which `edge`'s bisection needs.
fn check_interval<S: Selection>(
    link: &str,
    realised: &impl Fn(&MixedMassRatio<ZBeta, S, f64>, f64, &LinkParams<f64>) -> bool,
    mass: [f64; 2],
    pair: [u32; 2],
    p: &LinkParams<f64>,
) {
    let chart =
        saturating_chart::<S>(mass, pair, [0.5, 2.0], Mapping::Linear, p).expect("a linear chart");
    let taken: Vec<bool> = (-600..=600)
        .map(|k| realised(&chart, 10f64.powf(f64::from(k) / 100.0), p))
        .collect();
    let starts = taken.windows(2).filter(|w| !w[0] && w[1]).count() + usize::from(taken[0]);
    assert!(
        starts == 1,
        "{link} at μ_max = {}, mass controls {mass:?}, bodies {pair:?}: the realised ratios are {starts} runs, not one \
         interval",
        p.mu_max
    );
}

/// [`check_interval`] on each slice, the chart's own predicate, with the band `|q − 1| < 0.1` refused where `gap`.
fn check_intervals(gap: bool) {
    let softmax = |c: &MixedMassRatio<ZBeta, Defaults, f64>, q: f64, p: &LinkParams<f64>| {
        c.realised(q, p) && !(gap && (q - 1.0).abs() < 0.1)
    };
    let stick = |c: &MixedMassRatio<ZBeta, Stick, f64>, q: f64, p: &LinkParams<f64>| {
        c.realised(q, p) && !(gap && (q - 1.0).abs() < 0.1)
    };
    for s in &SATURATING {
        check_interval("softmax_tanh", &softmax, s.mass, s.pair, &mu(s.mu_max));
    }
    let range = tunables()
        .iter()
        .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
        .expect("μ_max's range");
    for pair in [[0, 1], [0, 2], [1, 2], [2, 0]] {
        let z = [Z0[6], Z0[7]];
        check_interval("stick_breaking", &stick, z, pair, &LinkParams::DEFAULT);
        check_interval(
            "stick_breaking",
            &stick,
            [-3.0, 2.0],
            pair,
            &LinkParams::DEFAULT,
        );
        for mu_max in [range.lo, range.default, range.hi] {
            check_interval("softmax_tanh", &softmax, z, pair, &mu(mu_max));
        }
    }
}

#[test]
fn physical_axis_warps_mass_ratio_held_interval() {
    check_intervals(false);
}

negative_control!(
    physical_axis_warps_mass_ratio_held_interval,
    "a predicate refusing the band |q − 1| < 0.1 inside the realised set splits it in two runs, so it must fail",
    expected = "not one interval",
    check_intervals(true)
);

/// From the energy axes' four requirements and chart_reference §2.1, each with its negative
/// control. Every decode is read back through the physics, not the chart's own targets: the masses,
/// `U = −Σ mᵢmⱼ/rᵢⱼ`, `I`, `K = Σ|pᵢ|²/2mᵢ` and `L_z` about the centre of mass are recomputed here from the decoded
/// `(m, r, p)` ([`phys`]), and each is held to the formula §2.1 writes for the axis.
///
/// - `energy_axes_warped_*`: every pixel of a 65 × 65 grid over `[0,1]²` validates and decodes to
///   the system §2.1's warp names, on `(L_z, K)`, `(L_z, E)` (bare and under a mapping with both axes warped), the
///   Burrau family's `(ν, K)` and `(θ, K)`, and a lone `K`, `KE`, `E`, `L_z` and virial axis beside a mass logit
///   that moves `U`; a lone `E` decodes `E = U + K_max·t^γ_K` at the pixel's own `U`; the `t > 1` side continues: on
///   `(L_z, K)`, `(L_z, E)` and `(ν, K)` a window reaching `t = 1.5` decodes the warp continued (`K > K_max`) and
///   validates, the `t` axis affine past 1 and bounded below 0, `s` bounded past both edges; a mass-ratio axis keeps
///   every pixel's masses positive and summing to 1; under a mapping with every axis warped, an invariant chart decodes
///   and checks as the chart, bitwise, over `[−¼, 1¼]²` at `γ_K = 2` and `3/2` ("bit-identical to before"; its control
///   reads the mapped chart's rule path in place, which differs below `t = 0` at `γ_K = 3/2`). Controls (the verify's):
///   a lone `E` mapped linearly onto `[U₀, U₀ + K_max]` fails at the corners; a lone `L_z` warp taken at the wrong held
///   `K` leaves the feasible region; a `t` axis declared affine below 0 decodes a non-system there (γ_K = 3/2) or the
///   fold of the `t > 0` side (γ_K = 2).
/// - `energy_axis_linear_option_*`: `(L_z, E)` under the linear option: exactly the corners past
///   `|L_z| = √(2I(E − U))` are not a system, their decodes `DEGENERATE` (never integrated), none warns, and each is
///   projected by `validate` onto a feasible point (the navigation stop); the area count ([`count`]) makes the corners forbidden and the linear axis affine past its edge; a
///   linear mass ratio draws its non-positive ratios blank. Controls: a warped chart's would-be corners are integrated,
///   a warning that fires on a linear chart, and the warped extension types.
/// - `energy_warp_per_pixel_*`: `(L_z, K)`, `(L_z, E)` and a lone `E` tilted into a mass logit and
///   into a shape control at a single `τ ∈ {10°, 45°, 80°}` and at `(30°, 20°)` under Lean each axis validate every
///   pixel and meet each pixel's own targets; under Tip as sheet at `(30°, 20°)` every pixel whose `(a, b)` lie in the
///   square does; untilted the tilted chart is the chart, bitwise. Control: the warp computed once at the centre
///   (`E = U₀ + K(t)`, `K* = E − U`) leaves pixels with `K < L_z²/2I`.
/// - `physical_axis_warps_*`: the
///   virial ratio warps as `Q_max·t^γ_K`, `K* = Q·|U|/2` at the pixel's `U`, bounded past both edges; the mass ratio
///   warps geometrically through the active link, every pixel validating under `stick_breaking` and under
///   `softmax_tanh` at both ends of `μ_max`'s allowed range. Controls: a virial `K*` read at the centre's `U`, and a
///   ratio warp written for `softmax_tanh` at `μ_max = 5` alone. (The validator's refusal is in the engine's tests.)
///
/// **Values.** `K_max` and `γ_K` are placeholders, `validation::{K_MAX, GAMMA_K}`. The decode's
/// `K` and `L_z` residuals are the decode's proposed tolerances (8 and 4 eps, as the energy-axes checks state them),
/// plus [`RND`], the rounding of this file's own f64 re-evaluation of `K` and `L_z` (a few products and a three-term
/// sum per quantity, bounded by 16 eps of the terms' absolute sum). A mass ratio is held to `ε_μ`, relative
/// (chart_reference §2.1: "realised … to within `ε_μ`"), a mass sum to 4 eps. Every slice centre, range, `Q_max`, held
/// value and angle here is test data.
mod four_requirements {
    use kernel::chart::energy::{
        count, decoder_bug_warning, extension, Count, ExtensionType, Mapped, Mapping, Quantity,
        Sides,
    };
    use kernel::chart::invariant::Invariant;
    use kernel::chart::mixed::{ZBeta, ZMu1};
    use kernel::chart::physical::{
        AxisE, AxisK, AxisKE, AxisLz, AxisVirial, EnergyAxis, MixedEnergy, MixedMassRatio,
    };
    use kernel::chart::{Burrau, BurrauThetaK, Chart, InvariantLE, InvariantLK, ValidationResult};
    use kernel::decode::Decoded;
    use kernel::generated::constants::ChartConstants;
    use kernel::generated::links::{
        Defaults, Link, LinkParams, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        StickBreaking,
    };
    use validation::{negative_control, tunables, GAMMA_K, K_MAX};

    const EPS: f64 = f64::EPSILON;
    /// `|K(p) − K*|` in units of `eps·K*` (the decode's proposed tolerance).
    const TOL_K: f64 = 8.0;
    /// `|L_z(p) − L_z|` in units of `eps·(|L_z| + √(2K*))` (the decode's proposed tolerance).
    const TOL_L: f64 = 4.0;
    /// This file's own re-evaluation rounding, eps of the terms' absolute sum (the module's note).
    const RND: f64 = 16.0;
    /// The grid side, 65 points `i/64` per axis, edges included (the verify's 65 × 65).
    const N: u32 = 65;

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    fn k_max() -> f64 {
        K_MAX.number()
    }

    fn gamma_k() -> f64 {
        GAMMA_K.number()
    }

    /// §2.1's `K(t) = K_max·t^γ`.
    fn warp_k(gamma: f64, t: f64) -> f64 {
        k_max() * t.powf(gamma)
    }

    /// The 65 × 65 grid over `[u0, u1] × [v0, v1]`, edges included.
    fn grid(u: [f64; 2], v: [f64; 2]) -> Vec<[f64; 2]> {
        let at = |r: [f64; 2], i: u32| r[0] + (r[1] - r[0]) * f64::from(i) / f64::from(N - 1);
        (0..N)
            .flat_map(|j| (0..N).map(move |i| [at(u, i), at(v, j)]))
            .collect()
    }

    fn unit() -> Vec<[f64; 2]> {
        grid([0.0, 1.0], [0.0, 1.0])
    }

    /// A decoded system's physics, recomputed here from `(m, r, p)` about the centre of mass.
    #[derive(Clone, Copy, Debug)]
    struct Phys {
        /// `U = −Σ mᵢmⱼ/rᵢⱼ`, `G = 1`.
        u: f64,
        /// `I = Σ mᵢ|rᵢ − r_cm|²`.
        i: f64,
        /// `K = Σ |pᵢ|²/2mᵢ`.
        k: f64,
        /// `L_z = Σ (xᵢ − x_cm) p_yᵢ − (yᵢ − y_cm) p_xᵢ`.
        lz: f64,
        /// `Σ |xᵢ p_yᵢ| + |yᵢ p_xᵢ|`, `L_z`'s rounding scale.
        lz_scale: f64,
        finite: bool,
    }

    fn phys(d: &Decoded<f64>) -> Phys {
        let ic = &d.ic;
        let m = ic.m;
        let total: f64 = m.iter().sum();
        let c = [0, 1].map(|a| (0..3).map(|j| m[j] * ic.r[j][a]).sum::<f64>() / total);
        let rel = |j: usize| [ic.r[j][0] - c[0], ic.r[j][1] - c[1]];
        let i = (0..3)
            .map(|j| {
                let r = rel(j);
                m[j] * (r[0] * r[0] + r[1] * r[1])
            })
            .sum();
        let lz = (0..3)
            .map(|j| {
                let r = rel(j);
                r[0] * ic.p[j][1] - r[1] * ic.p[j][0]
            })
            .sum();
        let lz_scale = (0..3)
            .map(|j| {
                let r = rel(j);
                (r[0] * ic.p[j][1]).abs() + (r[1] * ic.p[j][0]).abs()
            })
            .sum();
        let k = (0..3)
            .map(|j| (ic.p[j][0].powi(2) + ic.p[j][1].powi(2)) / (2.0 * m[j]))
            .sum();
        let mut u = 0.0;
        for a in 0..3 {
            for b in (a + 1)..3 {
                let d =
                    ((ic.r[a][0] - ic.r[b][0]).powi(2) + (ic.r[a][1] - ic.r[b][1]).powi(2)).sqrt();
                u -= m[a] * m[b] / d;
            }
        }
        let finite = m
            .iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .all(|x| x.is_finite());
        Phys {
            u,
            i,
            k,
            lz,
            lz_scale,
            finite,
        }
    }

    /// The targets a pixel must decode: `K*` and `L_z`.
    #[derive(Clone, Copy, Debug)]
    struct Want {
        k: f64,
        lz: f64,
    }

    /// One chart's pixels: its check, its decode, and the targets §2.1 gives a pixel from its own physics.
    struct Pixels<'a> {
        name: &'a str,
        validate: &'a dyn Fn(f64, f64) -> ValidationResult,
        decode: &'a dyn Fn(f64, f64) -> Decoded<f64>,
        want: &'a dyn Fn(f64, f64, &Phys) -> Want,
    }

    /// Every point of `points` validates, decodes to a finite, non-`DEGENERATE` system, its targets are feasible
    /// (`K* ≥ 0`, `L_z² ≤ 2IK*` at the pixel's own `I`) and the decode meets them to the decode's proposed tolerance
    /// ([`TOL_K`], [`TOL_L`]).
    fn check_pixels(c: &Pixels, points: &[[f64; 2]]) {
        let name = c.name;
        let decoded: Vec<_> = points
            .iter()
            .map(|&[u, v]| {
                let d = (c.decode)(u, v);
                let p = phys(&d);
                ([u, v], d, p, (c.want)(u, v, &p))
            })
            .collect();
        // The targets first, over every point: a warp that leaves the feasible region anywhere is caught as that.
        for ([u, v], _, p, w) in &decoded {
            let slack = (TOL_K + RND) * EPS * w.k.abs();
            assert!(
            w.k >= -slack && w.lz * w.lz <= 2.0 * p.i * w.k * (1.0 + 64.0 * EPS) + slack,
            "{name}: pixel ({u}, {v}) is not its warp's system: its targets leave the feasible region, K* = {}, \
             L_z = {}, I = {}",
            w.k,
            w.lz,
            p.i
        );
        }
        for ([u, v], d, p, w) in &decoded {
            let valid = (c.validate)(*u, *v);
            assert!(
                valid == ValidationResult::Valid && d.degenerate.is_none() && p.finite,
                "{name}: pixel ({u}, {v}) is not its warp's system: {valid:?}, {:?}",
                d.degenerate
            );
            let k_err = (p.k - w.k).abs();
            let lz_err = (p.lz - w.lz).abs();
            assert!(
            k_err <= (TOL_K + RND) * EPS * w.k.abs() + f64::MIN_POSITIVE
                && lz_err
                    <= TOL_L * EPS * (w.lz.abs() + (2.0 * w.k.abs()).sqrt())
                        + RND * EPS * p.lz_scale
                        + f64::MIN_POSITIVE,
            "{name}: pixel ({u}, {v}) is not its warp's system: K = {}, want {}; L_z = {}, want {}",
            p.k,
            w.k,
            p.lz,
            w.lz
        );
        }
    }

    /// The invariant charts' slice centre (test data).
    fn inv(gamma: f64) -> Invariant<f64> {
        Invariant {
            z_cfg: [-0.2, 0.4],
            z_mass: [0.5, -0.3],
            k_max: k_max(),
            gamma_k: gamma,
        }
    }

    /// The mixed charts' slice centre (test data): its `z_β = 0.3` and `z_μ₁ = 0.5` inside the horizontal range `[−1, 1]`
    /// (the mass ratio beside `z_β`, the energy axes beside `z_μ₁`), so `U` rises and
    /// falls about the centre's across the window.
    const Z0: [f64; 8] = [-0.2, 0.3, 0.1, -0.2, 0.05, 0.15, 0.5, -0.3];
    const RANGE: [f64; 2] = [-1.0, 1.0];
    /// The virial axis's `Q_max` (test data).
    const Q_MAX: f64 = 1.5;

    /// A lone `Q` axis beside `z_μ₁` on [`RANGE`], its held value `held`, under `mapping`.
    fn lone<Q: EnergyAxis>(
        held: f64,
        mapping: Mapping,
        gamma: f64,
    ) -> MixedEnergy<ZMu1, Q, Defaults, f64> {
        let top = if Q::QUANTITY == Quantity::VirialRatio {
            Q_MAX
        } else {
            k_max()
        };
        MixedEnergy::new(Z0, RANGE, top, gamma, held, mapping)
    }

    /// The `(L_z, K)` / `(L_z, E)` targets of §2.1's warp at `(s, t)`: `K(t)`, `(2s − 1)·√(2IK)` at the pixel's own `I`.
    fn invariant_want(gamma: f64) -> impl Fn(f64, f64, &Phys) -> Want {
        move |s, t, p| {
            let k = warp_k(gamma, t);
            Want {
                k,
                lz: (2.0 * s - 1.0) * (2.0 * p.i * k).sqrt(),
            }
        }
    }

    /// A `t` axis's targets at the held `L_z = 0`: `K(t)`.
    fn t_want(gamma: f64) -> impl Fn(f64, f64, &Phys) -> Want {
        move |_, t, _| Want {
            k: warp_k(gamma, t),
            lz: 0.0,
        }
    }

    /// `check_pixels` over `points` on `chart`'s own check and decode.
    fn check_chart<C: Chart<Param = f64>>(
        name: &str,
        chart: &C,
        want: &dyn Fn(f64, f64, &Phys) -> Want,
        points: &[[f64; 2]],
    ) {
        let validate = |u, v| chart.validate(u, v);
        let decode = |u, v| chart.decode::<Defaults, f64>(u, v);
        check_pixels(
            &Pixels {
                name,
                validate: &validate,
                decode: &decode,
                want,
            },
            points,
        );
    }

    fn burrau(gamma: f64) -> Burrau<f64> {
        Burrau {
            nu_range: [0.2, 0.8],
            k_max: k_max(),
            gamma_k: gamma,
        }
    }

    fn theta_k(gamma: f64) -> BurrauThetaK<f64> {
        BurrauThetaK {
            theta_range: [0.15, 0.75],
            k_max: k_max(),
            gamma_k: gamma,
        }
    }

    // ── Energy axes, warped ──────────────────────────────────────────────────────────────────────────────────────────────

    /// Every chart with an energy-type axis, warped, its every pixel of `[0,1]²` its warp's system. `lone_e` is the
    /// mapping of the lone `E` axis (the default `Warped`; the control's `Linear`, mapped onto `[U₀, U₀ + K_max]`).
    fn check_warped_every_pixel(lone_e: Mapping) {
        let g = gamma_k();
        let pts = unit();
        let iw = invariant_want(g);
        let tw = t_want(g);
        check_chart("(L_z, K)", &InvariantLK(inv(g)), &iw, &pts);
        check_chart("(L_z, E)", &InvariantLE(inv(g)), &iw, &pts);
        let warped = [Mapping::Warped; 2];
        check_chart(
            "(L_z, K) mapped warped",
            &Mapped::<_, Defaults>::new(InvariantLK(inv(g)), warped),
            &iw,
            &pts,
        );
        check_chart(
            "(L_z, E) mapped warped",
            &Mapped::<_, Defaults>::new(InvariantLE(inv(g)), warped),
            &iw,
            &pts,
        );
        check_chart("(ν, K)", &burrau(g), &tw, &pts);
        check_chart("(θ, K)", &theta_k(g), &tw, &pts);
        check_chart("lone K", &lone::<AxisK>(0.0, Mapping::Warped, g), &tw, &pts);
        check_chart(
            "lone KE",
            &lone::<AxisKE>(0.0, Mapping::Warped, g),
            &tw,
            &pts,
        );
        // A lone E: K* = E − U = K(t) at the pixel's own U, whatever the mapping claims.
        check_chart("lone E", &lone::<AxisE>(0.0, lone_e, g), &tw, &pts);
        // A lone L_z at the held K: L_z = (2t − 1)·√(2IK).
        let held = 0.6 * k_max();
        check_chart(
            "lone L_z",
            &lone::<AxisLz>(held, Mapping::Warped, g),
            &lone_lz_want(held, held),
            &pts,
        );
    }

    /// The lone `L_z` axis's targets: `K* = held`, `L_z = (2t − 1)·√(2·I·k_line)`, §2.1's line at `k_line`, the chart's
    /// held `K` where right.
    fn lone_lz_want(held: f64, k_line: f64) -> impl Fn(f64, f64, &Phys) -> Want {
        move |_, t, p| Want {
            k: held,
            lz: (2.0 * t - 1.0) * (2.0 * p.i * k_line).sqrt(),
        }
    }

    #[test]
    fn energy_axes_warped_every_pixel_targets() {
        check_warped_every_pixel(Mapping::Warped);
    }

    negative_control!(
    energy_axes_warped_every_pixel_targets,
    "a lone E axis mapped linearly onto [U₀, U₀ + K_max] leaves pixels where the pixel's U exceeds U₀ at t = 0: not \
     its warp's system",
    expected = "is not its warp's system",
    check_warped_every_pixel(Mapping::Linear)
);

    /// The lone `L_z` warp taken at the held-fixed `K` `k_line`.
    fn check_lone_lz(k_line_factor: f64) {
        let held = 0.6 * k_max();
        check_chart(
            "lone L_z",
            &lone::<AxisLz>(held, Mapping::Warped, gamma_k()),
            &lone_lz_want(held, held * k_line_factor),
            &unit(),
        );
    }

    #[test]
    fn energy_axes_warped_lone_lz_held_k() {
        check_lone_lz(1.0);
    }

    negative_control!(
    energy_axes_warped_lone_lz_held_k,
    "a lone L_z warp computed at twice the held K puts the edge pixels outside the feasible region",
    expected = "leave the feasible region",
    check_lone_lz(2.0)
);

    /// A lone `E` decodes `E = U + K_max·t^γ_K`, `U` the pixel's own (`centre = false`) or, the control, the slice
    /// centre's `U₀`; `E` is read from the decode as `K + U`.
    fn check_lone_e(centre: bool) {
        let g = gamma_k();
        let chart = lone::<AxisE>(0.0, Mapping::Warped, g);
        let u0 = phys(&chart.decode::<Defaults, f64>(0.75, 0.0)).u; // z_μ₁ = 0.5, the centre's.
        let mut spread = (f64::INFINITY, f64::NEG_INFINITY);
        for [u, t] in unit() {
            let p = phys(&chart.decode::<Defaults, f64>(u, t));
            spread = (spread.0.min(p.u), spread.1.max(p.u));
            let e = p.k + p.u;
            let u_ref = if centre { u0 } else { p.u };
            let want = u_ref + warp_k(g, t);
            assert!(
                (e - want).abs() <= (TOL_K + RND) * EPS * (warp_k(g, t) + p.u.abs() + u_ref.abs()),
                "the lone E at ({u}, {t}) decodes E = {e}, not U + K_max·t^γ_K = {want}"
            );
        }
        assert!(
            spread.1 > spread.0,
            "U does not move across the window: {spread:?}"
        );
    }

    #[test]
    fn energy_axes_warped_lone_e_own_potential() {
        check_lone_e(false);
    }

    negative_control!(
        energy_axes_warped_lone_e_own_potential,
        "E read against the slice centre's U₀, not the pixel's own U, is not U + K_max·t^γ_K",
        expected = "not U + K_max",
        check_lone_e(true)
    );

    /// The `t > 1` side continues, on `(L_z, K)`, `(L_z, E)` and `(ν, K)`: a window reaching `t = 1.5` decodes the warp's
    /// formula continued and validates; the declared types are §2.1's (`t` bounded below 0 and affine past 1, `s` bounded);
    /// past `s`'s edges and below `t = 0` the check does not pass the point, and the area count counts the affine side's
    /// pixels as systems. `cap` caps the expected `t` at 1, the control's bounded `t > 1` side.
    fn check_t_continues(cap: bool) {
        let g = gamma_k();
        let pts = grid([0.0, 1.0], [0.0, 1.5]);
        let t_of = move |t: f64| if cap { t.min(1.0) } else { t };
        let iw = move |s: f64, t: f64, p: &Phys| invariant_want(g)(s, t_of(t), p);
        let tw = move |s: f64, t: f64, p: &Phys| t_want(g)(s, t_of(t), p);
        check_chart("(L_z, K) to t = 1.5", &InvariantLK(inv(g)), &iw, &pts);
        check_chart("(L_z, E) to t = 1.5", &InvariantLE(inv(g)), &iw, &pts);
        check_chart("(ν, K) to t = 1.5", &burrau(g), &tw, &pts);
        let warped = [Mapping::Warped; 2];
        let t_side = Sides {
            below: ExtensionType::Bounded,
            above: ExtensionType::Affine,
        };
        let s_side = Sides::both(ExtensionType::Bounded);
        assert_eq!(
            Mapped::<_, Defaults>::new(InvariantLK(inv(g)), warped).extension(),
            [s_side, t_side]
        );
        assert_eq!(
            Mapped::<_, Defaults>::new(InvariantLE(inv(g)), warped).extension(),
            [s_side, t_side]
        );
        assert_eq!(
            Mapped::<_, Defaults>::new(burrau(g), warped).extension()[1],
            t_side
        );
        for q in [Quantity::K, Quantity::KE, Quantity::E] {
            assert_eq!(
                extension(q, Mapping::Warped),
                Ok(t_side),
                "{q:?}'s warped sides"
            );
        }
        assert_eq!(extension(Quantity::Lz, Mapping::Warped), Ok(s_side));
        let lk = InvariantLK(inv(g));
        let le = InvariantLE(inv(g));
        for &[u, v] in &[
            [-0.05, 0.5],
            [1.05, 0.5],
            [0.5, -0.05],
            [-0.2, 1.2],
            [1.3, 1.4],
        ] {
            assert!(
                lk.validate(u, v) != ValidationResult::Valid,
                "(L_z, K): ({u}, {v}) past a bounded side passes"
            );
            assert!(
                le.validate(u, v) != ValidationResult::Valid,
                "(L_z, E): ({u}, {v}) past a bounded side passes"
            );
        }
        for t in [-0.05, -0.5] {
            assert!(
                burrau(g).validate(0.5, t) != ValidationResult::Valid,
                "(ν, K): t = {t} passes"
            );
        }
        let sides = [s_side, t_side];
        assert_eq!(
            count(sides, [0.5, 1.4], true),
            Count::System,
            "t > 1 is not counted a system"
        );
        assert_eq!(count(sides, [1.1, 0.5], true), Count::DomainEnd);
        assert_eq!(count(sides, [-0.1, 1.2], true), Count::DomainEnd);
        assert_eq!(count(sides, [0.5, -0.1], true), Count::DomainEnd);
    }

    #[test]
    fn energy_axes_warped_t_continues_decode() {
        check_t_continues(false);
    }

    negative_control!(
        energy_axes_warped_t_continues_decode,
        "a t > 1 side capped at K_max (bounded, not continuing) is not the decode past t = 1",
        expected = "is not its warp's system",
        check_t_continues(true)
    );

    /// Below `t = 0` on a lone `K` axis, the `(L_z, K)` chart and `(ν, K)` at `γ_K = gamma`: the side `declared` claims.
    /// Declared bounded, the check does not pass the point. Declared affine, the formula continued past `t = 0` must give
    /// a new system there: finite, not `DEGENERATE`, and not the system of `|t|`, which the `t > 0` side already draws.
    /// A chart's name, check, decode and vertical axis's sides, for [`check_below_zero`].
    type Arm<'a> = (
        &'a str,
        &'a dyn Fn(f64, f64) -> ValidationResult,
        &'a dyn Fn(f64, f64) -> Decoded<f64>,
        Sides,
    );

    fn check_below_zero(gamma: f64, declared: Option<ExtensionType>) {
        let lk = InvariantLK(inv(gamma));
        let lone_k = lone::<AxisK>(0.0, Mapping::Warped, gamma);
        let bu = burrau(gamma);
        let charts: [Arm; 3] = [
            (
                "(L_z, K)",
                &|u, v| lk.validate(u, v),
                &|u, v| lk.decode::<Defaults, f64>(u, v),
                Mapped::<_, Defaults>::new(lk, [Mapping::Warped; 2]).extension()[1],
            ),
            (
                "lone K",
                &|u, v| lone_k.validate(u, v),
                &|u, v| lone_k.decode::<Defaults, f64>(u, v),
                lone_k.extension(),
            ),
            (
                "(ν, K)",
                &|u, v| bu.validate(u, v),
                &|u, v| bu.decode::<Defaults, f64>(u, v),
                Mapped::<_, Defaults>::new(bu, [Mapping::Warped; 2]).extension()[1],
            ),
        ];
        for (name, validate, decode, sides) in charts {
            let below = declared.unwrap_or(sides.below);
            for &[u, t] in &[[0.3, -0.25], [0.5, -0.5], [0.7, -0.1]] {
                match below {
                    ExtensionType::Bounded => assert!(
                        validate(u, t) != ValidationResult::Valid,
                        "{name}: t = {t} below the bounded side passes"
                    ),
                    _ => {
                        let d = decode(u, t);
                        let p = phys(&d);
                        assert!(
                            p.finite && d.degenerate.is_none() && p.k.is_finite(),
                            "{name}: affine below t = 0 decodes a non-system at ({u}, {t}): {:?}",
                            d.degenerate
                        );
                        let mirror = decode(u, -t);
                        assert!(
                        format!("{:?}", d.ic) != format!("{:?}", mirror.ic),
                        "{name}: affine below t = 0 folds ({u}, {t}) onto the t > 0 side's system"
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn energy_axes_warped_below_zero() {
        check_below_zero(gamma_k(), None);
        check_below_zero(1.5, None);
    }

    negative_control!(
        energy_axes_warped_below_zero,
        "a t axis declared affine below t = 0 folds onto the t > 0 side at an even integer γ_K",
        expected = "affine below t = 0 folds",
        check_below_zero(2.0, Some(ExtensionType::Affine))
    );

    negative_control!(
        energy_axes_warped_below_zero_non_integer,
        "a t axis declared affine below t = 0 decodes a non-system there at a non-integer γ_K",
        expected = "affine below t = 0 decodes a non-system",
        check_below_zero(1.5, Some(ExtensionType::Affine))
    );

    /// A mass-ratio chart beside `z_β` (the ratio writes the mass block, so its partner is not a mass control).
    fn ratio<S: Selection>(
        asked: [f64; 2],
        pair: [u32; 2],
        mapping: Mapping,
        p: &LinkParams<f64>,
    ) -> Option<MixedMassRatio<ZBeta, S, f64>> {
        MixedMassRatio::<ZBeta, S, f64>::new(Z0, RANGE, asked, pair, mapping, p)
    }

    /// A builder mass-ratio axis under `mapping` over the asked `[lo, hi]`: every pixel's masses positive and summing to 1.
    /// `link` reads the masses the chart decodes, through the active link's inputs (§2.1); not `link`, the control, writes
    /// the ratio's masses `m_a = (1 − m_c)/(1 + q)`, `m_b = q·m_a` straight into the physical masses.
    fn check_ratio_simplex(mapping: Mapping, asked: [f64; 2], link: bool) {
        for pair in [[0, 1], [1, 2], [2, 0]] {
            let chart = ratio::<Defaults>(asked, pair, mapping, &LinkParams::DEFAULT)
                .expect("a realised range");
            for [u, v] in unit() {
                let m = if link {
                    chart.decode::<Defaults, f64>(u, v).ic.m
                } else {
                    let q = chart.ratio_at::<f64>(v);
                    let m_a = (1.0 - chart.held) / (1.0 + q);
                    let mut m = [chart.held; 3];
                    m[pair[0] as usize] = m_a;
                    m[pair[1] as usize] = q * m_a;
                    m
                };
                assert!(
                m.iter().all(|&x| x > 0.0) && (m.iter().sum::<f64>() - 1.0).abs() <= 4.0 * EPS,
                "the mass ratio {pair:?} at ({u}, {v}) decodes masses {m:?}, not positive summing to 1"
            );
            }
        }
    }

    #[test]
    fn energy_axes_warped_mass_ratio_pairs() {
        check_ratio_simplex(Mapping::Warped, [0.05, 20.0], true);
        check_ratio_simplex(Mapping::Warped, [-3.0, 1e6], true);
        // Under the linear option too the decode's masses stay in the simplex: the link's inputs carry them.
        check_ratio_simplex(Mapping::Linear, [-3.0, 4.0], true);
    }

    negative_control!(
    energy_axes_warped_mass_ratio_pairs,
    "the ratio written into the physical masses, not the link's inputs, over a range through zero reaches a \
     non-positive mass",
    expected = "not positive summing to 1",
    check_ratio_simplex(Mapping::Linear, [-3.0, 4.0], false)
);

    // ── The linear option ────────────────────────────────────────────────────────────────────────────────────────────────

    /// `(L_z, E)` under the mapping `mapping`, read as the linear option: `E = U₀ + K_max·t`, `L_z = (2s − 1)·√(2I₀K_max)`,
    /// `I₀ = 1`, and a pixel is past the parabola where `L_z² > 2I₀(E − U₀)`. Each such corner pixel is not a system:
    /// `validate` refuses it, its decode is `DEGENERATE` (never integrated), and `validate`'s projection (the navigation
    /// stop) lands on a point it passes; every other pixel validates; there are corners; none warns (`warns`).
    fn check_corners(mapping: [Mapping; 2], warns: &dyn Fn(&[Mapping]) -> bool) {
        let chart = Mapped::<_, Defaults>::new(InvariantLE(inv(gamma_k())), mapping);
        let lin = (2.0 * k_max()).sqrt();
        let mut corners = 0;
        for [s, t] in unit() {
            let (k, lz) = (k_max() * t, (2.0 * s - 1.0) * lin);
            // The parabola itself (`|L_z| = L_max`, the rigid rotation) is a system; a grid point on it, to the rounding
            // of this test's own `L_z²` and `2K`, is not classified here.
            let outside = lz * lz > 2.0 * k * (1.0 + 64.0 * EPS) + f64::MIN_POSITIVE;
            let inside = lz * lz < 2.0 * k * (1.0 - 64.0 * EPS);
            let valid = chart.validate(s, t);
            if outside {
                corners += 1;
                let d = chart.decode::<Defaults, f64>(s, t);
                assert!(
                    valid != ValidationResult::Valid && d.degenerate.is_some(),
                    "the corner pixel ({s}, {t}) is integrated: {valid:?}, {:?}",
                    d.degenerate
                );
                let ValidationResult::Project { u, v, .. } = valid else {
                    panic!("the corner pixel ({s}, {t}) has no navigation stop: {valid:?}");
                };
                assert!(
                    chart.validate(u, v) == ValidationResult::Valid,
                    "the navigation stop from ({s}, {t}) at ({u}, {v}) is not feasible"
                );
            } else if inside {
                assert!(
                    valid == ValidationResult::Valid,
                    "the feasible pixel ({s}, {t}) is refused: {valid:?}"
                );
            }
        }
        assert!(corners > 0, "the linear option leaves no corner");
        assert!(!warns(&mapping), "the linear chart's corners warn");
    }

    #[test]
    fn energy_axis_linear_option_corners_stop() {
        check_corners([Mapping::Linear; 2], &decoder_bug_warning);
        for one in [
            [Mapping::Linear, Mapping::Warped],
            [Mapping::Warped, Mapping::Linear],
        ] {
            assert!(!decoder_bug_warning(&one), "{one:?} warns");
        }
        assert!(
            decoder_bug_warning(&[Mapping::Warped; 2]),
            "an all-warped chart's in-square failure does not warn"
        );
    }

    negative_control!(
        energy_axis_linear_option_corners_stop,
        "the warped chart's would-be corners are systems, integrated",
        expected = "is integrated",
        check_corners([Mapping::Warped; 2], &decoder_bug_warning)
    );

    negative_control!(
        energy_axis_linear_option_corners_warn,
        "a warning that fires on the linear chart",
        expected = "corners warn",
        check_corners([Mapping::Linear; 2], &|_| true)
    );

    /// The area count over a window `[−¼, 1¼]²` on `(L_z, E)` under the linear option, with the sides `sides`: every pixel
    /// past the parabola is forbidden (in the count and the total), every other a system, none the domain's end.
    fn check_linear_count(sides: [Sides; 2]) {
        let chart = Mapped::<_, Defaults>::new(InvariantLE(inv(gamma_k())), [Mapping::Linear; 2]);
        let lin = (2.0 * k_max()).sqrt();
        let mut forbidden = 0;
        for [s, t] in grid([-0.25, 1.25], [-0.25, 1.25]) {
            let (k, lz) = (k_max() * t, (2.0 * s - 1.0) * lin);
            let outside = k < 0.0 || lz * lz > 2.0 * k;
            let valid = chart.validate(s, t) == ValidationResult::Valid;
            let want = if outside {
                Count::Forbidden
            } else {
                Count::System
            };
            let got = count(sides, [s, t], valid);
            assert_eq!(
                got, want,
                "the linear (L_z, E) pixel ({s}, {t}) counts {got:?}, not {want:?}"
            );
            forbidden += usize::from(got == Count::Forbidden);
        }
        assert!(forbidden > 0);
    }

    #[test]
    fn energy_axis_linear_option_count_parabola() {
        let chart = Mapped::<_, Defaults>::new(InvariantLE(inv(gamma_k())), [Mapping::Linear; 2]);
        assert_eq!(chart.extension(), [Sides::both(ExtensionType::Affine); 2]);
        for q in Quantity::ALL.into_iter().filter(|&q| q != Quantity::PE) {
            assert_eq!(
                extension(q, Mapping::Linear),
                Ok(Sides::both(ExtensionType::Affine)),
                "{q:?} linear"
            );
        }
        check_linear_count(chart.extension());
    }

    negative_control!(
    energy_axis_linear_option_count_parabola,
    "the warped sides make the linear axis's pixels past its edge the domain's end, not forbidden",
    expected = "counts DomainEnd",
    check_linear_count(
        Mapped::<_, Defaults>::new(InvariantLE(inv(gamma_k())), [Mapping::Warped; 2]).extension()
    )
);

    /// A builder mass ratio under the linear option over `[−1, 3]`: `q(t) = −1 + 4t`, each pixel with `q ≤ 0` not a
    /// system, each with `q > 0` a system with that ratio; some are blank.
    fn check_ratio_blank(mapping: Mapping) {
        let chart =
            ratio::<Defaults>([-1.0, 3.0], [0, 1], mapping, &LinkParams::DEFAULT).expect("a chart");
        let mut blank = 0;
        for [u, v] in unit() {
            let q = chart.ratio_at(v);
            let valid = chart.validate(u, v) == ValidationResult::Valid;
            if q <= 0.0 {
                blank += 1;
                assert!(
                    !valid,
                    "the non-positive ratio {q} at ({u}, {v}) is a system"
                );
            } else {
                let m = chart.decode::<Defaults, f64>(u, v).ic.m;
                assert!(
                    valid && (m[1] / m[0] - q).abs() <= <f64 as ChartConstants>::EPS_MU * q,
                    "the ratio {q} at ({u}, {v}) is not drawn: {m:?}"
                );
            }
        }
        if mapping == Mapping::Linear {
            for (i, v) in [0.0, 0.1, 0.25, 0.5, 1.0].into_iter().enumerate() {
                let want: f64 = -1.0 + 4.0 * v;
                assert!(
                    (chart.ratio_at::<f64>(v) - want).abs() <= 4.0 * EPS * want.abs().max(1.0),
                    "linear q at {i}"
                );
            }
        }
        assert!(blank > 0, "no non-positive ratio is drawn blank");
    }

    #[test]
    fn energy_axis_linear_option_ratio() {
        check_ratio_blank(Mapping::Linear);
    }

    negative_control!(
    energy_axis_linear_option_ratio,
    "the warped ratio over the same asked range reaches no non-positive ratio, so none is blank",
    expected = "no non-positive ratio",
    check_ratio_blank(Mapping::Warped)
);

    // ── The warp per pixel ───────────────────────────────────────────────────────────────────────────────────────────────

    // ── PE and the other physical axes ───────────────────────────────────────────────────────────────────────────────────

    /// The virial ratio at the held `L_z = 0`, warped: every pixel validates and decodes `K* = Q_max·t^γ_K·|U|/2` at the
    /// pixel's own `U` (`centre = false`) or, the control, the centre's.
    fn check_virial(centre: bool) {
        let g = gamma_k();
        let chart = lone::<AxisVirial>(0.0, Mapping::Warped, g);
        assert_eq!(chart.extension(), Sides::both(ExtensionType::Bounded));
        let u0 = phys(&chart.decode::<Defaults, f64>(0.75, 0.0)).u;
        let want = move |_: f64, t: f64, p: &Phys| {
            let u = if centre { u0 } else { p.u };
            assert!(p.u < 0.0, "U = {} at positive masses", p.u);
            Want {
                k: Q_MAX * t.powf(g) * u.abs() / 2.0,
                lz: 0.0,
            }
        };
        check_chart("virial", &chart, &want, &unit());
        for t in [-0.1, 1.1] {
            assert!(
                chart.validate(0.5, t) != ValidationResult::Valid,
                "the virial axis passes t = {t}"
            );
        }
    }

    #[test]
    fn physical_axis_warps_virial() {
        check_virial(false);
    }

    negative_control!(
        physical_axis_warps_virial,
        "K* read against the centre's U is not the pixel's virial system",
        expected = "is not its warp's system",
        check_virial(true)
    );

    /// The virial ratio under the linear option at a held `L_z ≠ 0` (chart_reference §2.1: "Under the linear option the
    /// axis is `Q = Q_max·t`, affine, and its pixels with `K* < L_z²/2I` are not a system"), the chart built under
    /// `mapping` (`Linear`; the control's `Warped`, whose floor makes those pixels systems): those pixels are
    /// refused and the others decode `K* = Q_max·t·|U|/2`; a pixel on the boundary, to this test's rounding, is not judged.
    fn check_virial_linear(mapping: Mapping) {
        let held = 0.3;
        let chart = lone::<AxisVirial>(held, mapping, gamma_k());
        let mut blank = 0;
        for [u, t] in unit() {
            let valid = chart.validate(u, t) == ValidationResult::Valid;
            let d = chart.decode::<Defaults, f64>(u, t);
            // U from the configuration, which the momenta do not move.
            let p = phys(&d);
            let k = Q_MAX * t * p.u.abs() / 2.0;
            if held * held > 2.0 * p.i * k * (1.0 + 64.0 * EPS) {
                blank += 1;
                assert!(
                    !valid,
                    "the virial pixel ({u}, {t}) with K* < L_z²/2I is a system"
                );
            } else if held * held < 2.0 * p.i * k * (1.0 - 64.0 * EPS) {
                assert!(
                    valid && d.degenerate.is_none() && (p.k - k).abs() <= (TOL_K + RND) * EPS * k,
                    "the linear virial pixel ({u}, {t}) is not its system: {valid}, K = {} not {k}",
                    p.k
                );
            }
        }
        assert!(blank > 0, "no virial pixel is blank");
        assert_eq!(chart.extension(), Sides::both(ExtensionType::Affine));
    }

    #[test]
    fn physical_axis_warps_virial_linear() {
        check_virial_linear(Mapping::Linear);
    }

    negative_control!(
        physical_axis_warps_virial_linear,
        "the warped virial axis stands on the floor, so its pixels with K* < L_z²/2I are systems",
        expected = "with K* < L_z²/2I is a system",
        check_virial_linear(Mapping::Warped)
    );

    /// One arm: under `S` at `p`, the warped ratio chart over `[0.05, 20]` validates every pixel of `[0,1]²`, its masses
    /// positive, summing to 1 and with ratio `q₀·(q₁/q₀)^t` to `ε_μ`.
    fn check_ratio_arm<S: Selection>(
        link: &str,
        pair: [u32; 2],
        p: &LinkParams<f64>,
        softmax5: bool,
    ) {
        let chart = ratio::<S>([0.05, 20.0], pair, Mapping::Warped, p).expect("a realised range");
        let [q0, q1] = chart.ratio;
        assert!(
            0.05 <= q0 && q0 < q1 && q1 <= 20.0,
            "{link}: the realised range [{q0}, {q1}]"
        );
        let eps_mu = <f64 as ChartConstants>::EPS_MU;
        for [u, v] in unit() {
            let q = q0 * (q1 / q0).powf(v);
            let m = if !softmax5 {
                chart.decode_params::<S, f64>(u, v, p).ic.m
            } else {
                let m_a = (1.0 - chart.held) / (1.0 + q);
                let mut want = [chart.held; 3];
                want[pair[0] as usize] = m_a;
                want[pair[1] as usize] = q * m_a;
                let five = LinkParams {
                    mu_max: 5.0,
                    ..LinkParams::DEFAULT
                };
                let z = <<Defaults as Selection>::MassLink as Link<2, 3>>::inverse_at(want, &five);
                <S::MassLink as Link<2, 3>>::forward_at(z, p)
            };
            let got = m[pair[1] as usize] / m[pair[0] as usize];
            assert!(
            chart.validate_params(u, v, p) == ValidationResult::Valid
                && m.iter().all(|&x| x > 0.0)
                && (m.iter().sum::<f64>() - 1.0).abs() <= 4.0 * EPS
                && (got - q).abs() <= eps_mu * q,
            "the mass ratio {pair:?} under {link} at μ_max = {} at ({u}, {v}) decodes {got}, not q = {q}",
            p.mu_max
        );
        }
        for v in [-0.1, 1.1] {
            assert!(
                chart.validate_params(0.5, v, p) != ValidationResult::Valid,
                "{link}: the ratio passes v = {v}"
            );
        }
    }

    /// Every arm: the masses the chart decodes, or (`softmax5`, the control) the masses of a warp written for
    /// `softmax_tanh` at `μ_max = 5` alone, its controls `L⁻¹` at `μ_max = 5` read through the arm's link.
    fn check_mass_ratio(softmax5: bool) {
        let mu = tunables()
            .iter()
            .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
            .expect("μ_max's allowed range");
        for pair in [[0, 1], [1, 2], [2, 0]] {
            check_ratio_arm::<Stick>("stick_breaking", pair, &LinkParams::DEFAULT, softmax5);
            for mu_max in [mu.lo, mu.hi] {
                let p = LinkParams {
                    mu_max,
                    ..LinkParams::DEFAULT
                };
                check_ratio_arm::<Defaults>("softmax_tanh", pair, &p, softmax5);
            }
        }
    }

    #[test]
    fn physical_axis_warps_mass_ratio_links() {
        check_mass_ratio(false);
    }

    negative_control!(
    physical_axis_warps_mass_ratio_links,
    "a mass-ratio warp written for softmax_tanh at μ_max = 5 alone decodes another ratio under stick_breaking or at an \
     end of μ_max's range",
    expected = "decodes",
    check_mass_ratio(true)
);

    /// Which decode of a mapped chart [`check_mapped_is_own`] holds against the chart.
    #[derive(Clone, Copy, PartialEq)]
    enum MappedRead {
        /// [`Chart::decode`].
        Own,
        /// The mapped chart's own rule path, `decode_from` on the frozen controls.
        Rule,
        /// [`Chart::decode`] one float up the `v` axis (the control): a difference no tolerance would see.
        UlpOff,
    }

    /// Every axis warped, a mapped invariant chart is the chart, bitwise, over a window past every edge of the square, at
    /// `γ_K = gamma`, through its decode and its rule path (the requirement: "the existing charts' decodes are
    /// bit-identical to before untilted").
    fn check_mapped_is_own(gamma: f64, read: MappedRead) {
        let warped = [Mapping::Warped; 2];
        let lk = InvariantLK(inv(gamma));
        let le = InvariantLE(inv(gamma));
        let mlk = Mapped::<_, Defaults>::new(lk, warped);
        let mle = Mapped::<_, Defaults>::new(le, warped);
        let p = LinkParams::DEFAULT;
        for [u, v] in grid([-0.25, 1.25], [-0.25, 1.25]) {
            let (a, b) = if read == MappedRead::Rule {
                (
                    mlk.decode_from(u, v, &lk.0.frozen(), &p).0,
                    mle.decode_from(u, v, &le.0.frozen(), &p).0,
                )
            } else {
                let at = if read == MappedRead::UlpOff {
                    f64::from_bits(v.to_bits() + 1)
                } else {
                    v
                };
                (
                    mlk.decode::<Defaults, f64>(u, at),
                    mle.decode::<Defaults, f64>(u, at),
                )
            };
            assert!(
                format!("{a:?}") == format!("{:?}", lk.decode::<Defaults, f64>(u, v))
                    && format!("{b:?}") == format!("{:?}", le.decode::<Defaults, f64>(u, v)),
                "the mapped warped chart at ({u}, {v}), γ_K = {gamma}, is not the chart bitwise"
            );
            assert!(
                mlk.validate(u, v) == lk.validate(u, v) && mle.validate(u, v) == le.validate(u, v),
                "the mapped warped chart's check at ({u}, {v}) is not the chart's"
            );
        }
    }

    #[test]
    fn energy_axes_warped_mapped_is_own() {
        for read in [MappedRead::Own, MappedRead::Rule] {
            check_mapped_is_own(gamma_k(), read);
            check_mapped_is_own(1.5, read);
        }
    }

    negative_control!(
    energy_axes_warped_mapped_is_own,
    "the mapped chart read one float up the v axis is a different system, which a bitwise comparison must see",
    expected = "is not the chart bitwise",
    check_mapped_is_own(1.5, MappedRead::UlpOff)
);

    // ── Fix round 1: a warped lone `t` axis at a held `L_z ≠ 0`; the virial ratio's own asked range ───────────────────────

    /// The held `L_z` of the refusal tests (test data).
    const HELD_LZ: f64 = 0.3;

    /// The configuration's `I` at `(u, t)` on a lone `Q` axis: read from the held `L_z = 0` chart's decode, whose
    /// configuration is the held-`L_z` chart's (the energy axis solves into the momenta alone, kind 3).
    fn config_i<Q: EnergyAxis>(u: f64, t: f64) -> f64 {
        let d = lone::<Q>(0.0, Mapping::Warped, gamma_k()).decode::<Defaults, f64>(u, t);
        phys(&d).i
    }

    /// A lone `Q` axis at the held `L_z = held` (chart_reference §2.1, "A warped `t` axis at a held `L_z ≠ 0` stands on the
    /// floor"), under `mapping` at `gamma`: warped, every pixel of `[0,1]²` validates, decodes §2.1's
    /// `K* = L_z²/2I + line`, the pixel's own `I`, and the held `L_z`, and the area count makes each a system. `line` is
    /// §2.1's line at `(t, U)`, which alone reaches `K* < L_z²/2I` inside the square, so the floor has ground.
    fn check_floored_axis<Q: EnergyAxis>(
        held: f64,
        mapping: Mapping,
        gamma: f64,
        line: &dyn Fn(f64, f64) -> f64,
    ) {
        let chart = lone::<Q>(held, mapping, gamma);
        let name = format!("{:?}", Q::QUANTITY);
        let mut nonsystems = 0;
        for [u, t] in unit() {
            let base = phys(&lone::<Q>(0.0, Mapping::Warped, gamma).decode::<Defaults, f64>(u, t));
            let k = line(t, base.u);
            nonsystems += usize::from(held * held > 2.0 * base.i * k * (1.0 + 64.0 * EPS));
            let valid = chart.validate(u, t);
            let d = chart.decode::<Defaults, f64>(u, t);
            assert!(
                valid == ValidationResult::Valid && d.degenerate.is_none(),
                "{name} warped at the held L_z = {held}: ({u}, {t}) is refused: {valid:?}"
            );
            let p = phys(&d);
            let want = held * held / (2.0 * base.i) + k;
            assert!(
            (p.k - want).abs() <= (TOL_K + RND) * EPS * want
                && (p.lz - held).abs()
                    <= TOL_L * EPS * (held.abs() + (2.0 * want).sqrt()) + RND * EPS * p.lz_scale,
            "{name} warped at the held L_z = {held}: ({u}, {t}) is not its system: K = {} not {want}, L_z = {}",
            p.k,
            p.lz
        );
            assert_eq!(
                count([Sides::both(ExtensionType::Bounded); 2], [u, t], true),
                Count::System,
                "{name}: an in-square pixel is not a system"
            );
        }
        assert!(
        nonsystems > 0,
        "{name} at the held L_z = {held} has no pixel its line alone leaves below L_z²/2I: the floor has no ground"
    );
    }

    /// Every lone `K`, `KE`, `E` and virial axis at the held `L_z = held` on the floor (the section above).
    fn check_floored(held: f64, mapping: Mapping, g: f64) {
        let kt = move |t: f64, _: f64| warp_k(g, t);
        check_floored_axis::<AxisK>(held, mapping, g, &kt);
        check_floored_axis::<AxisKE>(held, mapping, g, &kt);
        check_floored_axis::<AxisE>(held, mapping, g, &kt);
        check_floored_axis::<AxisVirial>(held, mapping, g, &move |t, u| {
            Q_MAX * t.powf(g) * u.abs() / 2.0
        });
    }

    #[test]
    fn energy_axes_warped_held_lz_floored() {
        check_floored(HELD_LZ, Mapping::Warped, gamma_k());
        check_floored(-HELD_LZ, Mapping::Warped, gamma_k());
    }

    negative_control!(
        energy_axes_warped_held_lz_floored,
        "the line with no floor, K_max·t, the linear chart at γ_K = 1, blanks its bottom rows",
        expected = "is refused",
        check_floored(HELD_LZ, Mapping::Linear, 1.0)
    );

    /// The linear option at the same held `L_z = 0.3` is offered (chart_reference §2.1: "Under the linear option it is
    /// offered, its pixels with `K* < L_z²/2I` not a system"), on a lone `K` and `KE` axis, `K* = K_max·t`: a pixel with
    /// `K* < L_z²/2I` at its own `I` is refused, one above it validates and decodes `K*` and the held `L_z`, and both kinds
    /// occur. `mapping` is the chart's (`Linear`; the control's `Warped`, whose floor makes those pixels systems).
    fn check_linear_held(mapping: Mapping) {
        fn axis<Q: EnergyAxis>(mapping: Mapping) {
            let chart = lone::<Q>(HELD_LZ, mapping, gamma_k());
            let (mut blank, mut systems) = (0, 0);
            for [u, t] in unit() {
                let i = config_i::<Q>(u, t);
                let k = k_max() * t;
                let bound = HELD_LZ * HELD_LZ / (2.0 * i);
                let valid = chart.validate(u, t);
                if k < bound * (1.0 - 64.0 * EPS) {
                    blank += 1;
                    assert!(
                        valid != ValidationResult::Valid,
                        "{:?} linear: ({u}, {t}) with K* < L_z²/2I is a system",
                        Q::QUANTITY
                    );
                } else if k > bound * (1.0 + 64.0 * EPS) {
                    systems += 1;
                    let d = chart.decode::<Defaults, f64>(u, t);
                    let p = phys(&d);
                    assert!(
                    valid == ValidationResult::Valid
                        && d.degenerate.is_none()
                        && (p.k - k).abs() <= (TOL_K + RND) * EPS * k
                        && (p.lz - HELD_LZ).abs()
                            <= TOL_L * EPS * (HELD_LZ + (2.0 * k).sqrt()) + RND * EPS * p.lz_scale,
                    "{:?} linear at the held L_z = {HELD_LZ}: ({u}, {t}) is not its system: {valid:?}, K = {} not {k}, \
                     L_z = {}",
                    Q::QUANTITY,
                    p.k,
                    p.lz
                );
                }
            }
            assert!(
                blank > 0 && systems > 0,
                "{:?}: {blank} blank, {systems} systems",
                Q::QUANTITY
            );
        }
        axis::<AxisK>(mapping);
        axis::<AxisKE>(mapping);
    }

    #[test]
    fn energy_axis_linear_option_held_lz() {
        check_linear_held(Mapping::Linear);
    }

    negative_control!(
    energy_axis_linear_option_held_lz,
    "the warped axis at the held L_z = 0.3 stands on the floor, so its pixels with K_max·t < L_z²/2I are systems",
    expected = "with K* < L_z²/2I is a system",
    check_linear_held(Mapping::Warped)
);

    /// A virial-ratio axis beside `z_μ₁` over the asked range `asked`, at the held `L_z = 0`, under `mapping`.
    fn virial_on(
        asked: [f64; 2],
        mapping: Mapping,
    ) -> Option<MixedEnergy<ZMu1, AxisVirial, Defaults, f64>> {
        MixedEnergy::virial(Z0, RANGE, asked, gamma_k(), 0.0, mapping)
    }

    /// The virial ratio keeps its own asked range `[Q_lo, Q_hi]` (chart_reference §2.1's paragraph): warped,
    /// `Q(t) = Q₀ + (Q_hi − Q₀)·t^γ_K`, `Q₀ = max(Q_lo, 0)`, every pixel of `[0,1]²` validating and decoding
    /// `K* = Q·|U|/2` at the pixel's own `U`, bounded past both edges; linear, `Q_lo + (Q_hi − Q_lo)·t`, affine, its
    /// pixels with `Q < 0` refused and forbidden in the area count, the others decoding their `K*`; a warped range with
    /// `Q_hi ≤ 0` is offered by no chart. `want` is the ratio the test asserts at `(asked, mapping, t)` (§2.1's; the
    /// control's).
    fn check_virial_asked(want: fn([f64; 2], Mapping, f64) -> f64) {
        for (asked, mapping) in [
            ([0.4, 1.5], Mapping::Warped),
            ([-0.5, 1.5], Mapping::Warped),
            ([0.4, 1.5], Mapping::Linear),
            ([-0.5, 1.5], Mapping::Linear),
        ] {
            let name = format!("virial {asked:?} {mapping:?}");
            let chart = virial_on(asked, mapping).expect("an offered virial range");
            let sides = match mapping {
                Mapping::Warped => Sides::both(ExtensionType::Bounded),
                Mapping::Linear => Sides::both(ExtensionType::Affine),
            };
            assert_eq!(chart.extension(), sides, "{name}'s extension type");
            let feasible: Vec<_> = unit()
                .into_iter()
                .filter(|&[u, t]| {
                    let q = want(asked, mapping, t);
                    if q < 0.0 {
                        let valid = chart.validate(u, t);
                        assert!(
                            valid != ValidationResult::Valid
                                && count(
                                    [Sides::both(ExtensionType::Affine), sides],
                                    [u, t],
                                    false
                                ) == Count::Forbidden,
                            "{name}: ({u}, {t}) at Q = {q} < 0 is a system: {valid:?}"
                        );
                    }
                    q >= 0.0
                })
                .collect();
            assert!(
                mapping == Mapping::Warped || asked[0] >= 0.0 || feasible.len() < unit().len(),
                "{name}: no pixel at Q < 0"
            );
            let target = move |_: f64, t: f64, p: &Phys| {
                assert!(p.u < 0.0, "U = {} at positive masses", p.u);
                Want {
                    k: want(asked, mapping, t) * p.u.abs() / 2.0,
                    lz: 0.0,
                }
            };
            check_chart(&name, &chart, &target, &feasible);
            if mapping == Mapping::Warped {
                for t in [-0.1, 1.1] {
                    assert!(
                        chart.validate(0.5, t) != ValidationResult::Valid,
                        "{name} passes t = {t}"
                    );
                }
            }
        }
        assert!(
            virial_on([-1.0, -0.2], Mapping::Warped).is_none(),
            "a warped virial range with no feasible part is offered"
        );
    }

    /// §2.1's ratio at `t` on `asked` under `mapping`.
    fn virial_asked_want([lo, hi]: [f64; 2], mapping: Mapping, t: f64) -> f64 {
        match mapping {
            Mapping::Warped => {
                let q0 = lo.max(0.0);
                q0 + (hi - q0) * t.powf(gamma_k())
            }
            Mapping::Linear => lo + (hi - lo) * t,
        }
    }

    #[test]
    fn physical_axis_warps_virial_asked() {
        check_virial_asked(virial_asked_want);
    }

    negative_control!(
        physical_axis_warps_virial_asked,
        "the range fixed at [0, Q_hi], as before the fix, is not the asked range's axis",
        expected = "is not its warp's system",
        check_virial_asked(|[_, hi], mapping, t| virial_asked_want([0.0, hi], mapping, t))
    );
}

/// A single energy axis at held spin, which follows the same rule as the energy pair: warped, every
/// pixel a system on the additive floor `K = L_z²/2I + K_max·t^γ`, exceeding `K_max` at the top; linear, rows keep
/// fixed physical values and infeasible cells are "not a system"; the warped mode must not blank the bottom row; as
/// chart_reference §2.1 writes it. Written from that rule and that paragraph, not from the implementation; every
/// decode is read back through the physics, recomputed here from `(m, r, p)` ([`phys`]); each test has its negative
/// control. `four_requirements`'s
/// `energy_axes_warped_held_lz_floored` holds the 65 × 65 grid at the held `L_z = ±0.3`; this file holds the rest.
///
/// - `energy_axes_warped_floor_bottom_row` and `_f32`: on a sweep of held `L_z` over every binade the floor's square
///   reaches, subnormal squares included, at f64 and at f32, the bottom row of a lone `K`, `KE`, `E` and virial axis
///   validates and decodes a system. The sweep holds values whose rounded `L_z²/2` is below `L_z²/2`, shown by the
///   linear chart fed that rounded value, which refuses them; the controls run the check on it.
/// - `energy_axes_warped_floor_rigid`: the bottom row is §2.2's rigid rotation, `a = 0`: the non-rigid part of the
///   kinetic energy is `K`'s tolerance. Control: the row `t = ½`, above the floor.
/// - `energy_axes_warped_floor_virial`: the pixel's own virial ratio is `max(Q₀, L_z²/(I·|U|)) + (Q_hi − Q₀)·t^γ_K`
///   over asked ranges with `Q_lo` below, at and above 0. Control: the ratio with no floor.
/// - `energy_axes_warped_floor_past_edges`: the top row exceeds `K_max`; past `t = 1` the additive line runs on,
///   affine, each pixel a counted system; below `t = 0` the axis is bounded, its clamp landing on the floor, a system.
///   Control: `K*` capped at the top row's.
/// - `energy_axes_warped_floor_links`: every pixel a system beside `z_β` and `z_μ₁`, under `stick_breaking` and
///   `softmax_tanh` at both ends of `μ_max`'s allowed range. Control: the line with no floor.
/// - `energy_warp_per_pixel_floor_tilted`: the lone axes tilted into their hidden coordinates at the per-pixel
///   warp's angles ([`tilts`]): every pixel whose `(a, b)` lie in the square validates and meets
///   `K* = L_z²/2I + line`, at its own `U`, `I` and masses. Control: the potential read once at the centre.
/// - `energy_axis_linear_option_floor_by_value`: under the linear option at a held `L_z ≠ 0`, no floor: `K`, `KE`,
///   `E` and virial pixels keep their fixed values, those with `K* < L_z²/2I` refused, `DEGENERATE` (never integrated),
///   forbidden in the area count (the count forbids only validity failures) and unwarned, the rest systems at exactly
///   those values. Control: the warped chart.
/// - `energy_axis_linear_option_floor_edge`: on the boundary, exactly representable (`L_z = ½`, `K* = ⅛`), a linear
///   pixel is a system and the float below it is not; the warped chart at `t = 0` decodes that same `K*`. Control: the
///   float below read as a system.
///
/// **Values.** `K_max` and `γ_K` are the register's placeholders, `validation::{K_MAX, GAMMA_K}`. `K` and `L_z`
/// are held to the decode's proposed tolerances (8 and 4 eps, as `four_requirements`), plus [`RND`], this file's own
/// re-evaluation's rounding. A pixel within 64 eps of the boundary is not judged by value (as `four_requirements`);
/// [`energy_axis_linear_option_floor_edge`] judges the boundary exactly. Every slice, range, angle and held value
/// is test data.
mod single_axis_floor {
    use kernel::chart::energy::{count, decoder_bug_warning, Count, ExtensionType, Mapping, Sides};
    use kernel::chart::mixed::{ZBeta, ZMu1};
    use kernel::chart::physical::{AxisE, AxisK, AxisKE, AxisVirial, EnergyAxis, MixedEnergy};
    use kernel::chart::{Chart, ValidationResult};
    use kernel::decode::Decoded;
    use kernel::generated::links::{
        Defaults, LinkParams, LinkReal, PeriodicBeta, Select, SigmoidAlpha, SigmoidQ, StickBreaking,
    };
    use kernel::payload::PayloadReal;
    use validation::{negative_control, tunables, GAMMA_K, K_MAX};

    const EPS: f64 = f64::EPSILON;
    /// `K`'s tolerance, in eps, the decode's proposed one.
    const TOL_K: f64 = 8.0;
    /// `L_z`'s tolerance, in eps, the decode's proposed one.
    const TOL_L: f64 = 4.0;
    /// The rounding of this file's own re-evaluation of `K` and `L_z`.
    const RND: f64 = 16.0;
    /// The boundary's margin: a pixel this close, relative, to `K* = L_z²/2I` is not judged by value.
    const MARGIN: f64 = 64.0 * EPS;
    /// The grid's side.
    const N: u32 = 65;
    /// The held `L_z` (test data).
    const HELD: f64 = 0.3;
    /// The slice centre (test data; `four_requirements`'s).
    const Z0: [f64; 8] = [-0.2, 0.3, 0.1, -0.2, 0.05, 0.15, 0.5, -0.3];
    const RANGE: [f64; 2] = [-1.0, 1.0];
    /// The virial axis's `Q_max` (test data).
    const Q_MAX: f64 = 1.5;
    /// The `u` at which `z_μ₁`, on [`RANGE`], is the slice centre's.
    const U_CENTRE: f64 = 0.75;

    /// The selection with `stick_breaking` on the mass block.
    type Stick =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    fn k_max() -> f64 {
        K_MAX.number()
    }

    fn gamma_k() -> f64 {
        GAMMA_K.number()
    }

    /// §2.1's `K_max·t^γ_K`.
    fn warp_k(t: f64) -> f64 {
        k_max() * t.powf(gamma_k())
    }

    fn grid(v: [f64; 2]) -> Vec<[f64; 2]> {
        let at = |x: u32, a: f64, b: f64| a + (b - a) * f64::from(x) / f64::from(N - 1);
        (0..N)
            .flat_map(|j| (0..N).map(move |i| [at(i, 0.0, 1.0), at(j, v[0], v[1])]))
            .collect()
    }

    fn unit() -> Vec<[f64; 2]> {
        grid([0.0, 1.0])
    }

    /// A decoded system's physics, recomputed from `(m, r, p)` about the centre of mass.
    #[derive(Clone, Copy, Debug)]
    struct Phys {
        u: f64,
        i: f64,
        k: f64,
        lz: f64,
        lz_scale: f64,
        /// The kinetic energy of the velocities' difference from the rigid rotation `ω = L_z/I`.
        non_rigid: f64,
        finite: bool,
    }

    fn phys(d: &Decoded<f64>) -> Phys {
        let ic = &d.ic;
        let m = ic.m;
        let total: f64 = m.iter().sum();
        let c = [0, 1].map(|a| (0..3).map(|j| m[j] * ic.r[j][a]).sum::<f64>() / total);
        let rel = |j: usize| [ic.r[j][0] - c[0], ic.r[j][1] - c[1]];
        let sum = |f: &dyn Fn(usize) -> f64| (0..3).map(f).sum::<f64>();
        let i = sum(&|j| m[j] * (rel(j)[0].powi(2) + rel(j)[1].powi(2)));
        let lz = sum(&|j| rel(j)[0] * ic.p[j][1] - rel(j)[1] * ic.p[j][0]);
        let lz_scale = sum(&|j| (rel(j)[0] * ic.p[j][1]).abs() + (rel(j)[1] * ic.p[j][0]).abs());
        let k = sum(&|j| (ic.p[j][0].powi(2) + ic.p[j][1].powi(2)) / (2.0 * m[j]));
        let omega = lz / i;
        let non_rigid = sum(&|j| {
            let dv = [
                ic.p[j][0] / m[j] + omega * rel(j)[1],
                ic.p[j][1] / m[j] - omega * rel(j)[0],
            ];
            m[j] * (dv[0] * dv[0] + dv[1] * dv[1]) / 2.0
        });
        let mut u = 0.0;
        for a in 0..3 {
            for b in (a + 1)..3 {
                let d =
                    ((ic.r[a][0] - ic.r[b][0]).powi(2) + (ic.r[a][1] - ic.r[b][1]).powi(2)).sqrt();
                u -= m[a] * m[b] / d;
            }
        }
        let finite = m
            .iter()
            .chain(ic.r.iter().flatten())
            .chain(ic.p.iter().flatten())
            .all(|x| x.is_finite());
        Phys {
            u,
            i,
            k,
            lz,
            lz_scale,
            non_rigid,
            finite,
        }
    }

    /// A lone `Q` axis beside `z_μ₁`, its held value `held`, under `mapping`, at the float `P`.
    fn lone_at<Q: EnergyAxis, P: num_float::Precision>(
        held: P,
        mapping: Mapping,
    ) -> MixedEnergy<ZMu1, Q, Defaults, P> {
        let top = if Q::QUANTITY == kernel::chart::energy::Quantity::VirialRatio {
            Q_MAX
        } else {
            k_max()
        };
        MixedEnergy::new(
            Z0.map(P::of),
            RANGE.map(P::of),
            P::of(top),
            P::of(gamma_k()),
            held,
            mapping,
        )
    }

    /// The parameters at f32 or f64.
    mod num_float {
        use spirv_std::num_traits::Float;

        /// A float the charts are held at.
        pub trait Precision: Float {
            /// `x` at this float.
            fn of(x: f64) -> Self;
        }

        impl Precision for f64 {
            fn of(x: f64) -> f64 {
                x
            }
        }

        impl Precision for f32 {
            fn of(x: f64) -> f32 {
                x as f32
            }
        }
    }

    fn lone<Q: EnergyAxis>(held: f64, mapping: Mapping) -> MixedEnergy<ZMu1, Q, Defaults, f64> {
        lone_at::<Q, f64>(held, mapping)
    }

    /// §2.1's line of the axis `Q`, warped, at `t` on the potential `u`: the `K*` above the floor.
    fn warped_line<Q: EnergyAxis>(t: f64, u: f64) -> f64 {
        if Q::QUANTITY == kernel::chart::energy::Quantity::VirialRatio {
            Q_MAX * t.powf(gamma_k()) * u.abs() / 2.0
        } else {
            warp_k(t)
        }
    }

    /// The configuration of a lone `Q` chart at `(u, t)`, which the held `L_z` does not move (kind 3).
    fn config<Q: EnergyAxis>(u: f64, t: f64) -> Phys {
        phys(&lone::<Q>(0.0, Mapping::Warped).decode::<Defaults, f64>(u, t))
    }

    /// The pixel `(u, v)` decodes `K* = want` and the held `L_z`, and is a system: `valid` passes, the decode is finite and
    /// not `DEGENERATE`.
    fn assert_system(
        name: &str,
        at: [f64; 2],
        d: &Decoded<f64>,
        valid: bool,
        want: f64,
        held: f64,
    ) {
        let p = phys(d);
        assert!(
            valid && d.degenerate.is_none() && p.finite,
            "{name}: {at:?} is refused: {:?}",
            d.degenerate
        );
        assert!(
            (p.k - want).abs() <= (TOL_K + RND) * EPS * want,
            "{name}: {at:?} is not its system: K = {} not {want}",
            p.k
        );
        assert!(
            (p.lz - held).abs()
                <= TOL_L * EPS * (held.abs() + (2.0 * want).sqrt()) + RND * EPS * p.lz_scale,
            "{name}: {at:?} is not its system: L_z = {} not {held}",
            p.lz
        );
    }

    // ── The bottom row ───────────────────────────────────────────────────────────────────────────────────────────────────

    const COLUMNS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

    /// The row `t = v` validates and decodes, at `R`, an undegenerate system, on `chart`.
    fn check_row<C, R>(
        name: &str,
        chart: &C,
        held: impl core::fmt::LowerExp,
        v: f64,
        of: fn(f64) -> R,
    ) where
        C: Chart,
        R: LinkReal + PayloadReal + From<C::Param>,
    {
        for u in COLUMNS {
            let valid = chart.validate(u, v);
            let d = chart.decode::<Defaults, R>(of(u), of(v));
            assert!(
                valid == ValidationResult::Valid && d.degenerate.is_none(),
                "{name}: the row {v} blanks at u = {u}, held L_z = {held:e}: {valid:?}, {:?}",
                d.degenerate
            );
        }
    }

    /// A sweep of held `L_z` (test data): `n` pseudo-random mantissas, a splitmix64 sequence, each at its own binade in
    /// `2^[lo, hi]`, alternating in sign, then `extra`.
    fn sweep(n: u32, [lo, hi]: [i32; 2], extra: &[f64]) -> Vec<f64> {
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let span = (hi - lo + 1) as u64;
        let mut all: Vec<f64> = (0..n)
            .map(|k| {
                let e = lo + (next() % span) as i32;
                let m = 1.0 + (next() >> 12) as f64 * f64::EPSILON;
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                sign * m * 2.0f64.powi(e)
            })
            .collect();
        all.extend_from_slice(extra);
        all
    }

    /// The linear chart whose `K*` at `t = 1` is `naive`: a held `L_z = held` fed a floor with no step up.
    fn fed<P: num_float::Precision>(held: P, naive: P) -> MixedEnergy<ZMu1, AxisK, Defaults, P> {
        let mut chart = lone_at::<AxisK, P>(held, Mapping::Linear);
        chart.top = naive;
        chart
    }

    /// The bottom row of each warped axis at each held `L_z` of the sweep at f64, and just above it where `t^γ_K`
    /// underflows; or (`naive`, the control) the row of the chart fed `L_z²/2` as rounded. The sweep must hold values whose
    /// rounded `L_z²/2` the exact test refuses (it would hold no rounding hazard otherwise).
    fn check_bottom_row(naive: bool) {
        let helds = sweep(
            4000,
            [-560, 8],
            &[
                1e-200,
                f64::MIN_POSITIVE,
                5e-324,
                1.5e-160,
                -3e-162,
                HELD,
                -HELD,
            ],
        );
        let of = |x: f64| x;
        let mut below = 0;
        for &l in &helds {
            let rounded = fed(l, l * l / 2.0);
            below += usize::from(rounded.validate(0.5, 1.0) != ValidationResult::Valid);
            if naive {
                check_row("the floor as rounded", &rounded, l, 1.0, of);
                continue;
            }
            for v in [0.0, 1e-200] {
                check_row("K", &lone::<AxisK>(l, Mapping::Warped), l, v, of);
                check_row("KE", &lone::<AxisKE>(l, Mapping::Warped), l, v, of);
                check_row("E", &lone::<AxisE>(l, Mapping::Warped), l, v, of);
                check_row("virial", &lone::<AxisVirial>(l, Mapping::Warped), l, v, of);
            }
        }
        assert!(
        below > helds.len() / 8,
        "the sweep has {below} held L_z whose rounded L_z²/2 falls short: the row is not at risk"
    );
    }

    #[test]
    fn energy_axes_warped_floor_bottom_row() {
        check_bottom_row(false);
    }

    negative_control!(
    energy_axes_warped_floor_bottom_row,
    "the floor as rounded, with no step up, leaves K* below L_z²/2 for some held L_z, blanking the row",
    expected = "blanks",
    check_bottom_row(true)
);

    /// [`check_bottom_row`] at f32, the decoder's float on the GPU, decoded at f32 and widened to f64.
    fn check_bottom_row_f32(naive: bool) {
        let helds: Vec<f32> = sweep(4000, [-90, 8], &[1e-30, 1e-45, -1.2e-23, 0.3])
            .into_iter()
            .map(|l| l as f32)
            .collect();
        let of32 = |x: f64| x as f32;
        let of64 = |x: f64| x;
        let mut below = 0;
        for &l in &helds {
            let rounded = fed(l, l * l / 2.0);
            below += usize::from(
                rounded
                    .decode::<Defaults, f32>(0.5, 1.0)
                    .degenerate
                    .is_some(),
            );
            if naive {
                check_row("the floor as rounded", &rounded, l, 1.0, of32);
                continue;
            }
            for v in [0.0, 1e-30] {
                let k = lone_at::<AxisK, f32>(l, Mapping::Warped);
                let ke = lone_at::<AxisKE, f32>(l, Mapping::Warped);
                let e = lone_at::<AxisE, f32>(l, Mapping::Warped);
                let virial = lone_at::<AxisVirial, f32>(l, Mapping::Warped);
                check_row("K", &k, l, v, of32);
                check_row("KE", &ke, l, v, of32);
                check_row("E", &e, l, v, of32);
                check_row("virial", &virial, l, v, of32);
                check_row("K widened", &k, l, v, of64);
                check_row("virial widened", &virial, l, v, of64);
            }
        }
        assert!(
        below > helds.len() / 8,
        "the sweep has {below} held L_z whose rounded L_z²/2 falls short: the row is not at risk"
    );
    }

    #[test]
    fn energy_axes_warped_floor_bottom_row_f32() {
        check_bottom_row_f32(false);
    }

    negative_control!(
        energy_axes_warped_floor_bottom_row_f32,
        "the floor as rounded at f32, with no step up, blanks the row",
        expected = "blanks",
        check_bottom_row_f32(true)
    );

    /// The row `t = v` of each warped axis at the held `L_z = ±HELD`, across the window, is the rigid rotation (chart_reference
    /// §2.1: "the bottom row `t = 0` is the floor itself, §2.2's rigid rotation with `a = 0`"): `K = L_z²/2I`, and the
    /// velocities are `ω × r`, `ω = L_z/I`, their kinetic difference within `K`'s tolerance.
    fn check_rigid(v: f64) {
        fn axis<Q: EnergyAxis>(held: f64, v: f64) {
            let chart = lone::<Q>(held, Mapping::Warped);
            for n in 0..N {
                let u = f64::from(n) / f64::from(N - 1);
                let d = chart.decode::<Defaults, f64>(u, v);
                let p = phys(&d);
                let tol = (TOL_K + RND) * EPS * p.k;
                assert!(
                p.non_rigid <= tol,
                "{:?} at the row {v}, u = {u}, is not the rigid rotation: {} of K = {} moves otherwise",
                Q::QUANTITY,
                p.non_rigid,
                p.k
            );
                assert!(
                    (p.k - held * held / (2.0 * p.i)).abs() <= tol,
                    "{:?} at the row {v}, u = {u}, is not the floor: K = {}",
                    Q::QUANTITY,
                    p.k
                );
            }
        }
        for held in [HELD, -HELD, 1.0, 1e-3] {
            axis::<AxisK>(held, v);
            axis::<AxisKE>(held, v);
            axis::<AxisE>(held, v);
            axis::<AxisVirial>(held, v);
        }
    }

    #[test]
    fn energy_axes_warped_floor_rigid() {
        check_rigid(0.0);
    }

    negative_control!(
        energy_axes_warped_floor_rigid,
        "the row t = ½, above the floor, has motion other than the rotation",
        expected = "is not the rigid rotation",
        check_rigid(0.5)
    );

    // ── The virial axis ──────────────────────────────────────────────────────────────────────────────────────────────────

    /// Over asked ranges, every pixel of the warped virial axis at the held `L_z` validates and its own ratio `2K/|U|` is
    /// §2.1's `max(Q₀, Q_min(U)) + (Q_hi − Q₀)·t^γ_K`, `Q_min(U) = L_z²/(I·|U|)`, `Q₀ = max(Q_lo, 0)`: at `Q₀ = 0` the
    /// additive `Q(t) + Q_min(U)`, and with `Q₀ > 0` the floor under the rise only; `floor` the floor's weight, 1 and (the
    /// control) 0.
    fn check_virial(floor: f64) {
        let g = gamma_k();
        for asked in [[0.0, Q_MAX], [0.4, Q_MAX], [-0.5, Q_MAX]] {
            let at = |held: f64| {
                MixedEnergy::<ZMu1, AxisVirial, Defaults, f64>::virial(
                    Z0,
                    RANGE,
                    asked,
                    g,
                    held,
                    Mapping::Warped,
                )
                .expect("an offered range")
            };
            let chart = at(HELD);
            let q0 = asked[0].max(0.0);
            for [u, t] in unit() {
                let d = chart.decode::<Defaults, f64>(u, t);
                let p = phys(&d);
                let rise = (asked[1] - q0) * t.powf(g);
                let ratio = q0.max(floor * HELD * HELD / (p.i * p.u.abs())) + rise;
                let own = 2.0 * p.k / p.u.abs();
                assert!(
                chart.validate(u, t) == ValidationResult::Valid
                    && d.degenerate.is_none()
                    && (own - ratio).abs() <= 2.0 * (TOL_K + RND) * EPS * ratio
                    && (p.lz - HELD).abs()
                        <= TOL_L * EPS * (HELD + (2.0 * p.k).sqrt()) + RND * EPS * p.lz_scale,
                "the virial pixel ({u}, {t}) over {asked:?} has the ratio {own}, not {ratio}, L_z = {}",
                p.lz
            );
            }
        }
    }

    #[test]
    fn energy_axes_warped_floor_virial() {
        check_virial(1.0);
    }

    negative_control!(
        energy_axes_warped_floor_virial,
        "the ratio read with no floor term",
        expected = "has the ratio",
        check_virial(0.0)
    );

    // ── Past the square ──────────────────────────────────────────────────────────────────────────────────────────────────

    /// The warped `t` axis on the floor past its edges (exceeding `K_max` at the top is intended: `K_max` is a range, and
    /// the `t > 1` side continues, its pixels counted as an affine side's systems). Its top row exceeds `K_max`; to
    /// `t = 1.5` every pixel validates, a counted system, at `K* = L_z²/2I + K_max·t^γ_K` (or, the control, `t` capped
    /// at 1); below
    /// `t = 0` the axis is bounded, and its clamp lands on the bottom row, itself a system.
    fn check_past(cap: bool) {
        fn axis<Q: EnergyAxis>(cap: bool) {
            let name = format!("{:?}", Q::QUANTITY);
            let chart = lone::<Q>(HELD, Mapping::Warped);
            let sides = [Sides::both(ExtensionType::Bounded), chart.extension()];
            for [u, t] in grid([0.0, 1.5]) {
                let c = config::<Q>(u, t);
                let line = warped_line::<Q>(if cap { t.min(1.0) } else { t }, c.u);
                let want = HELD * HELD / (2.0 * c.i) + line;
                let valid = chart.validate(u, t) == ValidationResult::Valid;
                let d = chart.decode::<Defaults, f64>(u, t);
                assert_system(&name, [u, t], &d, valid, want, HELD);
                assert_eq!(
                    count(sides, [u, t], valid),
                    Count::System,
                    "{name} ({u}, {t})"
                );
            }
            let top = phys(&chart.decode::<Defaults, f64>(0.5, 1.0));
            let line = warped_line::<Q>(1.0, top.u);
            assert!(
                top.k > line,
                "{name}: the top row does not exceed its line's top"
            );
            for t in [-1e-12, -0.05, -0.5] {
                for u in COLUMNS {
                    let ValidationResult::Clamp { u: cu, v: cv, .. } = chart.validate(u, t) else {
                        panic!(
                            "{name}: ({u}, {t}) below t = 0 is not clamped: {:?}",
                            chart.validate(u, t)
                        );
                    };
                    assert!(
                        (cu, cv) == (u, 0.0) && chart.validate(cu, cv) == ValidationResult::Valid,
                        "{name}: ({u}, {t}) clamps to ({cu}, {cv})"
                    );
                    assert_eq!(
                        count(sides, [u, t], false),
                        Count::DomainEnd,
                        "{name} ({u}, {t})"
                    );
                }
            }
        }
        axis::<AxisK>(cap);
        axis::<AxisKE>(cap);
        axis::<AxisE>(cap);
    }

    #[test]
    fn energy_axes_warped_floor_past_edges() {
        check_past(false);
    }

    negative_control!(
        energy_axes_warped_floor_past_edges,
        "K* capped at the top row's, which and the ruling continue past",
        expected = "is not its system",
        check_past(true)
    );

    // ── Other horizontal axes and links ──────────────────────────────────────────────────────────────────────────────────

    /// Every pixel of `chart` under `p` validates and decodes `K* = L_z²/2I + K_max·t^γ_K`, the pixel's own `I`, the held
    /// `L_z`.
    fn check_links_arm<C: Chart<Param = f64>>(name: &str, chart: &C, p: &LinkParams<f64>) {
        for [u, t] in unit() {
            let d = chart.decode_params::<Defaults, f64>(u, t, p);
            let valid = chart.validate_params(u, t, p) == ValidationResult::Valid;
            let want = HELD * HELD / (2.0 * phys(&d).i) + warp_k(t);
            assert_system(name, [u, t], &d, valid, want, HELD);
        }
    }

    /// The warped axes on the floor beside `z_β`, whose axis moves the configuration, and `z_μ₁`, under `softmax_tanh` and
    /// `stick_breaking`, at both ends of `μ_max`'s allowed range. `mapping` is the chart's (`Warped`; the control's `Linear`
    /// at `γ_K = 1`, the line with no floor).
    fn check_links(mapping: Mapping) {
        let g = if mapping == Mapping::Warped {
            gamma_k()
        } else {
            1.0
        };
        let mu = tunables()
            .iter()
            .find(|t| t.entry == "softmax_tanh" && t.param == "mu_max")
            .expect("μ_max's allowed range");
        let params = [mu.lo, LinkParams::DEFAULT.mu_max, mu.hi].map(|mu_max| LinkParams {
            mu_max,
            ..LinkParams::DEFAULT
        });
        let top = k_max();
        for p in &params {
            let beta =
                MixedEnergy::<ZBeta, AxisK, Defaults, f64>::new(Z0, RANGE, top, g, HELD, mapping);
            check_links_arm("K beside z_β", &beta, p);
            let e =
                MixedEnergy::<ZBeta, AxisE, Defaults, f64>::new(Z0, RANGE, top, g, HELD, mapping);
            check_links_arm("E beside z_β", &e, p);
            let soft =
                MixedEnergy::<ZMu1, AxisKE, Defaults, f64>::new(Z0, RANGE, top, g, HELD, mapping);
            check_links_arm("KE beside z_μ₁", &soft, p);
        }
        let stick = MixedEnergy::<ZMu1, AxisK, Stick, f64>::new(Z0, RANGE, top, g, HELD, mapping);
        check_links_arm("K under stick_breaking", &stick, &LinkParams::DEFAULT);
        let stick = MixedEnergy::<ZBeta, AxisE, Stick, f64>::new(Z0, RANGE, top, g, HELD, mapping);
        check_links_arm("E under stick_breaking", &stick, &LinkParams::DEFAULT);
    }

    #[test]
    fn energy_axes_warped_floor_links() {
        check_links(Mapping::Warped);
    }

    negative_control!(
        energy_axes_warped_floor_links,
        "the line with no floor, the linear chart at γ_K = 1, is refused at its bottom rows",
        expected = "is refused",
        check_links(Mapping::Linear)
    );

    // ── The linear option ────────────────────────────────────────────────────────────────────────────────────────────────

    /// A lone `Q` at the held `L_z = held` read as the linear option: `K*` is `value` at `(t, U, U₀)`, with no floor. Each
    /// pixel with `K* < L_z²/2I`, at its own `I`, is not a system: refused, its decode `DEGENERATE`, forbidden in the
    /// area count. Every other is a system at that `K*`, a counted one, so a row keeps its physical value. Both occur.
    fn check_value_axis<Q: EnergyAxis>(
        chart: &MixedEnergy<ZMu1, Q, Defaults, f64>,
        held: f64,
        value: &dyn Fn(f64, f64, f64) -> f64,
    ) {
        let name = format!("{:?}", Q::QUANTITY);
        let u0 = config::<Q>(U_CENTRE, 0.0).u;
        let sides = [Sides::both(ExtensionType::Bounded), chart.extension()];
        let (mut blank, mut systems) = (0, 0);
        for [u, t] in unit() {
            let c = config::<Q>(u, t);
            let k = value(t, c.u, u0);
            let floor = held * held / (2.0 * c.i);
            let result = chart.validate(u, t);
            let d = chart.decode::<Defaults, f64>(u, t);
            if k < floor * (1.0 - MARGIN) {
                blank += 1;
                assert!(
                matches!(result, ValidationResult::Reject { .. }) && d.degenerate.is_some(),
                "{name} linear: ({u}, {t}) with K* = {k} below L_z²/2I = {floor} is a system: {result:?}, {:?}",
                d.degenerate
            );
                assert_eq!(count(sides, [u, t], false), Count::Forbidden, "{name}");
            } else if k > floor * (1.0 + MARGIN) {
                systems += 1;
                let valid = result == ValidationResult::Valid;
                assert_system(&format!("{name} linear"), [u, t], &d, valid, k, held);
                assert_eq!(count(sides, [u, t], valid), Count::System, "{name}");
            }
        }
        assert!(
            blank > 0 && systems > 0,
            "{name}: {blank} blank, {systems} systems"
        );
    }

    /// The linear option's values (chart_reference §2.1): `K` and `KE` `K_max·t`, `E` `U₀ + K_max·t`, the virial ratio
    /// `Q_lo + (Q_hi − Q_lo)·t`, none warned. `mapping` is the chart's (`Linear`; the control's `Warped`).
    fn check_by_value(mapping: Mapping) {
        for held in [HELD, -HELD] {
            let k = |t: f64, _: f64, _: f64| k_max() * t;
            check_value_axis(&lone::<AxisK>(held, mapping), held, &k);
            check_value_axis(&lone::<AxisKE>(held, mapping), held, &k);
            // K* = E − U at the pixel, which may be below 0 as well as below the floor.
            let e = |t: f64, u: f64, u0: f64| u0 + k_max() * t - u;
            check_value_axis(&lone::<AxisE>(held, mapping), held, &e);
            let asked = [-0.5, Q_MAX];
            let virial = MixedEnergy::<ZMu1, AxisVirial, Defaults, f64>::virial(
                Z0,
                RANGE,
                asked,
                gamma_k(),
                held,
                mapping,
            )
            .expect("an offered range");
            let q = move |t: f64, u: f64, _: f64| {
                (asked[0] + (asked[1] - asked[0]) * t) * u.abs() / 2.0
            };
            check_value_axis(&virial, held, &q);
        }
        assert!(
            !decoder_bug_warning(&[mapping]) || mapping == Mapping::Warped,
            "the linear axis's blank pixels warn"
        );
    }

    #[test]
    fn energy_axis_linear_option_floor_by_value() {
        check_by_value(Mapping::Linear);
    }

    negative_control!(
    energy_axis_linear_option_floor_by_value,
    "the warped axis stands on the floor, so its pixels below the fixed values' boundary are systems",
    expected = "is a system",
    check_by_value(Mapping::Warped)
);

    /// The boundary judged exactly: at `L_z = ½` (so `L_z²/2 = ⅛`, exact), a linear `K` or `KE` axis's pixel at `t = 1` with
    /// `K_max = ⅛` is a system, the rigid rotation, and with `K_max` the float below it (or, the control, the float below
    /// read as feasible) is not; the warped chart at `t = 0` decodes that `⅛`.
    fn check_edge(float_below_is_a_system: bool) {
        fn axis<Q: EnergyAxis>(float_below_is_a_system: bool) {
            let name = format!("{:?}", Q::QUANTITY);
            let held = 0.5;
            let edge = 0.125f64;
            let under = f64::from_bits(edge.to_bits() - 1);
            let at = |top: f64| {
                let mut chart = lone::<Q>(held, Mapping::Linear);
                chart.top = top;
                chart
            };
            for u in COLUMNS {
                let on = at(edge);
                let valid = on.validate(u, 1.0) == ValidationResult::Valid;
                let d = on.decode::<Defaults, f64>(u, 1.0);
                assert_system(
                    &format!("{name} on the boundary"),
                    [u, 1.0],
                    &d,
                    valid,
                    edge,
                    held,
                );
                let off = at(under);
                assert!(
                    float_below_is_a_system || off.validate(u, 1.0) != ValidationResult::Valid,
                    "{name}: the float below the boundary is a system"
                );
                assert!(
                    !float_below_is_a_system || off.validate(u, 1.0) == ValidationResult::Valid,
                    "{name}: the float below the boundary, read as a system, blanks"
                );
                let warped = lone::<Q>(held, Mapping::Warped);
                let valid = warped.validate(u, 0.0) == ValidationResult::Valid;
                let d = warped.decode::<Defaults, f64>(u, 0.0);
                assert_system(&format!("{name} warped"), [u, 0.0], &d, valid, edge, held);
            }
        }
        axis::<AxisK>(float_below_is_a_system);
        axis::<AxisKE>(float_below_is_a_system);
    }

    #[test]
    fn energy_axis_linear_option_floor_edge() {
        check_edge(false);
    }

    negative_control!(
        energy_axis_linear_option_floor_edge,
        "the float below the boundary read as a system",
        expected = "read as a system, blanks",
        check_edge(true)
    );
}

// ── saved_chart_wide: a shift on three or four hidden coordinates ─────────────────────────────────────────────────

/// The shape sphere the wide shift is read on: its four momentum controls and two mass logits are all hidden.
fn wide_sphere() -> kernel::chart::ShapeSphere<f64> {
    kernel::chart::ShapeSphere {
        map: kernel::chart::ShapeMap::Spherical,
        n0: [1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.3, -0.4],
        z_mom: [0.2, -0.1, 0.15, 0.05],
    }
}

/// A shift of `used` offsets (3 or 4, or 4 with two on one coordinate) decodes as the chart sliced at each target's
/// value plus its offset, bit for bit, at every pixel of a grid: the shift is the slice, the offsets added in slot
/// order. `dropped` leaves the last offset out of the shift only, the broken sum a fourth slot not read gives.
fn check_wide(ids: [u32; 4], d: [f64; 4], dropped: bool) {
    let chart = wide_sphere();
    let mut at = d;
    if dropped {
        at[3] = 0.0;
    }
    let shift = Shift::new(ids, at);
    let mut sliced = chart;
    for (k, dk) in ids.into_iter().zip(d) {
        if k != u32::MAX {
            let z = control(&sliced, k);
            sliced = sliced.sliced(k, z + dk).expect("a hidden control");
        }
    }
    for i in 0..9 {
        for j in 0..9 {
            let (u, v) = (0.05 + 0.1 * f64::from(i), 0.05 + 0.1 * f64::from(j));
            let got = chart.decode_shifted::<Defaults, f64>(u, v, &shift, &LinkParams::DEFAULT);
            let want = sliced.decode::<Defaults, f64>(u, v);
            assert_eq!(
                got.ic, want.ic,
                "the shift decodes differently at ({u}, {v})"
            );
        }
    }
}

/// The control `k`'s value on `chart` now: a second offset on one coordinate adds to the first's.
fn control(chart: &kernel::chart::ShapeSphere<f64>, k: u32) -> f64 {
    match k {
        2..=5 => chart.z_mom[(k - 2) as usize],
        _ => chart.z_mass[(k - 6) as usize],
    }
}

#[test]
fn saved_chart_wide_shift() {
    let m = u32::MAX;
    check_wide([2, 3, 6, 7], [0.11, -0.07, 0.23, 0.05], false);
    check_wide([4, 6, 7, m], [0.3, -0.2, 0.1, 0.0], false);
    check_wide([5, 5, 6, 3], [0.1, 0.2, -0.3, 0.4], false);
}

negative_control!(
    saved_chart_wide_shift,
    "a shift that does not read its fourth offset must fail the slice's decode",
    expected = "the shift decodes differently",
    check_wide([2, 3, 6, 7], [0.11, -0.07, 0.23, 0.05], true)
);

// ── chart_extension, area_stats_primary_range: past [0,1]² ────────────────────────────────────────────────────────────

use kernel::chart::extension::{classify, fold, Classified};
use kernel::chart::{ChartOut, Float, MassSimplex, ShapeMap, ShapeSphere};

/// `inner` under another declaration of its axes' types: `Φ`, `validate` and the decode are `inner`'s.
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
struct Typed<'a, C> {
    inner: &'a C,
    types: [Sides; 2],
}

impl<C: Chart<Param = f64>> Chart for Typed<'_, C> {
    type Param = f64;

    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.inner.map(u, v)
    }

    fn name(&self) -> &str {
        self.inner.name()
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.inner.validate(u, v)
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        self.inner.phi_finite(u, v)
    }

    fn axis_extension(&self) -> [Sides; 2] {
        self.types
    }
}

/// A chart that declares no type, with scripted checks: `rejects` is layer 2 and `fails` is `Φ` not evaluating, each a
/// function of the point `validate` and `phi_finite` read.
struct Probe {
    types: Option<[Sides; 2]>,
    rejects: fn(f64, f64) -> bool,
    fails: fn(f64, f64) -> bool,
}

impl Chart for Probe {
    type Param = f64;

    fn map<F: Float + From<f64>>(&self, _u: F, _v: F) -> ChartOut<F> {
        ChartOut {
            z: Latent::new([F::zero(); 8]),
        }
    }

    fn name(&self) -> &str {
        "Probe"
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        if (self.rejects)(u, v) {
            ValidationResult::Reject {
                failed: Constraint::AxisDomain,
            }
        } else {
            ValidationResult::Valid
        }
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        !(self.fails)(u, v)
    }

    fn axis_extension(&self) -> [Sides; 2] {
        self.types
            .unwrap_or([Sides::both(ExtensionType::Bounded); 2])
    }
}

fn both(t: ExtensionType) -> [Sides; 2] {
    [Sides::both(t); 2]
}

fn sphere() -> ShapeSphere<f64> {
    ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [1.0, 0.0, 0.0],
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.0,
        z_mass: [0.3, -0.4],
        z_mom: [0.2, -0.1, 0.15, 0.05],
    }
}

fn latent_chart() -> kernel::chart::Latent<f64> {
    kernel::chart::Latent {
        z0: [0.1, -0.2, 0.3, 0.0, 0.5, -0.6, 0.7, 0.2],
        q1: [0.5, 0.1, 0.0, 0.2, 0.0, 0.3, 0.0, 0.1],
        q2: [0.0, 0.4, 0.2, 0.0, 0.1, 0.0, 0.6, 0.3],
    }
}

fn wrap_unit(x: f64) -> f64 {
    x - x.floor()
}

/// The latent chart continues `z₀ + (2s−1)q₁ + (2t−1)q₂` past each edge and past a corner: `Φ` is the formula, no
/// type moves the point, and no such pixel is hatched. Criterion: the point comes back with its input bits, `Φ`
/// agrees with the formula to 1e-15, and `hatched` is false.
fn check_latent_continues(chart: &impl Chart<Param = f64>, l: &kernel::chart::Latent<f64>) {
    for at in [
        [-0.3, 0.4],
        [1.4, 0.4],
        [0.6, -0.7],
        [0.6, 1.2],
        [-0.2, 1.3],
    ] {
        let c = classify(chart, at);
        assert!(
            c.folded.at == at && !c.hatched,
            "the latent chart does not continue past the edge at {at:?}: {c:?}"
        );
        let z = chart.map::<f64>(at[0], at[1]).z.z;
        for (k, zk) in z.iter().enumerate() {
            let want = l.z0[k] + (2.0 * at[0] - 1.0) * l.q1[k] + (2.0 * at[1] - 1.0) * l.q2[k];
            assert!((zk - want).abs() < 1e-15, "z{k} at {at:?}");
        }
    }
}

#[test]
fn chart_extension_latent_continues() {
    let l = latent_chart();
    check_latent_continues(&l, &l);
}

negative_control!(
    chart_extension_latent_continues,
    "the latent chart declared bounded is hatched past every edge, so it must fail",
    expected = "does not continue past the edge",
    check_latent_continues(
        &Typed {
            inner: &latent_chart(),
            types: both(ExtensionType::Bounded)
        },
        &latent_chart()
    )
);

/// The sphere's `θ = 2π·s` wraps and its `φ = π(1−t)` crosses the poles with `θ` shifted by half a period. `fold` is
/// the types' step under test. Criteria, each to 1e-12: `s` and `s ± 1` fold to the same point; `t = 1 + δ` folds to
/// `1 − δ` and `t = −δ` to `δ`, `s` moving by ½; and the unit vector the spherical map gives at the raw point (its
/// formula continues over the pole) is the one it gives at the folded point.
fn check_sphere(fold_at: &dyn Fn([f64; 2]) -> [f64; 2]) {
    let c = sphere();
    for s in [0.15, 0.6, 0.93] {
        for t in [0.25, 0.7] {
            for k in [-1.0, 1.0, 2.0] {
                let at = fold_at([s + k, t]);
                assert!(
                    (at[0] - s).abs() < 1e-12 && (at[1] - t).abs() < 1e-12,
                    "the periodic duplicate of ({s}, {t}) shifted by {k} lands at {at:?}"
                );
            }
        }
    }
    for s in [0.15, 0.6, 0.93] {
        for d in [0.05, 0.3, 0.9] {
            for (raw, want_t) in [(1.0 + d, 1.0 - d), (-d, d)] {
                let at = fold_at([s, raw]);
                let want = [wrap_unit(s + 0.5), want_t];
                assert!(
                    (at[0] - want[0]).abs() < 1e-12 && (at[1] - want[1]).abs() < 1e-12,
                    "past the pole at t = {raw}, ({s}, {raw}) folds to {at:?}, not {want:?}"
                );
                let (a, b) = (c.point(s, raw), c.point(at[0], at[1]));
                assert!(
                    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-12),
                    "past the pole the folded point is a different point of the sphere: {a:?} against {b:?}"
                );
            }
        }
    }
}

#[test]
fn chart_extension_sphere_wraps_and_crosses() {
    let c = sphere();
    check_sphere(&|at| fold(c.axis_extension(), at).at);
    assert_eq!(
        c.axis_extension(),
        [
            Sides::both(ExtensionType::Periodic),
            Sides::both(ExtensionType::PoleCrossing)
        ]
    );
    // A pixel past a pole is a repeat that no `validate` rejects: not hatched.
    let out = classify(&c, [0.3, 1.4]);
    assert!(!out.hatched && out.folded.repeat, "{out:?}");
}

negative_control!(
    chart_extension_sphere_wraps_and_crosses,
    "a periodic axis built as affine leaves the duplicate where it is, so it must fail",
    expected = "periodic duplicate",
    check_sphere(&|at| fold(
        [
            Sides::both(ExtensionType::Affine),
            Sides::both(ExtensionType::PoleCrossing)
        ],
        at
    )
    .at)
);

/// The pole-crossing fold with its half-period shift, the control's counterpart.
#[test]
fn chart_extension_sphere_pole_shift() {
    let c = sphere();
    check_sphere(&|at| fold(c.axis_extension(), at).at);
}

negative_control!(
    chart_extension_sphere_pole_shift,
    "a pole-crossing axis without the half-period shift folds to the other side of the sphere, so it must fail",
    expected = "past the pole at t",
    check_sphere(&|at| {
        let y = at[1] - 2.0 * (at[1] / 2.0).floor();
        let t = if y > 1.0 { 2.0 - y } else { y };
        [wrap_unit(at[0]), t]
    })
);

/// The sphere is the whole sphere over `[0,1]²`: `φ = π(1 − t)` runs pole to pole, `t = 1` the pole `+w`, `t = ½` the
/// equator and `t = 0` the pole `−w`, with no hemisphere mode, remap or equator fold. `point_at` is the chart point
/// under test, `counts` how a classified pixel counts. Criteria, each to 1e-12: the polar angle `acos(w)` of `(s, t)` is
/// `π(1 − t)` for `t = 0, ¼, ½, ¾, 1`; a pixel `(s, t)` below the equator and its mirror `(s, 1 − t)` are two points
/// with `w` opposite and `(n_u, n_v)` the same, and (with `decoded`) two different systems; and both count inside
/// `[0,1]²` as a system, not a repeat, not hatched.
fn check_whole_sphere_axis(
    point_at: &dyn Fn(f64, f64) -> [f64; 3],
    counts: &dyn Fn(&Classified) -> Tally,
    decoded: bool,
) {
    let c = sphere();
    for s in [0.1, 0.45, 0.8] {
        for k in 0..=4 {
            let t = f64::from(k) / 4.0;
            let w = point_at(s, t)[2];
            assert!(
                (w.clamp(-1.0, 1.0).acos() - std::f64::consts::PI * (1.0 - t)).abs() < 1e-12,
                "the polar angle at t = {t} is not π(1 − t): w = {w}"
            );
        }
        for t in [0.05, 0.2, 0.4] {
            let (low, up) = (point_at(s, t), point_at(s, 1.0 - t));
            assert!(
                (low[2] + up[2]).abs() < 1e-12
                    && (low[2] - up[2]).abs() > 1e-3
                    && (low[0] - up[0]).abs() < 1e-12
                    && (low[1] - up[1]).abs() < 1e-12,
                "({s}, {t}) and its mirror are not two points with w opposite: {low:?} and {up:?}"
            );
            if decoded {
                let (a, b) = (
                    c.decode::<Defaults, f64>(s, t).ic,
                    c.decode::<Defaults, f64>(s, 1.0 - t).ic,
                );
                assert!(
                    a.r != b.r,
                    "({s}, {t}) and its mirror decode to the same system"
                );
            }
            for at in [[s, t], [s, 1.0 - t]] {
                let k = classify(&c, at);
                assert!(
                    !k.hatched && !k.folded.repeat && counts(&k) == Tally::Total,
                    "the pixel {at:?} does not count inside [0,1]² as its own system: {k:?}"
                );
            }
        }
    }
}

#[test]
fn chart_extension_whole_sphere() {
    let c = sphere();
    check_whole_sphere_axis(&|s, t| c.point(s, t), &|k| counted(k), true);
}

mod whole_sphere_remap {
    use super::*;
    negative_control!(
        chart_extension_whole_sphere,
        "the hemisphere remap φ = (π/2)(1 − t) stops at the equator, so it must fail",
        expected = "the polar angle at t",
        check_whole_sphere_axis(
            &|s, t| {
                let phi = std::f64::consts::FRAC_PI_2 * (1.0 - t);
                let theta = 2.0 * std::f64::consts::PI * s;
                [phi.sin() * theta.cos(), phi.sin() * theta.sin(), phi.cos()]
            },
            &|k| counted(k),
            false,
        )
    );
}

mod whole_sphere_equator_fold {
    use super::*;
    negative_control!(
        chart_extension_whole_sphere,
        "a φ axis folded at the equator puts the pole −w nowhere, so it must fail",
        expected = "the polar angle at t",
        {
            let c = sphere();
            check_whole_sphere_axis(
                &|s, t| c.point(s, if t < 0.5 { 1.0 - t } else { t }),
                &|k| counted(k),
                false,
            );
        }
    );
}

mod whole_sphere_upper_only {
    use super::*;
    negative_control!(
        chart_extension_whole_sphere,
        "a classifier counting only w ≥ 0 leaves the lower pixel out, so it must fail",
        expected = "does not count inside",
        {
            let c = sphere();
            check_whole_sphere_axis(
                &|s, t| c.point(s, t),
                &|k| {
                    if sphere().point(k.folded.at[0], k.folded.at[1])[2] >= 0.0 {
                        counted(k)
                    } else {
                        Tally::Out
                    }
                },
                false,
            );
        }
    );
}

/// The invariant warp past its edges: the spin axis `s` and `t < 0` are the domain's end, hatched and not counted;
/// `t > 1` continues (the warp's `K` is unbounded above). Criterion: `DomainEnd` and `hatched` at each sample of
/// the first three edges, neither at the fourth, for both charts.
fn check_invariant<C: Chart<Param = f64>>(chart: &C) {
    for at in [[-0.2, 0.5], [1.3, 0.5], [0.5, -0.2], [-0.2, -0.2]] {
        let c = classify(chart, at);
        assert!(
            c.hatched && c.count == Count::DomainEnd,
            "the invariant warp is not hatched past the edge at {at:?}: {c:?}"
        );
    }
    let c = classify(chart, [0.5, 1.3]);
    assert!(
        !c.folded.domain_end && c.folded.at == [0.5, 1.3],
        "the warp does not continue past t = 1: {c:?}"
    );
}

#[test]
fn chart_extension_invariant_edges() {
    check_invariant(&InvariantLE(invariant()));
    check_invariant(&InvariantLK(invariant()));
}

negative_control!(
    chart_extension_invariant_edges,
    "an invariant warp whose axes continue is not hatched past its edges, so it must fail",
    expected = "is not hatched past the edge",
    check_invariant(&Typed {
        inner: &InvariantLE(invariant()),
        types: both(ExtensionType::Affine)
    })
);

fn simplex(eps: f64) -> MassSimplex<f64> {
    MassSimplex {
        nu0: 0.5,
        eps_m: eps,
    }
}

/// The mass simplex continues, and layer 2's narrowed simplex (buffered `mᵢ ≥ ε_m`, exactly raw `mᵢ ≥ 0`) hatches the
/// pixels whose mass goes negative from the edge itself. Criterion: at outward distances `p` of 1e-12, `ε_m/2`, `ε_m`
/// and 0.1 past each edge `hatch` is true, and false on every sample inside `[0,1]²`.
fn check_simplex_band(hatch: &dyn Fn(&MassSimplex<f64>, [f64; 2]) -> bool) {
    let eps = 1e-3;
    let c = simplex(eps);
    for p in [1e-12, eps / 2.0, eps, 0.1] {
        for at in [[-p, 0.4], [1.0 + p, 0.4], [0.4, -p], [0.4, 1.0 + p]] {
            assert!(
                hatch(&c, at),
                "the band past the edge is not hatched at {at:?}"
            );
        }
    }
    for at in [[0.0, 0.4], [1.0, 0.4], [0.4, 0.0], [0.4, 1.0], [0.5, 0.5]] {
        assert!(!hatch(&c, at), "a system is hatched at {at:?}");
    }
}

#[test]
fn chart_extension_simplex_band() {
    check_simplex_band(&|c, at| classify(c, at).hatched);
    let c = simplex(1e-3);
    assert_eq!(c.axis_extension(), both(ExtensionType::Affine));
}

negative_control!(
    chart_extension_simplex_band,
    "a check of the buffered masses alone, mᵢ > 0, passes the band within ε_m of the edge, so it must fail",
    expected = "the band past the edge",
    check_simplex_band(&|c, at| !c.masses(at[0], at[1]).iter().all(|m| *m > 0.0))
);

/// A custom chart's undeclared axis is hatched past its edge and a declared affine one continues; every pixel
/// the chart hatches is labelled and not integrated, which is the caller's reading of `hatched`. Criterion: `Probe`
/// with no declaration is `DomainEnd` and hatched past each edge and a system inside.
fn check_undeclared(types: Option<[Sides; 2]>) {
    let chart = Probe {
        types,
        rejects: |_, _| false,
        fails: |_, _| false,
    };
    for at in [[-0.1, 0.5], [1.1, 0.5], [0.5, -0.1], [0.5, 1.1]] {
        let c = classify(&chart, at);
        assert!(
            c.hatched && c.count == Count::DomainEnd,
            "the undeclared axis continues past its edge at {at:?}"
        );
    }
    let c = classify(&chart, [0.5, 0.5]);
    assert!(!c.hatched && c.count == Count::System, "{c:?}");
}

#[test]
fn chart_extension_undeclared_axis() {
    check_undeclared(None);
}

negative_control!(
    chart_extension_undeclared_axis,
    "an undeclared axis that continues is not hatched past its edge, so it must fail",
    expected = "the undeclared axis continues",
    check_undeclared(Some(both(ExtensionType::Affine)))
);

/// A physical-quantity axis mapped linearly continues past its edges and its unreachable pixels are hatched by
/// `validate`. Criterion: on the lone `E` axis under the linear mapping no sample past `t = 0` or `t = 1` is the
/// domain's end, `hatched` there is exactly `validate` rejecting, and at least one pixel past `t = 0` is rejected.
fn check_quantity_axis(chart: &impl Chart<Param = f64>) {
    let mut rejected = 0;
    for u in [0.1, 0.3, 0.5, 0.7, 0.9] {
        for v in [-0.4, -0.1, 1.1, 1.5] {
            let c = classify(chart, [u, v]);
            assert!(
                c.count != Count::DomainEnd,
                "the physical-quantity axis does not continue linearly at ({u}, {v})"
            );
            let rejects = chart.validate(u, v) != ValidationResult::Valid;
            assert_eq!(c.hatched, rejects, "({u}, {v})");
            rejected += usize::from(rejects && v < 0.0);
        }
    }
    assert!(rejected > 0, "no unreachable pixel is hatched past t = 0");
}

#[test]
fn chart_extension_quantity_axis() {
    let chart = lone::<AxisE>(0.0, Mapping::Linear);
    check_quantity_axis(&chart);
    assert_eq!(
        chart.axis_extension()[1],
        Sides::both(ExtensionType::Affine)
    );
}

negative_control!(
    chart_extension_quantity_axis,
    "a physical-quantity axis built as bounded is the domain's end past its edge, so it must fail",
    expected = "does not continue linearly",
    check_quantity_axis(&Typed {
        inner: &lone::<AxisE>(0.0, Mapping::Linear),
        types: both(ExtensionType::Bounded)
    })
);

/// Inside `[0,1]²` the point keeps its bits and the pixel is hatched
/// exactly where `validate` rejects or `Φ` fails to evaluate. `classify_at` is the classifier under test.
fn check_inside<C: Chart<Param = f64>>(
    chart: &C,
    classify_at: &dyn Fn(&C, [f64; 2]) -> Classified,
) {
    for [u, v] in grid(0.0, 1.0) {
        let c = classify_at(chart, [u, v]);
        assert_eq!(
            (c.folded.at[0].to_bits(), c.folded.at[1].to_bits()),
            (u.to_bits(), v.to_bits()),
            "the point moves inside the square"
        );
        let bad = chart.validate(u, v) != ValidationResult::Valid || !chart.phi_finite(u, v);
        assert_eq!(c.hatched, bad, "{} at ({u}, {v})", chart.name());
        assert!(!c.folded.repeat && !c.folded.domain_end);
    }
}

#[test]
fn chart_extension_inside_unchanged() {
    check_inside(&latent_chart(), &|c, at| classify(c, at));
    check_inside(&sphere(), &|c, at| classify(c, at));
    check_inside(&simplex(1e-3), &|c, at| classify(c, at));
    check_inside(&InvariantLE(invariant()), &|c, at| classify(c, at));
    check_inside(&InvariantLK(invariant()), &|c, at| classify(c, at));
    check_inside(&lone::<AxisE>(0.0, Mapping::Linear), &|c, at| {
        classify(c, at)
    });
}

negative_control!(
    chart_extension_inside_unchanged,
    "a classifier that wraps every coordinate moves the pixel at s = 1 inside the square, so it must fail",
    expected = "the point moves inside the square",
    check_inside(&sphere(), &|c, at| {
        let mut k = classify(c, at);
        k.folded.at[0] = wrap_unit(at[0]);
        k
    })
);

/// How each rule counts a classified pixel: out of the count and the total, in the total only, or forbidden.
#[derive(Clone, Copy, PartialEq)]
enum Tally {
    Out,
    Total,
    Forbidden,
}

fn counted(c: &Classified) -> Tally {
    match c.count {
        Count::System => Tally::Total,
        Count::Forbidden => Tally::Forbidden,
        Count::DomainEnd | Count::NotCounted => Tally::Out,
    }
}

/// `(forbidden, total)` over the pixel centres of the window `[lo, hi]` on each axis, `n` pixels per unit: `rule` says
/// how each pixel counts.
fn stat<C: Chart<Param = f64>>(
    chart: &C,
    [s0, s1, t0, t1]: [f64; 4],
    n: usize,
    rule: &dyn Fn(&Classified) -> Tally,
) -> (usize, usize) {
    let (mut forbidden, mut total) = (0, 0);
    let (w, h) = (
        ((s1 - s0) * n as f64) as usize,
        ((t1 - t0) * n as f64) as usize,
    );
    for j in 0..h {
        for i in 0..w {
            let at = [
                s0 + (i as f64 + 0.5) / n as f64,
                t0 + (j as f64 + 0.5) / n as f64,
            ];
            match rule(&classify(chart, at)) {
                Tally::Out => {}
                Tally::Total => total += 1,
                Tally::Forbidden => {
                    total += 1;
                    forbidden += 1;
                }
            }
        }
    }
    (forbidden, total)
}

/// A sphere whose layer 2 rejects `s < 0.25` of its primary range: every duplicate or pole redraw of those
/// pixels is a repeat, and none counts again.
fn gated(c: &ShapeSphere<f64>) -> impl Chart<Param = f64> + '_ {
    struct Gate<'a>(&'a ShapeSphere<f64>);
    impl Chart for Gate<'_> {
        type Param = f64;
        fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
            self.0.map(u, v)
        }
        fn name(&self) -> &str {
            "Gate"
        }
        fn validate(&self, u: f64, _v: f64) -> ValidationResult {
            if u < 0.25 {
                ValidationResult::Reject {
                    failed: Constraint::ShapeTheta,
                }
            } else {
                ValidationResult::Valid
            }
        }
        fn axis_extension(&self) -> [Sides; 2] {
            self.0.axis_extension()
        }
    }
    Gate(c)
}

const N16: usize = 16;

/// The whole sphere: a window reaching past `[0,1]²` in `s` (a periodic duplicate) and in `t` (past a pole, `θ`
/// shifted by π) gives the same forbidden count and total as `[0,1]²`. Criterion: `[0,1]²` has 64 forbidden of 256
/// (the columns `s < 0.25`); each reaching window gives exactly `(64, 256)`.
fn check_sphere_stat(rule: &dyn Fn(&Classified) -> Tally) {
    let c = sphere();
    let g = gated(&c);
    let unit = stat(&g, [0.0, 1.0, 0.0, 1.0], N16, rule);
    assert_eq!(unit, (64, 256), "the unit square's count");
    assert_eq!(
        stat(&g, [-0.5, 1.5, 0.0, 1.0], N16, rule),
        unit,
        "a periodic duplicate is counted again"
    );
    assert_eq!(
        stat(&g, [0.0, 1.0, -0.5, 1.5], N16, rule),
        unit,
        "a pixel past a pole is counted again"
    );
}

#[test]
fn area_stats_primary_range_sphere() {
    check_sphere_stat(&|k| counted(k));
}

negative_control!(
    area_stats_primary_range_sphere,
    "counting the pixel past a pole or the periodic duplicate by its own validity counts it again, so it must fail",
    expected = "is counted again",
    check_sphere_stat(&|k| if k.count == Count::DomainEnd {
        Tally::Out
    } else if k.hatched {
        Tally::Forbidden
    } else {
        Tally::Total
    })
);

/// The sphere's lower hemisphere is counted: over `[0,1]²` every pixel is its own system, the pixels below the equator
/// (`w < 0`) as much as above. Criterion: 256 pixels counted of 256, 128 of them below the equator, so that a statistic
/// over `w ≥ 0` alone, or a lower half folded onto the upper, counts 128 or fewer.
fn check_whole_sphere_stat(rule: &dyn Fn(&Classified) -> Tally) {
    let c = sphere();
    let counted_pixels = |lower: bool| {
        let mut n = 0;
        for j in 0..16 {
            for i in 0..16 {
                let at = [(f64::from(i) + 0.5) / 16.0, (f64::from(j) + 0.5) / 16.0];
                let below = c.point(at[0], at[1])[2] < 0.0;
                n += usize::from((below || !lower) && rule(&classify(&c, at)) == Tally::Total);
            }
        }
        n
    };
    assert_eq!(counted_pixels(false), 256, "the pixels counted of 256");
    assert_eq!(
        counted_pixels(true),
        128,
        "the lower hemisphere's pixels are not each counted"
    );
}

#[test]
fn area_stats_primary_range_whole_sphere() {
    check_whole_sphere_stat(&|k| counted(k));
}

negative_control!(
    area_stats_primary_range_whole_sphere,
    "a statistic counting only w ≥ 0 leaves the lower half out of the count, so it must fail",
    expected = "the pixels counted of 256",
    check_whole_sphere_stat(&|k| {
        if k.folded.at[1] >= 0.5 {
            counted(k)
        } else {
            Tally::Out
        }
    })
);

mod whole_sphere_stat_folded {
    use super::*;
    negative_control!(
        area_stats_primary_range_whole_sphere,
        "a lower half copied from the upper is counted as repeats of it, not as its own pixels, so it must fail",
        expected = "the pixels counted of 256",
        check_whole_sphere_stat(&|k| {
            let mut at = k.folded.at;
            at[1] = if at[1] < 0.5 { 1.0 - at[1] } else { at[1] };
            if at != k.folded.at {
                Tally::Out
            } else {
                counted(k)
            }
        })
    );
}

/// The invariant warp: a window past the spin edges and `t < 0` gives the unit square's count and total, the
/// domain-hatched band leaving both; past `t = 1` the continuation is counted. Criterion: `(0, 256)` for the
/// window `[−0.25, 1.25] × [−0.25, 1]` minus nothing, and more than 256 once `t` reaches 1.25.
fn check_invariant_stat(rule: &dyn Fn(&Classified) -> Tally) {
    let c = InvariantLE(invariant());
    let unit = stat(&c, [0.0, 1.0, 0.0, 1.0], N16, rule);
    assert_eq!(unit, (0, 256), "the unit square's count");
    assert_eq!(
        stat(&c, [-0.25, 1.25, -0.25, 1.0], N16, rule),
        unit,
        "the domain's end is in the count or the total"
    );
    let above = stat(&c, [0.0, 1.0, 0.0, 1.25], N16, rule);
    assert!(
        above.1 > 256,
        "the continuation past t = 1 is not counted: {above:?}"
    );
}

#[test]
fn area_stats_primary_range_invariant() {
    check_invariant_stat(&|k| counted(k));
}

negative_control!(
    area_stats_primary_range_invariant,
    "the domain-hatched band counted as forbidden changes the count, so it must fail",
    expected = "in the count or the total",
    check_invariant_stat(&|k| if k.count == Count::DomainEnd {
        Tally::Forbidden
    } else {
        counted(k)
    })
);

#[test]
fn area_stats_primary_range_invariant_total() {
    check_invariant_stat(&|k| counted(k));
}

negative_control!(
    area_stats_primary_range_invariant_total,
    "the band dropped from the count but not the total changes the total, so it must fail",
    expected = "in the count or the total",
    check_invariant_stat(&|k| if k.count == Count::DomainEnd {
        Tally::Total
    } else {
        counted(k)
    })
);

/// The mass simplex: the window's negative-mass pixels are forbidden and the share rises. Criterion: over
/// `[−0.25, 1.25]²` the forbidden count is the window's pixels with a raw mass below 0, computed from `m₁ = u`,
/// `m₂ = (1−u)v`, `m₀ = (1−u)(1−v)` (the window holds 576 pixels), and that share exceeds the unit square's 0.
fn check_simplex_stat(chart: &impl Chart<Param = f64>) {
    let window = stat(chart, [-0.25, 1.25, -0.25, 1.25], N16, &|k| counted(k));
    let mut want = 0;
    for j in 0..24 {
        for i in 0..24 {
            let (u, v) = (
                -0.25 + (i as f64 + 0.5) / 16.0,
                -0.25 + (j as f64 + 0.5) / 16.0,
            );
            let m = [(1.0 - u) * (1.0 - v), u, (1.0 - u) * v];
            want += usize::from(m.iter().any(|x| *x < 0.0));
        }
    }
    assert_eq!(
        window,
        (want, 576),
        "the negative-mass pixels are not forbidden"
    );
    assert!(
        window.0 as f64 / window.1 as f64 > 0.0,
        "the forbidden share does not rise"
    );
}

#[test]
fn area_stats_primary_range_simplex() {
    check_simplex_stat(&simplex(1e-3));
}

negative_control!(
    area_stats_primary_range_simplex,
    "a simplex whose axes are bounded leaves the window's negative-mass pixels out of the count, so it must fail",
    expected = "are not forbidden",
    check_simplex_stat(&Typed { inner: &simplex(1e-3), types: both(ExtensionType::Bounded) })
);

/// A custom chart's unreachable physical-quantity pixels count as forbidden. Criterion: on the linear lone `E` axis
/// the window `t ∈ [−0.5, 0]` has forbidden pixels, and none is the domain's end (the total is its 128 pixels).
fn check_quantity_stat(chart: &impl Chart<Param = f64>) {
    let (forbidden, total) = stat(chart, [0.0, 1.0, -0.5, 0.0], N16, &|k| counted(k));
    assert!(
        forbidden > 0 && total == 8 * N16,
        "the unreachable pixels are not forbidden: ({forbidden}, {total})"
    );
}

#[test]
fn area_stats_primary_range_quantity_axis() {
    check_quantity_stat(&lone::<AxisE>(0.0, Mapping::Linear));
}

negative_control!(
    area_stats_primary_range_quantity_axis,
    "a quantity axis built as bounded makes its unreachable pixels the domain's end, so it must fail",
    expected = "the unreachable pixels are not forbidden",
    check_quantity_stat(&Typed { inner: &lone::<AxisE>(0.0, Mapping::Linear), types: both(ExtensionType::Bounded) })
);

/// Part 3's order on a chart where no shipped one has the case: layer 2 before `Φ`. Criterion: a pixel where layer 2
/// rejects and `Φ` is non-finite is forbidden; one where `Φ` fails and layer 2 accepts is the domain's end, out of
/// the count and the total.
fn check_order(classify_at: &dyn Fn(&Probe, [f64; 2]) -> Count) {
    let chart = Probe {
        types: Some(both(ExtensionType::Affine)),
        rejects: |u, _| u < 0.3,
        fails: |_, v| v < 0.3,
    };
    assert_eq!(
        classify_at(&chart, [0.1, 0.1]),
        Count::Forbidden,
        "layer 2 rejects and Φ fails"
    );
    assert_eq!(
        classify_at(&chart, [0.6, 0.1]),
        Count::DomainEnd,
        "Φ fails and layer 2 accepts"
    );
    assert_eq!(classify_at(&chart, [0.6, 0.6]), Count::System);
}

#[test]
fn area_stats_primary_range_order() {
    check_order(&|c, at| classify(c, at).count);
}

negative_control!(
    area_stats_primary_range_order,
    "a classifier running Φ before validate calls the doubly failing pixel the domain's end, so it must fail",
    expected = "layer 2 rejects and Φ fails",
    check_order(&|c, at| if !c.phi_finite(at[0], at[1]) {
        Count::DomainEnd
    } else if c.validate(at[0], at[1]) != ValidationResult::Valid {
        Count::Forbidden
    } else {
        Count::System
    })
);

/// Each type's primary range beside it: affine unbounded, every other type the chart's `[0, 1]` span.
fn check_declared(sphere_types: Option<[Sides; 2]>) {
    let inf = f64::INFINITY;
    let sphere = sphere();
    let got = match sphere_types {
        None => sphere.primary_range(),
        Some(types) => Typed {
            inner: &sphere,
            types,
        }
        .primary_range(),
    };
    assert_eq!(got, [[0.0, 1.0]; 2], "the sphere's primary range");
    assert_eq!(latent_chart().primary_range(), [[-inf, inf]; 2]);
    assert_eq!(
        InvariantLE(invariant()).primary_range(),
        [[0.0, 1.0], [0.0, inf]]
    );
    assert_eq!(simplex(1e-3).primary_range(), [[-inf, inf]; 2]);
}

#[test]
fn area_stats_primary_range_declared() {
    check_declared(None);
}

negative_control!(
    area_stats_primary_range_declared,
    "a sphere declared affine has an unbounded primary range, so it must fail",
    expected = "the sphere's primary range",
    check_declared(Some(both(ExtensionType::Affine)))
);
