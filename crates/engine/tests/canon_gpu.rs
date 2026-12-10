//! Canonicalisation `C` on the GPU (`kernel::stage::canon`, `engine::decode_dispatch::canonicalise_gpu`; TASK-M2-07): the
//! kernel's f32 build, `target/spirv/kernel.wgsl`, dispatched natively, read back and checked against the same source on
//! the CPU at f64 and f32. CI runs this file in the `gpu-kernel` job, after `cargo xtask build-kernel`, and on Metal.
//! - `canonicaliser_mirror_tie`: states at `ρ = 0` whose steps 1a, 0, 1b and 2 are exact no-ops, so `λ̃_y` is exactly
//!   `±δ_λ`, its neighbours at each precision, `±2δ_λ` and `±0`: `C` takes no mirror (R-865), `λ̃_y` and `r₂` come out
//!   as rotated, the same output twice, on CPU-f64, CPU-f32 and GPU-f32; the test reads `λ̃_y`, not `λ_y`. Turned,
//!   translated and boosted ties take the same branches on CPU-f32 and GPU-f32, every one (REQ-DEC-017).
//! - `canonicaliser_seam_sweep`: the guard, step 0's coincidence select and its `τ_I` skip agree
//!   bit for bit between CPU-f32 and GPU-f32 on collinear f32 states at random angles, all at the `λ̃_y = 0` seam,
//!   some with `ρ = 0`; on states with `|I_in − 1|` at `τ_I` and one ulp either side of it, above 1 and below; on
//!   states with normal coordinates and subnormal pair differences; and on states with the bodies apart far below and
//!   above `I_in`'s float range, and coincident, where the GPU's output is finite and at `I = 1` (REQ-DEC-002,
//!   REQ-DEC-017, REQ-ENC-006, REQ-ENC-016).
//! - `canonicaliser_seam_sweep_beta`: the case of the encode's `β`, the signs of `λ̃_x` and `λ̃_y` that `C` decides on
//!   its input and records, equal bit for bit between CPU-f32 and GPU-f32 over collinear states in random gauge whose
//!   rotated `λ̃_y` is a rounding residue of either sign, subnormal residues included: the sweep's seam states and
//!   states whose terms of the decision are exact, where both backends must read the axis. Every other test's
//!   branches carry the case too (REQ-DEC-002).
//! - `canonicaliser_scale_invariance`: 2000 generic states and the free-fall plane's 2178 grid states scaled by powers of two from `2^−60` to `2^60` and by
//!   `1e-8` to `1e18`: GPU-f32 leaves `λ̃_y` on CPU-f32's side and the f64 one at every scale, and its notices at a
//!   power of two are those at `2⁰` (REQ-DEC-017).
//! - `canonicaliser_hierarchy`: hierarchical collinear states, the inner pair `10⁻³` to `10⁻⁸` of the outer distance,
//!   `λ̃_y` at `−δ_λ` and `−2δ_λ`: GPU-f32 takes CPU-f32's guard, skip and select, and on `+x` keeps `λ̃_y` negative,
//!   no mirror, where Metal flushes subnormals (REQ-DEC-017).
//! - `canonicaliser_hierarchy_edge`: states within 30 f32 steps of the retired deadband's edge, the inner pair `2^−12`
//!   to `2^−40` of the outer distance, on `+x` and turned: GPU-f32 takes CPU-f32's guard, skip and select on every
//!   one, and on `+x` keeps `λ̃_y` negative (REQ-DEC-017).
//! - `canonicaliser_canonicalise_order`: an off-CoM, boosted, scaled, rotated state, mirrored or not: `I` is the
//!   CoM-frame one, and the output is the canonical representative, mirrored where `Π` is taken (`C` has no mirror
//!   step, R-865), on both backends (REQ-ENC-015).
//! - `canonicaliser_coincident_inner_pair`: `ρ = 0` raises `lookup_clamped` with `φ = +0` and the identity rotation on
//!   CPU-f64 and GPU-f32, `ρ = (±0, ±0)` included; a `ρ` one step off 0 does not (REQ-ENC-016, R-13, R-437).
//! - `canonicaliser_phi_signed_zero`: `ρ_x = −0` exactly with `ρ_y ≠ 0`: `φ` is `±π/2` on `ρ_y`'s side on CPU-f64,
//!   CPU-f32 and GPU-f32, Metal's `atan2(y, −0)` sign kept out by `rotation_angle`'s select (pitfalls §11; REQ-ENC-016).
//! - `canonicaliser_noop_gpu`: dd_decoder §5 test 5 on the GPU, `C` on the GPU's own canonical-frame decodes, saturated
//!   controls included, turns by 0 and moves nothing beyond rounding (REQ-DEC-018); and on 65 536
//!   more GPU decodes over a wider `z`, step 0 is skipped on every one, no `lookup_rescaled`, `λ = 1`, their measured
//!   `|I_in − 1|` printed (REQ-ENC-014, REQ-ENC-035's evidence on the GPU).
//!
//! **Domain** (pitfalls §10): `C` alone, on states held fixed; no trajectory. **PIT-10:** the cross-backend branch claim
//! is for identical inputs. The backends' recorded `λ̃_y` and `φ` can differ in their last bits (WGSL's `√`, `/` and
//! `atan2` are not correctly rounded); the branches are decided before them (`kernel::canon`'s note) and do not.

use std::path::{Path, PathBuf};

use engine::contract::fast_math::FastMath;
use engine::decode_dispatch::{canonicalise_gpu, DecodeStage};
#[cfg(feature = "controls")]
use kernel::canon::LambdaSigns;
use kernel::canon::{canonicalise, inertia, Canonical};
use kernel::chart::Latent;
use kernel::decode::{decode, Ic};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::{Defaults, LinkReal};
use kernel::real::IeeeBits;
use kernel::stage::decode::{DecodeMode, LatentDefaults};
use validation::decode_f32_eps::{interior, Batch, Fuzz, SplitMix};
use validation::gpu::GpuHarness;
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The WGSL `cargo xtask build-kernel` wrote.
fn wgsl() -> String {
    std::fs::read_to_string(root().join("target/spirv/kernel.wgsl"))
        .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
}

fn harness() -> GpuHarness {
    GpuHarness::new().expect("a GPU device")
}

/// The GPU's `C` of `ics`.
fn gpu(h: &GpuHarness, ics: &[Ic<f32>]) -> Vec<Canonical<f32>> {
    canonicalise_gpu(h.device(), h.queue(), &wgsl(), ics, FastMath::default())
        .expect("the canonicalise dispatch")
}

fn narrow(ic: &Ic<f64>) -> Ic<f32> {
    Ic {
        m: ic.m.map(|x| x as f32),
        r: ic.r.map(|v| v.map(|x| x as f32)),
        p: ic.p.map(|v| v.map(|x| x as f32)),
    }
}

fn widen(ic: &Ic<f32>) -> Ic<f64> {
    Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    }
}

fn norm(v: [f64; 2]) -> f64 {
    v[0].hypot(v[1])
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

/// `c` at f64, every field converted exactly.
fn widen_canonical(c: &Canonical<f32>) -> Canonical<f64> {
    Canonical {
        ic: widen(&c.ic),
        i_in: c.i_in.into(),
        lambda: c.lambda.into(),
        phi: c.phi.into(),
        lambda_t_y: c.lambda_t_y.into(),
        rescaled: c.rescaled,
        clamped: c.clamped,
        signs: c.signs,
    }
}

/// The bits of every word of `c`, notices included, so two outputs compare bit for bit.
fn bits(c: &Canonical<f32>) -> Vec<u32> {
    let ic = &c.ic;
    ic.m.iter()
        .chain(ic.r.as_flattened())
        .chain(ic.p.as_flattened())
        .chain(&[c.i_in, c.lambda, c.phi, c.lambda_t_y])
        .map(|x| x.to_bits())
        .chain([u32::from(c.rescaled), u32::from(c.clamped), c.signs.word()])
        .collect()
}

const EPS32: f64 = f32::EPSILON as f64;

// ── canonicaliser_mirror_tie (REQ-DEC-017) ──────────────────────────────────────────────────────────────────────

/// A tie state, masses `(¼, ¼, ½)`, `r₀ = r₁ = (−1, a)`, `r₂ = (1, −a)`, at rest: its CoM is exactly 0, `I = 1`
/// exactly, `ρ = 0`, so step 2 is the identity (`lookup_clamped`, `φ = 0`), `Λ = M₀₁r₂ − m₀r₀ − m₁r₁ = (1, −a)` and
/// `λ_y = Λ_y/M₀₁ = −2a`, so `λ̃_y = √(m₂M₀₁)·λ_y = ½·(−2a) = −a`, each exact: `C`'s recorded `λ̃_y` is the same word
/// on every backend.
fn tie<R: LinkReal + IeeeBits>(a: R) -> Ic<R> {
    let (q, h, z, one) = (
        R::from(0.25).unwrap(),
        R::from(0.5).unwrap(),
        R::zero(),
        R::one(),
    );
    Ic {
        m: [q, q, h],
        r: [[-one, a], [-one, a], [one, -a]],
        p: [[z; 2]; 3],
    }
}

/// The tie's companion off the pole, `r₀ = (−1, a)`, `r₁ = (1, a)`, `r₂ = (0, −a)`: `ρ = (2, 0)`, `I = ½` and
/// `λ̃_y = −√2·a`, near the deadband's edge, not on it, for the turned ties.
fn axis_tie(a: f64) -> Ic<f64> {
    Ic {
        m: [0.25, 0.25, 0.5],
        r: [[-1.0, a], [1.0, a], [0.0, -a]],
        p: [[0.0; 2]; 3],
    }
}

/// The tie's `a` values, so `λ̃_y = −a`: `±δ_λ`, one step either side of each, `±2δ_λ`, and `±0`, straddling the band
/// the retired mirror step read (R-865).
fn tie_cases<R: LinkReal>(up: fn(R) -> R, down: fn(R) -> R) -> Vec<R> {
    let d = R::DELTA_LAMBDA;
    let two = d + d;
    vec![
        d,
        up(d),
        down(d),
        two,
        -d,
        -up(d),
        -down(d),
        -two,
        R::zero(),
        -R::zero(),
    ]
}

/// The tie on one backend's outputs: for each case `a` and its `C`, the recorded `λ̃_y` is `−a` exactly (`λ̃_y`, not
/// `λ_y = −2a`), steps 0 and 2 were the identity, and no mirror was taken (R-865): `r₂ = (1, −a)` comes out as it went
/// in, so `λ̃_y`'s sign is the input's.
fn check_tie<R: LinkReal + Into<f64> + std::fmt::LowerExp>(
    cases: &[R],
    outs: &[Canonical<R>],
    backend: &str,
) {
    for (a, c) in cases.iter().zip(outs) {
        let at = format!("{backend}, λ̃_y = −({a:e})");
        assert_eq!(c.lambda, R::one(), "step 0 rescaled at {at}");
        assert!(c.phi == R::zero(), "step 2 turned by {:?} at {at}", c.phi);
        assert!(
            c.lambda_t_y == -*a,
            "the branch input is {:?}, not λ̃_y = {:?}, at {at}",
            c.lambda_t_y,
            -*a
        );
        // `r₂`'s `y` is `−a`, compared on the bits, so `a = ±0` reads its own sign: a mirror would give `a`.
        let bits = |x: R| Into::<f64>::into(x).to_bits();
        assert_eq!(
            bits(c.ic.r[2][1]),
            bits(-*a),
            "C mirrored r₂'s y at {at}: C has no mirror step"
        );
        assert!(c.clamped, "no lookup_clamped at {at}, where ρ = 0");
    }
}

/// The tie's states rotated by `θ`, translated and boosted: `λ̃_y` is now within rounding of `−a`, not exact.
fn turned(x: &Ic<f64>, theta: f64) -> Ic<f64> {
    let (s, c) = theta.sin_cos();
    let rot = |v: [f64; 2]| [c * v[0] - s * v[1], s * v[0] + c * v[1]];
    Ic {
        m: x.m,
        r: x.r.map(|v| {
            let v = rot(v);
            [v[0] + 0.75, v[1] - 1.25]
        }),
        p: [0, 1, 2].map(|i| {
            let v = rot(x.p[i]);
            [v[0] + 0.3 * x.m[i], v[1] - 0.2 * x.m[i]]
        }),
    }
}

#[test]
fn canonicaliser_mirror_tie() {
    let h = harness();
    // CPU-f64.
    let cases64 = tie_cases::<f64>(f64::next_up, f64::next_down);
    let outs64: Vec<Canonical<f64>> = cases64.iter().map(|a| canonicalise(&tie(*a))).collect();
    check_tie(&cases64, &outs64, "CPU-f64");
    for (a, c) in cases64.iter().zip(&outs64) {
        assert_eq!(
            canonicalise(&tie(*a)),
            *c,
            "CPU-f64 gave two results at a = {a:e}"
        );
    }
    // CPU-f32 and GPU-f32, on identical inputs.
    let cases32 = tie_cases::<f32>(f32::next_up, f32::next_down);
    let states: Vec<Ic<f32>> = cases32.iter().map(|a| tie(*a)).collect();
    let cpu32: Vec<Canonical<f32>> = states.iter().map(canonicalise).collect();
    check_tie(&cases32, &cpu32, "CPU-f32");
    let (first, second) = (gpu(&h, &states), gpu(&h, &states));
    check_tie(&cases32, &first, "GPU-f32");
    for (k, (g, c)) in first.iter().zip(&cpu32).enumerate() {
        assert_eq!(
            bits(g),
            bits(&second[k]),
            "GPU-f32 gave two results at case {k}"
        );
        assert_eq!(
            g.lambda_t_y.to_bits(),
            c.lambda_t_y.to_bits(),
            "GPU-f32 and CPU-f32 read different λ̃_y at case {k}"
        );
    }
    eprintln!(
        "canonicaliser_mirror_tie: {} exact ties per precision; δ_λ = {:e} (f64), {:e} (f32)",
        cases64.len(),
        f64::DELTA_LAMBDA,
        f32::DELTA_LAMBDA
    );
    // Turned, translated and boosted ties: λ̃_y within rounding of the deadband's edges. Each backend gives the same
    // output twice, and CPU-f32 and GPU-f32 take the same branch on every one, on identical inputs (PIT-10).
    let turns: Vec<Ic<f64>> = cases64
        .iter()
        .flat_map(|a| {
            [0.3, 1.9, -2.6]
                .into_iter()
                .flat_map(move |t| [turned(&tie(*a), t), turned(&axis_tie(*a / 2f64.sqrt()), t)])
        })
        .collect();
    let narrow_turns: Vec<Ic<f32>> = turns.iter().map(narrow).collect();
    let (first, second) = (gpu(&h, &narrow_turns), gpu(&h, &narrow_turns));
    let cpu_turns: Vec<Canonical<f32>> = narrow_turns.iter().map(canonicalise).collect();
    for (k, x) in turns.iter().enumerate() {
        assert_eq!(
            canonicalise(x),
            canonicalise(x),
            "CPU-f64 gave two results at turn {k}"
        );
        assert_eq!(
            bits(&first[k]),
            bits(&second[k]),
            "GPU-f32 gave two results at turn {k}"
        );
    }
    check_branches(&first, &cpu_turns, "turn");
    eprintln!(
        "canonicaliser_mirror_tie: {} turned ties, the same branches on CPU-f32 and GPU-f32",
        turns.len()
    );
}

/// The branches `C` took on one state: step 2's guard (`lookup_clamped`), and step 0's skip
/// (`lookup_rescaled` not raised) and its coincidence select (no `lookup_rescaled`, `λ = 1` and `p = 0`); `λ`'s bits
/// where step 0 did not run, so 1 exactly; and the decided signs of `λ̃`, the case the encode's `β` takes
/// (`LambdaSigns::word`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Branches {
    clamped: bool,
    rescaled: bool,
    select: bool,
    lambda: Option<u32>,
    signs: u32,
}

/// `c`'s [`Branches`].
fn branches(c: &Canonical<f32>) -> Branches {
    Branches {
        clamped: c.clamped,
        rescaled: c.rescaled,
        select: !c.rescaled && c.lambda == 1.0 && c.ic.p.as_flattened().iter().all(|q| *q == 0.0),
        lambda: (!c.rescaled).then_some(c.lambda.to_bits()),
        signs: c.signs.word(),
    }
}

/// The two sides' branches agree on every state, `a` (GPU-f32's) against `b` (CPU-f32's) on the same inputs.
fn check_forks(a: &[Branches], b: &[Branches], what: &str) {
    assert_eq!(a.len(), b.len());
    for (k, (g, c)) in a.iter().zip(b).enumerate() {
        for (name, x, y) in [
            ("lookup_clamped", g.clamped, c.clamped),
            ("lookup_rescaled", g.rescaled, c.rescaled),
            ("coincidence selects", g.select, c.select),
        ] {
            assert_eq!(
                x, y,
                "the backends' {name} differ at {what} {k}: GPU-f32 {g:?}, CPU-f32 {c:?}"
            );
        }
        assert_eq!(
            g.lambda, c.lambda,
            "the backends' λ differ where step 0 did not run, at {what} {k}"
        );
        assert_eq!(
            g.signs, c.signs,
            "the backends' β cases (the signs of λ̃) differ at {what} {k}: GPU-f32 {g:?}, CPU-f32 {c:?}"
        );
    }
}

/// The backends' branches agree on every state ([`check_forks`]), GPU-f32's `gpu` against CPU-f32's `cpu`, the same
/// inputs.
fn check_branches(gpu: &[Canonical<f32>], cpu: &[Canonical<f32>], what: &str) {
    let (a, b): (Vec<Branches>, Vec<Branches>) = (
        gpu.iter().map(branches).collect(),
        cpu.iter().map(branches).collect(),
    );
    check_forks(&a, &b, what);
}

/// The mirror step left in (R-865 retired it), for the controls: `c`'s state reflected where its recorded `λ̃_y` is
/// below `−δ_λ`, as step 3 did, the record as it was.
#[cfg(feature = "controls")]
fn mirror_left_in<R: LinkReal>(mut c: Canonical<R>) -> Canonical<R> {
    c.ic = kernel::canon::reflect(&c.ic, c.lambda_t_y < -R::DELTA_LAMBDA);
    c
}

/// `C`'s output on the lower side of the seam: `λ̃_y < 0` read off the output state itself, so a mirror shows.
fn below<R: LinkReal>(c: &Canonical<R>) -> bool {
    kernel::canon::lambda_t_y(c.ic.m, c.ic.r) < R::zero()
}

negative_control!(
    canonicaliser_mirror_tie,
    "C with the mirror step left in mirrors the ties below −δ_λ and must fail",
    expected = "C mirrored r₂'s y at CPU-f64",
    {
        let cases = tie_cases::<f64>(f64::next_up, f64::next_down);
        let outs: Vec<Canonical<f64>> = cases
            .iter()
            .map(|a| mirror_left_in(canonicalise(&tie(*a))))
            .collect();
        check_tie(&cases, &outs, "CPU-f64")
    }
);

// ── canonicaliser_seam_sweep (REQ-DEC-017, REQ-ENC-016) ─────────────────────────────────────────────────────────

/// The sweep's size.
const SWEEP: usize = 20_000;

/// Collinear f32 states through a random point at a random angle, so `λ̃_y` is 0 in the reals and its computed value is
/// rounding: the `λ̃_y = 0` seam, at random masses and momenta. Every eighth has `r₁ = r₀` bit for bit, `ρ = 0`.
fn seam_states() -> Vec<Ic<f32>> {
    let mut rng = SplitMix::new(41);
    (0..SWEEP)
        .map(|n| {
            let w = [0; 3].map(|_| f64::from(rng.uniform(0.2, 1.2)));
            let total: f64 = w.iter().sum();
            let theta = f64::from(rng.uniform(0.0, 1.0)) * std::f64::consts::TAU;
            let (sn, cs) = theta.sin_cos();
            let origin = [0; 2].map(|_| f64::from(rng.uniform(-0.5, 0.5)));
            let mut t = [0; 3].map(|_| f64::from(rng.uniform(-1.0, 1.0)));
            if n % 8 == 0 {
                t[1] = t[0];
            }
            Ic {
                m: w.map(|x| (x / total) as f32),
                r: t.map(|ti| [(origin[0] + ti * cs) as f32, (origin[1] + ti * sn) as f32]),
                p: [0; 3].map(|_| [rng.uniform(-0.5, 0.5), rng.uniform(-0.5, 0.5)]),
            }
        })
        .collect()
}

/// `n` f32 states whose step-0 `I_in`, as `C` forms it, is `target` exactly: generic states with their positions scaled
/// by `k`, `k` set from the f64 `I` and walked one f32 step at a time until `I_in` lands on `target`.
fn at_inertia(target: f64, n: usize, seed: u64) -> Vec<Ic<f32>> {
    let mut out = Vec::new();
    for base in generic_seeded(4000, seed) {
        if out.len() == n {
            break;
        }
        let base = narrow(&base);
        let wide = widen(&base);
        let com = [0, 1].map(|j| (0..3).map(|i| wide.m[i] * wide.r[i][j]).sum::<f64>());
        let i0: f64 = (0..3)
            .map(|i| {
                wide.m[i] * ((wide.r[i][0] - com[0]).powi(2) + (wide.r[i][1] - com[1]).powi(2))
            })
            .sum();
        let mut k = (target / i0).sqrt() as f32;
        for _ in 0..64 {
            let x = Ic {
                r: base.r.map(|v| v.map(|q| q * k)),
                ..base
            };
            let i = f64::from(kernel::canon::scale_step(&x).i_in);
            if i == target {
                out.push(x);
                break;
            }
            k = if i < target {
                k.next_up()
            } else {
                k.next_down()
            };
        }
    }
    assert_eq!(
        out.len(),
        n,
        "found {} f32 states at I_in = {target:e}, not {n}",
        out.len()
    );
    out
}

/// States at step 0's skip edge: `|I_in − 1|` at `τ_I` and one ulp of `I_in` either side of it, above 1 and below,
/// eight each.
fn tau_states() -> Vec<Ic<f32>> {
    let (e, tau) = (EPS32, f64::from(f32::TAU_I));
    [
        1.0 + tau - e,
        1.0 + tau,
        1.0 + tau + e,
        1.0 - tau + e / 2.0,
        1.0 - tau,
        1.0 - tau - e / 2.0,
    ]
    .into_iter()
    .enumerate()
    .flat_map(|(k, t)| at_inertia(t, 8, 90 + k as u64))
    .collect()
}

/// `x` moved `k` f32 steps away from 0 (toward `+∞` for positive `x`).
fn ulps(x: f32, k: u32) -> f32 {
    f32::from_bits(x.to_bits() + k)
}

/// f32 states with normal coordinates and subnormal pair differences: `r₀` near `1e-36`, the inner pair a few thousand
/// f32 steps apart (`2⁻¹⁴³` each there, so under `1.2e-38`, subnormal) in one component or both, or `1e-37` apart in
/// `x` and a subnormal in `y`, or coincident; the third body `1e-36` or so away, or itself a subnormal from `r₀`.
fn subnormal_states() -> Vec<Ic<f32>> {
    let mut rng = SplitMix::new(53);
    (0..2000)
        .map(|n| {
            let w = [0; 3].map(|_| f64::from(rng.uniform(0.2, 1.2)));
            let total: f64 = w.iter().sum();
            let r0 = [0; 2].map(|_| rng.uniform(0.5, 2.0) * 1e-36);
            let mut k = || rng.uniform(1.0, 4000.0) as u32;
            let (kx, ky) = (k(), k());
            let r1 = match n % 5 {
                0 => [ulps(r0[0], kx), r0[1]],
                1 => [r0[0], ulps(r0[1], ky)],
                2 => [ulps(r0[0], kx), ulps(r0[1], ky)],
                3 => [r0[0] + 1e-37, ulps(r0[1], ky)],
                _ => r0,
            };
            let r2 = if n % 7 == 0 {
                [ulps(r0[0], k()), ulps(r0[1], k())]
            } else {
                [0; 2].map(|j| r0[j] + rng.uniform(0.2, 1.5) * 1e-36)
            };
            Ic {
                m: w.map(|x| (x / total) as f32),
                r: [r0, r1, r2],
                p: [0; 3].map(|_| [rng.uniform(-0.5, 0.5), rng.uniform(-0.5, 0.5)]),
            }
        })
        .collect()
}

/// The far and coincident states: the bodies apart at `k` from `1e-37` to `1e37`, where an f32 `I_in` underflows or
/// overflows (`1e-19` and below where a GPU flushes subnormals); and the three bodies coincident at the origin and off
/// it. Each with momenta.
fn range_states() -> Vec<Ic<f32>> {
    let p = [[0.1, 0.0], [-0.3, 0.2], [0.1, -0.1]];
    let m = [0.25, 0.25, 0.5];
    let far = [1e-37f32, 1e-30, 1e-25, 1e-20, 1e19, 1e20, 1e30, 1e37].map(|k| Ic {
        m,
        r: [[-k, 0.0], [k, 0.0], [0.0, k]],
        p,
    });
    let coincident = [[0.0f32, 0.0], [0.3, -1.7], [-2.5e-3, 7.0], [1e-36, 3e-36]].map(|point| Ic {
        m: [0.2, 0.3, 0.5],
        r: [point; 3],
        p,
    });
    far.into_iter().chain(coincident).collect()
}

/// The sweep's inputs: the seam states, then the `τ_I`, subnormal-difference and range states, with where each part
/// begins.
fn sweep_states() -> (Vec<Ic<f32>>, [usize; 4]) {
    let mut states = seam_states();
    let mut starts = [0; 4];
    for (k, part) in [tau_states(), subnormal_states(), range_states()]
        .into_iter()
        .enumerate()
    {
        starts[k] = states.len();
        states.extend(part);
    }
    starts[3] = states.len();
    (states, starts)
}

#[test]
fn canonicaliser_seam_sweep() {
    let h = harness();
    let (states, [tau, sub, range, end]) = sweep_states();
    let g = gpu(&h, &states);
    let c: Vec<Canonical<f32>> = states.iter().map(canonicalise).collect();
    check_branches(&g, &c, "seam state");
    let seam = &c[..SWEEP];
    let lower = seam.iter().filter(|x| x.lambda_t_y < 0.0).count();
    let clamped = seam.iter().filter(|x| x.clamped).count();
    let lambda_bits = g
        .iter()
        .zip(&c)
        .filter(|(a, b)| a.lambda_t_y.to_bits() != b.lambda_t_y.to_bits())
        .count();
    let phi_bits = g
        .iter()
        .zip(&c)
        .filter(|(a, b)| a.phi.to_bits() != b.phi.to_bits())
        .count();
    assert!(
        lower > 0 && lower < SWEEP,
        "the sweep reached one side of the seam only ({lower} of {SWEEP} with λ̃_y < 0)"
    );
    assert!(clamped >= SWEEP / 8, "only {clamped} states at ρ = 0");
    // The skip's edge: both sides reached.
    let runs = c[tau..sub].iter().filter(|x| x.rescaled).count();
    assert!(
        runs == (sub - tau) / 3,
        "{runs} of {} τ_I states ran step 0, not the third one ulp outside τ_I",
        sub - tau
    );
    // Subnormal differences: the lone f32 subtraction is subnormal on some, and C's guard reads the exact ρ.
    let subnormal = states[sub..range]
        .iter()
        .filter(|x| {
            let d = x.r[1][0] - x.r[0][0];
            d != 0.0 && d.abs() < f32::MIN_POSITIVE
        })
        .count();
    let guard = c[sub..range].iter().filter(|x| x.clamped).count();
    assert!(
        subnormal > 0 && guard == (range - sub) / 5,
        "subnormal-difference states: {subnormal} with a subnormal ρ_x, {guard} at ρ = 0, not {}",
        (range - sub) / 5
    );
    // The far and coincident states: the GPU's output finite, at I = 1 where the bodies are apart.
    for (k, out) in g[range..end].iter().enumerate() {
        let ic = widen(&out.ic);
        assert!(
            ic.r.iter().chain(&ic.p).flatten().all(|v| v.is_finite()) && out.lambda.is_finite(),
            "GPU-f32 formed a non-finite value at range state {k}: {out:?}"
        );
        if out.rescaled {
            let i = inertia(ic.m, ic.r);
            assert!(
                (i - 1.0).abs() <= 16.0 * EPS32,
                "GPU-f32 left I = {i} at range state {k}"
            );
        }
    }
    let selects = c[range..end].iter().filter(|x| branches(x).select).count();
    eprintln!(
        "canonicaliser_seam_sweep: {SWEEP} seam states ({lower} with λ̃_y < 0, {clamped} at ρ = 0), {} at the τ_I \
         edge ({runs} run), {} with subnormal pair differences ({subnormal} with a subnormal ρ_x, {guard} at ρ = 0), {} \
         far or coincident ({selects} coincidence selects): the same guard, skip and select on CPU-f32 and GPU-f32; \
         the recorded λ̃_y differs in {lambda_bits} and φ in {phi_bits} (not branched on)",
        sub - tau,
        range - sub,
        end - range
    );
}

/// The superseded forms of `C`'s branch inputs on `x` (R-547 replaces them): the CoM and `I_in` as explicit `fma`s,
/// `fma(m₂, x₂, fma(m₁, x₁, m₀x₀))` and `fma(m₂, ‖c₂‖², fma(m₁, ‖c₁‖², m₀‖c₀‖²))` with `‖c‖² = fma(c_x, c_x, c_y²)`;
/// the pair differences as lone f32 subtractions; and the select on `I_in = 0`. Each `fma` is fused or, as CI's lavapipe evaluates it, a rounded product and an add (`fused`), and
/// every result is flushed to zero where subnormal or not (`flush`), as Metal does.
#[cfg(feature = "controls")]
fn superseded(x: &Ic<f32>, fused: bool, flush_subnormals: bool) -> Branches {
    let f = |q: f32| if flush_subnormals { flush(q) } else { q };
    let mad = |a: f32, b: f32, c: f32| {
        if fused {
            f(a.mul_add(b, c))
        } else {
            f(f(a * b) + c)
        }
    };
    let (m, r) = (x.m, x.r);
    let com = [0, 1].map(|k| mad(m[2], r[2][k], mad(m[1], r[1][k], f(m[0] * r[0][k]))));
    let c = r.map(|v| [f(v[0] - com[0]), f(v[1] - com[1])]);
    let n2 = |v: [f32; 2]| mad(v[0], v[0], f(v[1] * v[1]));
    let i = mad(m[2], n2(c[2]), mad(m[1], n2(c[1]), f(m[0] * n2(c[0]))));
    let diff = |a: [f32; 2], b: [f32; 2]| [f(b[0] - a[0]), f(b[1] - a[1])];
    let rho = diff(r[0], r[1]);
    let select = i == 0.0;
    let rescaled = !select && (i - 1.0).abs() > f32::TAU_I;
    Branches {
        clamped: rho[0] == 0.0 && rho[1] == 0.0,
        rescaled,
        select,
        lambda: None,
        // The kernel's own decision, the same on both arms: this control is of the forks above. The superseded form
        // of the signs has its own, `canonicaliser_seam_sweep_beta`'s.
        signs: kernel::canon::lambda_signs(m, r).word(),
    }
}

/// The superseded form of the signs of `λ̃` (to TASK-M2-57's physics review the encode's `β` compared these floats
/// with 0): the rotated `λ̃ = (λ̃_x, λ̃_y)`, step 2's `R(−φ)` on step 0's output and `kernel::canon::lambda_t_axis`'s
/// arithmetic, each `fma` fused or a rounded product and an add (`fused`), every result flushed to zero where
/// subnormal or not (`flush_subnormals`). Step 0's output and the turn are the kernel's own, the same on both arms.
/// Fused and unflushed, its `λ̃_y` is `C`'s recorded one, bit for bit.
#[cfg(feature = "controls")]
fn plain_lambda_t(x: &Ic<f32>, fused: bool, flush_subnormals: bool) -> [f32; 2] {
    let f = |q: f32| if flush_subnormals { flush(q) } else { q };
    let mad = |a: f32, b: f32, c: f32| {
        if fused {
            f(a.mul_add(b, c))
        } else {
            f(f(a * b) + c)
        }
    };
    let r = kernel::canon::scale_step(x).r;
    let (c, s) = kernel::canon::rotation([x.r[1][0] - x.r[0][0], x.r[1][1] - x.r[0][1]]);
    let turned = r.map(|v| [mad(c, v[0], f(s * v[1])), mad(c, v[1], -f(s * v[0]))]);
    let m = x.m;
    let m01 = mad(m[1], 1.0, m[0]);
    [0, 1].map(|k| {
        let inner = f(mad(m[1], turned[1][k], f(m[0] * turned[0][k])) / m01);
        f(f(f(m[2] * m01).sqrt()) * f(turned[2][k] - inner))
    })
}

negative_control!(
    canonicaliser_seam_sweep,
    "the superseded forms of the branch inputs, the explicit-fma CoM and I_in and the lone float subtraction, \
     emulated unfused and flushing subnormals, decide a branch differently from the unflushed CPU on the sweep's \
     inputs and must fail",
    expected = "differ at seam state",
    {
        let (states, _) = sweep_states();
        let emulated: Vec<Branches> = states.iter().map(|x| superseded(x, false, true)).collect();
        let cpu: Vec<Branches> = states.iter().map(|x| superseded(x, true, false)).collect();
        check_forks(&emulated, &cpu, "seam state");
    }
);

// ── canonicaliser_seam_sweep_beta (REQ-DEC-002; dd_encode §3.2, "The signed encode of β") ──────────────────────

/// `2^e` at f32, `e` in the normal range.
fn pow2(e: i32) -> f32 {
    f32::from_bits(((e + 127) as u32) << 23)
}

/// The exact collinear states' number.
const EXACT: usize = 4000;

/// Collinear f32 states in a random rational gauge whose terms of the decision, `ρ × Λ` and `ρ · Λ`, are exact, as
/// `crates/kernel/tests/beta_case.rs` builds them: the bodies at `tᵢ·(a, b) + o`, `a` and `b` nonzero integers of at
/// most 4 bits, `tᵢ` quarters in `[−4, 4]` with `t₀ ≠ t₁`, `o` integers in `[−8, 8]`, all times one power of two from
/// `2⁻³⁰` to `2³⁰`, the masses of few bits; on one state in four the `y` components times a further `2⁻⁴⁰` to `2⁻⁵⁰`,
/// and two masses in five with `m₂` at `2⁻⁹⁰` and `2⁻¹²⁰`, where the rotated `λ̃_y`'s residue is subnormal. The cross
/// product is 0 exactly on every one: both backends must read the axis, whatever their float residue.
fn exact_states() -> Vec<Ic<f32>> {
    let mut rng = SplitMix::new(0x0057_be7a);
    let mut int = move |lo: i32, hi: i32| lo + (rng.next_u64() % (hi - lo + 1) as u64) as i32;
    (0..EXACT)
        .map(|n| {
            let m = match n % 5 {
                0 => [0.25, 0.25, 0.5],
                1 => [0.5, 0.25, 0.25],
                2 => [0.125, 0.375, 0.5],
                3 => [0.5, 0.5, pow2(-90)],
                _ => [0.5, 0.5, pow2(-120)],
            };
            let mut nonzero = || {
                let v = int(1, 15);
                if int(0, 1) == 0 {
                    v
                } else {
                    -v
                }
            };
            let (a, b) = (nonzero(), nonzero());
            let t0 = int(-16, 16);
            let t1 = (t0 + 16 + int(1, 32)) % 33 - 16;
            let t2 = int(-16, 16);
            let o = [int(-8, 8), int(-8, 8)];
            let k = pow2(int(-30, 30));
            let flat = if n % 4 == 3 { pow2(-int(40, 50)) } else { 1.0 };
            let at = |t: i32| {
                [
                    (t as f32 * 0.25 * a as f32 + o[0] as f32) * k,
                    (t as f32 * 0.25 * b as f32 + o[1] as f32) * k * flat,
                ]
            };
            let q = |j: i32| 0.125 * (j % 5 - 2) as f32;
            Ic {
                m,
                r: [at(t0), at(t1), at(t2)],
                p: [[q(t0), q(t1)], [q(t2), q(a)], [q(b), q(o[0])]],
            }
        })
        .collect()
}

/// The β arm's inputs: the sweep's seam states, collinear at random angles to their coordinates' rounding, then the
/// exact collinear states.
fn beta_states() -> Vec<Ic<f32>> {
    let mut states = seam_states();
    states.extend(exact_states());
    states
}

/// Two evaluations' signs of `λ̃` are one word on every state: the case of `β`, bit for bit.
fn check_cases(a: &[u32], b: &[u32], what: &str) {
    assert_eq!(a.len(), b.len());
    for (k, (x, y)) in a.iter().zip(b).enumerate() {
        assert_eq!(
            x, y,
            "the case of β is decided differently at seam state {k} ({what}): {x:#06b} against {y:#06b}"
        );
    }
}

/// The β arm (the task's acceptance line). The criteria, written before the first run:
/// - the decided signs of `λ̃` are the same word on CPU-f32 and GPU-f32 on every state, no exception;
/// - on the exact states both read the axis, `λ̃_y = 0`;
/// - the inputs put the residue to the test: the CPU's recorded float `λ̃_y` is above 0 on some states and below 0 on
///   others, among the seam states and among the exact ones, and subnormal and nonzero on some; and the seam states
///   are decided below on some and above on others.
///
/// Measured and printed, not asserted: on how many states the GPU's recorded float `λ̃_y` has another sign or zero
/// than the CPU's, the hazard the decision is there for.
#[test]
fn canonicaliser_seam_sweep_beta() {
    let h = harness();
    let states = beta_states();
    let g = gpu(&h, &states);
    let c: Vec<Canonical<f32>> = states.iter().map(canonicalise).collect();
    let word = |x: &Canonical<f32>| x.signs.word();
    check_cases(
        &g.iter().map(word).collect::<Vec<_>>(),
        &c.iter().map(word).collect::<Vec<_>>(),
        "GPU-f32 against CPU-f32",
    );
    for (k, (a, b)) in g[SWEEP..].iter().zip(&c[SWEEP..]).enumerate() {
        assert!(
            a.signs.y_zero && b.signs.y_zero,
            "an exact collinear state is not decided on the axis, at exact state {k}: GPU-f32 {:?}, CPU-f32 {:?}",
            a.signs,
            b.signs
        );
    }
    let count = |part: &[Canonical<f32>], f: fn(&Canonical<f32>) -> bool| {
        part.iter().filter(|x| f(x)).count()
    };
    let (seam, exact) = (&c[..SWEEP], &c[SWEEP..]);
    let residues = [seam, exact].map(|part| {
        (
            count(part, |x| x.lambda_t_y > 0.0),
            count(part, |x| x.lambda_t_y < 0.0),
        )
    });
    let subnormal = count(&c, |x| {
        x.lambda_t_y != 0.0 && x.lambda_t_y.abs() < f32::MIN_POSITIVE
    });
    let below = count(seam, |x| x.signs.y_negative);
    let above = count(seam, |x| !x.signs.y_negative && !x.signs.y_zero);
    assert!(
        residues.iter().all(|(up, down)| *up > 0 && *down > 0) && subnormal > 0,
        "the residue of λ̃_y does not reach both signs and a subnormal: above and below 0 on {residues:?} (seam, \
         exact), subnormal on {subnormal}"
    );
    assert!(
        below > 0 && above > 0,
        "the seam states are decided on one side only: {below} below, {above} above"
    );
    let class = |y: f32| (y < 0.0, y == 0.0);
    let float_forks = g
        .iter()
        .zip(&c)
        .filter(|(a, b)| class(a.lambda_t_y) != class(b.lambda_t_y))
        .count();
    let info = h.adapter_info();
    eprintln!(
        "canonicaliser_seam_sweep_beta: {SWEEP} seam states ({below} decided below, {above} above) and {EXACT} exact \
         collinear states (all on the axis): one case of β on CPU-f32 and GPU-f32 on every one; the CPU's float λ̃_y \
         above and below 0 on {residues:?} (seam, exact), subnormal on {subnormal}; the GPU's float λ̃_y has another \
         sign or zero than the CPU's on {float_forks} states (measured, not branched on), on {} ({:?})",
        info.name, info.backend
    );
}

negative_control!(
    canonicaliser_seam_sweep_beta,
    "the superseded form, the plain float λ̃ compared with 0, evaluated unfused and flushing subnormals, decides \
     the case of β differently from the fused, unflushed CPU on the arm's inputs and must fail",
    expected = "the case of β is decided differently at seam state",
    {
        let states = beta_states();
        for x in &states {
            assert_eq!(
                plain_lambda_t(x, true, false)[1].to_bits(),
                canonicalise(x).lambda_t_y.to_bits(),
                "the emulation, fused and unflushed, is not C's recorded λ̃_y"
            );
        }
        let case = |fused: bool, flushing: bool| -> Vec<u32> {
            states
                .iter()
                .map(|x| LambdaSigns::of_floats(plain_lambda_t(x, fused, flushing)).word())
                .collect()
        };
        check_cases(
            &case(false, true),
            &case(true, false),
            "the plain float λ̃, unfused and flushed against fused and unflushed",
        );
    }
);

// ── canonicaliser_scale_invariance (REQ-DEC-017) ───────────────────────────────────────────────────────────────

/// Generic f64 states, random masses, positions and momenta, `λ̃_y` anywhere.
fn generic(n: usize) -> Vec<Ic<f64>> {
    generic_seeded(n, 47)
}

/// [`generic`]'s states from the seed `seed`.
fn generic_seeded(n: usize, seed: u64) -> Vec<Ic<f64>> {
    let mut rng = SplitMix::new(seed);
    let mut u = |lo: f32, hi: f32| f64::from(rng.uniform(lo, hi));
    (0..n)
        .map(|_| {
            let w = [u(0.2, 1.2), u(0.2, 1.2), u(0.2, 1.2)];
            let total: f64 = w.iter().sum();
            Ic {
                m: w.map(|x| x / total),
                r: [0; 3].map(|_| [u(-1.0, 1.0), u(-1.0, 1.0)]),
                p: [0; 3].map(|_| [u(-0.5, 0.5), u(-0.5, 0.5)]),
            }
        })
        .collect()
}

/// The free-fall plane's decoded states at equal masses and at 3:4:5 over a 33 × 33 grid of `[−1.5, 1.5]²`, at rest, so
/// the scale arm also reads the states the free-fall field marches.
fn free_fall_states() -> Vec<Ic<f64>> {
    use kernel::chart::third_body::ThirdBody;
    use kernel::chart::Chart;
    let mut out = Vec::new();
    for m in [[1.0; 3], [3.0, 4.0, 5.0]] {
        let t: f64 = m.iter().sum();
        for j in 0..33 {
            for i in 0..33 {
                let chart = ThirdBody {
                    m: m.map(|x| x / t),
                    q: [0.0; 4],
                    centre: [-1.5 + 0.09375 * f64::from(i), -1.5 + 0.09375 * f64::from(j)],
                    half: [0.0; 2],
                };
                out.push(chart.decode::<Defaults, f64>(0.5, 0.5).ic);
            }
        }
    }
    out
}

/// How many generic states lead the scale sweep; the free-fall states follow.
const GENERIC_STATES: usize = 2000;

/// The scales: powers of two near `1e±8`, `1e±9`, `1e±12` and `1e±18`, under which the f32 inputs scale exactly; and
/// decimal ones, `1e-8`, `1e-9`, `1e-10`, `1e-12`, `1e16` and `1e18`, where the f32 inputs round anew.
const POW2_SCALES: [i32; 8] = [-60, -40, -30, -27, 27, 30, 40, 60];
const DECIMAL_SCALES: [f64; 6] = [1e-8, 1e-9, 1e-10, 1e-12, 1e16, 1e18];

/// `x`'s positions times `k`, then narrowed to f32.
fn scaled32(x: &Ic<f64>, k: f64) -> Ic<f32> {
    narrow(&Ic {
        m: x.m,
        r: x.r.map(|v| v.map(|q| q * k)),
        p: x.p,
    })
}

/// `C(x)`'s side of the seam ([`below`]): the input's as rotated, `C` having no mirror step (R-865).
fn lower<R: LinkReal + IeeeBits>(x: &Ic<R>) -> bool {
    below(&canonicalise(x))
}

/// GPU-f32's side of the seam, `λ̃_y < 0`, against `cpu`'s at each scale, on identical inputs, and against the f64 side
/// of the unscaled state; and, at the powers of two, its notices against GPU-f32's own at `2⁰`. The number with
/// `λ̃_y < 0` at `2⁰`.
fn check_scales(h: &GpuHarness, cpu: fn(&Ic<f32>) -> bool) -> usize {
    let mut states = generic(GENERIC_STATES);
    states.extend(free_fall_states());
    let truth: Vec<bool> = states.iter().map(lower).collect();
    let base = gpu(
        h,
        &states.iter().map(|x| scaled32(x, 1.0)).collect::<Vec<_>>(),
    );
    let scales = POW2_SCALES
        .iter()
        .map(|e| (format!("2^{e}"), 2f64.powi(*e)))
        .chain(DECIMAL_SCALES.iter().map(|k| (format!("{k:e}"), *k)));
    for (name, k) in scales {
        let inputs: Vec<Ic<f32>> = states.iter().map(|x| scaled32(x, k)).collect();
        let g = gpu(h, &inputs);
        for (j, x) in inputs.iter().enumerate() {
            let side = below(&g[j]);
            assert_eq!(
                side,
                cpu(x),
                "GPU-f32 and CPU-f32 put λ̃_y on different sides at scale {name}, state {j}"
            );
            assert_eq!(
                side, truth[j],
                "GPU-f32's side of λ̃_y at scale {name} is not the f64 one at state {j}"
            );
            if k.log2().fract() == 0.0 {
                // The free-fall states sit at `I = 1`, where step 0 is skipped at `2⁰` and runs at every other power of
                // two, so their `rescaled` notice (the word's first bit) is `k ≠ 1` by construction; the generic
                // states are never at `I = 1`, so theirs is the same at every scale.
                let from = if j >= GENERIC_STATES { 20 } else { 19 };
                assert_eq!(
                    bits(&g[j])[from..],
                    bits(&base[j])[from..],
                    "GPU-f32's notices at scale {name} differ from 2⁰'s at state {j}"
                );
                if j >= GENERIC_STATES {
                    assert_eq!(
                        bits(&g[j])[19],
                        u32::from(k != 1.0),
                        "the free-fall state {j} at scale {name} has `rescaled` wrong"
                    );
                }
            }
        }
    }
    truth.iter().filter(|m| **m).count()
}

#[test]
fn canonicaliser_scale_invariance() {
    let h = harness();
    let below = check_scales(&h, lower);
    let total = GENERIC_STATES + free_fall_states().len();
    assert!(
        below > 0 && below < total,
        "{below} of {total} generic and free-fall states with λ̃_y < 0, not both sides"
    );
    eprintln!(
        "canonicaliser_scale_invariance: {total} generic and free-fall states, {below} with λ̃_y < 0; GPU-f32 leaves λ̃_y on the CPU's \
         side and the f64 one at {} scales, 1e-8 and 1e-9 included",
        POW2_SCALES.len() + DECIMAL_SCALES.len()
    );
}

negative_control!(
    canonicaliser_scale_invariance,
    "a CPU C with the mirror step left in puts λ̃_y below −δ_λ on the other side and must fail",
    expected = "GPU-f32 and CPU-f32 put λ̃_y on different sides at scale",
    {
        check_scales(&harness(), |x| below(&mirror_left_in(canonicalise(x))));
    }
);

// ── canonicaliser_hierarchy (REQ-DEC-017) ───────────────────────────────────────────────────────────────────────

/// The inner pair's separation over the outer distance.
const RATIOS: [f64; 6] = [1e-3, 1e-4, 1e-5, 1e-6, 1e-7, 1e-8];

/// Hierarchical collinear f32 states: `r₀ = 0`, `r₁ = ρ` with `‖ρ‖ = ratio`, and `r₂` at distance `0.5…2` along `ρ`'s line
/// from the pair's centre of mass, offset across it so that `λ̃_y` is `−k·δ_λ`; `k` is `1 ± 10⁻⁶` at the retired
/// deadband's edge, or 2, which the retired mirror step mirrored. On `+x` where `axis`, so the offset survives the
/// rounding to f32; at a random angle otherwise, where it does not, and the state is at the seam.
fn hierarchy(ratio: f64, axis: bool, edge: bool, seed: u64) -> Vec<Ic<f32>> {
    let mut rng = SplitMix::new(seed);
    let mut u = |lo: f32, hi: f32| f64::from(rng.uniform(lo, hi));
    (0..2000)
        .map(|_| {
            let w = [u(0.01, 1.0), u(0.01, 1.0), u(0.01, 1.0)];
            let total: f64 = w.iter().sum();
            let m = w.map(|x| f64::from((x / total) as f32));
            let m01 = m[0] + m[1];
            let theta = if axis {
                0.0
            } else {
                u(0.0, 1.0) * std::f64::consts::TAU
            };
            let (dir, across) = ([theta.cos(), theta.sin()], [-theta.sin(), theta.cos()]);
            let rho = dir.map(|q| ratio * q);
            let inner = rho.map(|q| m[1] * q / m01);
            let l = u(0.5, 2.0);
            let i = m[0] * m[1] / m01 * ratio * ratio + m[2] * m01 * l * l;
            let k = if edge { 1.0 + u(-1e-6, 1e-6) } else { 2.0 };
            let ly = -k * f64::DELTA_LAMBDA * i.sqrt() / (m[2] * m01).sqrt();
            let r2 = [0, 1].map(|j| inner[j] + l * dir[j] + ly * across[j]);
            Ic {
                m: m.map(|x| x as f32),
                r: [[0.0, 0.0], rho.map(|q| q as f32), r2.map(|q| q as f32)],
                p: [[0.1, 0.0], [0.0, -0.2], [0.05, 0.1]],
            }
        })
        .collect()
}

/// What one backend's `C` gives on f32 states: GPU-f32's, or a control's.
type Outs<'a> = &'a dyn Fn(&[Ic<f32>]) -> Vec<Canonical<f32>>;

/// One backend's `C`, `outs`, on `states`, against CPU-f32's on identical inputs: the same guard, skip and select
/// ([`check_forks`]); and where `axis`, on `+x`, where `λ̃_y`'s offset survives the rounding to f32, the output's `λ̃_y`
/// negative ([`below`]), its sign as rotated: no mirror (R-865). The number whose sign is checked.
fn check_kept(outs: Outs, states: &[Ic<f32>], axis: bool, name: &str, what: &str) -> usize {
    let got = outs(states);
    let cpu: Vec<Canonical<f32>> = states.iter().map(canonicalise).collect();
    let (a, b): (Vec<Branches>, Vec<Branches>) = (
        got.iter().map(branches).collect(),
        cpu.iter().map(branches).collect(),
    );
    check_forks(&a, &b, what);
    if !axis {
        return 0;
    }
    for (j, (c, x)) in got.iter().zip(states).enumerate() {
        assert!(
            below(c),
            "{name} does not keep λ̃_y's sign as rotated, recorded λ̃_y = {:e}, at {what} {j}: {x:?}",
            c.lambda_t_y
        );
    }
    states.len()
}

/// One backend's `C` on the hierarchical states, at the edge and at `−2δ_λ`, on `+x` and at a random angle, at every
/// ratio ([`check_kept`]). The number whose sign is checked.
fn check_hierarchy(outs: Outs, name: &str) -> usize {
    let mut kept = 0;
    for (n, ratio) in RATIOS.into_iter().enumerate() {
        for axis in [true, false] {
            let states = hierarchy(ratio, axis, true, 61 + n as u64);
            kept += check_kept(
                outs,
                &states,
                axis,
                name,
                &format!("ratio {ratio:e}, edge state"),
            );
        }
        let states = hierarchy(ratio, true, false, 71 + n as u64);
        kept += check_kept(
            outs,
            &states,
            true,
            name,
            &format!("ratio {ratio:e}, −2δ_λ state"),
        );
    }
    kept
}

#[test]
fn canonicaliser_hierarchy() {
    let h = harness();
    let kept = check_hierarchy(&|states| gpu(&h, states), "GPU-f32");
    eprintln!(
        "canonicaliser_hierarchy: ratios {RATIOS:?}, 2000 states each at the retired deadband's edge (on +x and turned) \
         and at −2δ_λ; GPU-f32 takes CPU-f32's guard, skip and select on every one and keeps λ̃_y negative on all \
         {kept} on +x"
    );
}

negative_control!(
    canonicaliser_hierarchy,
    "a GPU C with the mirror step left in, emulated, turns the −2δ_λ states' λ̃_y positive and must fail",
    expected = "does not keep λ̃_y's sign as rotated",
    {
        check_hierarchy(
            &|states| {
                states
                    .iter()
                    .map(|x| mirror_left_in(canonicalise(x)))
                    .collect()
            },
            "a mirroring GPU",
        );
    }
);

/// `x`, or a zero of its sign where it is subnormal: a GPU that flushes subnormals.
#[cfg(feature = "controls")]
fn flush(x: f32) -> f32 {
    if x != 0.0 && x.abs() < f32::MIN_POSITIVE {
        0.0f32.copysign(x)
    } else {
        x
    }
}

// ── canonicaliser_hierarchy_edge (REQ-DEC-017) ─────────────────────────────────────────────────────────────────

/// The inner pair's half-separation over the outer distance, as powers of two.
const EDGE_RATIOS: [i32; 4] = [-12, -15, -20, -40];

/// `m₂c² − δ_λ²·M₀₁·‖ρ‖²·d²` at f64 on f64 inputs: positive where `|λ̃_y| > δ_λ`, the retired deadband's edge (R-865)
/// the states straddle.
fn edge_side(m: [f64; 3], r: [[f64; 2]; 3]) -> f64 {
    let diff = |a: [f64; 2], b: [f64; 2]| [b[0] - a[0], b[1] - a[1]];
    let (rho, d02, d12) = (diff(r[0], r[1]), diff(r[0], r[2]), diff(r[1], r[2]));
    let lam = [0, 1].map(|k| m[0] * d02[k] + m[1] * d12[k]);
    let c = rho[0] * lam[1] - rho[1] * lam[0];
    let sq = |v: [f64; 2]| v[0] * v[0] + v[1] * v[1];
    let d2 = m[0] * m[1] * sq(rho) + m[0] * m[2] * sq(d02) + m[1] * m[2] * sq(d12);
    let d = f64::DELTA_LAMBDA;
    m[2] * c * c - d * d * (m[0] + m[1]) * sq(rho) * d2
}

/// States at the deadband's edge, the inner pair `2^j` (times `1…2`) of the outer distance: `r = [(−u, a), (u, a),
/// (x₂, −a)]`, turned by `θ`, with `a` bisected at f64 to where [`edge_side`] changes sign and swept over the 61 f32
/// values from 30 below it to 30 above, for 40 random mass draws.
fn hierarchy_edge(j: i32, theta: f64, seed: u64) -> Vec<Ic<f32>> {
    let mut rng = SplitMix::new(seed);
    let mut u = |lo: f32, hi: f32| f64::from(rng.uniform(lo, hi));
    let (cs, sn) = (theta.cos(), theta.sin());
    let turn = |v: [f64; 2]| [v[0] * cs - v[1] * sn, v[0] * sn + v[1] * cs];
    let mut out = Vec::new();
    for _ in 0..40 {
        let w = [u(0.2, 1.2), u(0.2, 1.2), u(0.2, 1.2)];
        let total: f64 = w.iter().sum();
        let m32 = w.map(|x| (x / total) as f32);
        let m = m32.map(f64::from);
        let half = f64::from((2f64.powi(j) * u(1.0, 2.0)) as f32);
        let x2 = f64::from(u(0.5, 1.5) as f32);
        let state = |a: f64| [[-half, a], [half, a], [x2, -a]].map(turn);
        let (mut lo, mut hi) = (0.0f64, 1e-6f64);
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if edge_side(m, state(mid)) > 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let mut a = (0.5 * (lo + hi)) as f32;
        for _ in 0..30 {
            a = a.next_down();
        }
        for _ in 0..61 {
            out.push(Ic {
                m: m32,
                r: state(f64::from(a)).map(|v| v.map(|q| q as f32)),
                p: [[0.0; 2]; 3],
            });
            a = a.next_up();
        }
    }
    out
}

/// One backend's `C` on the edge states, on `+x` and turned, at every ratio ([`check_kept`]). Returns the number of
/// states and the number whose sign is checked.
fn check_hierarchy_edge(outs: Outs, name: &str) -> (usize, usize) {
    let (mut n, mut kept) = (0, 0);
    for (k, j) in EDGE_RATIOS.into_iter().enumerate() {
        for theta in [0.0, 0.7] {
            let states = hierarchy_edge(j, theta, 81 + k as u64);
            kept += check_kept(
                outs,
                &states,
                theta == 0.0,
                name,
                &format!("ratio 2^{j}, turned {theta}, edge state"),
            );
            n += states.len();
        }
    }
    (n, kept)
}

#[test]
fn canonicaliser_hierarchy_edge() {
    let h = harness();
    let (n, kept) = check_hierarchy_edge(&|states| gpu(&h, states), "GPU-f32");
    eprintln!(
        "canonicaliser_hierarchy_edge: ratios 2^{EDGE_RATIOS:?}, on +x and turned, {n} states within 30 f32 steps of \
         the retired deadband's edge; GPU-f32 takes CPU-f32's guard, skip and select on every one and keeps λ̃_y \
         negative on all {kept} on +x"
    );
}

negative_control!(
    canonicaliser_hierarchy_edge,
    "a GPU C with the mirror step left in, emulated, turns λ̃_y positive past the edge on +x and must fail",
    expected = "a mirroring GPU does not keep λ̃_y's sign as rotated",
    {
        check_hierarchy_edge(
            &|states| {
                states
                    .iter()
                    .map(|x| mirror_left_in(canonicalise(x)))
                    .collect()
            },
            "a mirroring GPU",
        );
    }
);

// ── canonicaliser_canonicalise_order (REQ-ENC-015) ──────────────────────────────────────────────────────────────

/// A gauge transform `g = (a, u, θ, s, Π)` of dd_encode §3.3: `rᵢ' = s·R(θ)·Π·rᵢ + a`, `pᵢ' = s^{−1/2}·R(θ)·Π·pᵢ + mᵢu`.
#[derive(Clone, Copy, Debug)]
struct Gauge {
    a: [f64; 2],
    u: [f64; 2],
    theta: f64,
    s: f64,
    mirror: bool,
}

fn apply(g: &Gauge, x: &Ic<f64>) -> Ic<f64> {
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

/// The gauges: three scales, three angles, both mirrors, a translation of several times the state's size, a boost.
fn gauges() -> Vec<Gauge> {
    let mut out = Vec::new();
    for (k, s) in [0.5, 3.0, 40.0].into_iter().enumerate() {
        for theta in [0.7, 2.9, -1.3] {
            for mirror in [false, true] {
                out.push(Gauge {
                    a: [3.0 * s, -2.0 * s - k as f64],
                    u: [0.4, -1.1],
                    theta,
                    s,
                    mirror,
                });
            }
        }
    }
    out
}

/// The order's tolerances, in eps of each precision: the output against the canonical representative, per
/// [`state_error`]; `I_in` against `s²`, relative.
const ORDER_EPS: f64 = 16.0;
const ORDER_I_EPS: f64 = 16.0;

/// Test for one backend's `c = C(g·x)`: `I_in` is the CoM-frame `s²·I(x) = s²`, not `Σmᵢ‖rᵢ'‖²` about the origin; and
/// the output is `x`, or `Π·x` where `g` takes `Π` (`C` has no mirror step, R-865), within `tol` eps. The worst output
/// error, in eps.
fn check_order(g: &Gauge, x: &Ic<f64>, c: &Canonical<f64>, eps: f64, at: &str) -> f64 {
    let di = (c.i_in - g.s * g.s).abs() / (g.s * g.s * eps);
    assert!(
        di <= ORDER_I_EPS,
        "I_in = {} is not the CoM-frame s² = {} ({di} eps) at {at}",
        c.i_in,
        g.s * g.s
    );
    let err = state_error(&kernel::canon::reflect(x, g.mirror), &c.ic, eps);
    assert!(err <= ORDER_EPS, "C(g·x) is {err} eps from x at {at}");
    err
}

/// Canonical representatives: decodes at f64, `λ̃_y` well away from the seam.
fn representatives() -> Vec<Ic<f64>> {
    [
        [0.4f64, -0.3, 0.5, -0.2, 0.3, 0.1, 0.6, -0.4],
        [-0.8, 1.1, -0.4, 0.7, -0.6, 0.2, -0.3, 0.9],
        [1.2, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ]
    .iter()
    .map(|z| decode::<Defaults, f64>(&kernel::decode::Latent::new(*z)).ic)
    .collect()
}

#[test]
fn canonicaliser_canonicalise_order() {
    let h = harness();
    let mut inputs = Vec::new();
    let mut cases = Vec::new();
    for (j, x) in representatives().into_iter().enumerate() {
        for (k, g) in gauges().into_iter().enumerate() {
            let y = apply(&g, &x);
            let origin = inertia(y.m, y.r);
            assert!(
                (origin - g.s * g.s).abs() > g.s * g.s,
                "the gauge's translation does not separate the CoM-frame I from the origin's"
            );
            inputs.push(narrow(&y));
            cases.push((j, k, g, x, y));
        }
    }
    let gpu_out = gpu(&h, &inputs);
    let (mut w64, mut w32) = (0.0f64, 0.0f64);
    for (n, (j, k, g, x, y)) in cases.iter().enumerate() {
        let at = format!("representative {j}, gauge {k} {g:?}");
        w64 = w64.max(check_order(
            g,
            x,
            &canonicalise(y),
            f64::EPSILON,
            &format!("CPU-f64 {at}"),
        ));
        let wide = widen_canonical(&gpu_out[n]);
        w32 = w32.max(check_order(g, x, &wide, EPS32, &format!("GPU-f32 {at}")));
    }
    eprintln!(
        "canonicaliser_canonicalise_order: worst output error {w64} eps (CPU-f64), {w32} eps (GPU-f32); tolerance \
         {ORDER_EPS}"
    );
}

negative_control!(
    canonicaliser_canonicalise_order,
    "a C that computes I before subtracting the CoM records Σmᵢ‖rᵢ‖² about the origin and must fail",
    expected = "is not the CoM-frame",
    {
        let x = representatives()[0];
        let g = gauges()[0];
        let y = apply(&g, &x);
        let mut c = canonicalise(&y);
        c.i_in = inertia(y.m, y.r);
        check_order(&g, &x, &c, f64::EPSILON, "I before the CoM");
    }
);

// ── canonicaliser_coincident_inner_pair (REQ-ENC-016) ───────────────────────────────────────────────────────────

/// States whose inner pair coincides, `r₀ = r₁` bit for bit, the third body elsewhere, with momenta.
fn coincident() -> Vec<Ic<f64>> {
    let mut rng = SplitMix::new(17);
    let mut u = |lo: f32, hi: f32| f64::from(rng.uniform(lo, hi));
    (0..24)
        .map(|_| {
            let w = [u(0.1, 1.0), u(0.1, 1.0), u(0.1, 1.0)];
            let total: f64 = w.iter().sum();
            let pair = [u(-3.0, 3.0), u(-3.0, 3.0)];
            Ic {
                m: w.map(|x| x / total),
                r: [pair, pair, [u(-3.0, 3.0), u(-3.0, 3.0)]],
                p: [0; 3].map(|_| [u(-1.0, 1.0), u(-1.0, 1.0)]),
            }
        })
        .collect()
}

/// `I_in = 0`: every body at the origin, `r₁ = (s_x·0, s_y·0)` for each sign, so step 2 sees `ρ = (±0, ±0)`.
fn signed_poles() -> Vec<(&'static str, Ic<f64>)> {
    let m = [0.25, 0.375, 0.375];
    let p = [[0.1, -0.2], [0.3, 0.05], [-0.4, 0.15]];
    [
        ("(+0, +0)", 0.0, 0.0),
        ("(−0, +0)", -0.0, 0.0),
        ("(−0, −0)", -0.0, -0.0),
        ("(+0, −0)", 0.0, -0.0),
    ]
    .map(|(name, x, y)| {
        (
            name,
            Ic {
                m,
                r: [[0.0, 0.0], [x, y], [0.0, 0.0]],
                p,
            },
        )
    })
    .to_vec()
}

/// `φ` at the pole is `+0`, bit for bit, whatever the signs of `ρ`'s zeros (R-437).
fn check_pole_phi(phi: f64, at: &str) {
    assert_eq!(
        phi.to_bits(),
        0.0f64.to_bits(),
        "φ at ρ = {at} is {phi}, not +0"
    );
}

/// The identity rotation at the pole: `C`'s output is the CoM-frame state over `√I`, no mirror (R-865), within `tol`
/// eps.
fn check_identity(x: &Ic<f64>, c: &Canonical<f64>, eps: f64, at: &str) {
    let com = [0, 1].map(|k| (0..3).map(|i| x.m[i] * x.r[i][k]).sum::<f64>());
    let i: f64 = (0..3)
        .map(|n| x.m[n] * ((x.r[n][0] - com[0]).powi(2) + (x.r[n][1] - com[1]).powi(2)))
        .sum();
    let total = [0, 1].map(|k| x.p[0][k] + x.p[1][k] + x.p[2][k]);
    let expected = Ic {
        m: x.m,
        r: x.r
            .map(|v| [(v[0] - com[0]) / i.sqrt(), (v[1] - com[1]) / i.sqrt()]),
        p: [0, 1, 2].map(|n| {
            let q = i.powf(0.25);
            [
                q * (x.p[n][0] - x.m[n] * total[0]),
                q * (x.p[n][1] - x.m[n] * total[1]),
            ]
        }),
    };
    let err = state_error(&expected, &c.ic, eps);
    assert!(
        err <= ORDER_EPS,
        "the rotation at ρ = 0 is not the identity ({err} eps) at {at}"
    );
}

#[test]
fn canonicaliser_coincident_inner_pair() {
    let h = harness();
    let states = coincident();
    let narrow_states: Vec<Ic<f32>> = states.iter().map(narrow).collect();
    let gpu_out = gpu(&h, &narrow_states);
    for (k, x) in states.iter().enumerate() {
        let c64 = canonicalise(x);
        let at = format!("coincident state {k}");
        assert!(c64.clamped, "CPU-f64 raised no lookup_clamped at {at}");
        check_pole_phi(c64.phi, &format!("+0 (CPU-f64, {at})"));
        check_identity(x, &c64, f64::EPSILON, &format!("CPU-f64 {at}"));
        let g = &gpu_out[k];
        assert!(g.clamped, "GPU-f32 raised no lookup_clamped at {at}");
        check_pole_phi(g.phi.into(), &format!("+0 (GPU-f32, {at})"));
        let wide = widen_canonical(g);
        check_identity(
            &widen(&narrow_states[k]),
            &wide,
            EPS32,
            &format!("GPU-f32 {at}"),
        );
    }
    // ρ = (±0, ±0) exactly, at I_in = 0 (RQ-296 holds C's state there; the guard and φ are R-13's and R-437's).
    let poles = signed_poles();
    let narrow_poles: Vec<Ic<f32>> = poles.iter().map(|(_, x)| narrow(x)).collect();
    let gpu_poles = gpu(&h, &narrow_poles);
    for (k, (name, x)) in poles.iter().enumerate() {
        for (backend, c) in [
            ("CPU-f64", canonicalise(x)),
            ("CPU-f32", widen_canonical(&canonicalise(&narrow_poles[k]))),
        ] {
            assert!(
                c.clamped,
                "{backend} raised no lookup_clamped at ρ = {name}"
            );
            check_pole_phi(c.phi, &format!("{name} ({backend})"));
        }
        let g = &gpu_poles[k];
        assert!(g.clamped, "GPU-f32 raised no lookup_clamped at ρ = {name}");
        check_pole_phi(g.phi.into(), &format!("{name} (GPU-f32)"));
        let finite =
            g.ic.r
                .as_flattened()
                .iter()
                .chain(g.ic.p.as_flattened())
                .all(|v| v.is_finite())
                && g.lambda.is_finite();
        assert!(
            finite,
            "GPU-f32 formed a non-finite value at I_in = 0, ρ = {name}"
        );
    }
    // One step off 0, on either axis and either side: not the guard.
    for (name, off) in [
        ("(+δ, 0)", [1.0, 0.0]),
        ("(−δ, 0)", [-1.0, 0.0]),
        ("(0, +δ)", [0.0, 1.0]),
        ("(0, −δ)", [0.0, -1.0]),
    ] {
        let step = 2f64.powi(-20);
        let mut x = states[0];
        x.r[1] = [x.r[0][0] + off[0] * step, x.r[0][1] + off[1] * step];
        let c64 = canonicalise(&x);
        let c32 = gpu(&h, &[narrow(&x)])[0];
        assert!(!c64.clamped, "CPU-f64 raised lookup_clamped at ρ = {name}");
        assert!(!c32.clamped, "GPU-f32 raised lookup_clamped at ρ = {name}");
    }
}

negative_control!(
    canonicaliser_coincident_inner_pair,
    "φ taken from atan2 at the pole, which gives π on the CPU for a −0 ρ_x, must fail",
    expected = "φ at ρ = (−0, +0) is 3.14",
    {
        for (name, x) in signed_poles() {
            let rho = [x.r[1][0] - x.r[0][0], x.r[1][1] - x.r[0][1]];
            check_pole_phi(rho[1].atan2(rho[0]), name);
        }
    }
);

// ── canonicaliser_phi_signed_zero (REQ-ENC-016; pitfalls §11) ───────────────────────────────────────────────────

/// `φ`'s limit off `±π/2`, in f32 eps of `π/2` (applied per R-369, a test tolerance): a backend reading `ρ_x = −0`'s
/// sign turns `φ` by `π`, `2²³` eps; WGSL's `atan2` is not correctly rounded, and 4 eps leaves it room.
const SIGNED_ZERO_EPS: f64 = 4.0;

/// States whose `ρ = r₁ − r₀` has `ρ_x = −0` exactly and `ρ_y ≠ 0` (`r₁_x = −0`, `r₀_x = +0`), each sign of `ρ_y`, one
/// `ρ_y` small, and one with `ρ_x = +0` beside them: `φ = ±π/2` on `ρ_y`'s side.
fn signed_zero_rho() -> Vec<(&'static str, f64, Ic<f64>)> {
    let m = [0.25, 0.375, 0.375];
    let p = [[0.1, -0.2], [0.3, 0.05], [-0.4, 0.15]];
    let tiny = 2f64.powi(-20);
    [
        ("(−0, +2)", 1.0, [0.0, -1.0], [-0.0, 1.0], [0.7, 0.2]),
        ("(−0, −2)", -1.0, [0.0, 1.0], [-0.0, -1.0], [-0.7, 0.2]),
        ("(−0, +2⁻²⁰)", 1.0, [0.0, 0.0], [-0.0, tiny], [0.5, -0.3]),
        ("(+0, −2)", -1.0, [-0.0, 1.0], [0.0, -1.0], [0.4, 0.6]),
    ]
    .map(|(name, sign, r0, r1, r2)| {
        (
            name,
            sign,
            Ic {
                m,
                r: [r0, r1, r2],
                p,
            },
        )
    })
    .to_vec()
}

/// `φ` is `sign·π/2` within [`SIGNED_ZERO_EPS`] `eps` of `π/2`; returns the miss in `eps`.
fn check_quarter(phi: f64, sign: f64, eps: f64, at: &str) -> f64 {
    let quarter = std::f64::consts::FRAC_PI_2;
    let err = (phi - sign * quarter).abs() / (eps * quarter);
    assert!(
        err <= SIGNED_ZERO_EPS,
        "φ = {phi:e} at ρ = {at}, not {}π/2 ({err:.3e} eps)",
        if sign < 0.0 { "−" } else { "+" }
    );
    err
}

/// A model of Metal's own `atan2` at its default math mode (naga passes the call through; pitfalls §11), consistent
/// with the outputs measured at the four sites, not taken from Metal's implementation: `atan(y/x)`, turned by `π` to
/// `y`'s side where `x < 0`; a `−0` `x` is not below 0, so `atan2(y, −0)` is `atan(∓∞)`, the opposite sign of `π/2` to
/// IEEE's.
#[cfg(feature = "controls")]
fn metal_atan2(y: f32, x: f32) -> f32 {
    let t = (y / x).atan();
    match (x < 0.0, y >= 0.0) {
        (true, true) => t + std::f32::consts::PI,
        (true, false) => t - std::f32::consts::PI,
        _ => t,
    }
}

#[test]
fn canonicaliser_phi_signed_zero() {
    let h = harness();
    let states = signed_zero_rho();
    let narrowed: Vec<Ic<f32>> = states.iter().map(|(_, _, x)| narrow(x)).collect();
    let gpu_out = gpu(&h, &narrowed);
    let mut worst = 0.0f64;
    for (k, (name, sign, x)) in states.iter().enumerate() {
        // The case is reached: step 2's `ρ_x`, formed as `C` forms it, is the zero the name gives, its sign included.
        let n = &narrowed[k];
        let rho_x = n.r[1][0] - n.r[0][0];
        assert_eq!(
            (rho_x == 0.0, rho_x.is_sign_negative()),
            (true, name.starts_with("(−0")),
            "ρ_x = {rho_x:e} at ρ = {name}"
        );
        check_quarter(canonicalise(x).phi, *sign, f64::EPSILON, name);
        check_quarter(canonicalise(n).phi.into(), *sign, EPS32, name);
        worst = worst.max(check_quarter(gpu_out[k].phi.into(), *sign, EPS32, name));
    }
    let info = h.adapter_info();
    eprintln!(
        "canonicaliser_phi_signed_zero: worst GPU-f32 φ {worst:.2} f32 eps of π/2 on {} ({:?})",
        info.name, info.backend
    );
}

negative_control!(
    canonicaliser_phi_signed_zero,
    "φ from Metal's atan2 with ρ_x's zero sign kept, which turns φ by π at ρ_x = −0, must fail",
    expected = "not +π/2",
    {
        for (name, sign, x) in signed_zero_rho() {
            let n = narrow(&x);
            let rho = [n.r[1][0] - n.r[0][0], n.r[1][1] - n.r[0][1]];
            check_quarter(metal_atan2(rho[1], rho[0]).into(), sign, EPS32, name);
        }
    }
);

// ── canonicaliser_noop_gpu (REQ-DEC-018) ────────────────────────────────────────────────────────────────────────

/// The GPU no-op's tolerance, per [`state_error`], in f32 eps.
const NOOP_GPU_EPS: f64 = 4.0;

/// The latent chart at the point `z`: `z₀ = z`, `q₁ = q₂ = 0`.
fn at(z: [f32; 8]) -> Latent<f32> {
    Latent {
        z0: z,
        q1: [0.0; 8],
        q2: [0.0; 8],
    }
}

/// Fuzzed interiors, each control alone at `±30` and `±1000`, and `(z_α, z_β)` together at each pair of those.
fn noop_batches() -> Vec<Batch> {
    let mut b = interior(Fuzz {
        seed: 23,
        charts: 16,
        per_chart: 64,
    });
    let mut rng = SplitMix::new(29);
    let sat = [-1000.0f32, -30.0, 30.0, 1000.0];
    for k in 0..8 {
        for s in sat {
            let mut z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-2.0, 2.0));
            z[k] = s;
            b.push((at(z), vec![[0.5, 0.5]]));
        }
    }
    for a in sat {
        for c in sat {
            let mut z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-2.0, 2.0));
            z[0] = a;
            z[1] = c;
            b.push((at(z), vec![[0.5, 0.5]]));
        }
    }
    b
}

/// Test 5 on one GPU decode `x` and its GPU `C`: `φ = 0` and the state unchanged within [`NOOP_GPU_EPS`], so no
/// mirror (R-865); the error.
fn check_noop_gpu(x: &Ic<f32>, c: &Canonical<f32>, at: &str) -> f64 {
    assert!(
        c.phi == 0.0,
        "the rotation angle is {}, not 0, at {at}",
        c.phi
    );
    let err = state_error(&widen(x), &widen(&c.ic), EPS32);
    assert!(
        err <= NOOP_GPU_EPS,
        "C moved the decode by {err} eps at {at}"
    );
    err
}

#[test]
fn canonicaliser_noop_gpu() {
    let h = harness();
    let stage = DecodeStage::<LatentDefaults>::new(h.device(), &wgsl(), FastMath::default())
        .expect("the decode stage's pipeline");
    let run = |batches: &[Batch]| -> Vec<Ic<f32>> {
        batches
            .iter()
            .flat_map(|(chart, uv)| {
                stage
                    .run(h.device(), h.queue(), chart, DecodeMode::Full, uv)
                    .expect("the decode dispatch")
            })
            .map(|o| o.ic)
            .collect()
    };
    let decodes = run(&noop_batches());
    let outs = gpu(&h, &decodes);
    let (mut worst, mut seam, mut clamped, mut off) = (0.0f64, 0, 0, 0.0f64);
    for (k, (x, c)) in decodes.iter().zip(&outs).enumerate() {
        let at = format!("GPU decode {k}");
        worst = worst.max(check_noop_gpu(x, c, &at));
        off = off.max(check_skip_gpu(c, &at));
        seam += usize::from(c.lambda_t_y.abs() <= f32::DELTA_LAMBDA);
        clamped += usize::from(c.clamped);
    }
    assert!(seam > 0, "no GPU decode reached the λ̃_y = 0 seam");
    let wider = run(&wide_batches());
    for (k, c) in gpu(&h, &wider).iter().enumerate() {
        off = off.max(check_skip_gpu(c, &format!("wider GPU decode {k}")));
    }
    let info = h.adapter_info();
    eprintln!(
        "canonicaliser_noop_gpu: {} decodes; worst state change {worst} eps (tolerance {NOOP_GPU_EPS}); {seam} at the \
         seam; {clamped} at ρ = 0; with {} wider decodes, step 0 skipped on every one, worst |I_in − 1| = {off} eps \
         (τ_I = {} eps) on {} ({:?})",
        decodes.len(),
        wider.len(),
        f64::from(f32::TAU_I) / EPS32,
        info.name,
        info.backend
    );
}

/// The wider decodes for step 0's skip on the GPU: 64 latent charts, `z₀` on `[−3, 3]⁸` and the slice vectors on
/// `[−2, 2]⁸`, 1024 points each.
fn wide_batches() -> Vec<Batch> {
    let mut rng = SplitMix::new(99);
    (0..64)
        .map(|_| {
            let mut eight = |h: f32| core::array::from_fn(|_| rng.uniform(-h, h));
            let chart = Latent {
                z0: eight(3.0),
                q1: eight(2.0),
                q2: eight(2.0),
            };
            let points = (0..1024)
                .map(|_| [rng.uniform(0.0, 1.0), rng.uniform(0.0, 1.0)])
                .collect();
            (chart, points)
        })
        .collect()
}

/// Step 0 skipped by the GPU's `C` on a canonical-frame decode: no `lookup_rescaled`, `λ = 1` exactly (R-547). The
/// decode's `|I_in − 1|`, in f32 eps.
fn check_skip_gpu(c: &Canonical<f32>, at: &str) -> f64 {
    assert!(
        !c.rescaled && c.lambda == 1.0,
        "step 0 ran on a canonical input at {at}: λ = {}, I_in = {}",
        c.lambda,
        c.i_in
    );
    (f64::from(c.i_in) - 1.0).abs() / EPS32
}

negative_control!(
    canonicaliser_noop_gpu,
    "a GPU output with the mirror step's reflection, on a decode of the lower half, must fail test 5",
    expected = "C moved the decode",
    {
        let h = harness();
        let x = narrow(&representatives()[0]);
        let mut c = gpu(&h, &[x])[0];
        c.ic = kernel::canon::reflect(&c.ic, true);
        check_noop_gpu(&x, &c, "a mirrored output");
    }
);

/// The canonicaliser's branches on the GPU against the CPU, over state families.
/// The test names carry `canonicaliser_` so CI's Metal step selects them. The binary reads
/// `target/spirv/kernel.wgsl`, which `cargo xtask build-kernel` writes.
///
/// **Domain** (pitfalls §10): `C` alone, on states held fixed; no trajectory. **PIT-10:** the claim is for identical
/// inputs; every state here is one `Ic<f32>` handed to both backends.
///
/// Each test has a registered negative control.
mod canonicaliser_families {
    use std::path::Path;

    use engine::contract::fast_math::FastMath;
    use engine::decode_dispatch::canonicalise_gpu;
    use kernel::canon::{canonicalise, lambda_t_y, Canonical};
    use kernel::decode::Ic;
    use validation::decode_f32_eps::SplitMix;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const DELTA: f64 = 1e-12;

    fn wgsl() -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv/kernel.wgsl"),
        )
        .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
    }

    fn gpu(h: &GpuHarness, ics: &[Ic<f32>]) -> Vec<Canonical<f32>> {
        canonicalise_gpu(h.device(), h.queue(), &wgsl(), ics, FastMath::default())
            .expect("the canonicalise dispatch")
    }

    fn narrow(x: &Ic<f64>) -> Ic<f32> {
        Ic {
            m: x.m.map(|v| v as f32),
            r: x.r.map(|v| v.map(|c| c as f32)),
            p: x.p.map(|v| v.map(|c| c as f32)),
        }
    }

    /// Masses each at least 0.2 before normalising, summing to 1.
    fn masses(rng: &mut SplitMix) -> [f64; 3] {
        let w = [0.0; 3].map(|_| f64::from(rng.uniform(0.2, 1.2)));
        let t: f64 = w.iter().sum();
        w.map(|v| v / t)
    }

    fn momenta(rng: &mut SplitMix) -> [[f64; 2]; 3] {
        [0; 3].map(|_| {
            [
                f64::from(rng.uniform(-0.5, 0.5)),
                f64::from(rng.uniform(-0.5, 0.5)),
            ]
        })
    }

    fn turn(v: [f64; 2], th: f64) -> [f64; 2] {
        let (s, c) = th.sin_cos();
        [c * v[0] - s * v[1], s * v[0] + c * v[1]]
    }

    /// Collinear states: the three bodies on one line through the origin at a random angle, so `λ̃_y` after step 2 is
    /// rounding alone, of either sign.
    fn collinear(n: usize, seed: u64) -> Vec<Ic<f32>> {
        let mut rng = SplitMix::new(seed);
        (0..n)
            .map(|_| {
                let m = masses(&mut rng);
                let th = f64::from(rng.uniform(0.0, std::f32::consts::TAU));
                let r = [0; 3].map(|_| turn([f64::from(rng.uniform(-1.0, 1.0)), 0.0], th));
                narrow(&Ic {
                    m,
                    r,
                    p: momenta(&mut rng),
                })
            })
            .collect()
    }

    /// States with `λ̃_y = k·δ_λ` in the canonical frame (dd_decoder §3.2's reconstruction), `k` straddling `±1`, the
    /// edge of the band the old mirror step read, then turned, translated and boosted.
    fn deadband(seed: u64) -> Vec<Ic<f32>> {
        let mut rng = SplitMix::new(seed);
        let mut out = Vec::new();
        for k in [-3.0, -1.1, -1.0, -0.9, 0.0, 0.9, 1.0, 1.1, 3.0] {
            for _ in 0..64 {
                let m = masses(&mut rng);
                let alpha = f64::from(rng.uniform(0.2, 1.3));
                let beta = (k * DELTA / alpha.sin()).asin();
                let m01 = m[0] + m[1];
                let rho = [alpha.cos() / (m[0] * m[1] / m01).sqrt(), 0.0];
                let lam = [
                    alpha.sin() * beta.cos() / (m[2] * m01).sqrt(),
                    alpha.sin() * beta.sin() / (m[2] * m01).sqrt(),
                ];
                let r01 = [-m[2] * lam[0], -m[2] * lam[1]];
                let r = [
                    [r01[0] - m[1] / m01 * rho[0], r01[1]],
                    [r01[0] + m[0] / m01 * rho[0], r01[1]],
                    [m01 * lam[0], m01 * lam[1]],
                ];
                let th = f64::from(rng.uniform(-3.1, 3.1));
                let a = [
                    f64::from(rng.uniform(-2.0, 2.0)),
                    f64::from(rng.uniform(-2.0, 2.0)),
                ];
                let r = r.map(|v| {
                    let w = turn(v, th);
                    [w[0] + a[0], w[1] + a[1]]
                });
                out.push(narrow(&Ic {
                    m,
                    r,
                    p: momenta(&mut rng),
                }));
            }
        }
        out
    }

    /// Coincident inner pairs, `r₀ = r₁` bit for bit at a random place, the third body elsewhere; and `ρ = (±0, ±0)`
    /// with the third body on an axis, so the signed zeros survive steps 1a and 0.
    fn coincident(n: usize, seed: u64) -> Vec<Ic<f32>> {
        let mut rng = SplitMix::new(seed);
        let mut out: Vec<Ic<f32>> = (0..n)
            .map(|_| {
                let m = masses(&mut rng);
                let pair = [
                    f64::from(rng.uniform(-3.0, 3.0)),
                    f64::from(rng.uniform(-3.0, 3.0)),
                ];
                let third = [
                    f64::from(rng.uniform(-3.0, 3.0)),
                    f64::from(rng.uniform(-3.0, 3.0)),
                ];
                narrow(&Ic {
                    m,
                    r: [pair, pair, third],
                    p: momenta(&mut rng),
                })
            })
            .collect();
        let m = [0.3f32, 0.25, 0.45];
        let p = [[0.1f32, -0.3], [0.2, 0.05], [-0.25, 0.4]];
        out.push(Ic {
            m,
            r: [[0.0, 0.0], [-0.0, 0.0], [0.0, 1.5]],
            p,
        });
        out.push(Ic {
            m,
            r: [[0.0, 0.0], [0.0, -0.0], [1.5, 0.0]],
            p,
        });
        out.push(Ic {
            m,
            r: [[0.0, 0.0], [-0.0, -0.0], [0.0, 0.0]],
            p,
        });
        out
    }

    /// Generic states: positions and momenta uniform in `[−4, 4]`.
    fn generic(n: usize, seed: u64) -> Vec<Ic<f32>> {
        let mut rng = SplitMix::new(seed);
        (0..n)
            .map(|_| {
                let m = masses(&mut rng);
                let r = [0; 3].map(|_| {
                    [
                        f64::from(rng.uniform(-4.0, 4.0)),
                        f64::from(rng.uniform(-4.0, 4.0)),
                    ]
                });
                narrow(&Ic {
                    m,
                    r,
                    p: momenta(&mut rng),
                })
            })
            .collect()
    }

    /// Every family, named.
    fn families() -> Vec<(&'static str, Vec<Ic<f32>>)> {
        vec![
            ("collinear", collinear(4096, 71)),
            ("deadband", deadband(73)),
            ("coincident", coincident(256, 79)),
            ("generic", generic(2048, 83)),
        ]
    }

    /// `C`'s output below its `ρ̃`: `λ̃_y < 0`, read off the output state itself, so a mirror taken shows.
    fn below(c: &Canonical<f32>) -> bool {
        lambda_t_y(c.ic.m, c.ic.r) < 0.0
    }

    /// `C` with the old mirror step left in, for the controls: `c`'s state reflected (`y → −y` on every `rᵢ` and `pᵢ`)
    /// where its recorded `λ̃_y` is below `−δ_λ`, as that step did.
    #[cfg(feature = "controls")]
    fn mirror_left_in(mut c: Canonical<f32>) -> Canonical<f32> {
        c.ic = kernel::canon::reflect(&c.ic, f64::from(c.lambda_t_y) < -DELTA);
        c
    }

    /// The branches of `cpu` and `gpu`, state by state, on the same inputs: every state's guard and step 0's skip
    /// (`lookup_rescaled`) agree, and where `side` holds (states whose `λ̃_y` is far above rounding) every output lies on
    /// the same side of its `ρ̃` ([`below`]). `Err` counts the disagreements and names the first.
    fn branches(
        name: &str,
        states: &[Ic<f32>],
        cpu: &[Canonical<f32>],
        gpu: &[Canonical<f32>],
        side: bool,
    ) -> Result<(), String> {
        let mut first = None;
        let (mut sides, mut clamp) = (0, 0);
        for (k, ((x, c), g)) in states.iter().zip(cpu).zip(gpu).enumerate() {
            let crossed = side && below(c) != below(g);
            sides += usize::from(crossed);
            let forked = c.clamped != g.clamped || c.rescaled != g.rescaled;
            clamp += usize::from(forked);
            if first.is_none() && (crossed || forked) {
                first = Some(format!(
                "state {k} {x:?}: CPU-f32 below ρ̃ {} clamped {} (λ̃_y {:e}), GPU-f32 below ρ̃ {} clamped {} \
                 (λ̃_y {:e})",
                below(c),
                c.clamped,
                c.lambda_t_y,
                below(g),
                g.clamped,
                g.lambda_t_y
            ));
            }
        }
        match first {
        None => Ok(()),
        Some(f) => Err(format!(
            "{name}: the branches differ on identical inputs, the side of ρ̃ at {sides} and the guard or the skip at \
             {clamp} of {} \
             states; first: {f}",
            states.len()
        )),
    }
    }

    #[test]
    fn canonicaliser_mirror_branches_agree() {
        let h = GpuHarness::new().expect("a GPU device");
        let mut failures = Vec::new();
        for (name, states) in families() {
            let cpu: Vec<Canonical<f32>> = states.iter().map(canonicalise).collect();
            let g = gpu(&h, &states);
            assert_eq!(g.len(), states.len(), "{name}: the GPU's count");
            let lower = cpu.iter().filter(|c| below(c)).count();
            let clamped = cpu.iter().filter(|c| c.clamped).count();
            eprintln!(
            "canonicaliser_mirror_branches_agree {name}: {} states, CPU-f32 below ρ̃ {lower}, clamped {clamped}",
            states.len()
        );
            if name == "coincident" {
                assert_eq!(
                    clamped,
                    states.len(),
                    "every coincident state reaches the guard on CPU-f32"
                );
            }
            // Generic: both halves. Collinear and band-straddling: the rounding residue of either sign.
            if name != "coincident" {
                assert!(
                    lower > 0 && lower < states.len(),
                    "{name}: both sides of ρ̃ reached"
                );
            }
            if let Err(f) = branches(name, &states, &cpu, &g, name == "generic") {
                failures.push(f);
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    negative_control!(
    canonicaliser_mirror_branches_agree,
    "a GPU output with the old mirror step left in, which reflects the generic states below ρ̃, must fail",
    expected = "the branches differ on identical inputs",
    {
        let states = generic(64, 83);
        let cpu: Vec<Canonical<f32>> = states.iter().map(canonicalise).collect();
        let g: Vec<Canonical<f32>> = cpu.iter().map(|c| mirror_left_in(*c)).collect();
        branches("mirroring", &states, &cpu, &g, true).unwrap();
    }
);

    /// Two dispatches over `states` give the same words, notices included.
    fn twice(a: &[Canonical<f32>], b: &[Canonical<f32>]) -> Result<(), String> {
        let bits = |c: &Canonical<f32>| {
            let mut w: Vec<u32> =
                c.ic.m
                    .iter()
                    .chain(c.ic.r.as_flattened())
                    .chain(c.ic.p.as_flattened())
                    .map(|v| v.to_bits())
                    .collect();
            w.extend([c.i_in, c.lambda, c.phi, c.lambda_t_y].map(f32::to_bits));
            w.extend([u32::from(c.rescaled), u32::from(c.clamped)]);
            w
        };
        match a.iter().zip(b).position(|(x, y)| bits(x) != bits(y)) {
            None => Ok(()),
            Some(k) => Err(format!("the GPU gave two results at state {k}")),
        }
    }

    #[test]
    fn canonicaliser_twice() {
        let h = GpuHarness::new().expect("a GPU device");
        for (name, states) in families() {
            let (a, b) = (gpu(&h, &states), gpu(&h, &states));
            twice(&a, &b).unwrap_or_else(|f| panic!("{name}: {f}"));
        }
    }

    negative_control!(
        canonicaliser_twice,
        "a second result differing in one notice must fail",
        expected = "two results",
        {
            let h = GpuHarness::new().expect("a GPU device");
            let states = generic(64, 83);
            let a = gpu(&h, &states);
            let mut b = a.clone();
            b[5].clamped = !b[5].clamped;
            twice(&a, &b).unwrap();
        }
    );

    // ── canonicaliser_edge_range (round 4) ─────────────────────────────────────────────────────

    /// The `k` of `λ̃_y = −k·δ_λ`: inside the band the old mirror step read and outside it, `10⁻³` either side of 1.
    const EDGE_KS: [f64; 4] = [0.5, 1.0 - 1e-3, 1.0 + 1e-3, 2.0];

    /// A hierarchical f32 state with its inner pair `2^j·(1…2)` long on `+x` from the origin, the third body at
    /// `x₂ ∈ [0.5, 1.5]` and `y₂` set in f64 so that `λ̃_y = √(m₂M₀₁)·y₂/√I_in = −k·δ_λ` (dd_encode §3.2 steps 1a, 0, 3;
    /// with `ρ` on `+x`, `λ_y = y₂`), then rounded to f32; the rounded state's own `λ̃_y`, recomputed at f64, is checked
    /// to land within `10⁻⁵·k` of `−k·δ_λ`, well inside the `10⁻³` margin.
    fn edge_base(rng: &mut SplitMix, j: i32, k: f64) -> Ic<f32> {
        let m = masses(rng).map(|v| f64::from(v as f32));
        let a = f64::from((2f64.powi(j) * f64::from(rng.uniform(1.0, 2.0))) as f32);
        let x2 = f64::from(rng.uniform(0.5, 1.5));
        let m01 = m[0] + m[1];
        let lx = x2 - m[1] * a / m01;
        let i = m[0] * m[1] / m01 * a * a + m[2] * m01 * lx * lx;
        let y2 = -k * DELTA * (i / (m[2] * m01)).sqrt();
        let x = narrow(&Ic {
            m,
            r: [[0.0, 0.0], [a, 0.0], [x2, y2]],
            p: momenta(rng),
        });
        let r = x.r.map(|v| v.map(f64::from));
        let mf = x.m.map(f64::from);
        let com = [0, 1].map(|c| (0..3).map(|b| mf[b] * r[b][c]).sum::<f64>());
        let i_in: f64 = (0..3)
            .map(|b| mf[b] * ((r[b][0] - com[0]).powi(2) + (r[b][1] - com[1]).powi(2)))
            .sum();
        let landed = (mf[2] * (mf[0] + mf[1])).sqrt() * r[2][1] / i_in.sqrt() / DELTA;
        assert!(
            (landed + k).abs() <= 1e-5 * k,
            "the construction missed λ̃_y = −{k}·δ_λ: {landed}·δ_λ at 2^{j}"
        );
        x
    }

    /// `x` turned by `q` exact quarter turns, reflected (`y → −y`) where `flip`, and its positions scaled by `2^e`.
    fn edge_variant(x: &Ic<f32>, q: usize, flip: bool, e: i32) -> Ic<f32> {
        let s = 2f32.powi(e);
        let f = |v: [f32; 2]| {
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

    /// `x`, scaled from `unscaled` by a power of two, kept every coordinate and pair difference a finite normal (or a 0
    /// where `unscaled` had one), and its CoM-frame `I_in` is a finite normal f32: the scaling was exact, the state is in
    /// the decision's domain, and the GPU does no arithmetic on `∞`.
    fn edge_in_range(x: &Ic<f32>, unscaled: &Ic<f32>) -> bool {
        let values = |r: [[f32; 2]; 3]| {
            let mut out: Vec<f32> = r.iter().flatten().copied().collect();
            for (i, j) in [(0, 1), (0, 2), (1, 2)] {
                out.extend([r[j][0] - r[i][0], r[j][1] - r[i][1]]);
            }
            out
        };
        let exact = values(x.r)
            .into_iter()
            .zip(values(unscaled.r))
            .all(|(q, u)| {
                (q == 0.0 && u == 0.0) || (q.is_finite() && q.abs() >= f32::MIN_POSITIVE)
            });
        let r = x.r.map(|v| v.map(f64::from));
        let m = x.m.map(f64::from);
        let com = [0, 1].map(|c| (0..3).map(|b| m[b] * r[b][c]).sum::<f64>());
        let i_in: f64 = (0..3)
            .map(|b| m[b] * ((r[b][0] - com[0]).powi(2) + (r[b][1] - com[1]).powi(2)))
            .sum();
        exact && i_in < f64::from(f32::MAX) / 4.0 && i_in > 4.0 * f64::from(f32::MIN_POSITIVE)
    }

    /// The hierarchical edge states at every ratio, `k`, quarter turn, reflection and scale in range, each with its side
    /// of `ρ̃`: below it (`λ̃_y < 0`) iff unreflected, at every `k`.
    fn edge_states() -> Vec<(Ic<f32>, bool)> {
        let mut rng = SplitMix::new(2207);
        let mut out = Vec::new();
        for j in [0, -10, -20, -30, -40] {
            for k in EDGE_KS {
                for _ in 0..16 {
                    let x = edge_base(&mut rng, j, k);
                    for e in [-60, -40, -20, 0, 20, 40, 60] {
                        for q in 0..4 {
                            for flip in [false, true] {
                                let v = edge_variant(&x, q, flip, e);
                                if edge_in_range(&v, &edge_variant(&x, q, flip, 0)) {
                                    out.push((v, !flip));
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// One backend's outputs' sides of `ρ̃`, `sides` ([`below`]), on the edge states against the inputs': `C` takes no
    /// mirror, so each output is below `ρ̃` iff its input is. `Err` counts the misses and names the first.
    fn edge_range(states: &[(Ic<f32>, bool)], sides: &[bool], name: &str) -> Result<(), String> {
        let misses: Vec<usize> = (0..states.len())
            .filter(|&s| sides[s] != states[s].1)
            .collect();
        match misses.first() {
        None => Ok(()),
        Some(&s) => Err(format!(
            "{name} moves λ̃_y across ρ̃ on {} of {} hierarchical edge states; first: state {s}, below ρ̃ must be {} \
             ({:?})",
            misses.len(),
            states.len(),
            states[s].1,
            states[s].0
        )),
    }
    }

    #[test]
    fn canonicaliser_edge_range() {
        let h = GpuHarness::new().expect("a GPU device");
        let states = edge_states();
        let ics: Vec<Ic<f32>> = states.iter().map(|s| s.0).collect();
        let lower = states.iter().filter(|s| s.1).count();
        assert!(
            states.len() > 5000 && lower > 0 && lower < states.len(),
            "the edge states: {} in range, {lower} below ρ̃",
            states.len()
        );
        let g: Vec<bool> = gpu(&h, &ics).iter().map(below).collect();
        assert_eq!(g.len(), ics.len(), "the GPU's count");
        let cpu: Vec<bool> = ics.iter().map(|x| below(&canonicalise(x))).collect();
        let failures: Vec<String> = [("GPU-f32", &g), ("CPU-f32", &cpu)]
            .into_iter()
            .filter_map(|(name, sides)| edge_range(&states, sides, name).err())
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        eprintln!(
        "canonicaliser_edge_range: {} hierarchical states (inner pair to 2^-40, scaled 2^±60, I_in normal) at \
         λ̃_y = ∓k·δ_λ, k = {EDGE_KS:?}: GPU-f32 and CPU-f32 each keep the {lower} unreflected below ρ̃ and the rest \
         above it",
        states.len()
    );
    }

    negative_control!(
    canonicaliser_edge_range,
    "C with the old mirror step left in reflects the unreflected states past the band's edge and must fail",
    expected = "a mirroring C moves",
    {
        let states = edge_states();
        let sides: Vec<bool> = states
            .iter()
            .map(|s| below(&mirror_left_in(canonicalise(&s.0))))
            .collect();
        edge_range(&states, &sides, "a mirroring C").unwrap();
    }
);
}

/// The canonicaliser's branches on the GPU over edge, subnormal and coincident states.
/// The names carry `canonicaliser_` so CI's Metal and lavapipe steps select them. The binary reads
/// `target/spirv/kernel.wgsl`, which `cargo xtask build-kernel` writes.
///
/// **Tolerances** (applied per a test's bound). `I = 1` on the GPU: 16 f32 eps (WGSL's `sqrt` and division
/// carry ulp bounds, not correct rounding).
///
/// **Domain** (pitfalls §10): `C` alone on states held fixed; no trajectory. **PIT-10:** the claim is for identical
/// inputs.
///
/// Each test has a registered negative control.
mod canonicaliser_edge_families {
    use std::path::Path;

    use engine::contract::fast_math::FastMath;
    use engine::decode_dispatch::canonicalise_gpu;
    use kernel::canon::{canonicalise, Canonical};
    use kernel::decode::{decode, Ic, Latent};
    use kernel::generated::links::Defaults;
    use kernel::real::IeeeBits;
    use validation::decode_f32_eps::SplitMix;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn wgsl() -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv/kernel.wgsl"),
        )
        .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
    }

    fn gpu(h: &GpuHarness, ics: &[Ic<f32>]) -> Vec<Canonical<f32>> {
        canonicalise_gpu(h.device(), h.queue(), &wgsl(), ics, FastMath::default())
            .expect("the canonicalise dispatch")
    }

    fn narrow(x: &Ic<f64>) -> Ic<f32> {
        Ic {
            m: x.m.map(|v| v as f32),
            r: x.r.map(|v| v.map(|c| c as f32)),
            p: x.p.map(|v| v.map(|c| c as f32)),
        }
    }

    fn widen(x: &Ic<f32>) -> Ic<f64> {
        Ic {
            m: x.m.map(f64::from),
            r: x.r.map(|v| v.map(f64::from)),
            p: x.p.map(|v| v.map(f64::from)),
        }
    }

    /// `log₂ v` for `v` a power of two.
    fn log2_exact(v: f64) -> i32 {
        let e = v.log2().round() as i32;
        assert!(2f64.powi(e) == v, "{v} is not a power of two");
        e
    }

    /// Masses `(¼, ¼, ½)`, `r₀ = (−1−f, −g)`, `r₁ = (−1+f, −g)`, `r₂ = (1, g)`: `I_in = 1 + g² + f²/2` exactly, an even
    /// exponent `e` taken as `g = 2^{e/2}` and an odd one as `f`, with `f²/2 = 2^e`.
    fn above(exps: &[i32]) -> Ic<f32> {
        let (mut f, mut g) = (0.0f64, 0.0f64);
        for &e in exps {
            if e % 2 == 0 {
                g = 2f64.powi(e / 2);
            } else {
                f = 2f64.powi((e + 1) / 2);
            }
        }
        narrow(&Ic {
            m: [0.25, 0.25, 0.5],
            r: [[-1.0 - f, -g], [-1.0 + f, -g], [1.0, g]],
            p: [[0.3, -0.2], [-0.1, 0.4], [-0.1, -0.1]],
        })
    }

    /// Masses `((1−μ)/2, (1−μ)/2, μ)`, `r₀ = (1, 0)`, `r₁ = (−1, 0)`, `r₂ = 0`: `I_in = 1 − μ` exactly.
    fn below(mu: f64) -> Ic<f32> {
        narrow(&Ic {
            m: [(1.0 - mu) / 2.0, (1.0 - mu) / 2.0, mu],
            r: [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]],
            p: [[0.3, -0.2], [-0.1, 0.4], [-0.2, -0.2]],
        })
    }

    /// The exact-`I` states at `1 ± τ_I`, inside and just outside, each with whether step 0 runs.
    fn edge_states() -> Vec<(Ic<f32>, bool)> {
        let tau = f64::from(f32::TAU_I);
        let e = f64::from(f32::EPSILON);
        let (t, k) = (log2_exact(tau), log2_exact(e));
        let extra = if (t - k) % 2 == 0 { k + 1 } else { k };
        vec![
            (above(&[]), false),
            (above(&[t - 1]), false),
            (above(&[t]), false),
            (above(&[t, extra]), true),
            (above(&[t + 2]), true),
            (below(tau / 2.0), false),
            (below(tau), false),
            (below(tau + e / 2.0), true),
            (below(2.0 * tau), true),
        ]
    }

    /// f32 states at coordinates near `1e-36`, the inner pair `1..=7` ulps apart per axis (a subnormal difference), the
    /// third body about `1e-36` off.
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

    /// Three coincident bodies at each point, with nonzero momenta.
    fn coincident_states() -> Vec<Ic<f32>> {
        [
            [0.0, 0.0],
            [0.3, -0.7],
            [-1.0e-20, 3.0e-21],
            [1.0e18, -2.5e17],
            [-7.0, 1.0e-3],
        ]
        .iter()
        .map(|&q| {
            narrow(&Ic {
                m: [0.25, 0.375, 0.375],
                r: [q, q, q],
                p: [[0.5, -0.25], [-0.25, 0.75], [-0.25, -0.5]],
            })
        })
        .collect()
    }

    /// Generic states (masses ≥ 0.2 before normalising, bodies ≥ 0.3 apart, off the origin, moving) scaled by `s`
    /// (`r ← s·r`, `p ← p/√s`).
    fn scaled_states(n: usize, seed: u64, scales: &[f64]) -> Vec<Ic<f32>> {
        let mut rng = SplitMix::new(seed);
        let mut out = Vec::new();
        while out.len() < n * scales.len() {
            let w = [0; 3].map(|_| f64::from(rng.uniform(0.2, 1.2)));
            let t: f64 = w.iter().sum();
            let a = [0; 2].map(|_| f64::from(rng.uniform(-1.0, 1.0)));
            let r = [0; 3].map(|_| {
                [
                    f64::from(rng.uniform(-1.0, 1.0)) + a[0],
                    f64::from(rng.uniform(-1.0, 1.0)) + a[1],
                ]
            });
            let p = [0; 3].map(|_| {
                [
                    f64::from(rng.uniform(-0.5, 0.5)),
                    f64::from(rng.uniform(-0.5, 0.5)),
                ]
            });
            let apart = [(0, 1), (0, 2), (1, 2)].iter().all(|&(i, j)| {
                ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt() >= 0.3
            });
            if !apart {
                continue;
            }
            for &s in scales {
                out.push(narrow(&Ic {
                    m: w.map(|v| v / t),
                    r: r.map(|v| v.map(|c| c * s)),
                    p: p.map(|v| v.map(|c| c / s.sqrt())),
                }));
            }
        }
        out
    }

    const SCALES: [f64; 8] = [1e-37, 1e-30, 1e-25, 3e-23, 1e-19, 3e19, 1e30, 1e37];

    fn canonical_decodes(n: usize, seed: u64) -> Vec<Ic<f32>> {
        let mut rng = SplitMix::new(seed);
        (0..n)
            .map(|_| {
                let z = [0; 8].map(|_| rng.uniform(-4.0, 4.0));
                decode::<Defaults, f32>(&Latent::new(z)).ic
            })
            .collect()
    }

    fn families() -> Vec<(&'static str, Vec<Ic<f32>>)> {
        let sub = subnormal_states(1000, 0x5ab);
        let pairs = sub
            .iter()
            .take(200)
            .map(|x| Ic {
                r: [x.r[0], x.r[0], x.r[2]],
                ..*x
            })
            .collect();
        vec![
            (
                "the τ_I edge",
                edge_states().into_iter().map(|s| s.0).collect(),
            ),
            ("subnormal differences", sub),
            ("coincident inner pairs", pairs),
            ("coincident bodies", coincident_states()),
            ("scaled", scaled_states(64, 47, &SCALES)),
            ("canonical decodes", canonical_decodes(1000, 0x4747)),
        ]
    }

    /// The branches of each backend's `C` on `ics`: `(lookup_rescaled, lookup_clamped)`, and where the
    /// CPU skipped step 0, the GPU's `λ` 1 by its bits. `Err` counts the disagreements and names the first.
    fn branches(
        name: &str,
        ics: &[Ic<f32>],
        cpu: &[Canonical<f32>],
        g: &[Canonical<f32>],
    ) -> Result<(), String> {
        let flags = |c: &Canonical<f32>| (c.rescaled, c.clamped);
        let bad: Vec<usize> = (0..ics.len())
            .filter(|&i| {
                flags(&cpu[i]) != flags(&g[i])
                    || (!cpu[i].rescaled && g[i].lambda.to_bits() != 1.0f32.to_bits())
            })
            .collect();
        match bad.first() {
        None => Ok(()),
        Some(&i) => Err(format!(
            "{name}: CPU-f32 and GPU-f32 differ on {} of {} states; first, state {i}: (rescaled, clamped) \
             CPU {:?} GPU {:?}, GPU λ = {:e}; {:?}",
            bad.len(),
            ics.len(),
            flags(&cpu[i]),
            flags(&g[i]),
            g[i].lambda,
            ics[i]
        )),
    }
    }

    #[test]
    fn canonicaliser_skip_and_guard_branches_agree() {
        let h = GpuHarness::new().expect("a GPU device");
        let mut failures = Vec::new();
        let mut summary = Vec::new();
        for (name, ics) in families() {
            let g = gpu(&h, &ics);
            assert_eq!(g.len(), ics.len(), "{name}: the GPU's count");
            let cpu: Vec<Canonical<f32>> = ics.iter().map(canonicalise).collect();
            let count = |f: fn(&Canonical<f32>) -> bool| cpu.iter().filter(|c| f(c)).count();
            summary.push(format!(
                "{name}: {} states ({} rescaled, {} clamped)",
                ics.len(),
                count(|c| c.rescaled),
                count(|c| c.clamped)
            ));
            if let Err(e) = branches(name, &ics, &cpu, &g) {
                failures.push(e);
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        println!(
            "canonicaliser_skip_and_guard_branches_agree on {}: the same skip and guard; {}",
            h.adapter_info().name,
            summary.join("; ")
        );
    }

    negative_control!(
    canonicaliser_skip_and_guard_branches_agree,
    "the CPU's result for the state at 1 + τ_I read against the GPU's for the state just above it differs in the \
     skip, so the comparison must fail",
    expected = "differ on",
    {
        let h = GpuHarness::new().expect("a GPU device");
        let edge = edge_states();
        let ics = [edge[2].0];
        let g = gpu(&h, &[edge[3].0]);
        let cpu = [canonicalise(&ics[0])];
        branches("swapped", &ics, &cpu, &g).unwrap();
    }
);

    /// `Σmᵢ‖rᵢ − R_com‖²`, in f64.
    fn inertia(x: &Ic<f64>) -> f64 {
        let t: f64 = x.m.iter().sum();
        let c = [0, 1].map(|k| (0..3).map(|i| x.m[i] * x.r[i][k]).sum::<f64>() / t);
        (0..3)
            .map(|i| x.m[i] * ((x.r[i][0] - c[0]).powi(2) + (x.r[i][1] - c[1]).powi(2)))
            .sum()
    }

    /// One GPU output against every output finite; the bodies apart, `I = 1` within 16 f32 eps; the bodies
    /// coincident, `p = 0`, `λ = 1`, `φ = +0`.
    fn check_output(c: &Canonical<f32>, coincident: bool, at: &str) -> Result<f64, String> {
        let w = widen(&c.ic);
        let finite =
            w.r.iter()
                .chain(w.p.iter())
                .all(|v| v[0].is_finite() && v[1].is_finite())
                && c.lambda.is_finite()
                && c.phi.is_finite()
                && c.lambda_t_y.is_finite();
        if !finite {
            return Err(format!("{at}: an output is not finite: {c:?}"));
        }
        if coincident {
            let zero_p = w.p.iter().all(|v| v[0] == 0.0 && v[1] == 0.0);
            return if zero_p && c.lambda == 1.0 && c.phi.to_bits() == 0 && c.clamped && !c.rescaled
            {
                Ok(0.0)
            } else {
                Err(format!("{at}: not the coincident select: {c:?}"))
            };
        }
        let err = (inertia(&w) - 1.0).abs() / f64::from(f32::EPSILON);
        if err > 16.0 {
            return Err(format!("{at}: I after C is 1 to {err} eps"));
        }
        Ok(err)
    }

    #[test]
    fn canonicaliser_range() {
        let h = GpuHarness::new().expect("a GPU device");
        let scaled = scaled_states(64, 47, &SCALES);
        let coincident = coincident_states();
        let g = gpu(&h, &scaled);
        let gc = gpu(&h, &coincident);
        let mut worst = 0.0f64;
        let mut failures = Vec::new();
        for (i, c) in g.iter().enumerate() {
            match check_output(
                c,
                false,
                &format!("scaled state {i} (s = {:e})", SCALES[i % SCALES.len()]),
            ) {
                Ok(e) => worst = worst.max(e),
                Err(e) => failures.push(e),
            }
        }
        for (i, c) in gc.iter().enumerate() {
            if let Err(e) = check_output(c, true, &format!("coincident state {i}")) {
                failures.push(e);
            }
        }
        assert!(
            failures.is_empty(),
            "{} failures; first: {}",
            failures.len(),
            failures.first().map(String::as_str).unwrap_or("")
        );
        println!(
        "canonicaliser_range on {}: {} scaled states at {SCALES:?}, every output finite, I = 1 to {worst} eps; \
         {} coincident states keep the select",
        h.adapter_info().name,
        g.len(),
        gc.len()
    );
    }

    negative_control!(
        canonicaliser_range,
        "a GPU output with its positions doubled is at I = 4, so the check must fail",
        expected = "I after C is 1 to",
        {
            let h = GpuHarness::new().expect("a GPU device");
            let mut c = gpu(&h, &scaled_states(1, 47, &[1.0]))[0];
            c.ic.r = c.ic.r.map(|v| v.map(|k| 2.0 * k));
            check_output(&c, false, "doubled").unwrap();
        }
    );
}
