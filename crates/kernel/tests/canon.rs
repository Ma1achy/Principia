//! Canonicalisation `C` and the scale gauge on the CPU, at f64 and f32, the one source's two instantiations
//! (`kernel::canon`). The GPU-f32 build's checks are `engine/tests/canon_gpu.rs`.
//! - `canonicalise_section`: on random physical states, the output has CoM at the origin, zero total momentum, `ρ̃` on
//!   `+x` and `I = 1`, `λ̃_y` of either sign (no mirror step), and `C` is idempotent.
//! - `canonical_noop`: dd_decoder §5 test 5, `C` on canonical-frame decodes of fuzzed and saturated `z` leaves them
//!   unchanged, and at the `λ̃_y = 0` seam gives the same result twice.
//! - `scale_gauge`: dd_decoder §5 test 10, the identity on canonical output; on a scaled input, `I = 1` and `E`, `L_z`
//!   transformed per the inverse-encode contract's table.
//! - `scale_step`: dd_encode §5 test 4 on `fixtures/states/burrau_2x.json`: `I_in = 4·I_canon`, `λ = 1/2`,
//!   `E_canon = 2·E_in`, `L_canon = L_in/I_in^{1/4}`, the timing factor `I_in^{3/4}`, `lookup_rescaled` raised.
//! - `scale_step_skip`: step 0 on canonical-frame decodes of fuzzed and saturated `z` is skipped, `λ = 1` and `r`, `p`
//!   bit for bit as they entered it, no `lookup_rescaled`, its measured `|I_in − 1|` printed; at `|I_in − 1| = τ_I` and
//!   one ulp inside it, on either side of 1, skipped, and one ulp outside it run, with `lookup_rescaled`.
//! - `scale_step_range`: states with the bodies apart from far below to far above `I_in`'s float range at each
//!   precision leave step 0 and `C` at `I = 1` to rounding, every output finite, `lookup_rescaled` and no
//!   `lookup_clamped`; the coincident bodies, at the origin and off it, keep the select: divisor 1, `λ = 1`, `p = 0`,
//!   `lookup_clamped`, `φ = +0`.
//! - `canon_lambda_t_y`: `λ̃_y` as `C` reads it is the decoder's own `λ̃_y` on canonical decodes, `z_β` over the full
//!   circle, at each precision.
//! - `canon_no_mirror`: `C` takes no mirror: on turned, scaled, translated and mirrored states `λ̃_y = k·δ_λ` either
//!   side of `k = ±1`, where a mirror decision at `±δ_λ` would fall, and on generic states, `C`'s output keeps the
//!   input's `λ̃_y` sign, raises no clamp and is deterministic.
//! - `canon_product_fusion_proof`: the f32 product that `C`'s wide arithmetic is built from rounds the same fused or
//!   not at each of its contractible sites, on 200 000 pairs.
//! - `canon_pow2_bits`: the bit-formed powers of two and exponents `C`'s wide arithmetic's integer exponents are read
//!   with.
//! - `canon_rotation`: step 2's turn `(cos φ, sin φ)`, formed as `ρ/‖ρ‖` ([`canon::rotation`]): `(1, +0)` at `ρ = 0`
//!   for every sign of the zeros, and elsewhere within 2 eps of `ρ/‖ρ‖`, in value and in the direction it leaves `ρ`
//!   in, from the least subnormal to the greatest finite `ρ` at each precision.
//! - `canon_rotation_angle`: step 2's recorded `φ` ([`canon::rotation_angle`]) is IEEE's `atan2(ρ_y, ρ_x)` bit for bit
//!   on random `ρ`, `±π/2` where `ρ_x` is either zero and `ρ_y ≠ 0`, `+0` at the pole, and `C`'s recorded `φ`, at
//!   each precision (pitfalls §11).
//! - `stage_canon_native`: the compute entry point `kernel::stage::canon::canonicalise`, called natively, writes each
//!   state's `C` in its word layout, notices included (`lookup_rescaled` among them), and nothing past the last state.
//! - `gvn_reproducer`: the standalone reproducer of the pinned nightly's MIR GVN miscompile (`fixtures/gvn_repro`),
//!   built under cargo with the workspace's host flags, `-Zmir-enable-passes=-GVN` among them, prints 0.5 at opt-level
//!   1, 2 and 3; its control, built on the pin with no flags, prints −0.5. With `stage_canon_native` at `--release`,
//!   the native build without MIR GVN.
//!
//! **Tolerances** (a test decision, as dd_decoder §5 test 1's "precision-appropriate tolerance"), each a multiple of
//! the precision's epsilon, set from the worst case these tests measure and print, with headroom.
//!
//! **Domain** (pitfalls §10): `C` alone, on states held fixed; no trajectory.

use std::path::Path;

use kernel::canon::{self, canonicalise, inertia, lambda_t_y, Canonical, Scaled};
use kernel::decode::descriptor::{kinetic, potential};
use kernel::decode::{decode, Ic, Latent};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::{Defaults, LinkReal};
use kernel::payload::PayloadReal;
use kernel::real::IeeeBits;
use kernel::stage::canon::{
    canon_words, canonicalise as canonicalise_entry, notices, read_canonical, write_canonical,
};
use kernel::stage::decode::{ic_words, write_ic};
use proptest::prelude::*;
use spirv_std::glam::UVec3;
use spirv_std::num_traits::NumCast;
use validation::decode_f32_eps::SplitMix;
use validation::{negative_control, prop};

/// A float the tests run at: f32 or f64.
trait Precision: LinkReal + PayloadReal + IeeeBits + Into<f64> {
    /// The next value toward `+∞` where `up`, else toward `−∞`.
    fn step(self, up: bool) -> Self;
}

impl Precision for f32 {
    fn step(self, up: bool) -> f32 {
        if up {
            self.next_up()
        } else {
            self.next_down()
        }
    }
}

impl Precision for f64 {
    fn step(self, up: bool) -> f64 {
        if up {
            self.next_up()
        } else {
            self.next_down()
        }
    }
}

fn eps<R: Precision>() -> f64 {
    R::epsilon().into()
}

fn cast<R: Precision>(x: f64) -> R {
    <R as NumCast>::from(x).expect("a finite value")
}

fn to64<R: Precision>(ic: &Ic<R>) -> Ic<f64> {
    Ic {
        m: ic.m.map(Into::into),
        r: ic.r.map(|v| v.map(Into::into)),
        p: ic.p.map(|v| v.map(Into::into)),
    }
}

fn from64<R: Precision>(ic: &Ic<f64>) -> Ic<R> {
    Ic {
        m: ic.m.map(cast),
        r: ic.r.map(|v| v.map(cast)),
        p: ic.p.map(|v| v.map(cast)),
    }
}

fn norm(v: [f64; 2]) -> f64 {
    v[0].hypot(v[1])
}

/// `E = K + V` of `ic`, at f64.
fn energy(ic: &Ic<f64>) -> f64 {
    kinetic(ic) + potential(ic)
}

/// `L_z = Σ rᵢ × pᵢ` of `ic`.
fn angular(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
        .sum()
}

/// `|a − b|` relative to `|b|`, in `eps`; 0 where both are 0.
fn rel(a: f64, b: f64, eps: f64) -> f64 {
    within(a, b, b.abs(), eps)
}

/// `|a − b|` relative to `scale`, in `eps`; 0 where `a = b`, so a zero `scale` asks for equality.
fn within(a: f64, b: f64, scale: f64, eps: f64) -> f64 {
    if a == b {
        0.0
    } else {
        (a - b).abs() / (scale * eps)
    }
}

/// `K + |V|` of `ic`, the scale of its `E`, which can cancel.
fn energy_scale(ic: &Ic<f64>) -> f64 {
    kinetic(ic) + potential(ic).abs()
}

/// `Σ ‖rᵢ‖‖pᵢ‖` of `ic`, the scale of its `L_z`, which can cancel.
fn angular_scale(ic: &Ic<f64>) -> f64 {
    (0..3).map(|i| norm(ic.r[i]) * norm(ic.p[i])).sum()
}

/// The largest component difference of `a` and `b`, positions over `a`'s largest `‖rᵢ‖` and momenta over its largest
/// `‖pᵢ‖` (1 where they are all zero), in `eps`.
fn state_error(a: &Ic<f64>, b: &Ic<f64>, eps: f64) -> f64 {
    let scale = |v: &[[f64; 2]; 3]| {
        let s = v.iter().map(|x| norm(*x)).fold(0.0, f64::max);
        if s == 0.0 {
            1.0
        } else {
            s
        }
    };
    let (sr, sp) = (scale(&a.r), scale(&a.p));
    let mut worst = 0.0f64;
    for i in 0..3 {
        for k in 0..2 {
            worst = worst.max((a.r[i][k] - b.r[i][k]).abs() / (sr * eps));
            worst = worst.max((a.p[i][k] - b.p[i][k]).abs() / (sp * eps));
        }
    }
    worst
}

// ── canonicalise_section ────────────────────────────────────────────────────────────────────────────────────────

/// The section's tolerances, in the precision's epsilon: the CoM relative to `Σmᵢ‖rᵢ‖` plus the input's CoM offset
/// in output units, `λ‖R_com‖`, which step 1a subtracts with its rounding; `Σpᵢ` relative to `Σ‖pᵢ‖` plus the input's
/// total momentum in output units, `‖P_tot‖/√λ`, which step 1b subtracts; `ρ_y` relative to
/// `‖r₀‖ + ‖r₁‖`, since step 2 rotates `r₀` and `r₁`, not `ρ`; `I − 1`; and `C ∘ C` against `C`, per [`state_error`].
const COM_EPS: f64 = 4.0;
const SUM_P_EPS: f64 = 4.0;
const RHO_Y_EPS: f64 = 4.0;
const INERTIA_EPS: f64 = 8.0;
const IDEMPOTENT_EPS: f64 = 2.0;

/// The worst of each section measure over a run, in eps: CoM, `Σp`, `ρ_y`, `I − 1`, idempotence.
#[derive(Default, Debug)]
struct Worst([f64; 5]);

/// The section conditions on `out`, each within its tolerance, the worst recorded in `worst`; `offset` is the input's
/// CoM offset and total momentum in output units, `λ‖R_com‖` and `‖P_tot‖/√λ`. `Err` names the first that fails.
fn check_section<R: Precision>(
    out: &Canonical<R>,
    offset: [f64; 2],
    worst: &mut Worst,
) -> Result<(), String> {
    let e = eps::<R>();
    let ic = to64(&out.ic);
    let (m, r, p) = (ic.m, ic.r, ic.p);
    let com = [0, 1].map(|k| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>());
    let size: f64 = (0..3).map(|i| m[i] * norm(r[i])).sum::<f64>() + offset[0];
    let measures = [
        norm(com) / (size * e),
        {
            let sum = [0, 1].map(|k| p[0][k] + p[1][k] + p[2][k]);
            let scale: f64 = p.iter().map(|v| norm(*v)).sum::<f64>() + offset[1];
            if scale == 0.0 {
                norm(sum)
            } else {
                norm(sum) / (scale * e)
            }
        },
        {
            let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
            if rho[0] <= 0.0 {
                return Err(format!("ρ̃ is not on +x: ρ = {rho:?}"));
            }
            rho[1].abs() / ((norm(r[0]) + norm(r[1])) * e)
        },
        (inertia(m, r) - 1.0).abs() / e,
    ];
    let bounds = [COM_EPS, SUM_P_EPS, RHO_Y_EPS, INERTIA_EPS];
    let names = ["the CoM", "Σp", "ρ_y", "I − 1"];
    for k in 0..4 {
        worst.0[k] = worst.0[k].max(measures[k]);
        if measures[k] > bounds[k] {
            return Err(format!(
                "{} is {} eps, over {}",
                names[k], measures[k], bounds[k]
            ));
        }
    }
    Ok(())
}

/// `C` applied to its own output `out`, which takes no guard, changes it by what its own steps
/// remove, plus at most [`IDEMPOTENT_EPS`] over the rotation's conditioning. The error model, per [`state_error`]'s
/// units (positions over the largest `‖rᵢ‖`, momenta over the largest `‖pᵢ‖`, in eps): the second `C`'s step 1a moves
/// every `rᵢ` by `out`'s CoM residual, `‖R_com‖`; its step 1b moves `pᵢ` by `mᵢ‖P_tot‖`; its step 0 scales `r` by
/// `I^{−1/2}` and `p` by `I^{1/4}`, `|I − 1|/2` and `|I − 1|/4` at most; and its step 2 turns by the residual
/// `ρ_y/ρ_x`, at most `ρ_y/‖ρ‖` of each vector, with its own rounding. The positions' change less the CoM and scale
/// terms, and the momenta's less the `Σp` and scale terms, each over the conditioning `1 + (‖r₀‖ + ‖r₁‖)/‖ρ‖`. The first three are `out`'s own residuals, each bounded by [`check_section`]; with a large
/// input offset (the CoM far from the bodies) the CoM's can be several eps of the output's size.
fn check_idempotent<R: Precision>(out: &Canonical<R>, worst: &mut Worst) -> Result<(), String> {
    let again = canonicalise(&out.ic);
    if again.clamped {
        return Err("C(C(x)) clamped".to_owned());
    }
    let e = eps::<R>();
    let ic = to64(&out.ic);
    let largest = |v: &[[f64; 2]; 3]| v.iter().map(|x| norm(*x)).fold(0.0, f64::max);
    let (sr, sp) = (largest(&ic.r), largest(&ic.p));
    let com = [0, 1].map(|k| (0..3).map(|i| ic.m[i] * ic.r[i][k]).sum::<f64>());
    let total = [0, 1].map(|k| (0..3).map(|i| ic.p[i][k]).sum::<f64>());
    let m_max = ic.m.iter().copied().fold(0.0, f64::max);
    let shift_r = norm(com) / (sr * e);
    let shift_p = if sp == 0.0 {
        0.0
    } else {
        m_max * norm(total) / (sp * e)
    };
    let shrink = (inertia(ic.m, ic.r) - 1.0).abs() / e;
    let rho = norm([ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]]);
    let conditioning = 1.0 + (norm(ic.r[0]) + norm(ic.r[1])) / rho;
    let again = to64(&again.ic);
    let part = |a: &[[f64; 2]; 3], b: &[[f64; 2]; 3], size: f64| {
        let size = if size == 0.0 { 1.0 } else { size };
        (0..3)
            .flat_map(|i| (0..2).map(move |k| (a[i][k] - b[i][k]).abs()))
            .fold(0.0, f64::max)
            / (size * e)
    };
    let (change_r, change_p) = (part(&ic.r, &again.r, sr), part(&ic.p, &again.p, sp));
    // Each part less its own steps' shifts: `r` by the CoM and `|I − 1|/2`, `p` by `mᵢ·Σp` and `|I − 1|/4`.
    let err_r = (change_r - shift_r - shrink / 2.0).max(0.0) / conditioning;
    let err_p = (change_p - shift_p - shrink / 4.0).max(0.0) / conditioning;
    let (change, err) = (change_r.max(change_p), err_r.max(err_p));
    worst.0[4] = worst.0[4].max(err);
    if err > IDEMPOTENT_EPS {
        return Err(format!(
            "C(C(x)) differs from C(x) by {change} eps, {err} eps over the model (positions {err_r}, momenta \
             {err_p}; CoM shift {shift_r}, Σp shift {shift_p}, |I − 1| {shrink}, conditioning {conditioning})"
        ));
    }
    Ok(())
}

/// A random physical state: masses on the simplex (each at least 0.05 before normalising), positions and momenta in
/// `[−10, 10]`, then a similarity scale `s = 10^t`, `t ∈ [−3, 3]`: `r·s`, `p·s^{−1/2}`.
fn states() -> impl Strategy<Value = Ic<f64>> {
    (
        proptest::array::uniform3(0.05f64..1.0),
        proptest::array::uniform6(-10.0f64..10.0),
        proptest::array::uniform6(-10.0f64..10.0),
        -3.0f64..3.0,
    )
        .prop_map(|(w, r, p, t)| {
            let total: f64 = w.iter().sum();
            let s = 10f64.powf(t);
            let q = s.powf(-0.5);
            Ic {
                m: w.map(|x| x / total),
                r: [
                    [r[0] * s, r[1] * s],
                    [r[2] * s, r[3] * s],
                    [r[4] * s, r[5] * s],
                ],
                p: [
                    [p[0] * q, p[1] * q],
                    [p[2] * q, p[3] * q],
                    [p[4] * q, p[5] * q],
                ],
            }
        })
}

fn section_at<R: Precision>() -> Worst {
    let worst = std::cell::RefCell::new(Worst::default());
    prop::run(&states(), |x| {
        let x = from64::<R>(&x);
        let out = canonicalise(&x);
        let x64 = to64(&x);
        let lambda: f64 = out.lambda.into();
        let com = [0, 1].map(|k| (0..3).map(|i| x64.m[i] * x64.r[i][k]).sum::<f64>());
        let total = [0, 1].map(|k| (0..3).map(|i| x64.p[i][k]).sum::<f64>());
        let offset = [norm(com) * lambda, norm(total) / lambda.sqrt()];
        let mut w = worst.borrow_mut();
        check_section(&out, offset, &mut w).map_err(TestCaseError::fail)?;
        check_idempotent(&out, &mut w).map_err(TestCaseError::fail)?;
        Ok(())
    });
    worst.into_inner()
}

#[test]
fn canonicalise_section() {
    for (name, worst) in [("f64", section_at::<f64>()), ("f32", section_at::<f32>())] {
        eprintln!(
            "canonicalise_section {name}: worst CoM, Σp, ρ_y, I − 1, idempotence (eps) = {:?}; {}",
            worst.0,
            prop::cases_status()
        );
    }
}

negative_control!(
    canonicalise_section,
    "an output turned off the x axis by 0.1 rad must fail the section's ρ̃ on +x",
    expected = "ρ_y is",
    {
        let x = Ic {
            m: [0.2, 0.3, 0.5],
            r: [[1.0, 2.0], [-0.5, 0.25], [0.3, -1.5]],
            p: [[0.1, 0.2], [-0.3, 0.4], [0.2, -0.1]],
        };
        let mut out = canonicalise(&x);
        let (s, c) = 0.1f64.sin_cos();
        for v in out.ic.r.iter_mut().chain(out.ic.p.iter_mut()) {
            *v = [c * v[0] - s * v[1], s * v[0] + c * v[1]];
        }
        check_section(&out, [0.0; 2], &mut Worst::default()).unwrap()
    }
);

// ── canonical_noop ──────────────────────────────────────────────────────────────────────────────────────────────

/// The no-op's tolerance, per [`state_error`], in eps: what step 1a's CoM and step 0's rescale move by rounding.
const NOOP_EPS: f64 = 4.0;

/// The `z` the no-op runs on: 4096 fuzzed on `[−4, 4]⁸`; each component alone at `±30` and `±1000`, the others fuzzed
/// on `[−2, 2]`; `(z_α, z_β)` together at every pair of `{±30, ±1000}`, the rest fuzzed; and `z_β` on the
/// `λ̃_y = 0` seam, at `0`, `±π` and `±2π` as f32 (the collinear shapes, `β` periodic), the rest
/// fuzzed.
fn noop_z() -> Vec<[f32; 8]> {
    let mut rng = SplitMix::new(11);
    let mut out: Vec<[f32; 8]> = (0..4096)
        .map(|_| core::array::from_fn(|_| rng.uniform(-4.0, 4.0)))
        .collect();
    let sat = [-1000.0f32, -30.0, 30.0, 1000.0];
    for k in 0..8 {
        for s in sat {
            let mut z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-2.0, 2.0));
            z[k] = s;
            out.push(z);
        }
    }
    for a in sat {
        for b in sat {
            let mut z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-2.0, 2.0));
            z[0] = a;
            z[1] = b;
            out.push(z);
        }
    }
    // `β` at the half-axes and a period on, `z_β = β − c` under the offset link, `c` f32's `fl↓(π/2)`.
    let pi = std::f32::consts::PI;
    let c = f32::from_bits(0x3FC9_0FDA);
    for b in [0.0f32, -0.0, pi, -pi, 2.0 * pi, -2.0 * pi] {
        for _ in 0..8 {
            let mut z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-2.0, 2.0));
            z[1] = b - c;
            out.push(z);
        }
    }
    out
}

/// Test 5 on one decode `x` and `C(x)`: the rotation angle 0 and the state unchanged within [`NOOP_EPS`], so no
/// mirror, on either half of `β`; the measured error.
fn check_noop<R: Precision>(x: &Ic<R>, out: &Canonical<R>, at: &str) -> f64 {
    assert!(
        out.phi == R::zero(),
        "the rotation angle is {:?}, not 0, at {at}",
        out.phi
    );
    let err = state_error(&to64(x), &to64(&out.ic), eps::<R>());
    assert!(err <= NOOP_EPS, "C moved the decode by {err} eps at {at}");
    err
}

fn noop_at<R: Precision>() {
    let (mut worst, mut seam, mut clamped) = (0.0f64, 0, 0);
    for (j, z) in noop_z().into_iter().enumerate() {
        let x = decode::<Defaults, R>(&Latent::new(z.map(|v| cast::<R>(v as f64)))).ic;
        let out = canonicalise(&x);
        let at = format!("{} z = {z:?} (sample {j})", R::NAME);
        worst = worst.max(check_noop(&x, &out, &at));
        clamped += out.clamped as usize;
        if Into::<f64>::into(out.lambda_t_y).abs() <= Into::<f64>::into(R::DELTA_LAMBDA) {
            seam += 1;
            assert_eq!(
                canonicalise(&x),
                out,
                "the seam's tie gave two results at {at}"
            );
        }
    }
    assert!(seam > 0, "no {} decode reached the λ̃_y = 0 seam", R::NAME);
    eprintln!(
        "canonical_noop {}: worst state change {worst} eps (tolerance {NOOP_EPS}); {seam} decodes at the seam; \
         {clamped} at ρ = 0 (lookup_clamped)",
        R::NAME
    );
}

#[test]
fn canonical_noop() {
    noop_at::<f64>();
    noop_at::<f32>();
}

negative_control!(
    canonical_noop,
    "a C that mirrors the seam (the old deadband's test, sign reversed, λ̃_y ≤ δ_λ) must fail test 5",
    expected = "C moved the decode",
    {
        // `z_β = −π/2` is `β = 0` under the offset link, the seam `λ̃_y = 0`.
        let seam = -core::f64::consts::FRAC_PI_2;
        let x = decode::<Defaults, f64>(&Latent::new([0.3, seam, 0.1, 0.2, -0.4, 0.5, 0.2, -0.1])).ic;
        let mut out = canonicalise(&x);
        assert!(out.lambda_t_y.abs() <= f64::DELTA_LAMBDA, "not at the seam");
        out.ic.r = out.ic.r.map(|v| [v[0], -v[1]]);
        out.ic.p = out.ic.p.map(|v| [v[0], -v[1]]);
        check_noop(&x, &out, "the seam");
    }
);

// ── scale_gauge ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The scale gauge's tolerances, in eps: the identity on canonical output, per [`state_error`]; `I − 1` on a scaled
/// input; `E` and `L_z` against the table, relative.
const GAUGE_ID_EPS: f64 = 4.0;
const GAUGE_I_EPS: f64 = 8.0;
const GAUGE_TABLE_EPS: f64 = 8.0;

/// Test 10's table on `x` and `g = scale_gauge(x)`: `I(g) = 1`, `E(g) = √I·E(x)`, `L_z(g) = L_z(x)/I^{1/4}`, `I = I(x)`;
/// the worst of the `E` and `L_z` rows' errors, in eps.
fn check_table<R: Precision>(x: &Ic<R>, g: &Ic<R>, at: &str) -> f64 {
    let e = eps::<R>();
    let (x, g) = (to64(x), to64(g));
    let i = inertia(x.m, x.r);
    let ig = inertia(g.m, g.r);
    assert!(
        (ig - 1.0).abs() / e <= GAUGE_I_EPS,
        "I = {ig} after the scale gauge at {at}"
    );
    let de = within(energy(&g), i.sqrt() * energy(&x), energy_scale(&g), e);
    assert!(
        de <= GAUGE_TABLE_EPS,
        "E_canon is {de} eps from √I·E_in at {at}"
    );
    let dl = within(
        angular(&g),
        angular(&x) / i.powf(0.25),
        angular_scale(&g),
        e,
    );
    assert!(
        dl <= GAUGE_TABLE_EPS,
        "L_canon is {dl} eps from L_in/I^(1/4) at {at}"
    );
    de.max(dl)
}

fn gauge_at<R: Precision>() {
    let mut rng = SplitMix::new(5);
    let (mut worst, mut table) = (0.0f64, 0.0f64);
    for j in 0..512 {
        let z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-3.0, 3.0));
        let x = decode::<Defaults, R>(&Latent::new(z.map(|v| cast::<R>(v as f64)))).ic;
        let err = state_error(&to64(&x), &to64(&canon::scale_gauge(&x)), eps::<R>());
        worst = worst.max(err);
        assert!(
            err <= GAUGE_ID_EPS,
            "the scale gauge moved canonical output by {err} eps at {} z = {z:?}",
            R::NAME
        );
        let s = 10f64.powf(rng.uniform(-2.0, 2.0) as f64);
        let mut scaled = to64(&x);
        for v in scaled.r.iter_mut() {
            *v = v.map(|c| c * s);
        }
        for v in scaled.p.iter_mut() {
            *v = v.map(|c| c / s.sqrt());
        }
        let scaled = from64::<R>(&scaled);
        table = table.max(check_table(
            &scaled,
            &canon::scale_gauge(&scaled),
            &format!("{} z = {z:?}, s = {s} (sample {j})", R::NAME),
        ));
    }
    eprintln!(
        "scale_gauge {}: worst change on canonical output {worst} eps (tolerance {GAUGE_ID_EPS}); worst E, L_z row \
         {table} eps (tolerance {GAUGE_TABLE_EPS})",
        R::NAME
    );
}

#[test]
fn scale_gauge() {
    gauge_at::<f64>();
    gauge_at::<f32>();
}

negative_control!(
    scale_gauge,
    "a scale gauge that divides the momenta by √ℓ, the s^{+1/2} error dd_encode §3.3 names, must fail the E row",
    expected = "E_canon is",
    {
        let x = decode::<Defaults, f64>(&Latent::new([0.2, 0.4, 0.5, -0.3, 0.2, 0.6, 0.1, -0.2])).ic;
        let mut scaled = x;
        for v in scaled.r.iter_mut() {
            *v = v.map(|c| c * 9.0);
        }
        let mut g = canon::scale_gauge(&scaled);
        for v in g.p.iter_mut() {
            *v = v.map(|c| c / 3.0);
        }
        check_table(&scaled, &g, "momenta scaled by 1/√ℓ");
    }
);

// ── scale_step ──────────────────────────────────────────────────────────────────────────────────────────────────

/// `fixtures/states/burrau_2x.json`: its state and its stated `I_in` and scale.
fn burrau_2x() -> (Ic<f64>, f64, f64) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/states/burrau_2x.json");
    let text = std::fs::read_to_string(&path).expect("fixtures/states/burrau_2x.json");
    let j: serde_json::Value = serde_json::from_str(&text).expect("the fixture's JSON");
    let num = |v: &serde_json::Value| v.as_f64().expect("a number");
    let pair = |v: &serde_json::Value| [num(&v[0]), num(&v[1])];
    let ic = Ic {
        m: [num(&j["m"][0]), num(&j["m"][1]), num(&j["m"][2])],
        r: [pair(&j["r"][0]), pair(&j["r"][1]), pair(&j["r"][2])],
        p: [pair(&j["p"][0]), pair(&j["p"][1]), pair(&j["p"][2])],
    };
    (ic, num(&j["i_in"]), num(&j["scale"]))
}

/// The scale step's tolerance, relative, in eps.
const STEP_EPS: f64 = 8.0;

/// Encode test 4's row on the input `x` and `c = C(x)`: `I_in = 4·I_canon` with `I_canon = 1`, `λ = 1/2` carried,
/// `E_canon = 2·E_in = √I_in·E_in`, `L_canon = L_in/I_in^{1/4}`, and the timing factor `I_in^{3/4} = 2^{3/2}`.
fn check_row<R: Precision>(x: &Ic<R>, c: &Canonical<R>, at: &str) -> f64 {
    let e = eps::<R>();
    let (x, out) = (to64(x), to64(&c.ic));
    let i_in: f64 = c.i_in.into();
    let i_canon = inertia(out.m, out.r);
    let lambda: f64 = c.lambda.into();
    let checks = [
        ("I_in = 4", rel(i_in, 4.0, e)),
        ("I_in = 4·I_canon", rel(i_in, 4.0 * i_canon, e)),
        ("λ = 1/2", rel(lambda, 0.5, e)),
        ("λ = I_in^(−1/2)", rel(lambda, i_in.powf(-0.5), e)),
        (
            "E_canon = 2·E_in",
            within(energy(&out), 2.0 * energy(&x), energy_scale(&out), e),
        ),
        (
            "E_canon = √I_in·E_in",
            within(
                energy(&out),
                i_in.sqrt() * energy(&x),
                energy_scale(&out),
                e,
            ),
        ),
        (
            "L_canon = L_in/I_in^(1/4)",
            within(
                angular(&out),
                angular(&x) / i_in.powf(0.25),
                angular_scale(&out),
                e,
            ),
        ),
        (
            "the timing factor I_in^(3/4) = 2^(3/2)",
            rel(i_in.powf(0.75), 2f64.powf(1.5), e),
        ),
        (
            "the timing factor = λ^(−3/2)",
            rel(i_in.powf(0.75), lambda.powf(-1.5), e),
        ),
    ];
    let mut worst = 0.0f64;
    for (what, err) in checks {
        assert!(err <= STEP_EPS, "{what}: {err} eps off at {at}");
        worst = worst.max(err);
    }
    worst
}

/// `x` with momenta of zero sum and non-zero `L_z`, so the `E` and `L_z` rows carry kinetic energy and an angular
/// momentum.
fn moving(x: &Ic<f64>) -> Ic<f64> {
    Ic {
        p: [[0.1, -0.2], [-0.3, 0.05], [0.2, 0.15]],
        ..*x
    }
}

fn step_at<R: Precision>() {
    let (x, i_stated, scale) = burrau_2x();
    assert_eq!(
        x.m,
        [5.0 / 12.0, 4.0 / 12.0, 3.0 / 12.0],
        "the fixture's masses are not (5,4,3)/12"
    );
    assert_eq!((i_stated, scale), (4.0, 2.0), "the fixture's stated I_in");
    for (what, x) in [("at rest", x), ("moving", moving(&x))] {
        let xr = from64::<R>(&x);
        let c = canonicalise(&xr);
        let at = format!("{} {what}", R::NAME);
        assert!(!c.clamped, "a notice besides λ at {at}");
        assert!(c.rescaled, "no lookup_rescaled at I_in = 4, {at}");
        let worst = check_row(&xr, &c, &at);
        eprintln!("scale_step {at}: λ = {:?}, I_in = {:?}; worst row error {worst} eps (tolerance {STEP_EPS})", c.lambda, c.i_in);
    }
}

#[test]
fn scale_step() {
    step_at::<f64>();
    step_at::<f32>();
}

negative_control!(
    scale_step,
    "a step 0 that scales momenta by I^(−1/4), the s^(+1/2) error, must fail the E row",
    expected = "E_canon = 2·E_in",
    {
        let (x, _, _) = burrau_2x();
        let x = moving(&x);
        let mut c = canonicalise(&x);
        for v in c.ic.p.iter_mut() {
            *v = v.map(|q| q / 2.0);
        }
        check_row(&x, &c, "momenta scaled by I^(−1/4)");
    }
);

// ── scale_step_skip ─────────────────────────────────────────────────────────────────────────────────────────────

/// Steps 1a and 0 as a function of the state: [`scale_step`], or a control's.
type Step<R> = fn(&Ic<R>) -> Scaled<R>;

/// The bits of `v`'s components, for a bitwise comparison.
fn bits_of<R: Precision>(v: &[[R; 2]; 3]) -> Vec<u64> {
    v.as_flattened()
        .iter()
        .map(|q| Into::<f64>::into(*q).to_bits())
        .collect()
}

/// Step 0 skipped on `x`: no `lookup_rescaled`, `λ = 1` exactly, `r` step 1a's output and `p` the input's, bit for bit;
/// and `C` on `x` raises no `lookup_rescaled` and records `λ = 1`. Returns `|I_in − 1|`, in eps.
fn check_skipped<R: Precision>(step: Step<R>, x: &Ic<R>, at: &str) -> f64 {
    let s = step(x);
    assert!(!s.rescaled, "step 0 ran on a canonical input, {at}");
    assert!(s.lambda == R::one(), "λ = {:?}, not 1, at {at}", s.lambda);
    assert_eq!(bits_of(&s.r), bits_of(&s.centred), "step 0 moved r at {at}");
    assert_eq!(bits_of(&s.p), bits_of(&x.p), "step 0 moved p at {at}");
    let c = canonicalise(x);
    assert!(
        !c.rescaled && c.lambda == R::one(),
        "C raised lookup_rescaled (λ = {:?}) at {at}",
        c.lambda
    );
    (Into::<f64>::into(s.i_in) - 1.0).abs() / eps::<R>()
}

/// A generic f64 state: masses on the simplex, each at least about 0.14, positions in `[−1, 1]`, momenta in `[−½, ½]`.
fn generic_state(rng: &mut SplitMix) -> Ic<f64> {
    let mut u = |lo: f32, hi: f32| rng.uniform(lo, hi) as f64;
    let w = [u(0.2, 1.2), u(0.2, 1.2), u(0.2, 1.2)];
    let total: f64 = w.iter().sum();
    Ic {
        m: w.map(|x| x / total),
        r: [0; 3].map(|_| [u(-1.0, 1.0), u(-1.0, 1.0)]),
        p: [0; 3].map(|_| [u(-0.5, 0.5), u(-0.5, 0.5)]),
    }
}

/// `n` states at `R` whose step-0 `I_in`, as `C` forms it, is `target` exactly: generic states with their positions
/// scaled by `k`, `k` set from the f64 `I` and walked a step at a time at `R` until `I_in` lands on `target`.
fn at_inertia<R: Precision>(target: f64, n: usize, seed: u64) -> Vec<Ic<R>> {
    let mut rng = SplitMix::new(seed);
    let mut out = Vec::new();
    for _ in 0..4000 {
        if out.len() == n {
            break;
        }
        let base = from64::<R>(&generic_state(&mut rng));
        let wide = to64(&base);
        let com = [0, 1].map(|j| (0..3).map(|i| wide.m[i] * wide.r[i][j]).sum::<f64>());
        let i0: f64 = (0..3)
            .map(|i| {
                wide.m[i] * ((wide.r[i][0] - com[0]).powi(2) + (wide.r[i][1] - com[1]).powi(2))
            })
            .sum();
        let mut k = cast::<R>((target / i0).sqrt());
        for _ in 0..64 {
            let x = Ic {
                r: base.r.map(|v| v.map(|q| q * k)),
                ..base
            };
            let i: f64 = canon::scale_step(&x).i_in.into();
            if i == target {
                out.push(x);
                break;
            }
            k = k.step(i < target);
        }
    }
    assert_eq!(
        out.len(),
        n,
        "{}: found {} states at I_in = {target:e}, not {n}",
        R::NAME,
        out.len()
    );
    out
}

/// The skip's edge: `|I_in − 1|` at `τ_I`, one ulp of `I_in` inside it and one outside, above 1 and below it; four
/// states each. Skipped at and inside `τ_I` ([`check_skipped`]); run outside it, `lookup_rescaled` raised by step 0
/// and `C` and `λ ≠ 1`. The number of states.
fn check_edges<R: Precision>(step: Step<R>) -> usize {
    let (e, tau) = (eps::<R>(), Into::<f64>::into(R::TAU_I));
    let mut n = 0;
    for (k, (target, run)) in [
        (1.0 + tau - e, false),
        (1.0 + tau, false),
        (1.0 + tau + e, true),
        (1.0 - tau + e / 2.0, false),
        (1.0 - tau, false),
        (1.0 - tau - e / 2.0, true),
    ]
    .into_iter()
    .enumerate()
    {
        for (j, x) in at_inertia::<R>(target, 4, 70 + k as u64).iter().enumerate() {
            let at = format!(
                "{} I_in = 1 {:+} eps, state {j}",
                R::NAME,
                (target - 1.0) / e
            );
            if run {
                let s = step(x);
                let c = canonicalise(x);
                assert!(
                    s.rescaled && c.rescaled && s.lambda != R::one(),
                    "step 0 did not run at {at}: rescaled {} (C {}), λ = {:?}",
                    s.rescaled,
                    c.rescaled,
                    s.lambda
                );
            } else {
                check_skipped(step, x, &at);
            }
            n += 1;
        }
    }
    n
}

/// Step 0 on canonical-frame decodes at `R`: [`noop_z`]'s 4096 fuzzed and 48 saturated `z`, and 60 000 more fuzzed on
/// `[−4, 4]⁸`, each skipped; then the skip's edge. The worst `|I_in − 1|` of the decodes, in eps.
fn skip_at<R: Precision>(step: Step<R>) -> f64 {
    let mut rng = SplitMix::new(19);
    let fuzzed = (0..60_000).map(|_| core::array::from_fn(|_| rng.uniform(-4.0, 4.0)));
    let zs: Vec<[f32; 8]> = noop_z().into_iter().chain(fuzzed).collect();
    let mut worst = 0.0f64;
    for (j, z) in zs.iter().enumerate() {
        let x = decode::<Defaults, R>(&Latent::new(z.map(|v| cast::<R>(v as f64)))).ic;
        worst = worst.max(check_skipped(
            step,
            &x,
            &format!("{} z = {z:?} (sample {j})", R::NAME),
        ));
    }
    let edges = check_edges(step);
    eprintln!(
        "scale_step_skip {}: {} canonical-frame decodes, worst |I_in − 1| = {worst} eps (τ_I = {} eps), each skipped \
         bit for bit; {edges} states at the skip's edge",
        R::NAME,
        zs.len(),
        Into::<f64>::into(R::TAU_I) / eps::<R>()
    );
    worst
}

#[test]
fn scale_step_skip() {
    skip_at::<f64>(canon::scale_step);
    skip_at::<f32>(canon::scale_step);
}

negative_control!(
    scale_step_skip,
    "a step 0 that always runs, rescaling a canonical input by λ = 1 to rounding, must fail",
    expected = "step 0 ran on a canonical input",
    {
        skip_at::<f64>(|x| {
            let s = canon::scale_step(x);
            let (r, p, lambda) = canon::similarity(s.centred, x.p, s.i_in);
            Scaled {
                r,
                p,
                lambda,
                rescaled: true,
                ..s
            }
        });
    }
);

// ── scale_step_range ────────────────────────────────────────────────────────────────────────────────────────────

/// Bodies apart at the scale `k`, masses `(¼, ¼, ½)`, with momenta, one of them zero in `x`.
fn spread<R: Precision>(k: f64) -> Ic<R> {
    from64(&Ic {
        m: [0.25, 0.25, 0.5],
        r: [[-k, 0.0], [k, 0.0], [0.0, k]],
        p: [[0.1, 0.0], [-0.3, 0.2], [0.1, -0.1]],
    })
}

/// The scales of [`spread`]'s states: at f64 below about `1e-162` and above about `1e154` per coordinate, where a
/// float `I_in` underflows or overflows, and at f32 below about `4e-23` (`1e-19` where a GPU flushes subnormals) and
/// above about `1e19`, to the ends of the normal range.
const RANGE_F64: [f64; 8] = [1e-300, 1e-200, 1e-170, 1e-163, 1e155, 1e160, 1e200, 1e300];
const RANGE_F32: [f64; 8] = [1e-37, 1e-30, 1e-25, 4e-23, 1e19, 1e20, 1e30, 1e37];

/// The tolerance on `I − 1` after step 0 and `C` on the far states, in eps.
const RANGE_EPS: f64 = 8.0;

/// `Σ mᵢ‖rᵢ‖²` at f64.
fn inertia64(ic: &Ic<f64>) -> f64 {
    (0..3)
        .map(|i| ic.m[i] * (ic.r[i][0].powi(2) + ic.r[i][1].powi(2)))
        .sum()
}

/// Whether every value is finite.
fn finite(values: impl IntoIterator<Item = f64>) -> bool {
    values.into_iter().all(f64::is_finite)
}

/// The recorded `I_in` of [`spread`]'s state at the scale `k` (as `R` holds it) against its exact `0.75·k²`: `+∞` past
/// `R`'s range, `+0` below half its least subnormal, and that value rounded to `R` between.
fn check_record<R: Precision>(i_in: R, k: R, at: &str) {
    let k: f64 = k.into();
    let log2 = 0.75f64.log2() + 2.0 * k.abs().log2();
    let max: f64 = R::max_value().into();
    let least: f64 = R::min_positive_value().into();
    let i: f64 = i_in.into();
    if log2 > max.log2() {
        assert!(i == f64::INFINITY, "I_in = {i:e} recorded, not +∞, at {at}");
    } else if log2 < (least * eps::<R>()).log2() - 1.0 {
        assert!(i.to_bits() == 0, "I_in = {i:e} recorded, not +0, at {at}");
    } else {
        let want: f64 = cast::<R>(0.75 * k * k).into();
        assert!(
            i == want || rel(i, want, eps::<R>()) <= RANGE_EPS,
            "I_in = {i:e} recorded, not {want:e}, at {at}"
        );
    }
}

/// On [`spread`]'s state at each scale, step 1a's `R_com` is `(0, k/2)` exactly (every product and sum in it exact),
/// step 0 runs and leaves `I = 1` to [`RANGE_EPS`], `r`, `p` and `λ` finite, and records `I_in` as [`check_record`]
/// has it; and `C` leaves `I = 1`, every output finite, `lookup_rescaled` raised and no `lookup_clamped`. The worst
/// `I − 1`, in eps.
fn check_range<R: Precision>(step: Step<R>, scales: &[f64]) -> f64 {
    let e = eps::<R>();
    let mut worst = 0.0f64;
    for &k in scales {
        let x = spread::<R>(k);
        let at = format!("{} scale {k:e}", R::NAME);
        assert!(x.r[0] != x.r[1], "the bodies coincide at {at}");
        let half = x.r[1][0] * cast::<R>(0.5);
        let com = canon::centre_of_mass(x.m, x.r);
        assert!(
            com == [R::zero(), half],
            "R_com = {com:?}, not (0, {half:?}), at {at}"
        );
        let s = step(&x);
        check_record(s.i_in, x.r[1][0], &at);
        let out = to64(&Ic {
            m: x.m,
            r: s.r,
            p: s.p,
        });
        let lambda: f64 = s.lambda.into();
        assert!(
            finite(
                out.r
                    .iter()
                    .chain(&out.p)
                    .flatten()
                    .copied()
                    .chain([lambda])
            ),
            "a non-finite value from step 0 at {at}: {s:?}"
        );
        let di = (inertia64(&out) - 1.0).abs() / e;
        assert!(
            di <= RANGE_EPS,
            "step 0 left I = {}, not 1, at {at}",
            inertia64(&out)
        );
        assert!(s.rescaled, "step 0 did not run at {at}");
        let c = canonicalise(&x);
        let ic = to64(&c.ic);
        let record = [c.lambda, c.phi, c.lambda_t_y].map(Into::<f64>::into);
        assert!(
            finite(ic.r.iter().chain(&ic.p).flatten().copied().chain(record)),
            "a non-finite output of C at {at}: {c:?}"
        );
        let dc = (inertia64(&ic) - 1.0).abs() / e;
        assert!(
            dc <= RANGE_EPS,
            "C left I = {}, not 1, at {at}",
            inertia64(&ic)
        );
        assert!(
            c.rescaled && !c.clamped,
            "C's notices at {at}: lookup_rescaled {}, lookup_clamped {}",
            c.rescaled,
            c.clamped
        );
        worst = worst.max(di).max(dc);
    }
    worst
}

/// Coincident bodies' masses and their common position.
type Coincident = ([f64; 3], [f64; 2]);

/// Coincident bodies at about `2^23` (f32) and `2^52` (f64), where an ulp is 1: their CoM, rounded, is one ulp off them,
/// so step 1a leaves each body at `±1` on an axis and `I_in = Σmᵢ`, within `τ_I` of 1 (found by search over masses and
/// positions; [`check_coincident`] asserts it).
const EDGE_F32: Coincident = ([0.1843747, 0.7421608, 0.07346449], [10329377.0, 13607172.0]);
const EDGE_F64: Coincident = (
    [0.1845703125, 0.7421875, 0.0732421875],
    [5545542082084134.0, 7305294624835838.0],
);

/// The coincident bodies, at the origin and off it, with momenta: step 0 keeps the select, divisor 1 (`r` is step 1a's
/// output, bit for bit), `λ = 1`, `p = +0`, no `lookup_rescaled`; and `C` raises `lookup_clamped` with `φ = +0`, records
/// `λ = 1`, and forms no non-finite value; that too at `edge`, far from the origin, where the rounded CoM is an ulp off
/// the bodies, an ulp of 1, so `I_in` is within `τ_I` of 1 and the coincidence select, not the skip, decides. Two bodies
/// coincident and the third apart, step 0 runs.
fn check_coincident<R: Precision>(step: Step<R>, edge: Coincident) {
    let near = [[0.0, 0.0], [0.3, -1.7], [-2.5e-3, 7.0]].map(|point| ([0.2, 0.3, 0.5], point));
    for (k, (m, point)) in near.into_iter().chain([edge]).enumerate() {
        let x = from64::<R>(&Ic {
            m,
            r: [point; 3],
            p: [[0.1, -0.2], [0.3, 0.05], [-0.4, 0.15]],
        });
        let at = format!("{} coincident at {point:?}", R::NAME);
        let s = step(&x);
        if k == near.len() {
            let i: f64 = inertia(x.m, s.centred).into();
            assert!(
                s.centred.iter().flatten().any(|c| *c != R::zero())
                    && (i - 1.0).abs() <= R::TAU_I.into(),
                "the coincident state at {at} is not one ulp from its rounded CoM with I_in within τ_I of 1: \
                 I_in = {i}, step 1a's output {:?}",
                s.centred
            );
        }
        assert!(
            !s.rescaled && s.lambda == R::one(),
            "step 0 at {at}: rescaled {}, λ = {:?}",
            s.rescaled,
            s.lambda
        );
        assert_eq!(
            bits_of(&s.r),
            bits_of(&s.centred),
            "step 0's divisor is not 1 at {at}"
        );
        assert!(
            bits_of(&s.p).iter().all(|b| *b == 0),
            "p = {:?}, not +0, at {at}",
            s.p
        );
        let c = canonicalise(&x);
        assert!(
            c.clamped && !c.rescaled && c.lambda == R::one(),
            "C at {at}: lookup_clamped {}, lookup_rescaled {}, λ = {:?}",
            c.clamped,
            c.rescaled,
            c.lambda
        );
        assert_eq!(
            Into::<f64>::into(c.phi).to_bits(),
            0,
            "φ = {:?}, not +0, at {at}",
            c.phi
        );
        let ic = to64(&c.ic);
        assert!(
            finite(ic.r.iter().chain(&ic.p).flatten().copied())
                && ic.p.iter().flatten().all(|q| *q == 0.0),
            "C's state at {at}: {:?}",
            c.ic
        );
    }
    // A coincident pair with the third body apart is no coincidence: step 0 runs, `p` scaled, not selected to 0;
    // `lookup_clamped` is `C`'s where the pair is the inner one, `ρ = 0`.
    for (pair, r) in [
        ("ρ = 0", [[0.5, 0.5], [0.5, 0.5], [-1.0, 2.0]]),
        ("r₂ = r₀", [[0.5, 0.5], [-1.0, 2.0], [0.5, 0.5]]),
    ] {
        let x = from64::<R>(&Ic {
            m: [0.2, 0.3, 0.5],
            r,
            p: [[0.1, -0.2], [0.3, 0.05], [-0.4, 0.15]],
        });
        let at = format!("{} pair at {pair}", R::NAME);
        let s = step(&x);
        assert!(
            s.rescaled && s.lambda != R::one() && s.p.iter().flatten().all(|q| *q != R::zero()),
            "step 0 at {at}: rescaled {}, λ = {:?}, p = {:?}",
            s.rescaled,
            s.lambda,
            s.p
        );
        let c = canonicalise(&x);
        assert!(
            c.rescaled && c.clamped == (pair == "ρ = 0"),
            "C at {at}: lookup_rescaled {}, lookup_clamped {}",
            c.rescaled,
            c.clamped
        );
    }
}

#[test]
fn scale_step_range() {
    let w64 = check_range::<f64>(canon::scale_step, &RANGE_F64);
    let w32 = check_range::<f32>(canon::scale_step, &RANGE_F32);
    check_coincident::<f64>(canon::scale_step, EDGE_F64);
    check_coincident::<f32>(canon::scale_step, EDGE_F32);
    eprintln!(
        "scale_step_range: scales {RANGE_F64:?} (f64) and {RANGE_F32:?} (f32) leave I = 1 to {w64:.2} and {w32:.2} eps \
         (tolerance {RANGE_EPS}), every output finite; the coincident bodies keep the select"
    );
}

negative_control!(
    scale_step_range,
    "a one-step rescale, I_in formed as a float, underflows at f64 1e-300 and must fail",
    expected = "not 1, at f64 scale 1e-300",
    {
        check_range::<f64>(
            |x| {
                let s = canon::scale_step(x);
                let c = s.centred;
                let i: f64 = (0..3)
                    .map(|n| x.m[n] * (c[n][0] * c[n][0] + c[n][1] * c[n][1]))
                    .sum();
                let (r, p, lambda) = canon::similarity(c, x.p, i);
                Scaled {
                    r,
                    p,
                    lambda,
                    i_in: i,
                    rescaled: true,
                    ..s
                }
            },
            &RANGE_F64,
        );
    }
);

// ── stage_canon_native ──────────────────────────────────────────────────────────────────────────────────────────

/// States reaching the notices: at `I_in = 0.75`, so `lookup_rescaled`, alone, on a lower-half state, with
/// `lookup_clamped`, and with both; and at `I = 1` to under an eps, so no `lookup_rescaled`, alone and on a lower-half
/// state. A lower-half state raises no notice of its own.
fn notice_states() -> [Ic<f32>; 6] {
    let plain = Ic {
        m: [0.25f32, 0.25, 0.5],
        r: [[-1.0, -0.5], [1.0, -0.5], [0.0, 0.5]],
        p: [[0.1, 0.2], [-0.3, 0.1], [0.1, -0.15]],
    };
    // `I = ½ + a²`, `a` f32's nearest to `1/√2`.
    let a = std::f32::consts::FRAC_1_SQRT_2;
    let unit = Ic {
        r: [[-1.0, -a], [1.0, -a], [0.0, a]],
        ..plain
    };
    let flip = |mut x: Ic<f32>| {
        for v in x.r.iter_mut() {
            v[1] = -v[1];
        }
        x
    };
    let pair = |mut x: Ic<f32>| {
        x.r[1] = x.r[0];
        x
    };
    [
        plain,
        flip(plain),
        pair(plain),
        pair(flip(plain)),
        unit,
        flip(unit),
    ]
}

/// The entry point over `states`, invoked once more than there are states, into a buffer of `u32::MAX`; each state's
/// words read back as its `C`, its notices word as [`notices`] gives, and the words past the last state untouched.
fn check_stage(states: &[Ic<f32>], entry: fn(UVec3, &[u32], &mut [u32])) {
    let mut input = vec![0; states.len() * ic_words()];
    for (i, x) in states.iter().enumerate() {
        write_ic(&mut input, i, x);
    }
    let mut out = vec![u32::MAX; (states.len() + 1) * canon_words()];
    for i in 0..=states.len() {
        entry(UVec3::new(i as u32, 0, 0), &input, &mut out);
    }
    for (i, x) in states.iter().enumerate() {
        let want = canonicalise(x);
        assert_eq!(read_canonical(&out, i), want, "state {i}'s C");
        assert_eq!(
            out[i * canon_words() + ic_words() + 4],
            notices(&want),
            "state {i}'s notices word"
        );
    }
    assert!(
        out[states.len() * canon_words()..]
            .iter()
            .all(|&w| w == u32::MAX),
        "the entry wrote past the last state"
    );
}

#[test]
fn stage_canon_native() {
    assert_eq!(canon_words(), ic_words() + 5, "the words of a Canonical");
    let states = notice_states();
    let flags: Vec<(bool, bool)> = states
        .iter()
        .map(|x| {
            let c = canonicalise(x);
            (c.clamped, c.rescaled)
        })
        .collect();
    assert_eq!(
        flags,
        [
            (false, true),
            (false, true),
            (true, true),
            (true, true),
            (false, false),
            (false, false),
        ],
        "the states do not reach each set of notices"
    );
    // The notices are the low four bits; bits 4 to 7 carry the decided signs of λ̃, the encode's case of β, since
    // that case is decided in C and no longer read off the rotated floats. The pins of the notices are unchanged.
    assert_eq!(
        states.map(|x| notices(&canonicalise(&x)) & 0xF),
        [4, 4, 5, 5, 0, 0],
        "the notices word: bit 0 clamped, bit 2 rescaled"
    );
    assert_eq!(
        states.map(|x| notices(&canonicalise(&x)) >> 4),
        states.map(|x| canonicalise(&x).signs.word()),
        "the notices word: bits 4 to 7 the decided signs of λ̃, and nothing above them"
    );
    check_stage(&states, canonicalise_entry);
    // A Canonical written at sample 1 of three reads back there, its neighbours untouched.
    let c = canonicalise(&states[3]);
    let mut words = vec![7u32; 3 * canon_words()];
    write_canonical(&mut words, 1, &c);
    assert_eq!(read_canonical(&words, 1), c, "sample 1 read back");
    assert!(
        words[..canon_words()]
            .iter()
            .chain(&words[2 * canon_words()..])
            .all(|&w| w == 7),
        "writing sample 1 touched another sample"
    );
}

negative_control!(
    stage_canon_native,
    "an entry that writes every invocation's output, past the last state too, must fail",
    expected = "the entry wrote past the last state",
    {
        let states = notice_states();
        check_stage(&states, |id, input, out| {
            let i = id.x as usize;
            let x = kernel::stage::decode::read_ic(input, i.min(input.len() / ic_words() - 1));
            write_canonical(out, i, &canonicalise(&x));
        })
    }
);

// ── canon_no_mirror ───────────────────────────────────────────────────────────────────────────────────────────────

/// The tolerance on `λ̃_y` against the decoder's, absolute (`|λ̃| ≤ 1`), in eps.
const LAMBDA_T_EPS: f64 = 4.0;

/// `λ̃_y`, as `C`'s step 2 reads it ([`lambda_t_y`]), is the decoder's own `λ̃_y = sin α·sin β` on canonical decodes
/// of `z` over the full circle in `z_β`, at `R`, `test` reading `λ̃_y` of `r` and `m`.
fn check_lambda_t_y<R: Precision>(test: fn([R; 3], [[R; 2]; 3]) -> R) {
    let mut rng = SplitMix::new(31);
    for j in 0..256 {
        let mut z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-2.0, 2.0));
        z[1] = rng.uniform(-7.0, 7.0);
        let x = decode::<Defaults, R>(&Latent::new(z.map(|v| cast::<R>(v as f64))));
        let got: f64 = test(x.ic.m, x.ic.r).into();
        let want: f64 = x.config.lambda_t[1].into();
        assert!(
            (got - want).abs() <= LAMBDA_T_EPS * eps::<R>(),
            "{}: λ̃_y = {got}, the decoder's {want}, at sample {j}",
            R::NAME
        );
    }
}

/// A state whose `λ̃_y` is `t` exactly in the reals, under masses `m`: built on the section (`ρ̃ = (√(1 − 0.36 − t²), 0)`,
/// `λ̃ = (0.6, t)`, `I = 1`), then mirrored or not, turned by `θ`, scaled by `s` and translated by `(2s, −s)`, at f64; its
/// CoM-frame positions as the test forms them, and their `I`. `λ̃_y` of the gauged state is `t`, or `−t` where mirrored.
fn gauged(m: [f64; 3], t: f64, mirror: bool, theta: f64, s: f64) -> [[f64; 2]; 3] {
    let m01 = m[0] + m[1];
    let (mu_rho, mu_lambda) = (m[0] * m[1] / m01, m[2] * m01);
    let rho = [(1.0 - 0.36 - t * t).sqrt() / mu_rho.sqrt(), 0.0];
    let lam = [0.6 / mu_lambda.sqrt(), t / mu_lambda.sqrt()];
    let place = |a: f64, b: f64| [a * rho[0] + b * lam[0], a * rho[1] + b * lam[1]];
    let r = [
        place(-m[1] / m01, -m[2]),
        place(m[0] / m01, -m[2]),
        place(0.0, m01),
    ];
    let (sn, cs) = theta.sin_cos();
    r.map(|v| {
        let y = if mirror { -v[1] } else { v[1] };
        [
            s * (cs * v[0] - sn * y) + 2.0 * s,
            s * (sn * v[0] + cs * y) - s,
        ]
    })
}

/// `C` takes no mirror: on [`gauged`]'s states, `λ̃_y = k·δ_λ` for `k` either side of `±1`, where a mirror decision at
/// `±δ_λ` would fall, and well past them, under masses with `m₂/M₀₁` of 1.5 and of 3/7, turned, scaled, translated and
/// mirrored, at `I_in ≠ 1`; and on generic states, whose `λ̃_y` lies anywhere: `canon`'s output keeps the sign of the
/// input's own `λ̃_y` (`t`, or `−t` where the input is mirrored), raises no notice besides `λ`'s, and is the same
/// twice.
fn check_no_mirror(canon: fn(&Ic<f64>) -> Canonical<f64>) {
    let d = <f64 as ChartConstants>::DELTA_LAMBDA;
    let mut states = Vec::new();
    for m in [[0.3, 0.1, 0.6], [0.4, 0.3, 0.3]] {
        for mirror in [false, true] {
            for k in [
                -1e6, -2.0, -1.01, -1.0, -0.99, -0.5, 0.5, 0.99, 1.0, 1.01, 2.0, 1e6,
            ] {
                for s in [0.5, 3.0] {
                    let ic = Ic {
                        m,
                        r: gauged(m, k * d, mirror, 0.9, s),
                        p: [[0.1, -0.2], [0.05, 0.3], [-0.15, -0.1]],
                    };
                    states.push((ic, if mirror { -k } else { k } < 0.0));
                }
            }
        }
    }
    let mut lower = 0;
    for ic in generic::<f64>(512) {
        let own = lambda_t_y(ic.m, rotated(&ic).r);
        states.push((ic, own < 0.0));
        lower += <usize as From<bool>>::from(own < 0.0);
    }
    assert!(lower > 0, "no generic state in the lower half");
    for (j, (ic, below)) in states.iter().enumerate() {
        let out = canon(ic);
        let y = lambda_t_y(out.ic.m, out.ic.r);
        assert!(
            (y < 0.0) == *below && !out.clamped,
            "C changed λ̃_y's sign at state {j}: λ̃_y = {y:e}, the input's below 0: {below}"
        );
        let again = canon(ic);
        assert!(
            again.ic.r == out.ic.r && again.ic.p == out.ic.p,
            "C is not deterministic at state {j}"
        );
    }
}

/// `ic` turned so `ρ` lies on `+x`, by `C`'s own steps 1a and 2 alone, unscaled: the sign of its `λ̃_y` is the input's.
fn rotated(ic: &Ic<f64>) -> Ic<f64> {
    let com = canon::centre_of_mass(ic.m, ic.r);
    let r = ic.r.map(|v| [v[0] - com[0], v[1] - com[1]]);
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let n = rho[0].hypot(rho[1]);
    let (c, s) = (rho[0] / n, rho[1] / n);
    Ic {
        m: ic.m,
        r: r.map(|v| [c * v[0] + s * v[1], -s * v[0] + c * v[1]]),
        p: ic.p,
    }
}

/// Generic states, random masses, positions and momenta: `λ̃_y` anywhere, about half in the lower half.
fn generic<R: Precision>(n: usize) -> Vec<Ic<R>> {
    let mut rng = SplitMix::new(43);
    let mut u = |lo: f32, hi: f32| rng.uniform(lo, hi) as f64;
    (0..n)
        .map(|_| {
            let w = [u(0.2, 1.2), u(0.2, 1.2), u(0.2, 1.2)];
            let total: f64 = w.iter().sum();
            from64(&Ic {
                m: w.map(|x| x / total),
                r: [0; 3].map(|_| [u(-1.0, 1.0), u(-1.0, 1.0)]),
                p: [0; 3].map(|_| [u(-0.5, 0.5), u(-0.5, 0.5)]),
            })
        })
        .collect()
}

#[test]
fn canon_lambda_t_y() {
    check_lambda_t_y::<f64>(lambda_t_y);
    check_lambda_t_y::<f32>(lambda_t_y);
}

negative_control!(
    canon_lambda_t_y,
    "a branch input that reads λ_y, not λ̃_y = √μ_λ·λ_y, must fail",
    expected = "the decoder's",
    check_lambda_t_y::<f64>(|m, r| lambda_t_y(m, r) / (m[2] * (m[0] + m[1])).sqrt())
);

#[test]
fn canon_no_mirror() {
    check_no_mirror(canonicalise);
}

negative_control!(
    canon_no_mirror,
    "C with its mirror step left in (R-82's test, λ̃_y < −δ_λ mirrors the full state) must fail",
    expected = "C changed λ̃_y's sign",
    check_no_mirror(|ic| {
        let mut out = canonicalise(ic);
        if lambda_t_y(out.ic.m, out.ic.r) < -<f64 as ChartConstants>::DELTA_LAMBDA {
            out.ic.r = out.ic.r.map(|v| [v[0], -v[1]]);
            out.ic.p = out.ic.p.map(|v| [v[0], -v[1]]);
        }
        out
    })
);

// ── canon_product_fusion_proof ─────────────────────────────────────────────────────────────────────────────────

/// The f32 [`IeeeBits::product`]'s four partial products and its fixed sum, written out with each of its two
/// contractible sites `x·y + z` fused or not as `fuse` says.
fn product_with(a: f32, b: f32, fuse: [bool; 2]) -> f32 {
    let ah = f32::from_bits(a.to_bits() & 0xFFFF_F000);
    let bh = f32::from_bits(b.to_bits() & 0xFFFF_F000);
    let (al, bl) = (a - ah, b - bh);
    let mul_add =
        |x: f32, y: f32, z: f32, fused: bool| if fused { x.mul_add(y, z) } else { x * y + z };
    let inner = mul_add(ah, bl, al * bh, fuse[0]) + al * bl;
    mul_add(ah, bh, inner, fuse[1])
}

/// On `n` random pairs over a wide exponent range, `product(a, b)` is the same whether each of its two contractible
/// sites (`ah·bl + al·bh` and `ah·bh + rest`) is fused or not: the partial products are exact, so fusion cannot change
/// a sum's rounding. `with` is the product under test, given the fusion choice. The number of pairs.
fn check_fusion_proof(with: fn(f32, f32, [bool; 2]) -> f32) -> usize {
    let mut rng = SplitMix::new(53);
    let n = 200_000;
    for j in 0..n {
        let e = |r: &mut SplitMix| 2f32.powi((r.uniform(-40.0, 40.0)) as i32);
        let a = rng.uniform(-2.0, 2.0) * e(&mut rng);
        let b = rng.uniform(-2.0, 2.0) * e(&mut rng);
        let plain = a.product(b);
        for fuse in [[false, false], [true, false], [false, true], [true, true]] {
            assert_eq!(
                with(a, b, fuse).to_bits(),
                plain.to_bits(),
                "the product of {a:e} and {b:e} changes with fusion {fuse:?} at pair {j}"
            );
        }
    }
    n
}

#[test]
fn canon_product_fusion_proof() {
    let n = check_fusion_proof(product_with);
    eprintln!("canon_product_fusion_proof: {n} pairs, the same bits fused or not at each site");
}

negative_control!(
    canon_product_fusion_proof,
    "a split that clears 10 bits, not 12, leaves 14-bit parts whose product is rounded, and must fail",
    expected = "changes with fusion",
    {
        check_fusion_proof(|a, b, fuse| {
            let ah = f32::from_bits(a.to_bits() & 0xFFFF_FC00);
            let bh = f32::from_bits(b.to_bits() & 0xFFFF_FC00);
            let (al, bl) = (a - ah, b - bh);
            let inner = (ah * bl + al * bh) + al * bl;
            if fuse[1] {
                ah.mul_add(bh, inner)
            } else {
                a.product(b)
            }
        });
    }
);

// ── canon_pow2_bits ─────────────────────────────────────────────────────────────────────────────────────────────

/// [`IeeeBits::pow2`] is `2^e` and [`IeeeBits::exponent`] reads `e` back, over every normal exponent at `R`, and the
/// exponent of `±1.5·2^e` is `e`; zero reads the field's least value. `pow2` is the function under test.
fn check_pow2<R: Precision>(pow2: fn(i32) -> R, lo: i32, hi: i32) {
    for e in lo..=hi {
        let want = cast::<R>(2f64.powi(e));
        assert_eq!(pow2(e), want, "{}: pow2({e})", R::NAME);
        assert_eq!(want.exponent(), e, "{}: the exponent of 2^{e}", R::NAME);
        let x = want * cast::<R>(-1.5);
        assert_eq!(x.exponent(), e, "{}: the exponent of −1.5·2^{e}", R::NAME);
    }
    assert_eq!(
        R::zero().exponent(),
        lo - 1,
        "{}: the exponent of 0",
        R::NAME
    );
}

#[test]
fn canon_pow2_bits() {
    check_pow2::<f32>(<f32 as IeeeBits>::pow2, -126, 127);
    check_pow2::<f64>(<f64 as IeeeBits>::pow2, -1022, 1023);
}

negative_control!(
    canon_pow2_bits,
    "a pow2 whose bias has the wrong sign must fail",
    expected = "f32: pow2(-126)",
    check_pow2::<f32>(|e| f32::from_bits(((e - 127) as u32) << 23), -126, 127)
);

// ── canon_rotation ──────────────────────────────────────────────────────────────────────────────────────────────

/// A step-2 turn: `ρ ↦ (cos φ, sin φ)`.
type Turn<R> = fn([R; 2]) -> (R, R);

/// `ρ` at `2^e` in the direction `θ`, each component rounded to `R` (a subnormal one included).
fn turned<R: Precision>(theta: f64, e: i32) -> [R; 2] {
    // In two factors, each normal, so `2^e` below f64's normal range is not formed by `powi`.
    let (a, b) = (2f64.powi(e / 2), 2f64.powi(e - e / 2));
    [
        cast::<R>(theta.cos() * a * b),
        cast::<R>(theta.sin() * a * b),
    ]
}

/// The turn on `ρ` against `ρ/‖ρ‖`, from `ρ`'s own `R` values at f64 (at f64 itself, to its own rounding): `c` and `s` each within `tol` eps of it, and
/// the turn's error in direction, `|c·ρ_y − s·ρ_x|/‖ρ‖`, the `y` that `R(−φ)` leaves on `ρ`, within `tol` eps. The
/// worst of the two, in eps.
fn check_turn<R: Precision>(turn: Turn<R>, rho: [R; 2], tol: f64) -> f64 {
    let (x, y): (f64, f64) = (rho[0].into(), rho[1].into());
    // Taken by a power of two, exactly, away from f64's overflow and underflow, so `ρ/‖ρ‖` is f64's to an ulp or so.
    let big = x.abs().max(y.abs());
    let k = if big > 1e300 {
        2f64.powi(-600)
    } else if big < 1e-300 {
        2f64.powi(600)
    } else {
        1.0
    };
    let (x, y) = (x * k, y * k);
    let n = f64::hypot(x, y);
    let (c, s) = turn(rho);
    let (c, s): (f64, f64) = (c.into(), s.into());
    let dc = (c - x / n).abs().max((s - y / n).abs()) / eps::<R>();
    let dy = c.mul_add(y / n, -(s * (x / n))).abs() / eps::<R>();
    assert!(
        dy <= tol,
        "{}: at ρ = {rho:?}, the turn turns ρ {dy:.2} eps off +x, over {tol}",
        R::NAME
    );
    assert!(
        dc <= tol,
        "{}: at ρ = {rho:?}, (c, s) = ({c:e}, {s:e}) is {dc:.2} eps from ρ/‖ρ‖, over {tol}",
        R::NAME
    );
    dc.max(dy)
}

/// Step 2's turn ([`canon::rotation`]): at `ρ = 0`, `(1, +0)` exactly for every sign of the zeros; elsewhere
/// `ρ/‖ρ‖` to `tol` eps, in value and in direction, on 64 directions at every power of two from the least subnormal to
/// the greatest exponent, at the format's greatest value and with the components at opposite ends of the range. The
/// worst, in eps.
fn check_rotation<R: Precision>(turn: Turn<R>, lo: i32, hi: i32, tol: f64) -> f64 {
    for rho in [[0.0, 0.0], [-0.0, 0.0], [0.0, -0.0], [-0.0, -0.0]].map(|v| v.map(cast::<R>)) {
        let (c, s) = turn(rho);
        let (c, s): (f64, f64) = (c.into(), s.into());
        assert!(
            c.to_bits() == 1f64.to_bits() && s.to_bits() == 0f64.to_bits(),
            "{}: at ρ = {rho:?}, (c, s) = ({c:?}, {s:?}), not (1, +0)",
            R::NAME
        );
    }
    let mut rng = SplitMix::new(437);
    let mut worst: f64 = 0.0;
    for e in lo..=hi {
        for j in 0..64 {
            let theta: f64 = <f64 as From<f32>>::from(rng.uniform(-3.2, 3.2)) + 1e-3 * j as f64;
            let rho = turned::<R>(theta, e);
            if rho[0] != R::zero() || rho[1] != R::zero() {
                worst = worst.max(check_turn(turn, rho, tol));
            }
        }
    }
    let tiny = cast::<R>(2f64.powi(lo + 100)) * cast::<R>(2f64.powi(-100));
    assert!(tiny > R::zero(), "{}: 2^{lo} is 0", R::NAME);
    // `2^hi·(2 − ε)`, the greatest finite value.
    let max = cast::<R>(2f64.powi(hi)) * (cast::<R>(2.0) - cast::<R>(eps::<R>()));
    for rho in [
        [max, max],
        [-max, max],
        [max, tiny],
        [tiny, -max],
        [tiny, tiny],
    ] {
        worst = worst.max(check_turn(turn, rho, tol));
    }
    worst
}

#[test]
fn canon_rotation() {
    let w32 = check_rotation::<f32>(canon::rotation, -149, 127, 2.0);
    let w64 = check_rotation::<f64>(canon::rotation, -1074, 1023, 2.0);
    eprintln!("canon_rotation: worst {w32:.2} eps at f32, {w64:.2} at f64 (bound 2)");
}

// ── canon_rotation_angle (pitfalls §11) ─────────────────────────────────────────────────────────────────────────

/// A step-2 angle: `ρ ↦ φ`.
type Angle<R> = fn([R; 2]) -> R;

/// Step 2's recorded `φ` ([`canon::rotation_angle`]) at `R`: IEEE's `atan2(ρ_y, ρ_x)`, bit for bit, on 4096 random `ρ`
/// over every quadrant; `±π/2` on `ρ_y`'s side, IEEE's `atan2(ρ_y, +0)`'s bits, where `ρ_x` is either zero and
/// `ρ_y ≠ 0` (pitfalls §11); `+0` at the pole, every sign of the zeros; and `C`'s recorded `φ` is it.
fn check_angle<R: Precision>(angle: Angle<R>) {
    let f = |v: R| -> f64 { v.into() };
    let bits = |v: R| f(v).to_bits();
    for y in [3.0, 1.0, -1.0, 1e-3, -1e-20] {
        let want = cast::<R>(y).arctangent2(R::zero());
        for x in [-0.0, 0.0] {
            let phi = angle([cast::<R>(x), cast::<R>(y)]);
            assert!(
                bits(phi) == bits(want),
                "{}: φ = {:e} at ρ = ({x:?}, {y:e}), not {:e}",
                R::NAME,
                f(phi),
                f(want)
            );
        }
    }
    for rho in [[0.0, 0.0], [-0.0, 0.0], [0.0, -0.0], [-0.0, -0.0]] {
        let phi = angle(rho.map(cast::<R>));
        assert!(
            bits(phi) == 0f64.to_bits(),
            "{}: φ = {:e} at the pole ρ = {rho:?}, not +0",
            R::NAME,
            f(phi)
        );
    }
    let mut rng = SplitMix::new(11);
    for _ in 0..4096 {
        let rho = [rng.uniform(-4.0, 4.0), rng.uniform(-4.0, 4.0)].map(|v| cast::<R>(v.into()));
        let (phi, want) = (angle(rho), rho[1].arctangent2(rho[0]));
        assert!(
            bits(phi) == bits(want),
            "{}: φ = {:e} at ρ = {:?}, not atan2's {:e}",
            R::NAME,
            f(phi),
            rho.map(Into::<f64>::into),
            f(want)
        );
    }
    let x = from64::<R>(&Ic {
        m: [0.25, 0.375, 0.375],
        r: [[0.0, -1.0], [-0.0, 1.0], [0.7, 0.2]],
        p: [[0.1, -0.2], [0.3, 0.05], [-0.4, 0.15]],
    });
    let rho = [x.r[1][0] - x.r[0][0], x.r[1][1] - x.r[0][1]];
    let (recorded, step) = (canonicalise(&x).phi, angle(rho));
    assert!(
        bits(recorded) == bits(step),
        "{}: C records φ = {:e} at ρ = {:?}, not step 2's {:e}",
        R::NAME,
        f(recorded),
        rho.map(Into::<f64>::into),
        f(step)
    );
}

#[test]
fn canon_rotation_angle() {
    check_angle::<f32>(canon::rotation_angle);
    check_angle::<f64>(canon::rotation_angle);
}

negative_control!(
    canon_rotation_angle,
    "φ from Metal's atan2 (pitfalls §11), atan(ρ_y/ρ_x) turned by π only where ρ_x < 0, must fail at ρ_x = −0",
    expected = "at ρ = (-0.0",
    {
        check_angle::<f32>(|rho| {
            let [x, y] = rho;
            let t = (y / x).atan();
            let t = match (x < 0.0, y >= 0.0) {
                (true, true) => t + std::f32::consts::PI,
                (true, false) => t - std::f32::consts::PI,
                _ => t,
            };
            if x == 0.0 && y == 0.0 {
                0.0
            } else {
                t
            }
        });
    }
);

negative_control!(
    canon_rotation,
    "a turn through sin and cos of an angle 10⁻⁶ rad off, the order of CI's lavapipe trig, must fail the direction",
    expected = "the turn turns ρ",
    {
        check_rotation::<f32>(
            |rho| {
                // Off by 10⁻⁶ away from the pole, where the pole's φ = 0 is kept.
                let phi = canon::rotation_angle(rho);
                let phi = if phi == 0.0 { phi } else { phi + 1e-6 };
                (phi.cos(), phi.sin())
            },
            -20,
            20,
            2.0,
        );
    }
);

// ── gvn_reproducer ──────────────────────────────────────────────────────────────────────────────────────────────

/// `fixtures/gvn_repro`, the standalone reproducer of the pinned nightly's MIR GVN miscompile, built by the cargo that
/// runs these tests from the fixture's own directory, so the workspace's `.cargo/config.toml` and `rust-toolchain.toml`
/// apply, at `opt_level`, and run: what it printed. With `host_flags`, the build takes the workspace's host flags, the
/// config's, any rustflags in the environment removed; without, none, an empty CARGO_ENCODED_RUSTFLAGS overriding every
/// rustflags table in the config. Each opt-level and set of flags has a target directory of its own, so a concurrent
/// build of another never replaces the binary run.
fn gvn_repro(opt_level: u8, host_flags: bool) -> String {
    use std::process::Command;
    use validation::spawn::Spawn;

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/gvn_repro");
    let tag = if host_flags { "host" } else { "none" };
    let target = validation::kept_path!(format!("gvn_repro/{tag}-o{opt_level}"));
    let mut cargo = Command::new(env!("CARGO"));
    cargo
        .current_dir(&dir)
        .args(["run", "--quiet", "--locked", "--release", "--config"])
        .arg(format!("profile.release.opt-level={opt_level}"))
        .arg("--target-dir")
        .arg(&target)
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
    if !host_flags {
        cargo.env("CARGO_ENCODED_RUSTFLAGS", "");
    }
    let output = cargo
        .timed_output()
        .expect("cargo runs RQ-299's reproducer");
    assert!(
        output.status.success(),
        "building or running RQ-299's reproducer failed ({}):\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// The GVN reproducer, built with the workspace's host flags or with none ([`gvn_repro`]), prints 0.5 at opt-level 1,
/// 2 and 3, where the pin's MIR GVN miscompiles it to −0.5.
fn check_gvn_repro(host_flags: bool) {
    for opt_level in [1, 2, 3] {
        let printed = gvn_repro(opt_level, host_flags);
        eprintln!("gvn_reproducer: opt-level {opt_level}, host flags {host_flags}: {printed}");
        assert_eq!(
            printed, "0.5 (want 0.5)",
            "RQ-299's reproducer miscompiled at opt-level {opt_level}"
        );
    }
}

#[test]
fn gvn_reproducer() {
    check_gvn_repro(true);
}

negative_control!(
    gvn_reproducer,
    "RQ-299's reproducer built on the pin without the workspace's -Zmir-enable-passes=-GVN must print −0.5",
    expected = "RQ-299's reproducer miscompiled at opt-level 1",
    check_gvn_repro(false)
);

/// Canonicalisation, written from the requirements and their sources, not from the implementation: `C`
/// (`kernel::canon::canonicalise`) and the scale gauge (`kernel::canon::scale_gauge`) on the CPU, the shared source's
/// f64 and f32 instantiations. The GPU-f32 build is the implementer's `engine/tests/canon_gpu.rs`.
///
/// Every expected value here comes from an independent construction: a canonical representative built from
/// dd_decoder §3.2's Jacobi reconstruction, the gauge group action of dd_encode §3.3, a plain f64 reference of
/// dd_encode §3.2's steps 1a → 0 → 1b → 2 written from the text ([`reference`]), and chart_reference §4.2's Burrau
/// construction.
///
/// **`C` takes no mirror**: the decoder has no mirror step and latent `β` runs over the full circle, so a state below
/// the `x`-axis stays there. The tests on the lower half check that: a lower-half state keeps `λ̃_y < 0` through `C`,
/// and each one's control is a `C` with a mirror step left in.
/// - `gauge_quotient`: for a canonical representative `x` and a random gauge
///   `g = (a, u, θ, s, Π)`, `C(g·x)` lies on the section (CoM 0, `Σp = 0`, `ρ̃` on `+x`, `I = 1`, `λ̃_y` of either
///   sign), equals `x` where `Π` is off and `x`'s reflection where it is on (so `λ̃_y` keeps the sign the gauge left
///   it), records `I_in = s²` (the CoM-frame `I`, not the origin's) and `λ = 1/s`, and `C` is idempotent; at f64 and
///   f32.
/// - `reference`: on arbitrary physical states, `C` agrees with the f64 reference of the ordered
///   procedure, its notice and the half its output lies in included; both halves are reached.
/// - `deadband_tilde`: `C` reads no `δ_λ`: states with `λ̃_y = k·δ_λ`, `k` straddling `±1`, where a mirror
///   deadband's edges would be, and 0, under rotations, translations, boosts, scales and `Π`, at masses where
///   `|λ_y| > δ_λ > |λ̃_y|`, leave `C` with the `λ̃_y` they entered with, its sign kept; the same output twice; f32 on
///   states whose steps are exact there.
/// - dd_encode §5 test 3's half-mirror catch (`mirror_full_state`): `C` keeps `L_z`'s sign on either half
///   (`L_canon = +L_in/I_in^{1/4}`), and the mirror map `Π` on the full state, every `rᵢ` and every `pᵢ`, negates it:
///   `L_z(C(g·x)) = det(Π_g)·L_z(C(x))`.
/// - `noop_extreme`: dd_decoder §5 test 5 on decodes at the extreme finite `z` (each control at
///   `±10³⁰` and at the precision's largest finite value, `z_β` among them, so on both halves), at f32 and f64: the
///   half kept, rotation angle ≈ 0, the state unchanged to rounding, the same result twice.
/// - `scale_gauge_powers`: dd_decoder §3.5 component by component, `rᵢ/ℓ` and `√ℓ·pᵢ` (the
///   asymmetric powers chart_reference §0.5 warns of), `I = 1`, the identity on canonical output, idempotent, and the
///   same map as `C`'s step 0.
/// - `burrau_scale_step`: chart_reference §4.2's Burrau (3,4,5) state, built here, at 2× the
///   canonical scale, checked against `fixtures/states/burrau_2x.json`: `I_in = 4`, `λ = 1/2`, `r ← r/2`, `p ← √2·p`,
///   `E_canon = 2·E_in`, `L_canon = L_in/√2`, and the timing factor `I_in^{3/4}` read off the dynamics: velocities scale
///   by `λ·I_in^{3/4}` and accelerations by `λ·I_in^{3/2}`, the similarity `t ← t/I_in^{3/4}` of inverse-encode Part 2.
/// - `coincident_pole`: `ρ = 0` with `I_in > 0`, components `(+0, +0)`, `(−0, +0)` and `(+0, −0)`, raises
///   `lookup_clamped` with `φ = +0` by its bits and the identity rotation, at f64 and f32; at `I_in = 0` only the flag
///   and `φ` are asserted; a `ρ` off 0 does not clamp.
///
/// **Not asserted here:** when `lookup_rescaled` is raised, and `C`'s state and `λ` at `I_in = 0` (divisor 1, `λ = 1`,
/// `p = 0` in inverse-encode Part 6); `canon.rs`'s `scale_step_skip` and `scale_step_range` check them.
///
/// **Tolerances.** Each is an exact identity checked to rounding: a multiple of the precision's epsilon from the
/// number of rounded operations on the path (CoM, rescale, unboost, the rotation from `atan2`/`sin`/`cos`), times the
/// conditioning the constructions bound (`α ∈ [0.15, 1.42]`, so `‖ρ̃‖` and `‖λ̃‖` stay above 0.15; translations within
/// 3× the state's size). Each test prints its measured worst case.
///
/// **Domain** (pitfalls §10): `C` alone, on states held fixed; no trajectory.
///
/// Each test has a registered negative control.
mod canonicalisation {
    use std::path::Path;

    use kernel::canon::{canonicalise, scale_gauge, Canonical};
    use kernel::decode::{decode, Ic, Latent};
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::payload::PayloadReal;
    use proptest::prelude::*;

    use validation::{negative_control, prop};

    /// δ_λ, the old mirror deadband's half-width (dd_decoder §3.3): no longer read by `C`, kept here as the scale the
    /// straddling states are built at and as the test of the controls' mirror step.
    const DELTA: f64 = 1e-12;

    /// A precision the shared source runs at.
    trait P: LinkReal + PayloadReal + Into<f64> + std::fmt::Debug {}
    impl P for f32 {}
    impl P for f64 {}

    fn eps<R: P>() -> f64 {
        R::epsilon().into()
    }

    fn narrow<R: P>(x: &Ic<f64>) -> Ic<R> {
        let c = |v: f64| <R as spirv_std::num_traits::NumCast>::from(v).expect("finite");
        Ic {
            m: x.m.map(c),
            r: x.r.map(|v| v.map(c)),
            p: x.p.map(|v| v.map(c)),
        }
    }

    fn wide<R: P>(x: &Ic<R>) -> Ic<f64> {
        Ic {
            m: x.m.map(Into::into),
            r: x.r.map(|v| v.map(Into::into)),
            p: x.p.map(|v| v.map(Into::into)),
        }
    }

    /// `C` as a function the checks take, so a control can hand them a wrong one.
    type Canon<R> = fn(&Ic<R>) -> Canonical<R>;

    fn norm(v: [f64; 2]) -> f64 {
        v[0].hypot(v[1])
    }

    /// The worst component gap of `got` from `want`, positions over `want`'s largest `‖rᵢ‖`, momenta over its largest
    /// `‖pᵢ‖` (or 1 where all are 0), in `eps`.
    fn gap(want: &Ic<f64>, got: &Ic<f64>, eps: f64) -> f64 {
        gap_over(want, got, eps, [0.0; 2])
    }

    /// [`gap`] with `extra[0]` added to the position scale and `extra[1]` to the momentum scale: the translation and boost
    /// a step subtracts, in output units, whose rounding the output carries.
    fn gap_over(want: &Ic<f64>, got: &Ic<f64>, eps: f64, extra: [f64; 2]) -> f64 {
        let size = |v: &[[f64; 2]; 3], extra: f64| {
            let s = v.iter().map(|x| norm(*x)).fold(0.0, f64::max) + extra;
            if s == 0.0 {
                1.0
            } else {
                s
            }
        };
        let (sr, sp) = (size(&want.r, extra[0]), size(&want.p, extra[1]));
        let mut worst = 0.0f64;
        for i in 0..3 {
            worst = worst.max((want.m[i] - got.m[i]).abs() / eps);
            for k in 0..2 {
                worst = worst.max((want.r[i][k] - got.r[i][k]).abs() / (sr * eps));
                worst = worst.max((want.p[i][k] - got.p[i][k]).abs() / (sp * eps));
            }
        }
        worst
    }

    // ── Independent physics, all at f64 ─────────────────────────────────────────────────────────────────────────────

    fn com(x: &Ic<f64>) -> [f64; 2] {
        let m: f64 = x.m.iter().sum();
        [0, 1].map(|k| (0..3).map(|i| x.m[i] * x.r[i][k]).sum::<f64>() / m)
    }

    fn total_p(x: &Ic<f64>) -> [f64; 2] {
        [0, 1].map(|k| (0..3).map(|i| x.p[i][k]).sum::<f64>())
    }

    /// `I = Σmᵢ‖rᵢ − R_com‖²`, the CoM-frame moment of inertia.
    fn inertia_com(x: &Ic<f64>) -> f64 {
        let c = com(x);
        (0..3)
            .map(|i| x.m[i] * ((x.r[i][0] - c[0]).powi(2) + (x.r[i][1] - c[1]).powi(2)))
            .sum()
    }

    /// `λ̃ = √μ_λ·(r₂ − (m₀r₀ + m₁r₁)/M₀₁)`, `μ_λ = m₂M₀₁` (dd_decoder §3.2).
    fn lambda_tilde(x: &Ic<f64>) -> [f64; 2] {
        let m01 = x.m[0] + x.m[1];
        let mu = (x.m[2] * m01).sqrt();
        [0, 1].map(|k| mu * (x.r[2][k] - (x.m[0] * x.r[0][k] + x.m[1] * x.r[1][k]) / m01))
    }

    fn rho(x: &Ic<f64>) -> [f64; 2] {
        [x.r[1][0] - x.r[0][0], x.r[1][1] - x.r[0][1]]
    }

    /// `E = Σ‖pᵢ‖²/2mᵢ − Σ mᵢmⱼ/rᵢⱼ`, `G = 1`.
    fn energy(x: &Ic<f64>) -> f64 {
        let k: f64 = (0..3)
            .map(|i| (x.p[i][0].powi(2) + x.p[i][1].powi(2)) / (2.0 * x.m[i]))
            .sum();
        let u: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| -x.m[i] * x.m[j] / norm([x.r[i][0] - x.r[j][0], x.r[i][1] - x.r[j][1]]))
            .sum();
        k + u
    }

    /// `L_z = Σ rᵢ × pᵢ`.
    fn lz(x: &Ic<f64>) -> f64 {
        (0..3)
            .map(|i| x.r[i][0] * x.p[i][1] - x.r[i][1] * x.p[i][0])
            .sum()
    }

    /// Each body's Newtonian acceleration, `G = 1`.
    fn accelerations(x: &Ic<f64>) -> [[f64; 2]; 3] {
        [0, 1, 2].map(|i| {
            let mut a = [0.0; 2];
            for j in (0..3).filter(|&j| j != i) {
                let d = [x.r[j][0] - x.r[i][0], x.r[j][1] - x.r[i][1]];
                let r3 = norm(d).powi(3);
                a[0] += x.m[j] * d[0] / r3;
                a[1] += x.m[j] * d[1] / r3;
            }
            a
        })
    }

    /// A canonical representative (dd_decoder §3.2): masses `m` (`Σ = 1`), `ρ̃ = cos α·(1, 0)`,
    /// `λ̃ = sin α·(cos β, sin β)`, unweighted and reconstructed; momenta `p₀`, `p₁` and `p₂ = −p₀ − p₁`.
    fn representative(m: [f64; 3], alpha: f64, beta: f64, p0: [f64; 2], p1: [f64; 2]) -> Ic<f64> {
        let m01 = m[0] + m[1];
        let (mu_rho, mu_lambda) = (m[0] * m[1] / m01, m[2] * m01);
        let rho = [alpha.cos() / mu_rho.sqrt(), 0.0];
        let lam = [
            alpha.sin() * beta.cos() / mu_lambda.sqrt(),
            alpha.sin() * beta.sin() / mu_lambda.sqrt(),
        ];
        let r01 = [-m[2] * lam[0], -m[2] * lam[1]];
        Ic {
            m,
            r: [
                [r01[0] - m[1] / m01 * rho[0], r01[1] - m[1] / m01 * rho[1]],
                [r01[0] + m[0] / m01 * rho[0], r01[1] + m[0] / m01 * rho[1]],
                [m01 * lam[0], m01 * lam[1]],
            ],
            p: [p0, p1, [-p0[0] - p1[0], -p0[1] - p1[1]]],
        }
    }

    /// dd_encode §3.3's gauge `g = (a, u, θ, s, Π)`: `rᵢ' = s·R(θ)·Π·rᵢ + a`, `pᵢ' = s^{−1/2}·R(θ)·Π·pᵢ + mᵢu`.
    #[derive(Clone, Copy, Debug)]
    struct Gauge {
        a: [f64; 2],
        u: [f64; 2],
        theta: f64,
        s: f64,
        mirror: bool,
    }

    fn act(g: &Gauge, x: &Ic<f64>) -> Ic<f64> {
        let (sn, cs) = g.theta.sin_cos();
        let map = |v: [f64; 2], k: f64| {
            let y = if g.mirror { -v[1] } else { v[1] };
            [k * (cs * v[0] - sn * y), k * (sn * v[0] + cs * y)]
        };
        Ic {
            m: x.m,
            r: x.r.map(|v| {
                let w = map(v, g.s);
                [w[0] + g.a[0], w[1] + g.a[1]]
            }),
            p: [0, 1, 2].map(|i| {
                let w = map(x.p[i], g.s.powf(-0.5));
                [w[0] + x.m[i] * g.u[0], w[1] + x.m[i] * g.u[1]]
            }),
        }
    }

    /// The ordered procedure of dd_encode §3.2 written from its text, at f64, `M` kept general: 1a `r ← r − R_com`;
    /// 0 `I_in = Σmᵢ‖rᵢ‖²`, `r ← r/√I_in`, `p ← I_in^{1/4}·p`, `λ = I_in^{−1/2}`; 1b `p ← p − mᵢP_tot/M`; 2 rotate by
    /// `−φ`, `φ = atan2(ρ_y, ρ_x)` and 0 at `ρ = 0`, `lookup_clamped` there. There is no step 3: the state keeps the half
    /// `λ̃_y` puts it in, with no mirror. Defined for `I_in > 0`.
    struct Reference {
        ic: Ic<f64>,
        i_in: f64,
        lambda: f64,
        clamped: bool,
        /// `λ̃_y` of `ic`: its sign is the half the state lies in.
        lambda_t_y: f64,
    }

    /// `x` with every `rᵢ` and every `pᵢ` reflected in the `x`-axis: the mirror map `Π` on the full state.
    fn mirror_image(x: &Ic<f64>) -> Ic<f64> {
        Ic {
            m: x.m,
            r: x.r.map(|v| [v[0], -v[1]]),
            p: x.p.map(|v| [v[0], -v[1]]),
        }
    }

    /// `C` with the removed mirror step left in after it: the full state reflected iff `λ̃_y < −δ_λ` (the old step 3). The
    /// controls' broken `C`.
    #[cfg(feature = "controls")]
    fn mirror_left_in(x: &Ic<f64>) -> Canonical<f64> {
        let mut c = canonicalise(x);
        if lambda_tilde(&c.ic)[1] < -DELTA {
            c.ic = mirror_image(&c.ic);
            c.lambda_t_y = -c.lambda_t_y;
        }
        c
    }

    fn reference(x: &Ic<f64>) -> Reference {
        let total_m: f64 = x.m.iter().sum();
        let c = com(x);
        let centred = x.r.map(|v| [v[0] - c[0], v[1] - c[1]]);
        let i_in: f64 = (0..3)
            .map(|i| x.m[i] * (centred[i][0].powi(2) + centred[i][1].powi(2)))
            .sum();
        let root = i_in.sqrt();
        let r = centred.map(|v| [v[0] / root, v[1] / root]);
        let p = x.p.map(|v| [v[0] * root.sqrt(), v[1] * root.sqrt()]);
        let pt = [0, 1].map(|k| p[0][k] + p[1][k] + p[2][k]);
        let p = [0, 1, 2].map(|i| {
            [
                p[i][0] - x.m[i] * pt[0] / total_m,
                p[i][1] - x.m[i] * pt[1] / total_m,
            ]
        });
        let rh = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
        let clamped = rh[0] == 0.0 && rh[1] == 0.0;
        let phi = if clamped { 0.0 } else { rh[1].atan2(rh[0]) };
        let (s, cs) = phi.sin_cos();
        let rot = |v: [f64; 2]| [cs * v[0] + s * v[1], cs * v[1] - s * v[0]];
        let out = Ic {
            m: x.m,
            r: r.map(rot),
            p: p.map(rot),
        };
        Reference {
            ic: out,
            i_in,
            lambda: 1.0 / root,
            clamped,
            lambda_t_y: lambda_tilde(&out)[1],
        }
    }

    // ── gauge_quotient ──────────────────────────────────────────────────────────────────────────────────────

    /// The quotient's tolerance, in eps: on `I_in` and `λ`, and on the output state over its conditioning `κ`
    /// ([`quotient`]).
    const QUOTIENT_EPS: f64 = 32.0;
    /// The section conditions' tolerance, in eps: the CoM over `Σmᵢ‖rᵢ‖`, `Σp` over `Σ‖pᵢ‖`, `ρ_y` over `‖ρ‖`, `I − 1`.
    const SECTION_EPS: f64 = 32.0;

    /// A representative and a gauge: masses each ≥ 0.05 before normalising, `α ∈ [0.15, 1.42]`, `β ∈ [0.05, π − 0.05]`,
    /// momenta in `[−1, 1]`; the gauge's `s = 10^t`, `t ∈ [−3, 3]`, `θ ∈ [−π, π]`, `‖a‖ ≤ 3s`, `|uₖ| ≤ 2`. The
    /// representative is in the upper half, `sin β ≥ sin 0.05`, and `Π`, drawn half the time, puts `g·x` in the lower.
    fn cases() -> impl Strategy<Value = (Ic<f64>, Gauge)> {
        (
            proptest::array::uniform3(0.05f64..1.0),
            0.15f64..1.42,
            0.05f64..(std::f64::consts::PI - 0.05),
            proptest::array::uniform4(-1.0f64..1.0),
            (
                -3.0f64..3.0,
                -std::f64::consts::PI..std::f64::consts::PI,
                proptest::array::uniform4(-1.0f64..1.0),
                any::<bool>(),
            ),
        )
            .prop_map(|(w, alpha, beta, q, (t, theta, au, mirror))| {
                let total: f64 = w.iter().sum();
                let x = representative(
                    w.map(|v| v / total),
                    alpha,
                    beta,
                    [q[0], q[1]],
                    [q[2], q[3]],
                );
                let s = 10f64.powf(t);
                let g = Gauge {
                    a: [2.1 * s * au[0], 2.1 * s * au[1]],
                    u: [2.0 * au[2], 2.0 * au[3]],
                    theta,
                    s,
                    mirror,
                };
                (x, g)
            })
    }

    /// The section conditions on `out`, each within [`SECTION_EPS`]; the worst, in eps. `boost` is the input's total
    /// momentum in output units, `‖P_tot‖·I_in^{1/4}`, which step 1b subtracts with its rounding.
    fn section<R: P>(out: &Canonical<R>, boost: f64) -> Result<f64, String> {
        let e = eps::<R>();
        let x = wide(&out.ic);
        let c = com(&x);
        let size: f64 = (0..3).map(|i| x.m[i] * norm(x.r[i])).sum();
        let pt = total_p(&x);
        let psize: f64 = (x.p.iter().map(|v| norm(*v)).sum::<f64>() + boost).max(f64::MIN_POSITIVE);
        let rh = rho(&x);
        if rh[0] <= 0.0 {
            return Err(format!("ρ̃ is not on +x: ρ = {rh:?}"));
        }
        // λ̃_y is of either sign on the section: there is no fourth condition (*was:* "λ̃_y ≥ −δ_λ").
        let m = [
            ("the CoM", norm(c) / (size * e)),
            ("Σp", norm(pt) / (psize * e)),
            ("ρ_y", rh[1].abs() / (norm(rh) * e)),
            ("I − 1", (inertia_com(&x) - 1.0).abs() / e),
        ];
        let mut worst = 0.0f64;
        for (what, v) in m {
            if v > SECTION_EPS {
                return Err(format!("{what} is {v} eps off the section"));
            }
            worst = worst.max(v);
        }
        Ok(worst)
    }

    /// `C(g·x)` against `x`, at the precision `R`: the section, `x` itself where `Π` is off and its reflection where `Π`
    /// is on (`C` takes no mirror, so the lower half `Π` put the state in is kept: `λ̃_y < 0` iff `Π`), `I_in = s²`,
    /// `λ = 1/s`, no clamp, and `C` idempotent, the half kept again; the worst gap, in eps.
    fn quotient<R: P>(c: Canon<R>, x: &Ic<f64>, g: &Gauge) -> Result<f64, String> {
        let e = eps::<R>();
        let y = narrow::<R>(&act(g, x));
        let out = c(&y);
        // The boost `mᵢu` sums to `u` (Σmᵢ = 1); step 0 multiplies it by `s^{1/2}` before step 1b removes it.
        let boost = norm(g.u) * g.s.sqrt();
        let mut worst = section(&out, boost)?;
        let i_in: f64 = out.i_in.into();
        let lambda: f64 = out.lambda.into();
        let di = (i_in - g.s * g.s).abs() / (g.s * g.s * e);
        if di > QUOTIENT_EPS {
            return Err(format!(
                "I_in = {i_in}, not the CoM-frame s² = {} ({di} eps)",
                g.s * g.s
            ));
        }
        let dl = (lambda * g.s - 1.0).abs() / e;
        if dl > QUOTIENT_EPS {
            return Err(format!("λ = {lambda}, not 1/s = {} ({dl} eps)", 1.0 / g.s));
        }
        // The representative's λ̃_y is at least sin 0.15·sin 0.05 > 0.007, far above any rounding here, so its sign after C
        // is the half the gauge left the state in: below the axis exactly when Π acted.
        let lower = Into::<f64>::into(out.lambda_t_y) < 0.0;
        if lower != g.mirror || lower != (lambda_tilde(&wide(&out.ic))[1] < 0.0) || out.clamped {
            return Err(format!(
                "C changed λ̃_y's half: lower {lower} (λ̃_y = {:e}) clamped {} under Π = {}",
                Into::<f64>::into(out.lambda_t_y),
                out.clamped,
                g.mirror
            ));
        }
        // What C(g·x) must be: x, reflected where Π acted.
        let x = &if g.mirror { mirror_image(x) } else { *x };
        // The error model: a translation of `‖a‖` rounds the positions by `eps·‖a‖`, `‖a‖/s` in output units, and step 2's
        // angle, read off `ρ`, turns every `rᵢ` and `pᵢ` by that over `‖ρ‖`; so the output's gap is `eps` times
        // `κ = (1 + ‖a‖/(s·R))·(1 + R/‖ρ‖)`, `R = maxᵢ‖rᵢ‖` of `x`.
        let big_r = x.r.iter().map(|v| norm(*v)).fold(0.0, f64::max);
        let kappa = (1.0 + norm(g.a) / (g.s * big_r)) * (1.0 + big_r / norm(rho(x)));
        let d = gap_over(x, &wide(&out.ic), e, [norm(g.a) / g.s, boost]) / kappa;
        if d > QUOTIENT_EPS {
            return Err(format!("C(g·x) is {d} eps from x, over κ = {kappa}"));
        }
        // Idempotence carries step 1b's residual too: `C(y)`'s momenta hold the rounding of the boost the first unboost
        // subtracted, `eps·boost` in output units, and the second `C`'s step 1b removes `mᵢ·Σp` of that residue. Where
        // `x`'s momenta are small, that residue is `C(y)`'s whole momentum scale, so the momenta are measured over
        // `C(y)`'s largest `‖pᵢ‖` plus `boost`, as the clause above does; positions carry no added translation, `C(y)`
        // being already at its CoM to rounding of its own size.
        let again = c(&out.ic);
        let di = gap_over(&wide(&out.ic), &wide(&again.ic), e, [0.0, boost]) / kappa;
        let lower_again = Into::<f64>::into(again.lambda_t_y) < 0.0;
        if lower_again != lower || again.clamped || di > QUOTIENT_EPS {
            return Err(format!(
            "C(C(y)) is {di} eps from C(y), lower {lower_again} after lower {lower}, clamped {}",
            again.clamped
        ));
        }
        worst = worst.max(d).max(di);
        Ok(worst)
    }

    fn quotient_at<R: P>(name: &str) {
        let worst = std::cell::Cell::new(0.0f64);
        prop::run(&cases(), |(x, g)| {
            let w = quotient::<R>(canonicalise, &x, &g).map_err(TestCaseError::fail)?;
            worst.set(worst.get().max(w));
            Ok(())
        });
        eprintln!(
            "gauge_quotient {name}: worst {} eps (tolerance {QUOTIENT_EPS}); {}",
            worst.get(),
            prop::cases_status()
        );
    }

    #[test]
    fn gauge_quotient() {
        quotient_at::<f64>("f64");
        quotient_at::<f32>("f32");
    }

    /// `C` with step 0's `I` taken about the origin, before step 1a: the wrong order, since `I_in` is the CoM-frame `I`.
    #[cfg(feature = "controls")]
    fn origin_inertia(x: &Ic<f64>) -> Canonical<f64> {
        let mut c = canonicalise(x);
        c.i_in = (0..3)
            .map(|i| x.m[i] * (x.r[i][0].powi(2) + x.r[i][1].powi(2)))
            .sum();
        c
    }

    negative_control!(
        gauge_quotient,
        "a C that records I about the origin, not in the CoM frame, must fail",
        expected = "not the CoM-frame",
        {
            let x = representative([0.2, 0.3, 0.5], 0.7, 1.1, [0.1, 0.2], [-0.3, 0.1]);
            let g = Gauge {
                a: [5.0, -4.0],
                u: [0.3, 0.2],
                theta: 0.9,
                s: 2.0,
                mirror: true,
            };
            quotient::<f64>(origin_inertia, &x, &g).unwrap();
        }
    );

    // ── reference ───────────────────────────────────────────────────────────────────────────────────────────

    /// Arbitrary physical states: masses ≥ 0.05 before normalising, positions and momenta in `[−5, 5]`, the inner pair at
    /// least 0.5 apart so the rotation is well conditioned, and `|λ̃_y|` of the reference's frame away from 0, where the
    /// two could round to different halves (rejected in the run).
    fn states() -> impl Strategy<Value = Ic<f64>> {
        (
            proptest::array::uniform3(0.05f64..1.0),
            proptest::array::uniform6(-5.0f64..5.0),
            proptest::array::uniform6(-5.0f64..5.0),
        )
            .prop_map(|(w, r, p)| {
                let total: f64 = w.iter().sum();
                Ic {
                    m: w.map(|v| v / total),
                    r: [[r[0], r[1]], [r[2], r[3]], [r[4], r[5]]],
                    p: [[p[0], p[1]], [p[2], p[3]], [p[4], p[5]]],
                }
            })
            .prop_filter("a well-separated inner pair", |x| norm(rho(x)) > 0.5)
    }

    const REFERENCE_EPS: f64 = 32.0;

    fn against_reference(c: Canon<f64>, x: &Ic<f64>) -> Result<f64, String> {
        let want = reference(x);
        let got = c(x);
        if got.clamped != want.clamped {
            return Err(format!(
                "notice clamped {}, the reference's {}",
                got.clamped, want.clamped
            ));
        }
        let checks = [
            (
                "I_in",
                (got.i_in - want.i_in).abs() / (want.i_in * f64::EPSILON),
            ),
            (
                "λ",
                (got.lambda - want.lambda).abs() / (want.lambda * f64::EPSILON),
            ),
            ("the state", gap(&want.ic, &got.ic, f64::EPSILON)),
        ];
        let mut worst = 0.0f64;
        for (what, d) in checks {
            if d > REFERENCE_EPS {
                return Err(format!("{what} is {d} eps from the reference"));
            }
            worst = worst.max(d);
        }
        // The half: C's recorded λ̃_y has the sign of the reference's, the state staying on its side of the x-axis.
        if (got.lambda_t_y < 0.0) != (want.lambda_t_y < 0.0) {
            return Err(format!(
                "C's λ̃_y = {:e} is not in the reference's half, λ̃_y = {:e}",
                got.lambda_t_y, want.lambda_t_y
            ));
        }
        Ok(worst)
    }

    #[test]
    fn reference_test() {
        let worst = std::cell::Cell::new(0.0f64);
        let halves = std::cell::Cell::new([0usize; 2]);
        prop::run(&states(), |x| {
            let pre = reference(&x);
            // Keep away from the x-axis, where the two may round to different halves.
            prop_assume!(pre.lambda_t_y.abs() > 1e-9);
            let mut h = halves.get();
            h[usize::from(pre.lambda_t_y < 0.0)] += 1;
            halves.set(h);
            let w = against_reference(canonicalise, &x).map_err(TestCaseError::fail)?;
            worst.set(worst.get().max(w));
            Ok(())
        });
        let [upper, lower] = halves.get();
        assert!(lower > 0, "no state lay in the lower half");
        assert!(upper > 0, "no state lay in the upper half");
        eprintln!(
            "reference: worst {} eps (tolerance {REFERENCE_EPS}); {upper} upper, {lower} lower; {}",
            worst.get(),
            prop::cases_status()
        );
    }

    /// `C` with a mirror step left in on the positions only: `rᵢ` reflected iff `λ̃_y < −δ_λ`, the momenta not, the
    /// config-only mirror dd_encode §5 test 3 exists to catch.
    #[cfg(feature = "controls")]
    fn config_only_mirror(x: &Ic<f64>) -> Canonical<f64> {
        let mut c = canonicalise(x);
        if lambda_tilde(&c.ic)[1] < -DELTA {
            for v in c.ic.r.iter_mut() {
                v[1] = -v[1];
            }
            c.lambda_t_y = -c.lambda_t_y;
        }
        c
    }

    /// A state whose canonical frame is in the lower half, for the controls.
    #[cfg(feature = "controls")]
    fn lower_half_state() -> Ic<f64> {
        let x = Ic {
            m: [0.3, 0.3, 0.4],
            r: [[0.0, 0.0], [2.0, 0.0], [1.0, -1.5]],
            p: [[0.2, 0.4], [-0.1, -0.3], [0.5, 0.1]],
        };
        assert!(
            reference(&x).lambda_t_y < -DELTA,
            "the control's state must lie in the lower half"
        );
        x
    }

    negative_control!(
    reference_test,
    "C with its mirror step left in (the full state reflected where λ̃_y < −δ_λ) must fail on a lower-half state",
    expected = "the state is",
    {
        against_reference(mirror_left_in, &lower_half_state()).unwrap();
    }
);

    /// A second control: the mirror step left in on the positions only.
    #[cfg(feature = "controls")]
    mod reference_config_only_mirror {
        use super::*;

        negative_control!(
            reference_test,
            "a C that mirrors the positions but not the momenta must fail",
            expected = "the state is",
            {
                against_reference(config_only_mirror, &lower_half_state()).unwrap();
            }
        );
    }

    // ── mirror_full_state (dd_encode §5 test 3; the mirror map on the full state) ───────────────────────────

    /// On `x` and `C(x)`: `L_z(C(x)) = +L_z(x)·λ^{1/2}`, `L_z(x)` taken in `x`'s CoM frame at zero total momentum
    /// (`L_canon = L_in/I_in^{1/4}`), on either half: `C` is a translation, a boost, a scaling and a rotation, none of
    /// which reverses orientation. *Was:* "minus exactly when mirrored".
    fn lz_sign(c: Canon<f64>, x: &Ic<f64>) -> Result<(), String> {
        let out = c(x);
        // `L_in` in the input's CoM frame at zero total momentum, the `L_z` the scale step's table transforms.
        let (cm, pt) = (com(x), total_p(x));
        let internal = Ic {
            m: x.m,
            r: x.r.map(|v| [v[0] - cm[0], v[1] - cm[1]]),
            p: [0, 1, 2].map(|i| [x.p[i][0] - x.m[i] * pt[0], x.p[i][1] - x.m[i] * pt[1]]),
        };
        let want = lz(&internal) * out.lambda.sqrt();
        let got = lz(&out.ic);
        let scale: f64 = (0..3).map(|i| norm(out.ic.r[i]) * norm(out.ic.p[i])).sum();
        if (got - want).abs() > 64.0 * f64::EPSILON * scale {
            return Err(format!(
                "L_z(C(x)) = {got}, not {want}, λ̃_y = {:e}",
                out.lambda_t_y
            ));
        }
        Ok(())
    }

    /// `L_z(C(g·x)) = det(Π_g)·L_z(C(x))` for a canonical `x`, whose `C(x)` is itself: the mirror map negates `L_z` and
    /// nothing else in the gauge moves it, `s·s^{−1/2}` of the gauge against `λ^{1/2}` of step 0. `mirror_p` false is the
    /// half-mirror, `Π` on the positions only.
    fn lz_det(x: &Ic<f64>, g: &Gauge, mirror_p: bool) -> Result<(), String> {
        let mut y = act(g, x);
        if g.mirror && !mirror_p {
            // Undo Π on the momenta: p' = s^{−1/2}·R(θ)·p + m·u.
            let whole = act(
                &Gauge {
                    mirror: false,
                    ..*g
                },
                x,
            );
            y.p = whole.p;
        }
        let out = canonicalise(&y);
        let det = if g.mirror { -1.0 } else { 1.0 };
        let want = det * lz(x);
        let got = lz(&out.ic);
        let scale: f64 = (0..3).map(|i| norm(out.ic.r[i]) * norm(out.ic.p[i])).sum();
        if (got - want).abs() > 64.0 * f64::EPSILON * scale {
            return Err(format!(
                "L_z(C(g·x)) = {got}, not det(Π)·L_z(C(x)) = {want}, at {g:?}"
            ));
        }
        Ok(())
    }

    #[test]
    fn mirror_full_state() {
        // λ̃_y below −δ_λ by far, at three gauges each: the first two leave the state in the lower half, where C keeps it;
        // the third's Π puts it in the upper.
        let x = representative([0.25, 0.35, 0.4], 0.8, -1.2, [0.3, -0.2], [0.1, 0.4]);
        let mut seen = [false; 2];
        for g in [
            Gauge {
                a: [0.0; 2],
                u: [0.0; 2],
                theta: 0.0,
                s: 1.0,
                mirror: false,
            },
            Gauge {
                a: [3.0, 1.0],
                u: [0.5, -0.5],
                theta: 2.2,
                s: 7.0,
                mirror: false,
            },
            Gauge {
                a: [-1.0, 2.0],
                u: [-0.2, 0.1],
                theta: -0.4,
                s: 0.2,
                mirror: true,
            },
        ] {
            let y = act(&g, &x);
            let out = canonicalise(&y);
            let lower = out.lambda_t_y < 0.0;
            seen[usize::from(lower)] = true;
            // The half is the one the gauge left the state in: x's own, the lower, unless Π acted.
            assert_eq!(lower, !g.mirror, "C changed λ̃_y's half at {g:?}");
            lz_sign(canonicalise, &y).unwrap();
            lz_det(&x, &g, true).unwrap();
            // The state: the reference's, which takes no mirror; and x itself, reflected in full where Π acted.
            let want = reference(&y);
            assert_eq!(
                lower,
                want.lambda_t_y < 0.0,
                "the half against the reference's at {g:?}"
            );
            let d = gap(&want.ic, &out.ic, f64::EPSILON);
            assert!(
                d <= REFERENCE_EPS,
                "C's state is {d} eps from the reference's at {g:?}"
            );
            let image = if g.mirror { mirror_image(&x) } else { x };
            // The same error model as the quotient's: the translation's and the boost's rounding, over the conditioning.
            let big_r = x.r.iter().map(|v| norm(*v)).fold(0.0, f64::max);
            let kappa = (1.0 + norm(g.a) / (g.s * big_r)) * (1.0 + big_r / norm(rho(&x)));
            let extra = [norm(g.a) / g.s, norm(g.u) * g.s.sqrt()];
            let d = gap_over(&image, &out.ic, f64::EPSILON, extra) / kappa;
            assert!(
                d <= QUOTIENT_EPS,
                "C(g·x) is {d} eps from x under the full-state mirror map at {g:?}"
            );
        }
        assert_eq!(seen, [true, true], "the gauges must reach both halves");
    }

    negative_control!(
        mirror_full_state,
        "C with its mirror step left in reverses L_z on a lower-half state and must fail",
        expected = "L_z(C(x)) =",
        {
            let x = representative([0.25, 0.35, 0.4], 0.8, -1.2, [0.3, -0.2], [0.1, 0.4]);
            assert!(
                canonicalise(&x).lambda_t_y < -DELTA,
                "the control's state must lie in the lower half"
            );
            lz_sign(mirror_left_in, &x).unwrap();
        }
    );

    /// A second control: a mirror step left in on the positions only changes `L_z` and must fail the same check.
    #[cfg(feature = "controls")]
    mod full_state_config_only_mirror {
        use super::*;

        negative_control!(
            mirror_full_state,
            "a config-only mirror left in C must fail",
            expected = "L_z(C(x)) =",
            {
                let x = representative([0.25, 0.35, 0.4], 0.8, -1.2, [0.3, -0.2], [0.1, 0.4]);
                assert!(
                    canonicalise(&x).lambda_t_y < -DELTA,
                    "the control's state must lie in the lower half"
                );
                lz_sign(config_only_mirror, &x).unwrap();
            }
        );
    }

    /// A third control: the half-mirror on the test's side, `Π` on the positions only, does not negate `L_z`.
    #[cfg(feature = "controls")]
    mod full_state_half_mirror {
        use super::*;

        negative_control!(
            mirror_full_state,
            "a mirror map reflecting the positions only must fail the determinant's sign",
            expected = "not det(Π)·L_z(C(x))",
            {
                let x = representative([0.25, 0.35, 0.4], 0.8, -1.2, [0.3, -0.2], [0.1, 0.4]);
                let g = Gauge {
                    a: [-1.0, 2.0],
                    u: [-0.2, 0.1],
                    theta: -0.4,
                    s: 0.2,
                    mirror: true,
                };
                lz_det(&x, &g, false).unwrap();
            }
        );
    }

    // ── deadband_tilde ──────────────────────────────────────────────────────────────────────────────────────

    /// The `k` of `λ̃_y = k·δ_λ`: straddling `±1` and inside, with 0.
    const KS: [f64; 9] = [-3.0, -1.1, -0.9, -0.5, 0.0, 0.5, 0.9, 1.1, 3.0];

    /// Masses with `√μ_λ = √(m₂M₀₁) = 0.3`, so `|λ_y| = |λ̃_y|/0.3`: every `|k| ≥ 0.5` here has `|λ_y| > δ_λ`.
    const LIGHT: [f64; 3] = [0.5, 0.4, 0.1];

    /// The output `λ̃_y` of `C` against the frame's, `λ̃_y = (Π ? −k : k)·δ_λ`: `C` takes no mirror and reads no `δ_λ`,
    /// so the output's is the frame's at every `k`, either side of the old deadband's edges and inside it, its sign kept
    /// (*was:* "mirrored iff below `−δ_λ`, and then `+|λ̃_y|`"); the recorded `λ̃_y` the same; no clamp; read to `ABS`
    /// absolute. Twice the same.
    fn deadband(c: Canon<f64>, k: f64, g: &Gauge) -> Result<(), String> {
        const ABS: f64 = 1e-14;
        let x = representative(
            LIGHT,
            0.9,
            (k * DELTA / 0.9f64.sin()).asin(),
            [0.2, -0.1],
            [0.05, 0.3],
        );
        let y = act(g, &x);
        let out = c(&y);
        if c(&y) != out {
            return Err(format!("two results at k = {k}"));
        }
        let want = if g.mirror { -k } else { k } * DELTA;
        if out.clamped {
            return Err(format!("lookup_clamped at λ̃_y = {want:e}, k = {k}, {g:?}"));
        }
        for got in [lambda_tilde(&out.ic)[1], out.lambda_t_y] {
            if (got - want).abs() > ABS {
                return Err(format!(
                    "the output's λ̃_y is {got:e}, not {want:e}, at k = {k}, {g:?}"
                ));
            }
        }
        Ok(())
    }

    #[test]
    fn deadband_tilde() {
        let m01 = LIGHT[0] + LIGHT[1];
        assert!(((LIGHT[2] * m01).sqrt() - 0.3).abs() < 1e-15, "√μ_λ = 0.3");
        let mut n = 0;
        for k in KS {
            for (j, theta) in [0.0, 0.37, 1.9, -2.8, std::f64::consts::FRAC_PI_2]
                .into_iter()
                .enumerate()
            {
                for mirror in [false, true] {
                    let s = [1.0, 0.25, 6.0][j % 3];
                    let g = Gauge {
                        a: [0.7 * s, -1.3 * s],
                        u: [0.4, -0.25],
                        theta,
                        s,
                        mirror,
                    };
                    deadband(canonicalise, k, &g).unwrap();
                    n += 1;
                }
            }
        }
        // f32: states whose steps 1a, 1b and 2 are exact and step 0 is 1 to an ulp (`I = ½·2 = 1`), λ̃_y = −a = kδ_λ
        // with masses (¼, ¼, ½), √μ_λ = ½, so λ_y = 2kδ_λ.
        for k in KS {
            let a = (-k * DELTA) as f32;
            let x = Ic {
                m: [0.25f32, 0.25, 0.5],
                r: [
                    [-std::f32::consts::SQRT_2, a],
                    [std::f32::consts::SQRT_2, a],
                    [0.0, -a],
                ],
                p: [[0.0; 2]; 3],
            };
            let out = canonicalise(&x);
            assert_eq!(canonicalise(&x), out, "f32: two results at k = {k}");
            // The recorded λ̃_y keeps the sign the state entered with, k's, at every k (0 at k = 0).
            let lt: f64 = f64::from(out.lambda_t_y);
            assert!(
                (lt < 0.0) == (k < 0.0) && (lt > 0.0) == (k > 0.0),
                "f32: C changed λ̃_y's sign at λ̃_y = {k}δ_λ (C read {lt:e})"
            );
            // r₂'s y is the input's, −a, on either side (to step 0's relative ulp): no mirror moved it.
            let r2y = f64::from(out.ic.r[2][1]);
            let want = -f64::from(a);
            assert!(
                (r2y - want).abs() <= 4.0 * f64::from(f32::EPSILON) * want.abs(),
                "f32: r₂'s y is {r2y:e}, not {want:e}, at k = {k}"
            );
            n += 1;
        }
        eprintln!("deadband_tilde: {n} states");
    }

    /// `C` with a mirror step left in whose test reads `λ_y = λ̃_y/√μ_λ`: the full state reflected iff `λ_y < −δ_λ`.
    #[cfg(feature = "controls")]
    fn lambda_y_test(x: &Ic<f64>) -> Canonical<f64> {
        let mut c = canonicalise(x);
        let m01 = x.m[0] + x.m[1];
        let ly = lambda_tilde(&c.ic)[1] / (x.m[2] * m01).sqrt();
        if ly < -DELTA {
            c.ic = mirror_image(&c.ic);
            c.lambda_t_y = -c.lambda_t_y;
        }
        c
    }

    /// The controls' gauge: a turn only.
    #[cfg(feature = "controls")]
    fn turned() -> Gauge {
        Gauge {
            a: [0.0; 2],
            u: [0.0; 2],
            theta: 0.37,
            s: 1.0,
            mirror: false,
        }
    }

    negative_control!(
    deadband_tilde,
    "C with its mirror step left in (λ̃_y < −δ_λ reflects the full state) changes λ̃_y's sign past the old edge and \
     must fail",
    // The output's λ̃_y read positive, +3δ_λ, where the state entered at −3δ_λ.
    expected = "_y is 3.0",
    deadband(mirror_left_in, -3.0, &turned()).unwrap()
);

    /// A second control: a mirror step left in that reads `λ_y`, which is past `−δ_λ` at `k = −0.9` under these masses.
    #[cfg(feature = "controls")]
    mod deadband_lambda_y_test {
        use super::*;

        negative_control!(
        deadband_tilde,
        "a mirror step on λ_y left in C changes λ̃_y's sign inside the old deadband and must fail",
        // The output's λ̃_y read positive, +0.9δ_λ, where the state entered at −0.9δ_λ.
        expected = "_y is 9.0",
        deadband(lambda_y_test, -0.9, &turned()).unwrap()
    );
    }

    // ── noop_extreme ────────────────────────────────────────────────────────────────────────────────────────

    /// The no-op's tolerance on the state, in eps: step 1a's and step 0's rounding on a state already at CoM 0, `I = 1`.
    const NOOP_EPS: f64 = 8.0;

    /// A decode this far below the `x`-axis is in the lower half whatever rounds: the states [`noop`] holds to it.
    const CLEAR_OF_AXIS: f64 = 1e-3;

    /// dd_decoder §5 test 5 on `C(x)`: the half kept (a decode with `λ̃_y < −`[`CLEAR_OF_AXIS`] leaves `C` with
    /// `λ̃_y < 0`, and one above it with `λ̃_y > 0`; *was:* "no mirror"), `|φ| ≤ NOOP_EPS·eps`, the state within
    /// `NOOP_EPS`, the same twice.
    fn noop<R: P>(c: Canon<R>, x: &Ic<R>, at: &str) -> Result<f64, String> {
        let out = c(x);
        if c(x) != out {
            return Err(format!("two results at {at}"));
        }
        let (before, after) = (lambda_tilde(&wide(x))[1], Into::<f64>::into(out.lambda_t_y));
        if (before < -CLEAR_OF_AXIS && after >= 0.0) || (before > CLEAR_OF_AXIS && after <= 0.0) {
            return Err(format!(
                "C changed λ̃_y's half, {before:e} to {after:e}, at {at}"
            ));
        }
        let phi: f64 = out.phi.into();
        if phi.abs() > NOOP_EPS * eps::<R>() {
            return Err(format!("the rotation angle is {phi:e} at {at}"));
        }
        let d = gap(&wide(x), &wide(&out.ic), eps::<R>());
        if d > NOOP_EPS {
            return Err(format!("C moved the decode by {d} eps at {at}"));
        }
        Ok(d)
    }

    /// `z` with one control at each extreme finite value, the others at fixed interior values; and `(z_α, z_β)` together at
    /// every pair of the extremes.
    fn extreme_z<R: P>() -> Vec<[R; 8]> {
        let c = |v: f64| <R as spirv_std::num_traits::NumCast>::from(v).expect("finite");
        let big: f64 = R::max_value().into();
        let ext = [-big, -1e30, 1e30, big];
        let base = [0.3, -0.7, 0.4, -0.2, 0.9, -1.1, 0.5, -0.6];
        let mut out = Vec::new();
        for k in 0..8 {
            for e in ext {
                let mut z = base;
                z[k] = e;
                out.push(z.map(c));
            }
        }
        for a in ext {
            for b in ext {
                let mut z = base;
                z[0] = a;
                z[1] = b;
                out.push(z.map(c));
            }
        }
        out
    }

    fn noop_at<R: P>(name: &str) {
        let mut worst = 0.0f64;
        let mut halves = [0usize; 2];
        for (j, z) in extreme_z::<R>().into_iter().enumerate() {
            let x = decode::<Defaults, R>(&Latent::new(z)).ic;
            let at = format!("{name} z = {z:?} (case {j})");
            worst = worst.max(noop::<R>(canonicalise, &x, &at).unwrap());
            let lt = lambda_tilde(&wide(&x))[1];
            halves[0] += usize::from(lt > CLEAR_OF_AXIS);
            halves[1] += usize::from(lt < -CLEAR_OF_AXIS);
        }
        assert!(
            halves[0] > 0 && halves[1] > 0,
            "{name}: the extreme decodes must reach both halves, {halves:?}"
        );
        eprintln!(
            "noop_extreme {name}: worst {worst} eps (tolerance {NOOP_EPS}); {} upper, {} lower",
            halves[0], halves[1]
        );
    }

    #[test]
    fn noop_extreme() {
        noop_at::<f64>("f64");
        noop_at::<f32>("f32");
    }

    negative_control!(
        noop_extreme,
        "a C that turns a canonical decode by a quarter turn must fail test 5",
        expected = "the rotation angle is",
        {
            let x =
                decode::<Defaults, f64>(&Latent::new([0.3, -0.7, 0.4, -0.2, 0.9, -1.1, 0.5, -0.6]))
                    .ic;
            noop::<f64>(
                |x| {
                    let mut c = canonicalise(x);
                    c.phi = std::f64::consts::FRAC_PI_2;
                    c
                },
                &x,
                "a turned C",
            )
            .unwrap();
        }
    );

    // ── scale_gauge_powers ──────────────────────────────────────────────────────────────────────────────────

    const GAUGE_EPS: f64 = 16.0;

    /// dd_decoder §3.5 on a CoM-frame state `x` scaled by `s` (`r·s`, `p·s^{−1/2}`, so `I = s²·I(x)`): component by
    /// component `rᵢ/ℓ` and `√ℓ·pᵢ`, `ℓ = √I`; `I = 1` after; `E·ℓ` and `L_z/√ℓ`; applied again, the identity; and the
    /// same map as `C`'s step 0 on that state. The worst, in eps.
    fn powers(gauge: fn(&Ic<f64>) -> Ic<f64>, x: &Ic<f64>, s: f64) -> Result<f64, String> {
        let e = f64::EPSILON;
        let y = Ic {
            m: x.m,
            r: x.r.map(|v| v.map(|c| c * s)),
            p: x.p.map(|v| v.map(|c| c / s.sqrt())),
        };
        let l = inertia_com(&y).sqrt();
        let want = Ic {
            m: y.m,
            r: y.r.map(|v| v.map(|c| c / l)),
            p: y.p.map(|v| v.map(|c| c * l.sqrt())),
        };
        let g = gauge(&y);
        let checks = [
            ("the components", gap(&want, &g, e)),
            ("I − 1", (inertia_com(&g) - 1.0).abs() / e),
            (
                "E",
                (energy(&g) - l * energy(&y)).abs() / (e * energy(&g).abs().max(1.0)),
            ),
            (
                "L_z",
                (lz(&g) - lz(&y) / l.sqrt()).abs() / (e * lz(&g).abs().max(1.0)),
            ),
            ("the gauge twice", gap(&g, &gauge(&g), e)),
            ("C's step 0", gap(&canonicalise(&y).ic, &g, e)),
        ];
        let mut worst = 0.0f64;
        for (what, d) in checks {
            if d > GAUGE_EPS {
                return Err(format!("{what}: {d} eps at s = {s}"));
            }
            worst = worst.max(d);
        }
        Ok(worst)
    }

    #[test]
    fn scale_gauge_powers() {
        let mut worst = 0.0f64;
        for (j, (alpha, beta)) in [
            (0.3, 0.4),
            (0.8, 1.7),
            (1.3, 2.9),
            (std::f64::consts::FRAC_PI_4, 1.0),
        ]
        .into_iter()
        .enumerate()
        {
            let x = representative([0.2, 0.45, 0.35], alpha, beta, [0.4, -0.3], [-0.2, 0.5]);
            for s in [1.0, 1e-3, 0.37, 4.0, 2.5e3] {
                worst = worst
                    .max(powers(scale_gauge, &x, s).unwrap_or_else(|f| panic!("state {j}: {f}")));
            }
        }
        eprintln!("scale_gauge_powers: worst {worst} eps (tolerance {GAUGE_EPS})");
    }

    negative_control!(
        scale_gauge_powers,
        "a scale gauge with the symmetric powers, pᵢ/ℓ, must fail",
        expected = "the components",
        {
            let x = representative([0.2, 0.45, 0.35], 0.8, 1.7, [0.4, -0.3], [-0.2, 0.5]);
            powers(
                |y| {
                    let mut g = scale_gauge(y);
                    let l = inertia_com(y).sqrt();
                    g.p = y.p.map(|v| v.map(|c| c / l));
                    g
                },
                &x,
                4.0,
            )
            .unwrap();
        }
    );

    // ── burrau_scale_step ───────────────────────────────────────────────────────────────────────────────────

    /// chart_reference §4.2 at `(m, n) = (2, 1)`: `a = 3`, `b = 4`, `c = 5`, `r₀ = 0`, `r₁ = (a/c, 0)`, `r₂ = (0, b/c)`,
    /// `m = (c, b, a)/(a + b + c)`; its CoM-frame `I`.
    fn burrau() -> (Ic<f64>, f64) {
        let (a, b, c) = (3.0, 4.0, 5.0);
        let x = Ic {
            m: [c / 12.0, b / 12.0, a / 12.0],
            r: [[0.0, 0.0], [a / c, 0.0], [0.0, b / c]],
            p: [[0.0; 2]; 3],
        };
        let i = inertia_com(&x);
        (x, i)
    }

    /// The Burrau state at 2× the canonical scale: `r·2/√I`, the origin kept at body 0.
    fn burrau_2x() -> Ic<f64> {
        let (x, i) = burrau();
        let k = 2.0 / i.sqrt();
        Ic {
            m: x.m,
            r: x.r.map(|v| v.map(|c| c * k)),
            p: x.p,
        }
    }

    const STEP_EPS: f64 = 16.0;

    /// Encode test 4's row on `x` (at `I_in = 4`) and `C(x)`, at precision `R`: `I_in = 4·I_canon`, `λ = 1/2`,
    /// `r ← (r − R_com)/2` and `p ← √2·p` (no rotation needed: the Burrau `ρ` is on `+x` and `λ̃_y > 0`),
    /// `E_canon = 2·E_in`, `L_canon = L_in/√2`, and the time scale `T = I_in^{3/4} = 2^{3/2}`: velocities `λT·v` and
    /// accelerations `λT²·a`. The worst, in eps.
    fn row<R: P>(c: Canon<R>, x: &Ic<f64>) -> Result<f64, String> {
        let e = eps::<R>();
        let xr = narrow::<R>(x);
        let xin = wide(&xr);
        let out = c(&xr);
        let o = wide(&out.ic);
        let t = 2f64.powf(1.5);
        let lam = 0.5;
        let cm = com(&xin);
        let want = Ic {
            m: xin.m,
            r: xin.r.map(|v| [(v[0] - cm[0]) * lam, (v[1] - cm[1]) * lam]),
            p: xin.p.map(|v| v.map(|q| q * 2f64.sqrt())),
        };
        let vel = |s: &Ic<f64>| [0, 1, 2].map(|i| s.p[i].map(|q| q / s.m[i]));
        let (vin, vout) = (vel(&xin), vel(&o));
        let (ain, aout) = (accelerations(&xin), accelerations(&o));
        let vs: f64 = vin
            .iter()
            .map(|v| norm(*v))
            .fold(0.0, f64::max)
            .max(f64::MIN_POSITIVE);
        let as_: f64 = ain.iter().map(|v| norm(*v)).fold(0.0, f64::max);
        let mut dv = 0.0f64;
        let mut da = 0.0f64;
        for i in 0..3 {
            for k in 0..2 {
                dv = dv.max((vout[i][k] - lam * t * vin[i][k]).abs() / (lam * t * vs * e));
                da = da.max((aout[i][k] - lam * t * t * ain[i][k]).abs() / (lam * t * t * as_ * e));
            }
        }
        let i_in: f64 = out.i_in.into();
        let lambda: f64 = out.lambda.into();
        let ecale = energy(&o).abs();
        let checks = [
            ("velocities × λ·I_in^(3/4)", dv),
            ("accelerations × λ·I_in^(3/2)", da),
            ("I_in = 4", (i_in - 4.0).abs() / (4.0 * e)),
            (
                "I_in = 4·I_canon",
                (i_in - 4.0 * inertia_com(&o)).abs() / (4.0 * e),
            ),
            ("λ = 1/2", (lambda - 0.5).abs() / (0.5 * e)),
            ("the state", gap(&want, &o, e)),
            (
                "E_canon = 2·E_in",
                (energy(&o) - 2.0 * energy(&xin)).abs() / (ecale * e),
            ),
            (
                "L_canon = L_in/√2",
                (lz(&o) - lz(&xin) / 2f64.sqrt()).abs()
                    / (e * (0..3)
                        .map(|i| norm(o.r[i]) * norm(o.p[i]))
                        .sum::<f64>()
                        .max(f64::MIN_POSITIVE)),
            ),
        ];
        if out.clamped {
            return Err("a notice besides λ: lookup_clamped".to_string());
        }
        let mut worst = 0.0f64;
        for (what, d) in checks {
            if d > STEP_EPS {
                return Err(format!("{what}: {d} eps off"));
            }
            worst = worst.max(d);
        }
        Ok(worst)
    }

    #[test]
    fn burrau_scale_step() {
        let (base, i) = burrau();
        assert!(
            (i - 0.2).abs() < 1e-15,
            "§4.2's hypotenuse-normalised Burrau triangle has I = 1/5, got {i}"
        );
        let x = burrau_2x();
        assert!(
            (inertia_com(&x) - 4.0).abs() < 1e-14,
            "2× scale is I_in = 4"
        );
        // The checked-in fixture is this construction.
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/states/burrau_2x.json");
        let j: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&path).expect("fixtures/states/burrau_2x.json"),
        )
        .expect("JSON");
        for b in 0..3 {
            assert_eq!(j["m"][b].as_f64(), Some(base.m[b]), "the fixture's m{b}");
            for k in 0..2 {
                let f = j["r"][b][k].as_f64().expect("a number");
                assert!(
                    (f - x.r[b][k]).abs() <= 2.0 * f64::EPSILON * x.r[b][k].abs(),
                    "the fixture's r{b}[{k}] = {f}, built {}",
                    x.r[b][k]
                );
                assert_eq!(j["p"][b][k].as_f64(), Some(0.0), "the fixture is at rest");
            }
        }
        // At rest, and with momenta of zero sum (so the E, L_z and velocity rows carry kinetic terms).
        let moving = Ic {
            p: [[0.3, -0.1], [-0.2, 0.25], [-0.1, -0.15]],
            ..x
        };
        for (what, s) in [("at rest", x), ("moving", moving)] {
            let w64 = row::<f64>(canonicalise, &s).unwrap_or_else(|f| panic!("f64 {what}: {f}"));
            let w32 = row::<f32>(canonicalise, &s).unwrap_or_else(|f| panic!("f32 {what}: {f}"));
            eprintln!("burrau_scale_step {what}: worst {w64} eps (f64), {w32} eps (f32); tolerance {STEP_EPS}");
        }
    }

    negative_control!(
        burrau_scale_step,
        "a step 0 that leaves the momenta unscaled must fail the velocity row (the timing factor)",
        expected = "velocities",
        {
            let x = Ic {
                p: [[0.3, -0.1], [-0.2, 0.25], [-0.1, -0.15]],
                ..burrau_2x()
            };
            row::<f64>(
                |y| {
                    let mut c = canonicalise(y);
                    c.ic.p = c.ic.p.map(|v| v.map(|q| q / 2f64.sqrt()));
                    c
                },
                &x,
            )
            .unwrap();
        }
    );

    // ── coincident_pole ─────────────────────────────────────────────────────────────────────────────────────

    /// States with `ρ = 0` exactly after steps 1a and 0, `I_in > 0`, named by `ρ`'s zeros: `r₀ = r₁` bit for bit gives
    /// `(+0, +0)`; `r₀ = (+0, 0)`, `r₁ = (−0, 0)` with body 2 on the y axis keeps `R_com,x = +0`, so `ρ_x = −0 − (+0) = −0`;
    /// and the transpose gives `ρ_y = −0`.
    fn poles() -> Vec<(&'static str, Ic<f64>)> {
        let m = [0.3, 0.25, 0.45];
        let p = [[0.1, -0.3], [0.2, 0.05], [-0.25, 0.4]];
        vec![
            (
                "(+0, +0)",
                Ic {
                    m,
                    r: [[0.7, -1.2], [0.7, -1.2], [-0.4, 2.0]],
                    p,
                },
            ),
            (
                "(−0, +0)",
                Ic {
                    m,
                    r: [[0.0, 0.0], [-0.0, 0.0], [0.0, 1.5]],
                    p,
                },
            ),
            (
                "(+0, −0)",
                Ic {
                    m,
                    r: [[0.0, 0.0], [0.0, -0.0], [1.5, 0.0]],
                    p,
                },
            ),
        ]
    }

    /// At `ρ = 0`: `lookup_clamped`, `φ = +0` by its bits, and the output the reference's with no rotation (`φ = 0`:
    /// `R(−φ)` the identity), which takes no mirror; at precision `R`.
    fn pole<R: P>(c: Canon<R>, name: &str, x: &Ic<f64>) -> Result<(), String> {
        let xr = narrow::<R>(x);
        let out = c(&xr);
        let phi: f64 = out.phi.into();
        if !out.clamped {
            return Err(format!("no lookup_clamped at ρ = {name}"));
        }
        if phi.to_bits() != 0.0f64.to_bits() {
            return Err(format!("φ = {phi} at ρ = {name}, not +0"));
        }
        let want = reference(&wide(&xr));
        if !want.clamped {
            return Err(format!(
                "the reference disagrees at ρ = {name}: not clamped"
            ));
        }
        let d = gap(&want.ic, &wide(&out.ic), eps::<R>());
        if d > REFERENCE_EPS {
            return Err(format!(
                "the rotation at ρ = {name} is not the identity: {d} eps"
            ));
        }
        Ok(())
    }

    #[test]
    fn coincident_pole() {
        for (name, x) in poles() {
            // The construction reaches the signed zero it is named for.
            let r = reference(&x);
            assert!(r.clamped && r.i_in > 0.0, "{name}: ρ = 0 with I_in > 0");
            pole::<f64>(canonicalise, name, &x).unwrap();
            pole::<f32>(canonicalise, name, &x).unwrap();
        }
        // I_in = 0, every body at one point: only the flag and φ (canon.rs's `scale_step_range` checks the state and λ).
        for (sx, sy) in [(0.0, 0.0), (-0.0, 0.0), (0.0, -0.0), (-0.0, -0.0)] {
            let x = Ic {
                m: [0.2, 0.3, 0.5],
                r: [[0.0, 0.0], [sx, sy], [0.0, 0.0]],
                p: [[0.1, 0.0], [0.0, 0.2], [-0.1, -0.2]],
            };
            let c64 = canonicalise(&x);
            let c32 = canonicalise(&narrow::<f32>(&x));
            assert!(
                c64.clamped && c32.clamped,
                "no lookup_clamped at I_in = 0, ρ = ({sx}, {sy})"
            );
            assert_eq!(
                c64.phi.to_bits(),
                0.0f64.to_bits(),
                "f64 φ at I_in = 0, ρ = ({sx}, {sy})"
            );
            assert_eq!(
                c32.phi.to_bits(),
                0.0f32.to_bits(),
                "f32 φ at I_in = 0, ρ = ({sx}, {sy})"
            );
        }
        // ρ off 0: the inner pair one representable step apart in each direction, both precisions: no clamp.
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let base = poles()[0].1;
            let mut x = base;
            x.r[1] = [x.r[0][0] + dx * 1e-6, x.r[0][1] + dy * 1e-6];
            assert!(
                !canonicalise(&x).clamped,
                "f64 clamped at ρ = ({dx}, {dy})·1e-6"
            );
            assert!(
                !canonicalise(&narrow::<f32>(&x)).clamped,
                "f32 clamped at ρ = ({dx}, {dy})·1e-6"
            );
        }
    }

    negative_control!(
    coincident_pole,
    "a C whose φ is atan2 at the pole, π for a −0 ρ_x, turns the state by a half turn and must fail",
    expected = "φ = 3.14",
    {
        let (name, x) = poles()[1];
        pole::<f64>(
            |y| {
                let mut c = canonicalise(y);
                let rh = [y.r[1][0] - y.r[0][0], y.r[1][1] - y.r[0][1]];
                c.phi = rh[1].atan2(rh[0]);
                c
            },
            name,
            &x,
        )
        .unwrap();
    }
);
}

/// From the requirement, not from the implementation: `C` (`kernel::canon::canonicalise`) takes no
/// mirror and reads no `δ_λ` (dd_decoder §3.3, dd_encode §3.2), on hierarchical states at the precision's whole
/// exponent range, either side of the old deadband's edge, at f64 and f32.
///
/// - `edge_range`: states whose inner pair is `2^j` of the outer distance (`j` down to −40 at f32, −500 at
///   f64), built with `λ̃_y = −k·δ_λ` exactly in f64 and rounded to the precision, `k` either side of 1 by `10⁻³`, and
///   at `0.5` and 2; each turned by the exact quarter turns, reflected (`y → −y`, `λ̃_y = +k·δ_λ`) and scaled by
///   exact powers of two up to the precision's range, wherever every coordinate and pair difference stays 0 or normal
///   (the domain `C`'s branch inputs are claimed for). `C` keeps `λ̃_y`'s sign at every `k`: its output is in the
///   lower half, `λ̃_y < 0`, on the unreflected state and in the upper on the reflected one, whether `k` is inside or
///   outside the old deadband (*was:* "`C` mirrors iff `λ̃_y < −δ_λ`: for `k > 1` on the unreflected state").
///
/// The expected value is `k`'s, from the construction; the state's own `λ̃_y`, recomputed at f64 from its rounded
/// values at scale 1, is checked to land within `10⁻⁵·k` of `−k·δ_λ` (the rounding of the inputs, about `ε` relative),
/// so the margin of `10⁻³` is clear of it. Quarter turns, `y → −y` and power-of-two scalings are exact in floating
/// point, so every variant has the base state's `λ̃_y` (or its negative) exactly.
///
/// **Domain** (pitfalls §10): `C` alone, on states held fixed; no trajectory.
///
/// Its negative controls: `C` with the mirror step left in, which changes the sign for `k > 1`; and the half
/// read in plain floats off the input, the sign of `ρ × (M₀₁r₂ − m₀r₀ − m₁r₁)`, which underflows on the scaled states
/// at f32.
mod canonicalisation_edges {
    use kernel::canon::{canonicalise, Canonical};
    use kernel::decode::Ic;
    use kernel::generated::links::LinkReal;
    use kernel::payload::PayloadReal;
    use validation::decode_f32_eps::SplitMix;
    use validation::negative_control;

    /// δ_λ, the scale the states are built at, and the test of the control's mirror step.
    const DELTA: f64 = 1e-12;

    /// A precision the shared source runs at.
    trait P: LinkReal + PayloadReal + Into<f64> + std::fmt::Debug {
        /// The inner pair's size over the outer distance, as powers of two.
        const RATIOS: &'static [i32];
        /// The powers of two the states are scaled by.
        const SCALES: &'static [i32];
    }
    impl P for f32 {
        const RATIOS: &'static [i32] = &[0, -10, -20, -30, -40];
        const SCALES: &'static [i32] = &[-110, -90, -70, -50, -30, -10, 0, 10, 30, 50, 70, 90, 110];
    }
    impl P for f64 {
        const RATIOS: &'static [i32] = &[0, -50, -200, -500];
        const SCALES: &'static [i32] = &[
            -1000, -900, -700, -500, -300, -100, 0, 100, 300, 500, 700, 900, 1000,
        ];
    }

    fn cast<R: P>(v: f64) -> R {
        <R as spirv_std::num_traits::NumCast>::from(v).expect("finite")
    }

    /// The `k` of `λ̃_y = −k·δ_λ`: inside the old deadband and outside it (where the removed step mirrored).
    const KS: [f64; 4] = [0.5, 1.0 - 1e-3, 1.0 + 1e-3, 2.0];

    /// How far the rounded state's own `λ̃_y/δ_λ` may sit from `−k`, relative: the inputs' rounding, about `ε_f32`, with
    /// room; well inside the `10⁻³` margin of [`KS`].
    const LANDING: f64 = 1e-5;

    /// `λ̃_y/δ_λ` of `x` at f64, `x` with its inner pair on the x axis (`r₀ = 0`, `r₁ = (a, 0)`), so `λ_y = y₂` exactly:
    /// `λ̃_y = √(m₂M₀₁)·y₂/√I_in`, `I_in` the CoM-frame moment of inertia (dd_encode §3.2 steps 1a and 0).
    fn lambda_ratio(x: &Ic<f64>) -> f64 {
        let m = x.m;
        let com = [0, 1].map(|k| (0..3).map(|i| m[i] * x.r[i][k]).sum::<f64>());
        let i_in: f64 = (0..3)
            .map(|i| m[i] * ((x.r[i][0] - com[0]).powi(2) + (x.r[i][1] - com[1]).powi(2)))
            .sum();
        (m[2] * (m[0] + m[1])).sqrt() * x.r[2][1] / i_in.sqrt() / DELTA
    }

    /// A base state at `R`: random masses, the inner pair `2^j·(1…2)` long on `+x` from the origin, the third body at
    /// `x₂ ∈ [0.5, 1.5]` and `y₂` set so that `λ̃_y = −k·δ_λ`, momenta random.
    fn base<R: P>(rng: &mut SplitMix, j: i32, k: f64) -> Ic<R> {
        let mut u = |lo: f32, hi: f32| f64::from(rng.uniform(lo, hi));
        let w = [u(0.2, 1.2), u(0.2, 1.2), u(0.2, 1.2)];
        let total: f64 = w.iter().sum();
        let m = w.map(|v| cast::<R>(v / total).into());
        let a: f64 = cast::<R>(2f64.powi(j) * u(1.0, 2.0)).into();
        let x2: f64 = cast::<R>(u(0.5, 1.5)).into();
        let m01 = m[0] + m[1];
        let (mu_rho, mu_lambda) = (m[0] * m[1] / m01, m[2] * m01);
        let lx = x2 - m[1] * a / m01;
        let i = mu_rho * a * a + mu_lambda * lx * lx;
        let y2 = -k * DELTA * (i / mu_lambda).sqrt();
        let p = [0; 3].map(|_| [u(-0.5, 0.5), u(-0.5, 0.5)]);
        let x = Ic {
            m,
            r: [[0.0, 0.0], [a, 0.0], [x2, y2]],
            p,
        };
        let x = Ic {
            m: x.m.map(cast::<R>),
            r: x.r.map(|v| v.map(cast::<R>)),
            p: x.p.map(|v| v.map(cast::<R>)),
        };
        let back = Ic {
            m: x.m.map(Into::into),
            r: x.r.map(|v| v.map(Into::into)),
            p: x.p.map(|v| v.map(Into::into)),
        };
        let landed = lambda_ratio(&back);
        assert!(
            (landed + k).abs() <= LANDING * k,
            "{}: the construction missed λ̃_y = −{k}·δ_λ: {landed}·δ_λ at 2^{j}",
            R::NAME
        );
        x
    }

    /// `x` turned by `q` quarter turns, reflected where `flip`, and scaled by `2^e`: each exact where no value leaves the
    /// normal range, which the caller checks.
    fn variant<R: P>(x: &Ic<R>, q: usize, flip: bool, e: i32) -> Ic<R> {
        let s = cast::<R>(2f64.powi(e));
        let f = |v: [R; 2]| {
            let v = if flip { [v[0], -v[1]] } else { v };
            let v = (0..q).fold(v, |w, _| [-w[1], w[0]]);
            [v[0] * s, v[1] * s]
        };
        Ic {
            m: x.m,
            r: x.r.map(f),
            p: x.p,
        }
    }

    /// Every coordinate and pair difference of `x`, the scaling of `unscaled` by a power of two, is a finite normal, or 0
    /// where `unscaled`'s is 0: the scaling was exact, and `x` is in the decision's claimed domain.
    fn exact<R: P>(x: &Ic<R>, unscaled: &Ic<R>) -> bool {
        let ok = |q: R, u: R| {
            (q == R::zero() && u == R::zero())
                || (q.is_finite() && q.abs() >= R::min_positive_value())
        };
        let values = |r: [[R; 2]; 3]| {
            let mut out: Vec<R> = r.iter().flatten().copied().collect();
            for (i, j) in [(0, 1), (0, 2), (1, 2)] {
                out.extend([r[j][0] - r[i][0], r[j][1] - r[i][1]]);
            }
            out
        };
        values(x.r)
            .into_iter()
            .zip(values(unscaled.r))
            .all(|(q, u)| ok(q, u))
    }

    /// Whether a state's canonical form is in the lower half, `λ̃_y < 0`.
    type Decide<R> = fn(&Ic<R>) -> bool;

    /// The half of `C`'s output: `λ̃_y < 0`, read off the output state at f64 (`√μ_λ·(y₂ − (m₀y₀ + m₁y₁)/M₀₁)`), which
    /// `C`'s own record, [`Canonical::lambda_t_y`], must agree with.
    fn lower_half<R: P>(c: &Canonical<R>) -> bool {
        let m: [f64; 3] = c.ic.m.map(Into::into);
        let y: [f64; 3] = c.ic.r.map(|v| v[1].into());
        let m01 = m[0] + m[1];
        let lt = (m[2] * m01).sqrt() * (y[2] - (m[0] * y[0] + m[1] * y[1]) / m01);
        let recorded: f64 = c.lambda_t_y.into();
        assert_eq!(
            lt < 0.0,
            recorded < 0.0,
            "{}: C's recorded λ̃_y = {recorded:e} is not in its output's half, λ̃_y = {lt:e}",
            R::NAME
        );
        lt < 0.0
    }

    /// `decide` on every variant of 24 base states per ratio and `k`: the lower half exactly on the unreflected states,
    /// at every `k`; the numbers checked and found in the lower half.
    fn check_edge_range<R: P>(decide: Decide<R>) -> (usize, usize) {
        let mut rng = SplitMix::new(2207);
        let (mut n, mut lower) = (0, 0);
        for &j in R::RATIOS {
            for k in KS {
                for _ in 0..24 {
                    let x = base::<R>(&mut rng, j, k);
                    for &e in R::SCALES {
                        for q in 0..4 {
                            for flip in [false, true] {
                                let v = variant(&x, q, flip, e);
                                if !exact(&v, &variant(&x, q, flip, 0)) {
                                    continue;
                                }
                                let want = !flip;
                                let got = decide(&v);
                                assert_eq!(
                                got,
                                want,
                                "{}: λ̃_y = {}{k}·δ_λ, inner pair 2^{j} of the outer distance, scaled by 2^{e}, {q} \
                                 quarter turns: the lower half must be {want} (C keeps λ̃_y's sign); state {v:?}",
                                R::NAME,
                                if flip { "+" } else { "−" }
                            );
                                n += 1;
                                lower += usize::from(got);
                            }
                        }
                    }
                }
            }
        }
        (n, lower)
    }

    #[test]
    fn edge_range() {
        let c = |x: &Ic<f32>| lower_half(&canonicalise(x));
        let (n32, m32) = check_edge_range::<f32>(c);
        let c = |x: &Ic<f64>| lower_half(&canonicalise(x));
        let (n64, m64) = check_edge_range::<f64>(c);
        // Every ratio meets scales on both sides of 1 where it stays normal, so each precision checks thousands.
        assert!(
            n32 > 5000 && n64 > 5000,
            "too few states in range: {n32} (f32), {n64} (f64)"
        );
        // The reflected and unreflected variants are in range together, so half of the states are in the lower half.
        assert!(
            2 * m32 == n32 && 2 * m64 == n64,
            "the lower half is not half the states: {m32} of {n32} (f32), {m64} of {n64} (f64)"
        );
        eprintln!(
        "edge_range: {n32} f32 states ({m32} lower) and {n64} f64 states ({m64} lower), λ̃_y = ∓k·δ_λ \
         with k = {KS:?}, inner pairs 2^{:?} (f32) and 2^{:?} (f64), scaled 2^{:?} (f32) and 2^{:?} (f64): C keeps \
         λ̃_y's sign at every k",
        <f32 as P>::RATIOS,
        <f64 as P>::RATIOS,
        <f32 as P>::SCALES,
        <f64 as P>::SCALES
    );
    }

    /// `C` with the removed mirror step left in: the half read after reflecting the output where `λ̃_y < −δ_λ`.
    #[cfg(feature = "controls")]
    fn mirror_left_in(x: &Ic<f32>) -> bool {
        let mut c = canonicalise(x);
        if f64::from(c.lambda_t_y) < -DELTA {
            c.ic.r = c.ic.r.map(|v| [v[0], -v[1]]);
            c.ic.p = c.ic.p.map(|v| [v[0], -v[1]]);
            c.lambda_t_y = -c.lambda_t_y;
        }
        lower_half(&c)
    }

    negative_control!(
    edge_range,
    "C with its mirror step left in puts a state past the old deadband in the upper half and must fail",
    // The first state past the edge, unreflected: the message names its k.
    expected = "f32: λ̃_y = −1.001·δ_λ",
    {
        check_edge_range::<f32>(mirror_left_in);
    }
);

    /// The half in plain floats, read off the input: `c < 0`, `c = ρ × (M₀₁r₂ − m₀r₀ − m₁r₁)`, whose sign is `λ̃_y`'s.
    #[cfg(feature = "controls")]
    fn plain(x: &Ic<f32>) -> bool {
        let (m, r) = (x.m, x.r);
        let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
        let m01 = m[0] + m[1];
        let big = |k: usize| m01 * r[2][k] - m[0] * r[0][k] - m[1] * r[1][k];
        let c = rho[0] * big(1) - rho[1] * big(0);
        c < 0.0
    }

    /// A second control: the plain-float half.
    #[cfg(feature = "controls")]
    mod edge_plain_floats {
        use super::*;

        negative_control!(
            edge_range,
            "the half read in plain f32 floats underflows on scaled states and must fail",
            expected = "f32: λ̃_y = −",
            {
                check_edge_range::<f32>(plain);
            }
        );
    }
}

/// Tests, written from the spec, not from the implementation: `C`'s step 0
/// (`kernel::canon::canonicalise`, `kernel::canon::scale_step`) and its notices (`kernel::encode::encode`), at f64 and
/// f32 on the CPU. The GPU-f32 side is `engine`'s GPU test.
///
/// Every expected value comes from a construction made here, not from the code's own arithmetic:
/// - **Exact-`I` states.** Two families whose `I_in` is a known float, every step of `Σmᵢ‖rᵢ − R_com‖²` exact in any
///   correct evaluation (powers of two, CoM exactly 0): masses `(¼, ¼, ½)` with `r₀ = (−d−f, −g−h)`,
///   `r₁ = (−d+f, −g+h)`, `r₂ = (d, g)`, so `I_in = d² + g² + f²/2 + h²/2`, which reaches `1 + τ_I` exactly and
///   `1 + τ_I + 2ε`; and masses `((1−μ)/2, (1−μ)/2, μ)` with `r₀ = (1, 0)`, `r₁ = (−1, 0)`, `r₂ = 0`, so
///   `I_in = 1 − μ` exactly, reaching `1 − τ_I` and `1 − τ_I − ε/2`.
/// - **Scaled states.** A generic state `x` and `s·x` (`r ← s·r`, `p ← p/√s`, `s` a power of ten, not of two), whose
///   canonical form is `C(x)`'s (the scale gauge's orbit: T1 holds for scalings everywhere).
/// - **Exact differences.** f32 inputs whose pair differences are subnormal, against their differences taken in f64,
///   where they are exact and normal.
///
/// The tests:
/// - `skip_on_canonical_decodes`: canonical-frame decodes of fuzzed `z`
///   leave step 0 skipped: `λ = 1` exactly, step 0's `r` and `p` bit for bit as they entered it, no `lookup_rescaled`,
///   and encode raises no notice at all; the measured `|I_in − 1|` is printed against `τ_I`.
/// - `tau_edge`: on the exact-`I` states, step 0 is skipped at `|I_in − 1| = τ_I`
///   exactly, on either side of 1, and inside it; it runs, raising `lookup_rescaled` with `λ = I_in^{−1/2}`, at
///   `1 + τ_I + 2ε` and `1 − τ_I − ε/2`, the state leaving `C` at `I = 1`; encode's `lookup_rescaled` agrees.
/// - `range`: states with the bodies apart at scales from below to above `I_in`'s float range
///   (f64 `1e-300` to `1e300`; f32 `1e-37` to `1e37`) leave `C` at `I = 1` to rounding, every output finite,
///   `lookup_rescaled` and no `lookup_clamped`, `λ = 1/(s√I₀)`, and the same canonical state as the unscaled input,
///   with `E_canon = √I_in·E_in` and `L_z,canon = L_z,in/I_in^{1/4}`.
/// - `coincident`: three coincident bodies, at the origin and off it, small and far,
///   with nonzero momenta: divisor 1, `λ = 1`, `p = 0`, `lookup_clamped`, `φ = +0` by its bits, no `lookup_rescaled`,
///   every output finite (no `1/0` formed); encode reports the coincident pair and no rescale.
/// - `subnormal_differences`: f32 states at coordinates near `1e-36` whose inner pair is a
///   subnormal apart: `ρ ≠ 0`, so no `lookup_clamped`; `φ` the exact difference's angle; the half `C` leaves the
///   state in, `λ̃_y`'s sign, the exact difference's, `C` taking no mirror; every output finite at `I = 1`.
///
/// **Tolerances** (a test's bound, not a constant of the system). `τ_I` is the register's, read as
/// `IeeeBits::TAU_I` (provisional until M2). `I = 1` after step 0: 8 eps (each `rᵢ/√I_in` rounded by a
/// few half-ulps, `I` of degree 2 in them). `λ`: 4 eps. The scaled state against the unscaled one: 32 eps on the state
/// (measured up to 8), whose input roundings differ by an ulp per coordinate, through the rotation's conditioning on
/// these states; 16 eps on `E` and `L_z` (measured up to 3.5). `φ`
/// against `atan2` of the exact difference: 4 eps. Each test prints its worst case.
///
/// **Domain** (pitfalls §10): `C` alone on states held fixed; no trajectory.
///
/// Each test has a registered negative control.
mod step_zero {
    use kernel::canon::{canonicalise, scale_step, Canonical, Scaled};
    use kernel::decode::{decode, Ic, Latent};
    use kernel::encode::encode;
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::payload::PayloadReal;
    use kernel::real::IeeeBits;
    use validation::decode_f32_eps::SplitMix;
    use validation::negative_control;

    /// δ_λ, the old mirror deadband's half-width (dd_decoder §3.3), which `C` no longer reads: the scale of the margin
    /// about the `x`-axis inside which a state's half is not asserted.
    const DELTA: f64 = 1e-12;

    /// A precision the shared source runs at.
    trait P: LinkReal + PayloadReal + IeeeBits + Into<f64> + std::fmt::Debug {
        /// The bits of `self`, widened.
        fn bits(self) -> u64;
    }
    impl P for f32 {
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
    }
    impl P for f64 {
        fn bits(self) -> u64 {
            self.to_bits()
        }
    }

    fn eps<R: P>() -> f64 {
        R::epsilon().into()
    }

    fn of<R: P>(v: f64) -> R {
        <R as spirv_std::num_traits::NumCast>::from(v).expect("finite")
    }

    fn narrow<R: P>(x: &Ic<f64>) -> Ic<R> {
        Ic {
            m: x.m.map(of),
            r: x.r.map(|v| v.map(of)),
            p: x.p.map(|v| v.map(of)),
        }
    }

    fn widen<R: P>(x: &Ic<R>) -> Ic<f64> {
        Ic {
            m: x.m.map(Into::into),
            r: x.r.map(|v| v.map(Into::into)),
            p: x.p.map(|v| v.map(Into::into)),
        }
    }

    /// `Σmᵢ‖rᵢ − R_com‖²`, in f64.
    fn inertia64(x: &Ic<f64>) -> f64 {
        let t: f64 = x.m.iter().sum();
        let c = [0, 1].map(|k| (0..3).map(|i| x.m[i] * x.r[i][k]).sum::<f64>() / t);
        (0..3)
            .map(|i| x.m[i] * ((x.r[i][0] - c[0]).powi(2) + (x.r[i][1] - c[1]).powi(2)))
            .sum()
    }

    /// `E = Σ‖pᵢ‖²/2mᵢ − Σ mᵢmⱼ/rᵢⱼ` (G = 1), in f64.
    fn energy(x: &Ic<f64>) -> f64 {
        let kin: f64 = (0..3)
            .map(|i| (x.p[i][0].powi(2) + x.p[i][1].powi(2)) / (2.0 * x.m[i]))
            .sum();
        let pot: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| {
                x.m[i] * x.m[j]
                    / ((x.r[i][0] - x.r[j][0]).powi(2) + (x.r[i][1] - x.r[j][1]).powi(2)).sqrt()
            })
            .sum();
        kin - pot
    }

    /// `L_z = Σ rᵢ × pᵢ`, in f64.
    fn lz(x: &Ic<f64>) -> f64 {
        (0..3)
            .map(|i| x.r[i][0] * x.p[i][1] - x.r[i][1] * x.p[i][0])
            .sum()
    }

    fn finite_state(x: &Ic<f64>) -> bool {
        x.r.iter()
            .chain(x.p.iter())
            .all(|v| v[0].is_finite() && v[1].is_finite())
    }

    /// Every output `C` returns is finite: `r`, `p`, `λ`, `φ`, `λ̃_y`.
    fn check_finite<R: P>(c: &Canonical<R>, at: &str) {
        let w = widen(&c.ic);
        let lam: f64 = c.lambda.into();
        let phi: f64 = c.phi.into();
        let lty: f64 = c.lambda_t_y.into();
        assert!(
            finite_state(&w) && lam.is_finite() && phi.is_finite() && lty.is_finite(),
            "{at}: an output is not finite: {w:?}, λ = {lam}, φ = {phi}, λ̃_y = {lty}"
        );
    }

    // ── skip_on_canonical_decodes ───────────────────────────────────────────────────────────────────────────

    /// Step 0 skipped on `x`: `λ = 1` exactly, no `lookup_rescaled`, and step 0's `r` and `p` bit for bit its inputs
    /// (the CoM-frame positions and the momenta as given).
    fn check_skipped<R: P>(x: &Ic<R>, step: &Scaled<R>, c: &Canonical<R>, at: &str) {
        let lam: f64 = c.lambda.into();
        let step_lam: f64 = step.lambda.into();
        assert!(
        lam == 1.0 && step_lam == 1.0 && !c.rescaled && !step.rescaled,
        "{at}: step 0 ran on a state within τ_I: λ = {lam} (step {step_lam}), lookup_rescaled = {}",
        c.rescaled
    );
        check_unchanged(x, step, at);
    }

    /// Step 0's `r` and `p` are bit for bit the CoM frame's positions and `x`'s momenta.
    fn check_unchanged<R: P>(x: &Ic<R>, step: &Scaled<R>, at: &str) {
        for i in 0..3 {
            for k in 0..2 {
                assert!(
                step.r[i][k].bits() == step.centred[i][k].bits()
                    && step.p[i][k].bits() == x.p[i][k].bits(),
                "{at}: step 0 changed the state it should have skipped: body {i}, axis {k}: r {:?} → {:?}, \
                 p {:?} → {:?}",
                step.centred[i][k],
                step.r[i][k],
                x.p[i][k],
                step.p[i][k]
            );
            }
        }
    }

    /// Encode's two notices on `x`: `(lookup_clamped, lookup_rescaled)`. A decode in the lower half, as these are for half the
    /// `z_β` drawn, has nothing to report.
    fn notices<R: P>(x: &Ic<R>) -> (bool, bool) {
        let e = encode::<Defaults, R>(x);
        (e.report.lookup_clamped(), e.report.lookup_rescaled())
    }

    fn canonical_decodes<R: P>(n: usize, seed: u64) -> Vec<Ic<R>> {
        let mut rng = SplitMix::new(seed);
        (0..n)
            .map(|j| {
                // Every eighth draw takes some controls far out, toward saturation.
                let span = if j % 8 == 0 { 40.0 } else { 4.0 };
                let z = [0; 8].map(|_| of::<R>(f64::from(rng.uniform(-span, span))));
                decode::<Defaults, R>(&Latent::new(z)).ic
            })
            .collect()
    }

    fn skip_at<R: P>(n: usize) -> f64 {
        let tau: f64 = R::TAU_I.into();
        let mut worst = 0.0f64;
        for (j, x) in canonical_decodes::<R>(n, 0x4747).iter().enumerate() {
            let at = format!("decode {j}");
            let c = canonicalise(x);
            check_skipped(x, &scale_step(x), &c, &at);
            let i_in: f64 = c.i_in.into();
            worst = worst.max((i_in - 1.0).abs() / eps::<R>());
            assert!(
                (i_in - 1.0).abs() <= tau,
                "{at}: |I_in − 1| = {}",
                (i_in - 1.0).abs()
            );
            // An interior decode raises no notice at all; a saturated one may raise a control's `lookup_clamped`
            // (inverse-encode Part 3), never `lookup_rescaled`.
            let got = notices(x);
            let want = if j % 8 == 0 {
                (got.0, false)
            } else {
                (false, false)
            };
            assert_eq!(
                got, want,
                "{at}: a canonical input raised a notice (lookup_clamped, lookup_rescaled)"
            );
        }
        worst
    }

    #[test]
    fn skip_on_canonical_decodes() {
        let w64 = skip_at::<f64>(4000);
        let w32 = skip_at::<f32>(4000);
        let t64: f64 = f64::TAU_I / f64::EPSILON;
        let t32: f64 = f64::from(f32::TAU_I / f32::EPSILON);
        println!(
        "skip_on_canonical_decodes: 4000 decodes each, worst |I_in − 1| = {w64} eps (f64, τ_I = {t64} eps), \
         {w32} eps (f32, τ_I = {t32} eps); every one skipped bit for bit, no notice"
    );
    }

    negative_control!(
    skip_on_canonical_decodes,
    "a step 0 that always runs (step 0's map, r/√I_in and I_in^{1/4}·p, applied to the CoM frame) changes a \
     canonical decode, so the bit-for-bit check must fail on it",
    expected = "step 0 changed the state it should have skipped",
    {
        for x in canonical_decodes::<f32>(64, 0x4747) {
            let step = scale_step(&x);
            let (r, p, _) = kernel::canon::similarity(step.centred, x.p, step.i_in);
            let always = Scaled { r, p, ..step };
            check_unchanged(&x, &always, "always run");
        }
    }
);

    // ── tau_edge ────────────────────────────────────────────────────────────────────────────────────────────

    /// `log₂ v` for `v` a power of two.
    fn log2_exact(v: f64) -> i32 {
        let e = v.log2().round() as i32;
        assert!(2f64.powi(e) == v, "{v} is not a power of two");
        e
    }

    /// The first family at `I_in = 1 + Σ 2^{eₖ}`, each `eₖ` given, at most one even and two odd: `d = 1`, an even `e` as
    /// `g = 2^{e/2}`, the odd ones as `f`, `h` with `f²/2 = 2^e`.
    fn above<R: P>(exps: &[i32]) -> Ic<R> {
        let (mut f, mut g, mut h) = (0.0f64, 0.0f64, 0.0f64);
        for &e in exps {
            if e % 2 == 0 {
                assert!(g == 0.0, "two even exponents");
                g = 2f64.powi(e / 2);
            } else if f == 0.0 {
                f = 2f64.powi((e + 1) / 2);
            } else {
                assert!(h == 0.0, "three odd exponents");
                h = 2f64.powi((e + 1) / 2);
            }
        }
        let x = Ic {
            m: [0.25, 0.25, 0.5],
            r: [[-1.0 - f, -g - h], [-1.0 + f, -g + h], [1.0, g]],
            p: [[0.3, -0.2], [-0.1, 0.4], [-0.1, -0.1]],
        };
        let n = narrow::<R>(&x);
        assert!(
            widen(&n).r == x.r,
            "the construction is not exact at this precision"
        );
        n
    }

    /// The second family at `I_in = 1 − μ`.
    fn below<R: P>(mu: f64) -> Ic<R> {
        let x = Ic {
            m: [(1.0 - mu) / 2.0, (1.0 - mu) / 2.0, mu],
            r: [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]],
            p: [[0.3, -0.2], [-0.1, 0.4], [-0.2, -0.2]],
        };
        let n = narrow::<R>(&x);
        assert!(
            widen(&n).m == x.m,
            "the construction is not exact at this precision"
        );
        n
    }

    /// The edge states, each with its exact `I_in` and whether step 0 runs (skipped iff `|I_in − 1| ≤ τ_I`).
    fn edge_states<R: P>() -> Vec<(&'static str, Ic<R>, f64, bool)> {
        let tau: f64 = R::TAU_I.into();
        let e = eps::<R>();
        let t = log2_exact(tau);
        let k = log2_exact(e);
        // The least term of the other parity from τ's, at least ε: 2ε where ε's exponent has τ's parity, else ε.
        let extra = if (t - k) % 2 == 0 { k + 1 } else { k };
        vec![
            ("I = 1 exactly", above::<R>(&[]), 1.0, false),
            (
                "I = 1 + τ_I/2",
                above::<R>(&[t - 1]),
                1.0 + tau / 2.0,
                false,
            ),
            ("I = 1 + τ_I", above::<R>(&[t]), 1.0 + tau, false),
            (
                "I just above 1 + τ_I",
                above::<R>(&[t, extra]),
                1.0 + tau + 2f64.powi(extra),
                true,
            ),
            ("I = 1 + 4τ_I", above::<R>(&[t + 2]), 1.0 + 4.0 * tau, true),
            (
                "I = 1 − τ_I/2",
                below::<R>(tau / 2.0),
                1.0 - tau / 2.0,
                false,
            ),
            ("I = 1 − τ_I", below::<R>(tau), 1.0 - tau, false),
            (
                "I just below 1 − τ_I",
                below::<R>(tau + e / 2.0),
                1.0 - tau - e / 2.0,
                true,
            ),
            ("I = 1 − 2τ_I", below::<R>(2.0 * tau), 1.0 - 2.0 * tau, true),
        ]
    }

    /// Step 0 on one edge state: skipped (bit for bit) or run (`λ = I_in^{−1/2}`, the state at `I = 1`), with
    /// `lookup_rescaled` and encode's notice to match.
    fn check_edge<R: P>(name: &str, x: &Ic<R>, i_exact: f64, runs: bool) -> f64 {
        let at = format!("{} {name}", std::any::type_name::<R>());
        let c = canonicalise(x);
        let step = scale_step(x);
        let i_in: f64 = c.i_in.into();
        assert!(
            i_in == i_exact,
            "{at}: I_in = {i_in}, the construction's is {i_exact}"
        );
        assert_eq!(
            (c.rescaled, step.rescaled),
            (runs, runs),
            "{at}: lookup_rescaled (C, step 0) is not {runs}"
        );
        assert_eq!(
            encode::<Defaults, R>(x).report.lookup_rescaled(),
            runs,
            "{at}: encode's lookup_rescaled is not {runs}"
        );
        check_finite(&c, &at);
        if !runs {
            check_skipped(x, &step, &c, &at);
            return 0.0;
        }
        let lam: f64 = c.lambda.into();
        // `I_in^{−1/2}` to well below an f64 eps: `1 + δ` with `|δ| ≤ 2^{−17}`, so the series' next term is under `2^{−68}`.
        let d = i_exact - 1.0;
        let want = 1.0 - d / 2.0 + 3.0 * d * d / 8.0 - 5.0 * d * d * d / 16.0;
        let lam_err = (lam - want).abs() / (want * eps::<R>());
        assert!(
            lam_err <= 4.0,
            "{at}: λ = {lam}, not I_in^(−1/2) = {want} ({lam_err} eps)"
        );
        let i_err = (inertia64(&widen(&c.ic)) - 1.0).abs() / eps::<R>();
        assert!(i_err <= 8.0, "{at}: I after C is 1 to {i_err} eps");
        lam_err.max(i_err)
    }

    #[test]
    fn tau_edge() {
        let mut worst = 0.0f64;
        for (name, x, i, runs) in edge_states::<f64>() {
            worst = worst.max(check_edge(name, &x, i, runs));
        }
        for (name, x, i, runs) in edge_states::<f32>() {
            worst = worst.max(check_edge(name, &x, i, runs));
        }
        println!(
        "tau_edge: 9 exact-I states at each precision, skipped at |I_in − 1| ≤ τ_I and run just outside; \
         worst λ or I error where run {worst} eps"
    );
    }

    negative_control!(
    tau_edge,
    "the state at I_in = 1 + τ_I exactly, expected to run (a strict skip, |I_in − 1| < τ_I), must fail the check",
    expected = "lookup_rescaled (C, step 0) is not true",
    {
        let (name, x, i, _) = edge_states::<f32>().swap_remove(2);
        check_edge(name, &x, i, true);
    }
);

    mod edge_below {
        use super::*;
        negative_control!(
        tau_edge,
        "the state just below 1 − τ_I, expected skipped (a skip one half-ulp wider), must fail the check",
        expected = "lookup_rescaled (C, step 0) is not false",
        {
            let (name, x, i, _) = edge_states::<f64>().swap_remove(7);
            check_edge(name, &x, i, false);
        }
    );
    }

    // ── range ───────────────────────────────────────────────────────────────────────────────────────────────

    /// A generic state, masses each ≥ 0.2 before normalising, the bodies at least 0.3 apart, off the origin, moving.
    fn generic(rng: &mut SplitMix) -> Ic<f64> {
        loop {
            let w = [0; 3].map(|_| f64::from(rng.uniform(0.2, 1.2)));
            let t: f64 = w.iter().sum();
            let a = [0; 2].map(|_| f64::from(rng.uniform(-1.0, 1.0)));
            let r = [0; 3].map(|_| {
                [
                    f64::from(rng.uniform(-1.0, 1.0)) + a[0],
                    f64::from(rng.uniform(-1.0, 1.0)) + a[1],
                ]
            });
            let apart = [(0, 1), (0, 2), (1, 2)].iter().all(|&(i, j)| {
                ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt() >= 0.3
            });
            // Off the canonical frame's x-axis by far, on either side, so no state's half hangs on rounding.
            let c = (r[1][0] - r[0][0]) * (r[2][1] - r[0][1])
                - (r[1][1] - r[0][1]) * (r[2][0] - r[0][0]);
            if apart && c.abs() > 0.05 {
                return Ic {
                    m: w.map(|v| v / t),
                    r,
                    p: [0; 3].map(|_| {
                        [
                            f64::from(rng.uniform(-0.5, 0.5)),
                            f64::from(rng.uniform(-0.5, 0.5)),
                        ]
                    }),
                };
            }
        }
    }

    /// `x` in its rest frame: `rᵢ − R_com`, `pᵢ − mᵢP/M`.
    fn rest(x: &Ic<f64>) -> Ic<f64> {
        let t: f64 = x.m.iter().sum();
        let c = [0, 1].map(|k| (0..3).map(|i| x.m[i] * x.r[i][k]).sum::<f64>() / t);
        let q = [0, 1].map(|k| (0..3).map(|i| x.p[i][k]).sum::<f64>());
        Ic {
            m: x.m,
            r: x.r.map(|v| [v[0] - c[0], v[1] - c[1]]),
            p: [0, 1, 2].map(|i| [x.p[i][0] - x.m[i] * q[0] / t, x.p[i][1] - x.m[i] * q[1] / t]),
        }
    }

    /// `x` scaled by `s`: `r ← s·r`, `p ← p/√s`.
    fn scaled(x: &Ic<f64>, s: f64) -> Ic<f64> {
        Ic {
            m: x.m,
            r: x.r.map(|v| v.map(|c| c * s)),
            p: x.p.map(|v| v.map(|c| c / s.sqrt())),
        }
    }

    /// The largest component gap between two states, in eps.
    fn gap(a: &Ic<f64>, b: &Ic<f64>, e: f64) -> f64 {
        a.r.iter()
            .chain(a.p.iter())
            .zip(b.r.iter().chain(b.p.iter()))
            .map(|(u, v)| (u[0] - v[0]).abs().max((u[1] - v[1]).abs()))
            .fold(0.0, f64::max)
            / e
    }

    /// `C` on `x` scaled by `s`, against `C(x)` at the same precision and the scale gauge's table. The worst, in eps.
    fn check_scaled<R: P>(x: &Ic<f64>, s: f64, c: &Canonical<R>, at: &str) -> [f64; 3] {
        let e = eps::<R>();
        check_finite(c, at);
        let i0 = inertia64(&widen(&narrow::<R>(x)));
        assert!(
            c.rescaled && !c.clamped,
            "{at}: (lookup_rescaled, lookup_clamped) = ({}, {}), not (true, false)",
            c.rescaled,
            c.clamped
        );
        let out = widen(&c.ic);
        let i_err = (inertia64(&out) - 1.0).abs() / e;
        assert!(i_err <= 8.0, "{at}: I after C is 1 to {i_err} eps");
        let lam: f64 = c.lambda.into();
        let want = 1.0 / (s * i0.sqrt());
        let lam_err = (lam - want).abs() / (want * e);
        assert!(
            lam_err <= 4.0,
            "{at}: λ = {lam}, not 1/(s√I₀) = {want} ({lam_err} eps)"
        );
        let base = canonicalise(&narrow::<R>(x));
        let state = gap(&widen(&base.ic), &out, e);
        assert!(state <= 32.0, "{at}: C(s·x) is {state} eps from C(x)");
        // E_canon = √I_in·E_in and L_z,canon = L_z,in/I_in^{1/4}: with I_in = s²I₀, E_in = E₀/s, L_z,in = L₀/√s.
        // In the input's rest frame (CoM at the origin, `Σp = 0`), where steps 1a and 1b leave `E` and `L_z` alone.
        let x0 = rest(&widen(&narrow::<R>(x)));
        // `L_z` keeps its sign on either half: `C` takes no mirror, so nothing reverses it. The half itself is the
        // input's: `λ̃_y`'s sign is that of `ρ × (r₂ − r₀)`, which [`generic`] keeps past 0.05 in magnitude, at every
        // scale.
        let cross = (x.r[1][0] - x.r[0][0]) * (x.r[2][1] - x.r[0][1])
            - (x.r[1][1] - x.r[0][1]) * (x.r[2][0] - x.r[0][0]);
        let lty: f64 = c.lambda_t_y.into();
        assert_eq!(
            lty < 0.0,
            cross < 0.0,
            "{at}: C changed the state's half: λ̃_y = {lty:e} for ρ × (r₂ − r₀) = {cross:e}"
        );
        let (e_want, l_want) = (i0.sqrt() * energy(&x0), lz(&x0) / i0.sqrt().sqrt());
        let e_err = (energy(&out) - e_want).abs() / (e * e_want.abs().max(1.0));
        let l_err = (lz(&out) - l_want).abs() / (e * l_want.abs().max(1.0));
        assert!(
        e_err <= 16.0 && l_err <= 16.0,
        "{at}: E_canon {} against √I_in·E_in {e_want} ({e_err} eps), L_z {} against {l_want} ({l_err} eps)",
        energy(&out),
        lz(&out)
    );
        [i_err.max(lam_err), state, e_err.max(l_err)]
    }

    /// Scales per precision, past `I_in`'s float range at either end (the underflow and overflow states: f64 below about
    /// `1e-162` and above about `1e154`, f32 below about `4e-23` and above about `1e19`).
    const SCALES_F64: [f64; 7] = [1e-300, 1e-200, 1e-170, 1e-3, 1e160, 1e200, 1e300];
    const SCALES_F32: [f64; 7] = [1e-37, 1e-30, 1e-25, 3e-23, 3e19, 1e30, 1e37];

    fn range_at<R: P>(scales: &[f64], seed: u64) -> [f64; 3] {
        let mut rng = SplitMix::new(seed);
        let mut worst = [0.0f64; 3];
        for j in 0..200 {
            let x = generic(&mut rng);
            for &s in scales {
                let at = format!("{} state {j} at s = {s:e}", std::any::type_name::<R>());
                let xs = narrow::<R>(&scaled(&x, s));
                let w = check_scaled(&x, s, &canonicalise(&xs), &at);
                for k in 0..3 {
                    worst[k] = worst[k].max(w[k]);
                }
            }
        }
        worst
    }

    #[test]
    fn range() {
        let w64 = range_at::<f64>(&SCALES_F64, 11);
        let w32 = range_at::<f32>(&SCALES_F32, 12);
        println!(
        "range: 200 states at scales {SCALES_F64:?} (f64) and {SCALES_F32:?} (f32): every output finite, \
         lookup_rescaled, I = 1, C(s·x) = C(x); worst (I or λ, the state, E or L_z) {w64:?} eps (f64), {w32:?} eps (f32)"
    );
    }

    /// A one-step float rescale, the superseded form: `I_in` as one float `Σmᵢ‖cᵢ‖²`, then `r/√I_in` and `I_in^{1/4}·p`,
    /// on step 0's own CoM frame.
    #[cfg(feature = "controls")]
    fn one_step<R: P>(x: &Ic<R>) -> Canonical<R> {
        let step = scale_step(x);
        let c = step.centred;
        let mut i = R::zero();
        for (m, v) in x.m.iter().zip(c.iter()) {
            i = i + *m * (v[0] * v[0] + v[1] * v[1]);
        }
        let (r, p, lambda) = kernel::canon::similarity(c, x.p, i);
        Canonical {
            ic: Ic { m: x.m, r, p },
            lambda,
            rescaled: true,
            ..canonicalise(x)
        }
    }

    negative_control!(
    range,
    "a one-step float rescale at f64 coordinates near 1e-300 underflows I_in, so the state does not reach I = 1 and \
     the check must fail",
    expected = "I after C is 1 to",
    {
        let x = generic(&mut SplitMix::new(11));
        let xs = narrow::<f64>(&scaled(&x, 1e-300));
        check_scaled(&x, 1e-300, &one_step(&xs), "one step, underflow");
    }
);

    mod range_overflow {
        use super::*;
        negative_control!(
        range,
        "a one-step float rescale at f32 coordinates near 1e37 overflows I_in, so an output is not finite and the \
         check must fail",
        expected = "an output is not finite",
        {
            let x = generic(&mut SplitMix::new(12));
            let xs = narrow::<f32>(&scaled(&x, 1e37));
            check_scaled(&x, 1e37, &one_step(&xs), "one step, overflow");
        }
    );
    }

    // ── coincident ──────────────────────────────────────────────────────────────────────────────────────────

    /// Three coincident bodies at `q`, with nonzero momenta summing to 0.
    fn coincident<R: P>(q: [f64; 2]) -> Ic<R> {
        narrow(&Ic {
            m: [0.25, 0.375, 0.375],
            r: [q, q, q],
            p: [[0.5, -0.25], [-0.25, 0.75], [-0.25, -0.5]],
        })
    }

    const POINTS: [[f64; 2]; 6] = [
        [0.0, 0.0],
        [0.3, -0.7],
        [-1.0e-20, 3.0e-21],
        [1.0e18, -2.5e17],
        [0.1, 0.2],
        [-7.0, 1.0e-3],
    ];

    /// The coincident select: divisor 1 (no `1/0`, every output finite), `λ = 1`, `p = 0`, `lookup_clamped`, `φ = +0`,
    /// and no `lookup_rescaled` (step 0 did not run); encode reports the coincident pair and no rescale.
    fn check_coincident<R: P>(x: &Ic<R>, c: &Canonical<R>, at: &str) {
        check_finite(c, at);
        let lam: f64 = c.lambda.into();
        let phi: f64 = c.phi.into();
        assert!(lam == 1.0, "{at}: λ = {lam}, not 1");
        assert!(
            phi.to_bits() == 0,
            "{at}: φ = {phi:e} (bits {:#x}), not +0",
            phi.to_bits()
        );
        assert!(c.clamped, "{at}: no lookup_clamped at ρ = 0");
        assert!(
            !c.rescaled,
            "{at}: lookup_rescaled raised for coincident bodies"
        );
        for (i, v) in widen(&c.ic).p.iter().enumerate() {
            assert!(v[0] == 0.0 && v[1] == 0.0, "{at}: p{i} = {v:?}, not 0");
        }
        let e = encode::<Defaults, R>(x);
        assert!(
            e.report.coincident && e.report.lookup_clamped() && !e.report.lookup_rescaled(),
            "{at}: encode's report {:?} is not the coincident one",
            e.report
        );
    }

    #[test]
    fn coincident_test() {
        for q in POINTS {
            let x = coincident::<f64>(q);
            check_coincident(&x, &canonicalise(&x), &format!("f64 at {q:?}"));
            let x = coincident::<f32>(q);
            check_coincident(&x, &canonicalise(&x), &format!("f32 at {q:?}"));
        }
    }

    negative_control!(
    coincident_test,
    "step 0's map with no select at I_in = 0 forms 1/0, so an output is not finite and the check must fail",
    expected = "an output is not finite",
    {
        let x = coincident::<f32>([0.0, 0.0]);
        let c = canonicalise(&x);
        let lambda = 1.0 / 0.0f32.sqrt();
        let r = c.ic.r.map(|v| v.map(|k| k * lambda));
        check_coincident(
            &x,
            &Canonical {
                ic: Ic { r, ..c.ic },
                lambda,
                ..c
            },
            "no select",
        );
    }
);

    // ── subnormal_differences ───────────────────────────────────────────────────────────────────────────────

    /// f32 states at coordinates near `1e-36`, the inner pair `1..=7` ulps apart on each axis (a subnormal difference:
    /// an f32 ulp there is `2^−143`), the third body about `1e-36` off, in any direction; momenta order 1.
    fn subnormal_states(n: usize, seed: u64) -> Vec<Ic<f32>> {
        let mut rng = SplitMix::new(seed);
        (0..n)
            .map(|_| {
                let base = [0; 2].map(|_| rng.uniform(0.8, 1.6) * 1e-36);
                let mut r1 = base;
                for v in r1.iter_mut() {
                    let k = 1 + (rng.next_u64() % 7);
                    let up = rng.next_u64().is_multiple_of(2);
                    for _ in 0..k {
                        *v = if up { v.next_up() } else { v.next_down() };
                    }
                }
                let r2 = [
                    base[0] + rng.uniform(-1.0, 1.0) * 1e-36,
                    base[1] + rng.uniform(-1.0, 1.0) * 1e-36,
                ];
                let w = [0; 3].map(|_| rng.uniform(0.2, 1.2));
                let t: f32 = w.iter().sum();
                Ic {
                    m: w.map(|v| v / t),
                    r: [base, r1, r2],
                    p: [0; 3].map(|_| [rng.uniform(-0.5, 0.5), rng.uniform(-0.5, 0.5)]),
                }
            })
            .collect()
    }

    /// `(ρ, λ̃_y)` of `x` from its pair differences taken in f64, where an f32 difference is exact and normal: `ρ = r₁ − r₀`,
    /// and `λ̃_y = √(m₂M₀₁)·(ρ̂ × Λ)/(M₀₁√I)`, `Λ = m₀(r₂ − r₀) + m₁(r₂ − r₁)`, `I = Σ_{i<j}mᵢmⱼ‖rⱼ − rᵢ‖²` (`Σm`
    /// normalised), the canonical frame's `λ̃_y` (dd_decoder §3.2), `ρ̂ = (1, 0)` at `ρ = 0`.
    fn exact_branch_inputs(x: &Ic<f32>) -> ([f64; 2], f64) {
        let w = widen(x);
        let t: f64 = w.m.iter().sum();
        let m = w.m.map(|v| v / t);
        let d = |i: usize, j: usize| [w.r[j][0] - w.r[i][0], w.r[j][1] - w.r[i][1]];
        let rho = d(0, 1);
        let lam = [0, 1].map(|k| m[0] * d(0, 2)[k] + m[1] * d(1, 2)[k]);
        let n2 = |v: [f64; 2]| v[0] * v[0] + v[1] * v[1];
        let i = m[0] * m[1] * n2(d(0, 1)) + m[0] * m[2] * n2(d(0, 2)) + m[1] * m[2] * n2(d(1, 2));
        let norm = n2(rho).sqrt();
        let hat = if norm == 0.0 {
            [1.0, 0.0]
        } else {
            [rho[0] / norm, rho[1] / norm]
        };
        let m01 = m[0] + m[1];
        let cross = hat[0] * lam[1] - hat[1] * lam[0];
        (rho, (m[2] * m01).sqrt() * cross / (m01 * i.sqrt()))
    }

    /// `C` on `x` against its exact branch inputs `(ρ, λ̃_y)`: `lookup_clamped` iff `ρ = 0`; `φ` within 4 eps of
    /// `atan2(ρ_y, ρ_x)`; the half kept, `C`'s recorded `λ̃_y` negative iff the exact `λ̃_y` is (only where `λ̃_y` is
    /// clear of 0 by `10⁻³·δ_λ`); every output finite at `I = 1`. The worst `φ` error, in f32 eps.
    fn check_exact_branches(c: &Canonical<f32>, exact: ([f64; 2], f64), at: &str) -> f64 {
        let (rho, lty) = exact;
        let pole = rho[0] == 0.0 && rho[1] == 0.0;
        assert_eq!(
            c.clamped, pole,
            "{at}: lookup_clamped is not ρ = 0, the exact ρ being {rho:?}"
        );
        check_finite(c, at);
        let i_err = (inertia64(&widen(&c.ic)) - 1.0).abs() / eps::<f32>();
        assert!(i_err <= 8.0, "{at}: I after C is 1 to {i_err} eps");
        let phi_want = if pole { 0.0 } else { rho[1].atan2(rho[0]) };
        let phi_err =
            (f64::from(c.phi) - phi_want).abs() / (eps::<f32>() * phi_want.abs().max(1.0));
        assert!(
            phi_err <= 4.0,
            "{at}: φ = {}, the exact ρ's is {phi_want} ({phi_err} eps)",
            c.phi
        );
        if lty.abs() > 1e-3 * DELTA {
            assert_eq!(
                c.lambda_t_y < 0.0,
                lty < 0.0,
                "{at}: C's λ̃_y = {:e} is not in the exact half, λ̃_y = {lty:e}",
                c.lambda_t_y
            );
        }
        phi_err
    }

    #[test]
    fn subnormal_differences() {
        let mut worst = 0.0f64;
        let (mut lower, mut pole) = (0, 0);
        let states = subnormal_states(4000, 0x5ab);
        for (j, x) in states.iter().enumerate() {
            let c = canonicalise(x);
            worst = worst.max(check_exact_branches(
                &c,
                exact_branch_inputs(x),
                &format!("state {j}"),
            ));
            lower += usize::from(c.lambda_t_y < 0.0);
        }
        // The same states with the inner pair made coincident: the guard's other side.
        for (j, x) in states.iter().take(400).enumerate() {
            let y = Ic {
                r: [x.r[0], x.r[0], x.r[2]],
                ..*x
            };
            let c = canonicalise(&y);
            check_exact_branches(&c, exact_branch_inputs(&y), &format!("coincident pair {j}"));
            pole += usize::from(c.clamped);
        }
        assert!(
            lower > 0 && lower < states.len(),
            "{lower} of {} states in the lower half, so one half was never reached",
            states.len()
        );
        println!(
        "subnormal_differences: 4000 f32 states with subnormal inner-pair differences ({lower} in the lower \
         half) and 400 with the pair coincident ({pole} clamped): the guard, φ and the half the exact differences'; \
         worst φ {worst} eps"
    );
    }

    negative_control!(
    subnormal_differences,
    "the inner pair's difference as a lone f32 subtraction flushed to zero reads ρ = 0, so the guard check must fail",
    expected = "lookup_clamped is not ρ = 0",
    {
        for x in subnormal_states(64, 0x5ab) {
            let flushed = |a: f32, b: f32| {
                let d = b - a;
                if d.is_subnormal() {
                    0.0
                } else {
                    d
                }
            };
            let rho = [
                flushed(x.r[0][0], x.r[1][0]),
                flushed(x.r[0][1], x.r[1][1]),
            ];
            let mut c = canonicalise(&x);
            c.clamped = rho[0] == 0.0 && rho[1] == 0.0;
            check_exact_branches(&c, exact_branch_inputs(&x), "flushed");
        }
    }
);

    /// A second control: `C` with the removed mirror step left in, the full state reflected where `λ̃_y < −δ_λ`.
    #[cfg(feature = "controls")]
    mod subnormal_mirror_left_in {
        use super::*;

        negative_control!(
        subnormal_differences,
        "C with its mirror step left in moves a lower-half state to the upper half and must fail",
        expected = "is not in the exact half",
        {
            for x in subnormal_states(64, 0x5ab) {
                let mut c = canonicalise(&x);
                if f64::from(c.lambda_t_y) < -DELTA {
                    c.ic.r = c.ic.r.map(|v| [v[0], -v[1]]);
                    c.ic.p = c.ic.p.map(|v| [v[0], -v[1]]);
                    c.lambda_t_y = -c.lambda_t_y;
                }
                check_exact_branches(&c, exact_branch_inputs(&x), "mirror left in");
            }
        }
    );
    }
}
