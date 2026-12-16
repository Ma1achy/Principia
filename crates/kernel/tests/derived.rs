//! The read side's Rust target (lowering Part 3a; payload §4–§6), `kernel::payload`'s generated `read_side.rs`, for the
//! kernel and the host: the same properties `ledger/tests/all/derived.rs` checks on the WGSL target, each test named with
//! `rust` after its requirement's filter, and the two targets' parity on the GPU (`read_side_parity`).
//! - `derived_not_stored`: `ftle` equals a reference with the partial renorm interval finalised.
//! - `ftle_baked_out`: with FTLE baked out, `ftle` reads NaN and `ftle_valid` is false.
//! - `read_type_both_tiers`: both variants unpack into the one `SimState`; with the tier off, `ftle` reads NaN.
//! - `total_substeps_resume`: a resumed `total_substeps` equals the uninterrupted sum; the proxy is ⌊log₂⌋ over all
//!   of u32.
//! - `diffusion_slope`: `diffusion` is NaN and invalid for `n < 2`; a latched sample uses its own `n`.
//! - `ftle_valid_truth_table`: `ftle_valid`'s truth table, with the failed-sum clause: false where `S` is the
//!   mark of a shadow whose sum went non-finite, `S_FAILED_BITS`, and only there (`ftle_valid_rust_false_on_the_failed_sum`,
//!   `s_failed_bits_are_f32_max`).
//! - `tier_absent_nan_bits`: the tier-absent reads are lowering Part 3a's bits.
//! - `time_fraction`: the time fractions at a zero horizon and at it.
//! - `current_drift`: the current drifts `energy_drift = H(r, p) − E_0` and `Lz_drift = L_z(r, p) − Lz_0`,
//!   computed at read (payload §5; dd_generation_root §3.8), against hand-computed configurations and an f64 host
//!   reference, and the two targets' agreement on them on the GPU.
//! - `shape_twin`: the read side's shape point `n`, `kernel::shape::shape` in Rust and its WGSL transcription, each
//!   within a running error bound of an f64 reference of the same map, and the two within the sum on the GPU.
//!
//! Each check takes the read as a function, so its control runs the same check on a read with one fault and shows it
//! fails (pitfalls §9).

use core::mem::offset_of;

use kernel::payload::*;
use proptest::prelude::*;
use validation::gpu::GpuHarness;
use validation::{negative_control, prop};

/// The default landing grid, `Δ_sync` = 1/8, that these records are marched and read on.
const SYNC_QUANTUM: f32 = 0.125;

/// Lowering Part 3a's canonical quiet NaN and unbound word.
const QNAN: u32 = 0x7fc0_0000;
const UNBOUND: [u32; 4] = [0, 0, 0, 0xfe00_0000];

/// One read: the FTLE variant's stored state (the base variant is the same less the shadow), which variant is read,
/// the word and ensemble arguments, the sample's `ICDescriptor` masses, and the sim-key values.
#[derive(Clone, Copy, Debug)]
struct Case {
    state: SimStateFTLE,
    masses: [f32; 3],
    ftle_variant: bool,
    word: [u32; 4],
    has_word: bool,
    spread: f32,
    has_ensemble: bool,
    params: ReadParams,
}

/// A read: the generated unpacks ([`generated_read`]), or a control's faulty one.
type Read = fn(&Case) -> SimState;

/// `c.state` as `SimStateBase`: the shadow dropped.
fn base(s: &SimStateFTLE) -> SimStateBase {
    SimStateBase {
        r: s.r,
        p: s.p,
        S: s.S,
        theta: s.theta,
        mean_y: s.mean_y,
        C_ty: s.C_ty,
        E_0: s.E_0,
        Lz_0: s.Lz_0,
        packed_a: s.packed_a,
        packed_b: s.packed_b,
        times: s.times,
        total_substeps: s.total_substeps,
        budget_bits: s.budget_bits,
        dE_reg: s.dE_reg,
        closure_min: s.closure_min,
        closure_step: s.closure_step,
        _reserved: s._reserved,
        coll_floor_bits: s.coll_floor_bits,
        _nhat_lag_0: s._nhat_lag_0,
        _nhat_lag_1: s._nhat_lag_1,
        _nhat_lag_2: s._nhat_lag_2,
        _dmin_d2: s._dmin_d2,
        _march_bits: s._march_bits,
        _tail: [],
    }
}

/// The case read through the generated unpack of its variant.
fn generated_read(c: &Case) -> SimState {
    let (word, spread, m, p) = (c.word, c.spread, c.masses, &c.params);
    if c.ftle_variant {
        sim_state_from_ftle(&c.state, word, c.has_word, spread, c.has_ensemble, m, p)
    } else {
        sim_state_from_base(
            &base(&c.state),
            word,
            c.has_word,
            spread,
            c.has_ensemble,
            m,
            p,
        )
    }
}

/// The ticks in one landing at the default tick `τ` = 0.001 and `Δ_sync` = 1/8: 125, so the landings a tick `t` has
/// completed are `t / 125` (docs/design/principia_one_march.md, "Event times keep 0.001 resolution").
const M: u32 = 125;

/// The landings completed by tick `t` at the default tick: `⌊t·τ/Δ_sync⌋ = ⌊t/125⌋`.
fn n_land(t: u32) -> u32 {
    t / M
}

/// The tick most fixtures sit at: 1000, landing 8, four renormalisations of [`marching`]'s two landings.
const AT: u32 = 1000;

/// A bounded sample at tick `n` whose shadow sits `ratio · δ₀` (δ₀ = 1e-6) from it along `r[0].x`, `S` = 2, `C_ty` = 3,
/// `E_0` = −1, `Lz_0` = 0.1, read from the FTLE variant with the word bound, E ≥ 1, masses (0.25, 0.35, 0.4), the tick
/// `dt_macro` 0.001, `n_renorm` 2 landings and horizon 10000 ticks.
fn marching(n: u32, ratio: f32) -> Case {
    let r = [[0.5, -0.25], [-0.75, 0.125], [0.25, 0.125]];
    let p = [[0.1, 0.2], [-0.3, 0.05], [0.2, -0.25]];
    let mut r_sh = r;
    r_sh[0][0] += ratio * 1e-6;
    let state = SimStateFTLE {
        r,
        p,
        r_sh,
        p_sh: p,
        S: 2.0,
        theta: 7.0,
        C_ty: 3.0,
        E_0: -1.0,
        Lz_0: 0.1,
        packed_a: set_state(PA_D_MIN_UNSET << 16, STATE_BOUNDED),
        times: n | (n / 2) << 16,
        total_substeps: 1000,
        budget_bits: 0,
        dE_reg: 0,
        closure_step: 9,
        ..SimStateFTLE::default()
    };
    Case {
        state,
        masses: [0.25, 0.35, 0.4],
        ftle_variant: true,
        word: [1, 2, 3, 4 << 25],
        has_word: true,
        spread: 0.5,
        has_ensemble: true,
        params: ReadParams {
            dt_macro: 0.001,
            delta_0: 1e-6,
            n_renorm: 2,
            horizon_steps: 10_000,
            delta_sync: 0.125,
        },
    }
}

/// `c` at tick `n` (`t_end_step`), `t_dmin_step` kept.
fn at_step(mut c: Case, n: u32) -> Case {
    c.state.times = (c.state.times & 0xffff_0000) | n;
    c
}

/// `S_final / (n · dt)`, `S_final = S + ln(δ/δ₀)`, in f64 from the stored f32 values (payload §5), and the f32
/// read's error bound against it ([`ftle_bound`]).
fn ftle_reference(c: &Case) -> (f64, f64) {
    let s = &c.state;
    let sq = |a: &[[f32; 2]; 3], b: &[[f32; 2]; 3]| -> f64 {
        let a = a.iter().flatten();
        a.zip(b.iter().flatten())
            .map(|(&x, &y)| (f64::from(y) - f64::from(x)).powi(2))
            .sum()
    };
    let delta = (sq(&s.r, &s.r_sh) + sq(&s.p, &s.p_sh)).sqrt();
    let l = (delta / f64::from(c.params.delta_0)).ln();
    let s_final = f64::from(s.S) + l;
    let n_dt = f64::from(tm_t_end_step(s.times)) * f64::from(c.params.dt_macro);
    (s_final / n_dt, ftle_bound(l, s_final, n_dt))
}

/// `C_ty / C_tt(n)`, `C_tt(n) = h²·n(n²−1)/12`, `n` the landings and `h = Δ_sync`, in f64 (payload §4).
fn diffusion_reference(c_ty: f32, n: u32, h: f32) -> f64 {
    let (n, h) = (f64::from(n), f64::from(h));
    f64::from(c_ty) / (h * h * n * (n * n - 1.0) / 12.0)
}

/// The f32 unit roundoff, `2⁻²⁴`: a correctly rounded f32 `+ − ×` is within `U` of the exact result, relatively.
/// The bounds below take WGSL's stated accuracies (WGSL § "Floating Point Accuracy"), the looser target's: `x / y`
/// within 2.5 ULP (at most `5U` relative), `sqrt` inherited from `1 / inverseSqrt` (2 + 2.5 ULP, at most `9U`), and
/// `log` within an absolute `2⁻²¹` (`8U`) on [0.5, 2] and 3 ULP (`6U` relative) outside it. Rust's `/`, `sqrt` and
/// `ln` are within those, so a Rust read meets the same bound. A sum of `k` non-negative rounded terms, in any order,
/// is within `γ_k ≈ kU` (Higham, *Accuracy and Stability of Numerical Algorithms*, §3.1), so the GPU's reassociation
/// does not loosen them. The f64 reference's own error, ~1e-16, is covered by rounding each constant up.
const U: f64 = f32::EPSILON as f64 / 2.0;

/// The f32 `ftle`'s worst-case error against [`ftle_reference`]'s f64 value, derived from the read's operations:
/// - `δ²`: 12 differences and 12 squares, each term within `3U`, summed within `11U` more: `14U` relative;
/// - `δ = sqrt(δ²)`: half of `14U`, plus `sqrt`'s `9U`: `16U`; `δ / δ₀`: `5U` more, `21U`;
/// - `L = ln(δ/δ₀)`: its argument's `21U` becomes an absolute `22U`, plus `log`'s own, at most `8U + 6U·|L|`;
/// - `S + L`: `U·|S_final|` more, so `S_final` is within `30U + 6U·|L| + U·|S_final|` absolutely;
/// - `/ (f32(n) · dt)`: `f32(n)` is exact (`n < 2²⁴`), the product `U`, the division `5U`: `7U·|ftle|` with the
///   second-order terms, and `|ftle| = |S_final| / (n·dt)`.
///
/// Rounded up: `U·(32 + 8·|L| + 10·|S_final|) / (n·dt)`.
fn ftle_bound(l: f64, s_final: f64, n_dt: f64) -> f64 {
    U * (32.0 + 8.0 * l.abs() + 10.0 * s_final.abs()) / n_dt
}

/// The f32 `diffusion`'s worst-case error against [`diffusion_reference`]'s, relative: `f32(n)`, `n − 1` and `n + 1`
/// are exact (`n < 2²⁴`), the four products `h·h·m·(m−1)·(m+1)` within `U` each, the two divisions (`/ 12`,
/// `C_ty / C_tt`) within `5U` each: `γ_14`, rounded up to `15U`.
const DIFFUSION_REL: f64 = 15.0 * U;

/// Whether `got` is within `bound` of `want`.
fn close(got: f32, want: f64, bound: f64) -> bool {
    (f64::from(got) - want).abs() <= bound
}

// ── derived_not_stored ────────────────────────────────────────────────────────────────────────────────────────────

/// Each case's `ftle`, through `read`, against [`ftle_reference`].
fn check_ftle_reference(read: Read, cases: &[Case]) {
    for c in cases {
        let got = read(c);
        assert!(got.ftle_valid, "ftle_valid is false for {c:?}");
        let (want, bound) = ftle_reference(c);
        assert!(
            close(got.ftle, want, bound),
            "ftle {} differs from the finalised reference {want} for {c:?}",
            got.ftle
        );
    }
}

/// Payload §5's example: renormalised every 2 landings, read between renormalisations and between landings.
fn partial_interval() -> Vec<Case> {
    [300, 610, 999, 1130].map(|n| marching(n, 50.0)).to_vec()
}

#[test]
fn derived_not_stored_rust_ftle_finalises_the_partial_interval() {
    check_ftle_reference(generated_read, &partial_interval());
}

negative_control!(
    derived_not_stored_rust_ftle_finalises_the_partial_interval,
    "plain S/t, the unfinished interval dropped, must fail the reference",
    expected = "differs from the finalised reference",
    check_ftle_reference(
        |c| {
            let mut s = generated_read(c);
            let n = tm_t_end_step(c.state.times) as f32;
            s.ftle = c.state.S / (n * c.params.dt_macro);
            s
        },
        &partial_interval()
    )
);

/// 64 cases from `seed`: positions and momenta in [−2, 2], the shadow `ratio · δ₀` off along a random direction, `S`,
/// `δ₀`, the tick `n` and `n_renorm` (landings, at most 64) drawn, `n` at least `n_renorm` landings; each state a
/// resolved outcome or running. The tick is the default's, where `n_land = n / 125` exactly on both targets.
fn random_cases(seed: u64) -> Vec<Case> {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..64)
        .map(|_| {
            let mut c = marching(AT, 50.0);
            let mut v = [[[0f32; 2]; 3]; 2];
            v.iter_mut()
                .flatten()
                .flatten()
                .for_each(|x| *x = (4.0 * next() - 2.0) as f32);
            let delta_0 = 10f64.powf(-5.0 + 3.0 * next());
            let ratio = 2.0 + 998.0 * next();
            let mut dir = [0f64; 12];
            dir.iter_mut().for_each(|d| *d = next() - 0.5);
            let norm = dir.iter().map(|d| d * d).sum::<f64>().sqrt();
            let mut sh = v;
            for (k, x) in sh.iter_mut().flatten().flatten().enumerate() {
                *x = (f64::from(*x) + ratio * delta_0 * dir[k] / norm) as f32;
            }
            let n_renorm = 1 + (next() * 64.0) as u32;
            let n = n_renorm * M + (next() * f64::from(65535 - n_renorm * M)) as u32;
            (c.state.r, c.state.p, c.state.r_sh, c.state.p_sh) = (v[0], v[1], sh[0], sh[1]);
            c.state.S = (50.0 * next()) as f32;
            c.state.theta = (200.0 * next() - 100.0) as f32;
            c.state.packed_a = set_state(c.state.packed_a, (next() * 4.0) as u32);
            c.state.total_substeps = (next() * f64::from(u32::MAX)) as u32;
            c.params.delta_0 = delta_0 as f32;
            c.params.n_renorm = n_renorm;
            c.params.horizon_steps = n + (next() * f64::from(65535 - n)) as u32;
            c.masses = [0, 1, 2].map(|_| (0.05 + 0.95 * next()) as f32);
            c.state.E_0 = (8.0 * next() - 4.0) as f32;
            c.state.Lz_0 = (8.0 * next() - 4.0) as f32;
            at_step(c, n)
        })
        .collect()
}

#[test]
fn derived_not_stored_rust_ftle_property_matches_the_finalised_reference() {
    prop::run(&any::<u64>(), |seed| {
        check_ftle_reference(generated_read, &random_cases(seed));
        Ok(())
    });
}

negative_control!(
    derived_not_stored_rust_ftle_property_matches_the_finalised_reference,
    "dividing by the completed renormalisations' time instead of n·dt must fail the reference",
    expected = "differs from the finalised reference",
    check_ftle_reference(
        |c| {
            let mut s = generated_read(c);
            let land = n_land(tm_t_end_step(c.state.times));
            let done = (land - land % c.params.n_renorm) * M;
            s.ftle *= tm_t_end_step(c.state.times) as f32 / done as f32;
            s
        },
        &partial_interval()
    )
);

// ── ftle_baked_out ────────────────────────────────────────────────────────────────────────────────────────────────

/// A sample with every other `ftle_valid` clause true, read from `SimStateBase`: `ftle` is the canonical quiet NaN and
/// `ftle_valid` false.
fn check_ftle_baked_out(read: Read) {
    let mut c = marching(AT, 50.0);
    c.ftle_variant = false;
    let got = read(&c);
    assert!(!got.ftle_valid, "ftle_valid is true with FTLE baked out");
    assert_eq!(
        got.ftle.to_bits(),
        QNAN,
        "ftle reads {:#010x} with FTLE baked out, not the canonical quiet NaN",
        got.ftle.to_bits()
    );
}

#[test]
fn ftle_baked_out_rust_reads_nan_and_is_invalid() {
    check_ftle_baked_out(generated_read);
}

negative_control!(
    ftle_baked_out_rust_reads_nan_and_is_invalid,
    "a base read that returns the stored S as ftle must fail",
    expected = "with FTLE baked out, not the canonical quiet NaN",
    check_ftle_baked_out(|c| {
        let mut s = generated_read(c);
        s.ftle = c.state.S;
        s
    })
);

// ── read_type_both_tiers ──────────────────────────────────────────────────────────────────────────────────────────

/// One case read from each variant gives one `SimState` (the type is the same by construction): every member but
/// `ftle`, `ftle_valid` and the shadow agrees, and the variant without the shadow reads `ftle` and every component of
/// `r_sh` and `p_sh` as the canonical quiet NaN (lowering Part 3a).
fn check_both_tiers(read: Read) {
    let on = marching(AT, 50.0);
    let off = Case {
        ftle_variant: false,
        ..on
    };
    let (a, b) = (read(&on), read(&off));
    assert_eq!(
        b.ftle.to_bits(),
        QNAN,
        "the tier without the shadow reads ftle {:#010x}, not the canonical quiet NaN",
        b.ftle.to_bits()
    );
    let shadow: Vec<u32> = [b.r_sh, b.p_sh]
        .iter()
        .flatten()
        .flatten()
        .map(|x| x.to_bits())
        .collect();
    assert!(
        shadow.iter().all(|&x| x == QNAN),
        "the tier without the shadow reads r_sh and p_sh {shadow:#010x?}, not the canonical quiet NaN"
    );
    let strip = |s: SimState| SimState {
        ftle: 0.0,
        ftle_valid: false,
        r_sh: [[0.0; 2]; 3],
        p_sh: [[0.0; 2]; 3],
        ..s
    };
    assert_eq!(
        strip(a),
        strip(b),
        "the tiers' reads differ beyond ftle and the shadow"
    );
}

#[test]
fn read_type_both_tiers_rust_one_type_ftle_off_reads_nan() {
    check_both_tiers(generated_read);
}

negative_control!(
    read_type_both_tiers_rust_one_type_ftle_off_reads_nan,
    "a read that computes ftle at both tiers must fail",
    expected = "not the canonical quiet NaN",
    check_both_tiers(|c| generated_read(&Case {
        ftle_variant: true,
        ..*c
    }))
);

#[test]
fn read_type_both_tiers_rust_shadow_off_reads_nan() {
    check_both_tiers(generated_read);
}

negative_control!(
    read_type_both_tiers_rust_shadow_off_reads_nan,
    "a base read that reads the shadow as zero must fail",
    expected = "reads r_sh and p_sh",
    check_both_tiers(|c| {
        let mut s = generated_read(c);
        if !c.ftle_variant {
            s.p_sh[2][1] = 0.0;
        }
        s
    })
);

// ── total_substeps_resume ─────────────────────────────────────────────────────────────────────────────────────────

/// ⌊log₂ total⌋ for a total ≥ 2, 0 for 0 and 1 (payload §6).
fn log2_reference(total: u32) -> u32 {
    if total > 1 {
        total.ilog2()
    } else {
        0
    }
}

/// A march from `start` substeps adding `n_sub`, stored after its first `split` steps in each variant and resumed
/// from the read `total_substeps`: the resumed total equals the uninterrupted one, and the proxy is ⌊log₂⌋.
fn check_resume(read: Read, start: u32, n_sub: &[u32], split: usize) {
    let (done, rest) = n_sub.split_at(split);
    let stored = start + done.iter().sum::<u32>();
    for ftle_variant in [true, false] {
        let mut c = marching(AT, 50.0);
        c.ftle_variant = ftle_variant;
        c.state.total_substeps = stored;
        let got = read(&c);
        let resumed = got.total_substeps + rest.iter().sum::<u32>();
        assert_eq!(
            resumed,
            start + n_sub.iter().sum::<u32>(),
            "the resumed total differs from the uninterrupted march (stored {stored}, read {})",
            got.total_substeps
        );
        assert_eq!(
            got.total_substeps_log2,
            log2_reference(stored),
            "total_substeps_log2({stored})"
        );
    }
}

#[test]
fn total_substeps_resume_rust_equals_the_uninterrupted_march() {
    let marches = (
        0u32..=u32::MAX - 64 * 512,
        proptest::collection::vec(1u32..=64, 1..512),
        any::<proptest::sample::Index>(),
    );
    prop::run(&marches, |(start, n_sub, split)| {
        check_resume(generated_read, start, &n_sub, split.index(n_sub.len() + 1));
        Ok(())
    });
}

negative_control!(
    total_substeps_resume_rust_equals_the_uninterrupted_march,
    "a read that keeps only the log proxy cannot resume the count",
    expected = "the resumed total differs from the uninterrupted march",
    check_resume(
        |c| {
            let mut s = generated_read(c);
            s.total_substeps = 1 << s.total_substeps_log2;
            s
        },
        1000,
        &[3, 5, 7],
        1
    )
);

/// `proxy(total)` is [`log2_reference`]'s for each total.
fn check_proxy(proxy: fn(u32) -> u32, totals: &[u32]) {
    for &t in totals {
        assert_eq!(
            proxy(t),
            log2_reference(t),
            "total_substeps_log2({t}) is not ⌊log₂⌋"
        );
    }
}

/// 0, 1, and 2^k − 1, 2^k and 2^k + 1 for every k, and u32::MAX.
fn proxy_edges() -> Vec<u32> {
    let mut out = vec![0, 1, u32::MAX];
    for k in 1..32 {
        let p = 1u32 << k;
        out.extend([p - 1, p, p + 1]);
    }
    out
}

#[test]
fn total_substeps_resume_rust_proxy_at_every_power_of_two() {
    check_proxy(total_substeps_log2, &proxy_edges());
}

negative_control!(
    total_substeps_resume_rust_proxy_at_every_power_of_two,
    "a proxy one too large must fail",
    expected = "is not ⌊log₂⌋",
    check_proxy(|t| total_substeps_log2(t) + 1, &proxy_edges())
);

#[test]
fn total_substeps_resume_rust_proxy_property_over_u32() {
    prop::run(&any::<u32>(), |t| {
        check_proxy(total_substeps_log2, &[t]);
        Ok(())
    });
}

negative_control!(
    total_substeps_resume_rust_proxy_property_over_u32,
    "a proxy that rounds up must fail",
    expected = "is not ⌊log₂⌋",
    check_proxy(|t| 32 - t.saturating_sub(1).leading_zeros(), &[3])
);

// ── diffusion_slope ───────────────────────────────────────────────────────────────────────────────────────────────

/// The ticks of fewer than two landings: none, one tick, the last tick before landing 1, landing 1, and the last tick
/// before landing 2.
const BELOW_TWO: [u32; 5] = [0, 1, M - 1, M, 2 * M - 1];

/// At each tick of `ticks`, fewer than two landings in, `diffusion` is the canonical quiet NaN and
/// `diffusion_slope_valid` false.
fn check_diffusion_invalid(read: Read, ticks: &[u32]) {
    for &n in ticks {
        let got = read(&at_step(marching(AT, 50.0), n));
        assert!(
            !got.diffusion_slope_valid,
            "diffusion_slope_valid is true at tick {n}"
        );
        assert_eq!(
            got.diffusion.to_bits(),
            QNAN,
            "diffusion at tick {n} is not NaN"
        );
    }
}

#[test]
fn diffusion_slope_rust_reads_nan_below_two() {
    check_diffusion_invalid(generated_read, &BELOW_TWO);
}

negative_control!(
    diffusion_slope_rust_reads_nan_below_two,
    "a fit valid from one landing must fail",
    expected = "diffusion_slope_valid is true at tick 125",
    check_diffusion_invalid(
        |c| {
            let mut s = generated_read(c);
            s.diffusion_slope_valid = n_land(tm_t_end_step(c.state.times)) >= 1;
            s
        },
        &BELOW_TWO
    )
);

mod diffusion_slope_rust_reads_nan_below_two_landings {
    use super::*;

    negative_control!(
        diffusion_slope_rust_reads_nan_below_two,
        "a fit counted in ticks, the per-step form, must fail",
        expected = "diffusion_slope_valid is true at tick 124",
        check_diffusion_invalid(
            |c| {
                let mut s = generated_read(c);
                s.diffusion_slope_valid = tm_t_end_step(c.state.times) >= 2;
                s
            },
            &BELOW_TWO
        )
    );
}

/// A sample latched mid-interval at tick 400 (an escape, 3 landings) and one running at tick 1250 (landing 10), the
/// horizon 10000: each slope is `C_ty / C_tt` at its own landings `n = t_end_step / 125`, `h = Δ_sync`, and valid.
fn check_diffusion_own_n(read: Read) {
    let mut latched = at_step(marching(AT, 50.0), 400);
    latched.state.packed_a = set_state(latched.state.packed_a, STATE_ESCAPE);
    let mut running = at_step(marching(AT, 50.0), 1250);
    running.state.packed_a = set_state(running.state.packed_a, STATE_RUNNING);
    for c in [latched, running] {
        let t = tm_t_end_step(c.state.times);
        let n = n_land(t);
        let got = read(&c);
        let want = diffusion_reference(c.state.C_ty, n, SYNC_QUANTUM);
        assert!(
            got.diffusion_slope_valid,
            "diffusion_slope_valid is false at tick {t}"
        );
        assert!(
            close(got.diffusion, want, DIFFUSION_REL * want.abs()),
            "diffusion {} is not C_ty/C_tt at the sample's own n = {n} ({want})",
            got.diffusion
        );
    }
}

#[test]
fn diffusion_slope_rust_latched_sample_uses_its_own_n() {
    check_diffusion_own_n(generated_read);
}

negative_control!(
    diffusion_slope_rust_latched_sample_uses_its_own_n,
    "a slope at the horizon's n must fail",
    expected = "is not C_ty/C_tt at the sample's own n",
    check_diffusion_own_n(|c| {
        let mut s = generated_read(c);
        let h = n_land(c.params.horizon_steps);
        s.diffusion = diffusion_slope(c.state.C_ty, h, SYNC_QUANTUM);
        s
    })
);

/// Ticks from two landings to the u16's end: on a landing, mid-interval, and the last tick of an interval.
const SLOPE_NS: [u32; 7] = [250, 374, 2125, 2188, 30_000, 40_000, 65_535];

/// At each tick `t`, `diffusion` is [`diffusion_reference`]'s at the landings `t / 125`, `h = Δ_sync`.
fn check_diffusion_reference(read: Read, ns: &[u32]) {
    for &t in ns {
        let c = at_step(marching(AT, 50.0), t);
        let n = n_land(t);
        let want = diffusion_reference(c.state.C_ty, n, SYNC_QUANTUM);
        let got = read(&c).diffusion;
        assert!(
            close(got, want, DIFFUSION_REL * want.abs()),
            "diffusion {got} at tick {t} differs from C_ty/C_tt(n) = {want}, n = {n}"
        );
    }
}

#[test]
fn diffusion_slope_rust_matches_the_closed_form() {
    check_diffusion_reference(generated_read, &SLOPE_NS);
}

negative_control!(
    diffusion_slope_rust_matches_the_closed_form,
    "a C_tt without its /12 must fail",
    expected = "differs from C_ty/C_tt(n)",
    check_diffusion_reference(
        |c| {
            let mut s = generated_read(c);
            s.diffusion /= 12.0;
            s
        },
        &SLOPE_NS
    )
);

mod diffusion_slope_rust_matches_the_closed_form_per_tick {
    use super::*;

    negative_control!(
        diffusion_slope_rust_matches_the_closed_form,
        "the per-step form, the slope over every tick at h = τ, must fail",
        expected = "at tick 250 differs from C_ty/C_tt(n)",
        check_diffusion_reference(
            |c| {
                let mut s = generated_read(c);
                let t = tm_t_end_step(c.state.times);
                s.diffusion = diffusion_slope(c.state.C_ty, t, c.params.dt_macro);
                s
            },
            &SLOPE_NS
        )
    );
}

/// At a stretched tick, `τ = 100/65535` (`T = 100`), where `Δ_sync/τ ≈ 81.9` is not whole: each tick mid-interval
/// reads `n = ⌊t·τ/Δ_sync⌋` landings, from the design's form in f64, and the slope there.
fn check_stretched(read: Read) {
    let tau = 100.0f64 / 65535.0;
    for t in [200u32, 1000, 8000, 65_000] {
        let x = f64::from(t) * f64::from(tau as f32) / 0.125;
        assert!(
            (x - x.round()).abs() > 0.01,
            "tick {t} is within 0.01 of a landing: the case is a test input, off the landings"
        );
        let mut c = at_step(marching(AT, 50.0), t);
        c.params.dt_macro = tau as f32;
        c.params.horizon_steps = 65_535;
        let n = x.floor() as u32;
        let want = diffusion_reference(c.state.C_ty, n, SYNC_QUANTUM);
        let got = read(&c).diffusion;
        assert!(
            close(got, want, DIFFUSION_REL * want.abs()),
            "diffusion {got} at the stretched tick {t} differs from C_ty/C_tt(n) = {want}, n = {n}"
        );
    }
}

#[test]
fn diffusion_slope_rust_stretched_tick_reads_its_landings() {
    check_stretched(generated_read);
}

negative_control!(
    diffusion_slope_rust_stretched_tick_reads_its_landings,
    "landings read at the default's 125 ticks a landing, not the stretched tick's, must fail",
    expected = "at the stretched tick",
    check_stretched(|c| {
        let mut s = generated_read(c);
        let n = n_land(tm_t_end_step(c.state.times));
        s.diffusion = diffusion_slope(c.state.C_ty, n, SYNC_QUANTUM);
        s
    })
);

// ── ftle_valid_truth_table ────────────────────────────────────────────────────────────────────────────────────────

/// Every tier, state code 0–7, tick `n`, `n_renorm` (landings) and `S` (a sum, or the mark `S_FAILED_BITS`) of the
/// table: `ftle_valid` is the tier on, the state not failed, `n > 0`, the completed renormalisations
/// `(n / 125) / n_renorm > 0` (none when `n_renorm` is 0) and `S` not the mark; `ftle` is the canonical quiet NaN
/// exactly when it is false; and the state predicates follow the code (payload §6).
fn check_truth_table(read: Read) {
    for tier in [true, false] {
        for state in 0..8 {
            for n in [0, 1, M - 1, M, 2 * M - 1, 2 * M, 16 * M - 1, 16 * M, 65535] {
                for n_renorm in [0, 1, 16] {
                    for marked in [false, true] {
                        let mut c = at_step(marching(AT, 50.0), n);
                        c.state.packed_a = set_state(c.state.packed_a, state);
                        c.ftle_variant = tier;
                        c.params.n_renorm = n_renorm;
                        if marked {
                            c.state.S = f32::from_bits(S_FAILED_BITS);
                        }
                        let got = read(&c);
                        let renorms = n_land(n).checked_div(n_renorm).unwrap_or(0);
                        let valid = tier && state <= 3 && n > 0 && renorms > 0 && !marked;
                        let row = format!(
                        "tier {tier}, state {state}, tick {n}, n_renorm {n_renorm}, S marked {marked}"
                    );
                        assert_eq!(got.ftle_valid, valid, "ftle_valid at {row}");
                        assert_eq!(
                            got.ftle.to_bits() == QNAN,
                            !valid,
                            "ftle is NaN exactly when ftle_valid is false, at {row}"
                        );
                        let predicates = [state <= 2, state == 3, state >= 4, state != 3];
                        let got_predicates = [
                            got.is_resolved_outcome,
                            got.is_running,
                            got.is_failed,
                            got.is_finished,
                        ];
                        assert_eq!(got_predicates, predicates, "the state predicates at {row}");
                    }
                }
            }
        }
    }
}

#[test]
fn ftle_valid_truth_table_rust_over_tier_state_n_and_renorms() {
    check_truth_table(generated_read);
}

negative_control!(
    ftle_valid_truth_table_rust_over_tier_state_n_and_renorms,
    "an ftle_valid that ignores a failed state must fail",
    expected = "ftle_valid at tier true, state 4",
    check_truth_table(|c| {
        let mut s = generated_read(c);
        let n = tm_t_end_step(c.state.times);
        let renorms = completed_renorms(n_land(n), c.params.n_renorm);
        s.ftle_valid = ftle_valid(STATE_BOUNDED, c.ftle_variant, n, renorms, c.state.S);
        s
    })
);

mod ftle_valid_truth_table_rust_per_tick {
    use super::*;

    negative_control!(
        ftle_valid_truth_table_rust_over_tier_state_n_and_renorms,
        "renormalisations counted in ticks, the per-step form, must fail",
        expected = "ftle_valid at tier true, state 0, tick 1, n_renorm 1",
        check_truth_table(|c| {
            let mut s = generated_read(c);
            let n = tm_t_end_step(c.state.times);
            let renorms = completed_renorms(n, c.params.n_renorm);
            let state = sd_state(c.state.packed_a);
            s.ftle_valid = ftle_valid(state, c.ftle_variant, n, renorms, c.state.S);
            s
        })
    );
}

#[test]
fn ftle_valid_rust_false_on_the_failed_sum() {
    check_failed_sum(generated_read);
}

/// A sample valid on every other clause (the FTLE tier, bounded, tick 1000, `n_renorm` 2 landings): with `S` the mark
/// `S_FAILED_BITS`, `ftle_valid` is false and `ftle` the canonical quiet NaN; with `S` the largest
/// finite value below it, or a plain sum, it is valid and `ftle` not NaN: the clause is the mark's bits alone.
fn check_failed_sum(read: Read) {
    for (bits, marked) in [
        (S_FAILED_BITS, true),
        (S_FAILED_BITS - 1, false),
        (2f32.to_bits(), false),
        ((-2f32).to_bits(), false),
    ] {
        let mut c = at_step(marching(AT, 50.0), AT);
        c.params.n_renorm = 2;
        c.state.S = f32::from_bits(bits);
        let got = read(&c);
        assert_eq!(
            got.ftle_valid, !marked,
            "ftle_valid with S's bits {bits:#010x} is not the failed sum's clause (R-972)"
        );
        assert_eq!(
            got.ftle.to_bits() == QNAN,
            marked,
            "ftle with S's bits {bits:#010x} is NaN where ftle_valid is true, or not where it is false"
        );
    }
}

negative_control!(
    ftle_valid_rust_false_on_the_failed_sum,
    "an ftle_valid that ignores the shadow's failed sum (R-972) must fail",
    expected = "is not the failed sum's clause",
    check_failed_sum(|c| {
        let mut s = generated_read(c);
        let n = tm_t_end_step(c.state.times);
        let renorms = completed_renorms(n_land(n), c.params.n_renorm);
        let state = sd_state(c.state.packed_a);
        s.ftle_valid = ftle_valid(state, c.ftle_variant, n, renorms, 2.0);
        s
    })
);

#[test]
fn s_failed_bits_are_f32_max() {
    check_s_failed_bits(S_FAILED_BITS);
}

/// The mark `S_FAILED_BITS` is `f32::MAX`'s bits, a finite value, never NaN.
fn check_s_failed_bits(bits: u32) {
    let v = f32::from_bits(bits);
    assert!(
        v.is_finite() && v == f32::MAX,
        "the mark S_FAILED is {v}, not f32::MAX"
    );
}

negative_control!(
    s_failed_bits_are_f32_max,
    "a mark that is +inf must fail",
    expected = "not f32::MAX",
    check_s_failed_bits(f32::INFINITY.to_bits())
);

#[test]
fn ftle_valid_truth_table_rust_accessor_takes_the_tier() {
    check_accessor_tier(ftle_valid);
}

/// `ftle_valid(state, tier, n, renorms, S)`, payload §6's accessor, is false with the tier off and true with it on,
/// for a bounded sample at step 40 with 2 completed renorms and `S = 2`.
fn check_accessor_tier(valid: fn(u32, bool, u32, u32, f32) -> bool) {
    assert!(
        valid(STATE_BOUNDED, true, 40, 2, 2.0),
        "ftle_valid is false with the tier on"
    );
    assert!(
        !valid(STATE_BOUNDED, false, 40, 2, 2.0),
        "ftle_valid is true with the tier off"
    );
}

negative_control!(
    ftle_valid_truth_table_rust_accessor_takes_the_tier,
    "an accessor that ignores the tier must fail",
    expected = "ftle_valid is true with the tier off",
    check_accessor_tier(|s, _, n, r, sum| ftle_valid(s, true, n, r, sum))
);

// ── tier_absent_nan_bits ──────────────────────────────────────────────────────────────────────────────────────────

/// A no-FTLE read's `ftle`, and `ensemble_spread` at E = 0, are the canonical quiet NaN's bits, and an unbound word
/// reads the unbound word; at E ≥ 1 and with the word bound, the values pass through. The generated constants are
/// lowering Part 3a's.
fn check_tier_absent(read: Read) {
    assert_eq!(CANONICAL_QNAN_BITS, QNAN, "CANONICAL_QNAN_BITS");
    assert_eq!(FGW_UNBOUND, UNBOUND, "FGW_UNBOUND");
    let present = marching(AT, 50.0);
    let base = read(&Case {
        ftle_variant: false,
        ..present
    });
    let absent = read(&Case {
        has_ensemble: false,
        has_word: false,
        ..present
    });
    let bound = read(&present);
    assert_eq!(
        base.ftle.to_bits(),
        QNAN,
        "a no-FTLE read's ftle is {:#010x}, not the canonical quiet NaN",
        base.ftle.to_bits()
    );
    assert_eq!(
        absent.ensemble_spread.to_bits(),
        QNAN,
        "ensemble_spread at E = 0 is not the canonical quiet NaN"
    );
    assert_eq!(
        absent.word, UNBOUND,
        "an unbound word buffer does not read the unbound word"
    );
    assert_eq!(
        bound.ensemble_spread, present.spread,
        "ensemble_spread at E ≥ 1 is not the resolve value"
    );
    assert_eq!(
        bound.word, present.word,
        "a bound word does not read through"
    );
    assert!(
        !fgw_truncated(bound.word) && fgw_truncated(absent.word),
        "the unbound word is not invalid"
    );
}

#[test]
fn tier_absent_nan_bits_rust_read_the_canonical_patterns() {
    check_tier_absent(generated_read);
}

negative_control!(
    tier_absent_nan_bits_rust_read_the_canonical_patterns,
    "a NaN computed by arithmetic, sign set, must fail",
    expected = "a no-FTLE read's ftle is",
    check_tier_absent(|c| {
        let mut s = generated_read(c);
        if !c.ftle_variant {
            s.ftle = -f32::NAN;
        }
        s
    })
);

// ── time_fraction ─────────────────────────────────────────────────────────────────────────────────────────────────

/// `(t_end_step, t_dmin_step, horizon_steps)` and the expected fractions.
type FractionCase = (u32, u32, u32, f32, f32);

const FRACTIONS: [FractionCase; 4] = [
    (5, 7, 0, 0.0, 0.0),
    (0, 0, 0, 0.0, 0.0),
    (65535, 65535, 65535, 1.0, 1.0),
    (1000, 0, 1000, 1.0, 0.0),
];

/// Each case's fractions, bit for bit: 0 at a zero horizon, exactly 1.0 at it (payload §2, §6).
fn check_fractions(read: Read, fractions: &[FractionCase]) {
    for &(end, dmin, horizon, e, d) in fractions {
        let mut c = marching(AT, 50.0);
        c.state.times = end | dmin << 16;
        c.params.horizon_steps = horizon;
        let got = read(&c);
        assert_eq!(
            [got.t_end_fraction.to_bits(), got.t_dmin_fraction.to_bits()],
            [e.to_bits(), d.to_bits()],
            "the fractions of ({end}, {dmin}) at horizon {horizon} are ({}, {}), not ({e}, {d})",
            got.t_end_fraction,
            got.t_dmin_fraction
        );
    }
}

#[test]
fn time_fraction_rust_zero_horizon_and_endpoint() {
    check_fractions(generated_read, &FRACTIONS);
}

negative_control!(
    time_fraction_rust_zero_horizon_and_endpoint,
    "fractions without the zero-horizon guard must fail",
    expected = "at horizon 0",
    check_fractions(
        |c| {
            let mut s = generated_read(c);
            let h = c.params.horizon_steps as f32;
            s.t_end_fraction = tm_t_end_step(c.state.times) as f32 / h;
            s
        },
        &FRACTIONS
    )
);

// ── read_side_parity: the Rust and WGSL targets (lowering Part 3a; dd_generation_root §1) ────────────────────────

/// The generated fragment unpack layer and the read side that follows it, and the read side's test entry point.
const LAYER_WGSL: &str = include_str!("../../render/frag/generated/payload_unpack.wgsl");
const READ_SIDE_WGSL: &str = include_str!("../../render/frag/generated/read_side.wgsl");
const ENTRY_WGSL: &str = include_str!("../../ledger/tests/derived_entry.wgsl");
/// `derived_entry.wgsl`'s selectors, 0–25.
const MEMBERS: u32 = 26;

/// `SimStateFTLE`'s and `SimStateBase`'s f32 members, each with its byte offset in the variant.
macro_rules! words {
    ($ty:ty, $s:expr, $($f:ident),*) => {{
        let mut out = vec![0u32; size_of::<$ty>() / 4];
        let s = $s;
        $(
            let bits: Vec<u32> = words!(@bits s.$f);
            let at = offset_of!($ty, $f) / 4;
            out[at..at + bits.len()].copy_from_slice(&bits);
        )*
        out[offset_of!($ty, closure_step) / 4] = u32::from(s.closure_step) | u32::from(s._reserved) << 16;
        out
    }};
    (@bits $v:expr) => {
        Bits::bits(&$v)
    };
}

/// A stored member's u32 words.
trait Bits {
    fn bits(&self) -> Vec<u32>;
}

impl Bits for f32 {
    fn bits(&self) -> Vec<u32> {
        vec![self.to_bits()]
    }
}

impl Bits for u32 {
    fn bits(&self) -> Vec<u32> {
        vec![*self]
    }
}

impl Bits for [[f32; 2]; 3] {
    fn bits(&self) -> Vec<u32> {
        self.iter().flatten().map(|x| x.to_bits()).collect()
    }
}

/// The checked-in WGSL, the full tier, as the harness binds it: its two buffers moved from group 1 to group 0's
/// bindings 2 (the state) and 3 (the word), after the entry point's selectors and arguments, then the entry point and
/// its output at binding 4. The binding numbers are `cargo xtask lint wgsl`'s to check; the reads are the generated
/// `sample_read`'s.
fn wgsl_module() -> String {
    let mut text = format!("{LAYER_WGSL}{READ_SIDE_WGSL}");
    for (from, buffer, to) in [(0, "simstate_buffer", 2), (1, "word_buffer", 3)] {
        let at = format!("@group(1) @binding({from}) var<storage, read> {buffer}");
        assert!(text.contains(&at), "the generated WGSL has no `{at}`");
        text = text.replace(
            &at,
            &format!("@group(0) @binding({to}) var<storage, read> {buffer}"),
        );
    }
    format!(
        "{text}\n{ENTRY_WGSL}\n@group(0) @binding(4) var<storage, read_write> t_out: array<u32>;\n"
    )
}

/// Each case's members 0–25 read on the GPU through the WGSL read side's `sample_read` at the full tier, the one the
/// checked-in files declare: every case is read from `SimStateFTLE` with the word bound.
fn wgsl_reads(gpu: &GpuHarness, cases: &[Case]) -> Vec<Vec<u32>> {
    let (mut sel, mut ftle, mut word, mut args) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, c) in (0u32..).zip(cases) {
        assert!(
            c.ftle_variant && c.has_word,
            "the checked-in WGSL is the full tier: {c:?}"
        );
        sel.extend((0..MEMBERS).map(|m| i << 8 | m));
        let s = &c.state;
        ftle.extend(words!(
            SimStateFTLE,
            s,
            r,
            p,
            r_sh,
            p_sh,
            S,
            theta,
            mean_y,
            C_ty,
            E_0,
            Lz_0,
            packed_a,
            packed_b,
            times,
            total_substeps,
            closure_min
        ));
        word.extend(c.word);
        let p = &c.params;
        args.extend([
            u32::from(c.has_ensemble) << 2,
            c.spread.to_bits(),
            p.dt_macro.to_bits(),
            p.delta_0.to_bits(),
        ]);
        args.extend([p.n_renorm, p.horizon_steps, p.delta_sync.to_bits(), 0]);
        args.extend(c.masses.map(f32::to_bits));
        args.push(0);
    }
    let out = gpu.run_wgsl(&wgsl_module(), "t_derived", &[&sel, &args, &ftle, &word]);
    out.chunks(MEMBERS as usize).map(<[u32]>::to_vec).collect()
}

/// `s`'s members 0–25 in `derived_entry.wgsl`'s order, an f32 as its bits, a bool as 0 or 1.
fn rust_members(s: &SimState) -> [u32; 26] {
    let b = u32::from;
    [
        s.ftle.to_bits(),
        b(s.ftle_valid),
        s.diffusion.to_bits(),
        b(s.diffusion_slope_valid),
        s.total_substeps_log2,
        s.t_end_fraction.to_bits(),
        s.t_dmin_fraction.to_bits(),
        s.orbit_count,
        b(s.retrograde),
        b(s.is_resolved_outcome),
        b(s.is_running),
        b(s.is_failed),
        b(s.is_finished),
        s.ensemble_spread.to_bits(),
        s.word[0],
        s.word[1],
        s.word[2],
        s.word[3],
        s.total_substeps,
        s.t_end_step,
        s.state,
        s.S.to_bits(),
        s.closure_step,
        s.d_min.to_bits(),
        s.energy_drift.to_bits(),
        s.Lz_drift.to_bits(),
    ]
}

/// The continuous members, compared within tolerance; every other member is compared bit for bit: an exact field, a
/// predicate, a sentinel (dd_simstate_payload §1, "Parity"). The drifts, members 24 and 25, are continuous too, held
/// to [`DRIFT_TOL`] against their terms' scale.
const CONTINUOUS: [usize; 4] = [0, 2, 5, 6];
const DRIFTS: [usize; 2] = [24, 25];

/// How far the Rust and WGSL reads of continuous member `k` (`a`, `g`) may differ: each is within its bound of the f64
/// reference, so the two are within the sum, twice the WGSL bound, which covers Rust's too ([`U`]). `ftle` (member 0)
/// and `diffusion` (member 2) take [`ftle_bound`] and [`DIFFUSION_REL`]; the fractions (members 5, 6) are one division
/// of exact operands (`t_*_step` and `horizon_steps` below 2²⁴), within `U` in Rust and `5U` in WGSL: `6U` of the exact
/// quotient, `7U` of the larger read with the second-order term.
fn continuous_bound(k: usize, c: &Case, a: f64, g: f64) -> f64 {
    match k {
        0 => 2.0 * ftle_reference(c).1,
        2 => {
            let n = n_land(tm_t_end_step(c.state.times));
            2.0 * DIFFUSION_REL * diffusion_reference(c.state.C_ty, n, SYNC_QUANTUM).abs()
        }
        _ => 7.0 * U * a.abs().max(g.abs()),
    }
}

/// Each case read through `read` and through the WGSL read side agree: exact members bit for bit, the continuous ones
/// within [`continuous_bound`], or bit for bit where either is the canonical NaN, and the drifts within [`DRIFT_TOL`] of
/// their terms' scale ([`drift_scales`]). `orbit_count` may differ by one at an exact multiple of 2π, which the cases
/// avoid.
fn check_parity(gpu: &GpuHarness, read: Read, cases: &[Case]) {
    for (c, gpu_m) in cases.iter().zip(wgsl_reads(gpu, cases)) {
        let cpu_m = rust_members(&read(c));
        let scales = drift_scales(c);
        for (k, (&a, &g)) in cpu_m.iter().zip(&gpu_m).enumerate() {
            let same = if let Some(d) = DRIFTS.iter().position(|&m| m == k) {
                let (a, g) = (f64::from(f32::from_bits(a)), f64::from(f32::from_bits(g)));
                (a - g).abs() <= DRIFT_TOL * scales[d]
            } else if CONTINUOUS.contains(&k) && a != QNAN && g != QNAN {
                let (a, g) = (f64::from(f32::from_bits(a)), f64::from(f32::from_bits(g)));
                (a - g).abs() <= continuous_bound(k, c, a, g)
            } else {
                a == g
            };
            assert!(
                same,
                "member {k}: Rust {a:#010x}, WGSL {g:#010x}, for {c:?}"
            );
        }
    }
}

/// Every random case at the full tier, the checked-in WGSL's, with the ensemble each bound and absent. The other tiers'
/// WGSL is the assembler's (`ledger::gen::read::assemble`), checked against the same references on the GPU in
/// `ledger/tests/all/derived.rs` as the Rust read is here.
fn parity_cases(seed: u64) -> Vec<Case> {
    random_cases(seed)
        .into_iter()
        .enumerate()
        .map(|(k, c)| Case {
            ftle_variant: true,
            has_word: true,
            has_ensemble: k % 2 != 0,
            ..c
        })
        .collect()
}

#[test]
fn read_side_parity_rust_and_wgsl_agree() {
    let gpu = GpuHarness::new().expect("a GPU device");
    prop::run(&any::<u64>(), |seed| {
        check_parity(&gpu, generated_read, &parity_cases(seed));
        Ok(())
    });
}

negative_control!(
    read_side_parity_rust_and_wgsl_agree,
    "a Rust read with orbit_count off by one must fail",
    expected = "member 7: Rust",
    check_parity(
        &GpuHarness::new().expect("a GPU device"),
        |c| {
            let mut s = generated_read(c);
            s.orbit_count += 1;
            s
        },
        &parity_cases(1)
    )
);

// ── current_drift ─────────────────────────────────────────────────────────────────────────────────────────────────

/// The host reference of the current drifts' terms in f64, from the stored f32 values, in CoM-frame particle
/// coordinates with `G = 1` (integrator dd §3.5; decoder dd §3.6): `[K, V, L_z]`, `K = Σᵢ ‖pᵢ‖²/2mᵢ`,
/// `V = −Σ_{i<j} mᵢmⱼ/‖rᵢ − rⱼ‖`, `L_z = Σᵢ (xᵢ p_{y,i} − yᵢ p_{x,i})`.
type Reference = fn(&[[f32; 2]; 3], &[[f32; 2]; 3], &[f32; 3]) -> [f64; 3];

fn drift_reference(r: &[[f32; 2]; 3], p: &[[f32; 2]; 3], m: &[f32; 3]) -> [f64; 3] {
    let f = |x: f32| f64::from(x);
    let k: f64 = (0..3)
        .map(|i| (f(p[i][0]).powi(2) + f(p[i][1]).powi(2)) / (2.0 * f(m[i])))
        .sum();
    let v: f64 = [(0, 1), (0, 2), (1, 2)]
        .iter()
        .map(|&(i, j)| {
            let d = (f(r[i][0]) - f(r[j][0])).hypot(f(r[i][1]) - f(r[j][1]));
            -f(m[i]) * f(m[j]) / d
        })
        .sum();
    let lz: f64 = (0..3)
        .map(|i| f(r[i][0]) * f(p[i][1]) - f(r[i][1]) * f(p[i][0]))
        .sum();
    [k, v, lz]
}

/// The drifts' tolerance, relative to the scale of the terms they are differences of: parity §4's class for the
/// monitored `E₀`/`L_z`, ~1e-6 relative. The drift is a cancellation (payload §5), so its error is the terms', not its
/// own magnitude's.
const DRIFT_TOL: f64 = 1e-6;

/// The terms' scales the drifts are held to: `|K| + |V| + |E_0|`, and `Σᵢ (|xᵢ p_{y,i}| + |yᵢ p_{x,i}|) + |Lz_0|`.
fn drift_scales(c: &Case) -> [f64; 2] {
    let s = &c.state;
    let [k, v, _] = drift_reference(&s.r, &s.p, &c.masses);
    let f = |x: f32| f64::from(x);
    let lz: f64 = (0..3)
        .map(|i| (f(s.r[i][0]) * f(s.p[i][1])).abs() + (f(s.r[i][1]) * f(s.p[i][0])).abs())
        .sum();
    [k.abs() + v.abs() + f(s.E_0).abs(), lz + f(s.Lz_0).abs()]
}

/// A case with masses `m`, positions `r`, momenta `p`, `E_0` and `Lz_0`, read from the FTLE variant or not; the shadow
/// sits 50 δ₀ from it along `r[0].x`, as [`marching`]'s does.
fn drift_case(
    m: [f32; 3],
    r: [[f32; 2]; 3],
    p: [[f32; 2]; 3],
    e_0: f32,
    lz_0: f32,
    ftle: bool,
) -> Case {
    let mut c = marching(AT, 50.0);
    let mut r_sh = r;
    r_sh[0][0] += 50.0 * 1e-6;
    (c.state.r, c.state.p, c.state.r_sh, c.state.p_sh) = (r, p, r_sh, p);
    (c.state.E_0, c.state.Lz_0) = (e_0, lz_0);
    c.masses = m;
    c.ftle_variant = ftle;
    c
}

/// Hand-computed configurations, each from both variants, with its `(ΔE, ΔLz)`:
/// - equal unit masses at (1, 0), (−1, 0), (0, 0) with momenta (0, 1), (0, −1), 0: `K = ½ + ½ = 1`,
///   `V = −(1/2 + 1 + 1) = −5/2`, `H = −3/2`; `L_z = 1·1 + (−1)(−1) = 2`. Against `E_0 = −1`, `Lz_0 = 0.5`:
///   `ΔE = −1/2`, `ΔLz = 3/2`; against `E_0 = H`, `Lz_0 = L_z`: both 0.
/// - Burrau's problem (dd_predictability_horizon § "Units, so the numbers mean something": `G = 1`,
///   `m = (3, 4, 5)`, `E = −12.82`), at rest at (1, 3), (−2, −1), (1, −1), the CoM at the origin: the pair distances
///   5, 4 and 3 give `V = −(12/5 + 15/4 + 20/3) = −769/60`, `K = 0`, `L_z = 0`. Against `E_0 = 0`:
///   `ΔE = −769/60 ≈ −12.8167`.
/// - The Chenciner–Montgomery figure-eight (dd_validation_orbits §0: equal masses, `E = −1.2871419918`, `L_z = 0`
///   exactly), from its published initial condition, unit masses: `r₁ = −r₂ = (0.97000436, −0.24308753)`, `r₃ = 0`,
///   `p₃ = (−0.93240737, −0.86473146)`, `p₁ = p₂ = −p₃/2`. Against its own `E_0` and `Lz_0 = 0`: both drifts 0.
fn hand_cases() -> Vec<(Case, (f64, f64))> {
    const EIGHT_E: f32 = -1.287_141_991_8_f64 as f32;
    let unit = [1.0, 1.0, 1.0];
    let line = [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]];
    let line_p = [[0.0, 1.0], [0.0, -1.0], [0.0, 0.0]];
    let burrau = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]];
    let (x, y) = (0.970_004_36_f64 as f32, -0.243_087_53_f64 as f32);
    let (vx, vy) = (-0.932_407_37_f64 as f32, -0.864_731_46_f64 as f32);
    let eight = [[x, y], [-x, -y], [0.0, 0.0]];
    let eight_p = [[-vx / 2.0, -vy / 2.0], [-vx / 2.0, -vy / 2.0], [vx, vy]];
    let mut out = Vec::new();
    for ftle in [true, false] {
        out.push((drift_case(unit, line, line_p, -1.0, 0.5, ftle), (-0.5, 1.5)));
        out.push((drift_case(unit, line, line_p, -1.5, 2.0, ftle), (0.0, 0.0)));
        out.push((
            drift_case([3.0, 4.0, 5.0], burrau, [[0.0; 2]; 3], 0.0, 0.0, ftle),
            (-769.0 / 60.0, 0.0),
        ));
        out.push((
            drift_case(unit, eight, eight_p, EIGHT_E, 0.0, ftle),
            (0.0, 0.0),
        ));
    }
    out
}

/// Each case's drifts through `read` are within [`DRIFT_TOL`] of the f64 reference's and, where given, of `want`.
fn check_drifts(read: Read, cases: &[(Case, Option<(f64, f64)>)]) {
    for (c, want) in cases {
        let got = read(c);
        let s = &c.state;
        let [k, v, lz] = drift_reference(&s.r, &s.p, &c.masses);
        let [e_scale, lz_scale] = drift_scales(c);
        let reference = (k + v - f64::from(s.E_0), lz - f64::from(s.Lz_0));
        for (name, (want_e, want_lz)) in [("the reference", Some(reference)), ("by hand", *want)]
            .into_iter()
            .filter_map(|(n, w)| Some((n, w?)))
        {
            assert!(
                (f64::from(got.energy_drift) - want_e).abs() <= DRIFT_TOL * e_scale,
                "energy_drift {} differs from H(r,p) − E_0 = {want_e} ({name}) for {c:?}",
                got.energy_drift
            );
            assert!(
                (f64::from(got.Lz_drift) - want_lz).abs() <= DRIFT_TOL * lz_scale,
                "Lz_drift {} differs from L_z(r,p) − Lz_0 = {want_lz} ({name}) for {c:?}",
                got.Lz_drift
            );
        }
    }
}

fn hand_drifts() -> Vec<(Case, Option<(f64, f64)>)> {
    hand_cases()
        .into_iter()
        .map(|(c, w)| (c, Some(w)))
        .collect()
}

#[test]
fn current_drift_rust_hand_computed_configurations() {
    check_drifts(generated_read, &hand_drifts());
}

negative_control!(
    current_drift_rust_hand_computed_configurations,
    "a read with the masses in reverse order must fail Burrau's energy",
    expected = "differs from H(r,p) − E_0",
    check_drifts(
        |c| {
            let [a, b, d] = c.masses;
            generated_read(&Case {
                masses: [d, b, a],
                ..*c
            })
        },
        &hand_drifts()
    )
);

/// The host reference gives each hand-computed configuration's drifts: the reference itself is right.
fn check_reference_by_hand(reference: Reference) {
    for (c, (want_e, want_lz)) in hand_cases() {
        let s = &c.state;
        let [k, v, lz] = reference(&s.r, &s.p, &c.masses);
        let (e, l) = (k + v - f64::from(s.E_0), lz - f64::from(s.Lz_0));
        assert!(
            (e - want_e).abs() <= 1e-6 && (l - want_lz).abs() <= 1e-6,
            "the reference gives ({e}, {l}), by hand ({want_e}, {want_lz}), for {c:?}"
        );
    }
}

#[test]
fn current_drift_rust_reference_matches_the_hand_values() {
    check_reference_by_hand(drift_reference);
}

negative_control!(
    current_drift_rust_reference_matches_the_hand_values,
    "a reference without the ½ in its kinetic energy must fail",
    expected = "the reference gives",
    check_reference_by_hand(|r, p, m| {
        let mut out = drift_reference(r, p, m);
        out[0] *= 2.0;
        out
    })
);

#[test]
fn current_drift_rust_property_matches_the_reference() {
    prop::run(&any::<u64>(), |seed| {
        let cases: Vec<_> = random_cases(seed).into_iter().map(|c| (c, None)).collect();
        check_drifts(generated_read, &cases);
        Ok(())
    });
}

negative_control!(
    current_drift_rust_property_matches_the_reference,
    "a read whose L_z drift has the wrong sign must fail the reference",
    expected = "differs from L_z(r,p) − Lz_0",
    check_drifts(
        |c| {
            let mut s = generated_read(c);
            s.Lz_drift = -s.Lz_drift;
            s
        },
        &random_cases(1)
            .into_iter()
            .map(|c| (c, None))
            .collect::<Vec<_>>()
    )
);

/// The hand-computed configurations and the random cases at the full tier, the checked-in WGSL's.
fn drift_parity_cases(seed: u64) -> Vec<Case> {
    let hand = hand_cases()
        .into_iter()
        .map(|(c, _)| c)
        .filter(|c| c.ftle_variant);
    hand.chain(parity_cases(seed)).collect()
}

#[test]
fn current_drift_rust_and_wgsl_agree() {
    let gpu = GpuHarness::new().expect("a GPU device");
    prop::run(&any::<u64>(), |seed| {
        check_parity(&gpu, generated_read, &drift_parity_cases(seed));
        Ok(())
    });
}

negative_control!(
    current_drift_rust_and_wgsl_agree,
    "a Rust read with the masses in reverse order must fail the parity",
    expected = "member 24: Rust",
    check_parity(
        &GpuHarness::new().expect("a GPU device"),
        |c| {
            let [a, b, d] = c.masses;
            generated_read(&Case {
                masses: [d, b, a],
                ..*c
            })
        },
        &drift_parity_cases(1)
    )
);

// ── shape_twin: the read side's `n`, Rust and WGSL (dd_generation_root §3.8) ─────────────────────────────────────

/// `derived_entry.wgsl`'s selectors of `n`'s three components.
const N_MEMBERS: [u32; 3] = [28, 29, 30];

/// A value and a first-order bound on its f32 evaluation's error, propagated operation by operation (Higham, *Accuracy
/// and Stability of Numerical Algorithms*, §3.3, a running error bound): each operation adds its inputs' errors, weighted
/// by its partial derivatives, and its own rounding at WGSL's stated accuracy, the looser target's (WGSL § "Floating
/// Point Accuracy", as [`U`]'s note): `+ − ×` within `U`, `x / y` within `5U` and `sqrt` within `9U`, relatively.
#[derive(Clone, Copy, Debug)]
struct Tracked {
    v: f64,
    e: f64,
}

impl Tracked {
    /// An f32 input, exact.
    fn exact(x: f32) -> Tracked {
        Tracked {
            v: f64::from(x),
            e: 0.0,
        }
    }

    fn add(self, o: Tracked) -> Tracked {
        let v = self.v + o.v;
        Tracked {
            v,
            e: self.e + o.e + U * v.abs(),
        }
    }

    fn sub(self, o: Tracked) -> Tracked {
        self.add(Tracked { v: -o.v, e: o.e })
    }

    fn mul(self, o: Tracked) -> Tracked {
        let v = self.v * o.v;
        Tracked {
            v,
            e: o.v.abs() * self.e + self.v.abs() * o.e + self.e * o.e + U * v.abs(),
        }
    }

    /// The quotient's first-order bound, with `o`'s error well below `|o|`, as every case's is.
    fn div(self, o: Tracked) -> Tracked {
        let v = self.v / o.v;
        Tracked {
            v,
            e: (self.e + v.abs() * o.e) / (o.v.abs() - o.e) + 5.0 * U * v.abs(),
        }
    }

    fn sqrt(self) -> Tracked {
        let v = self.v.sqrt();
        Tracked {
            v,
            e: self.e / (2.0 * v) + 9.0 * U * v,
        }
    }
}

/// The shape map of `kernel::shape::shape` (integrator dd §3.7; chart_reference §3.1), operation for operation, in f64
/// with each operation's error bound ([`Tracked`]): each component's reference value and the bound an f32 evaluation
/// in either target keeps to it.
fn shape_reference(r: &[[f32; 2]; 3], m: &[f32; 3]) -> [Tracked; 3] {
    let x = |i: usize, j: usize| Tracked::exact(r[i][j]);
    let m = m.map(Tracked::exact);
    let two = Tracked::exact(2.0);
    let m01 = m[0].add(m[1]);
    let mu_rho = m[0].mul(m[1]).div(m01);
    let mu_lambda = m[2].mul(m01);
    let rho = [x(1, 0).sub(x(0, 0)), x(1, 1).sub(x(0, 1))];
    let r01 = [0, 1].map(|j| m[0].mul(x(0, j)).add(m[1].mul(x(1, j))).div(m01));
    let lambda = [x(2, 0).sub(r01[0]), x(2, 1).sub(r01[1])];
    let a = mu_rho.mul(rho[0].mul(rho[0]).add(rho[1].mul(rho[1])));
    let b = mu_lambda.mul(lambda[0].mul(lambda[0]).add(lambda[1].mul(lambda[1])));
    let s = mu_rho.mul(mu_lambda).sqrt();
    let p = s.mul(rho[0].mul(lambda[0]).add(rho[1].mul(lambda[1])));
    let q = s.mul(rho[0].mul(lambda[1]).sub(rho[1].mul(lambda[0])));
    let i = a.add(b);
    [a.sub(b).div(i), two.mul(p).div(i), two.mul(q).div(i)]
}

/// Each case's `n` on the GPU, through the WGSL read side's `sample_read` at the full tier: its three components' bits.
fn wgsl_n(gpu: &GpuHarness, cases: &[Case]) -> Vec<[u32; 3]> {
    let (mut sel, mut ftle, mut word, mut args) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, c) in (0u32..).zip(cases) {
        sel.extend(N_MEMBERS.map(|m| i << 8 | m));
        let s = &c.state;
        ftle.extend(words!(
            SimStateFTLE,
            s,
            r,
            p,
            r_sh,
            p_sh,
            S,
            theta,
            mean_y,
            C_ty,
            E_0,
            Lz_0,
            packed_a,
            packed_b,
            times,
            total_substeps,
            closure_min
        ));
        word.extend(c.word);
        let p = &c.params;
        args.extend([
            0,
            c.spread.to_bits(),
            p.dt_macro.to_bits(),
            p.delta_0.to_bits(),
        ]);
        args.extend([p.n_renorm, p.horizon_steps, p.delta_sync.to_bits(), 0]);
        args.extend(c.masses.map(f32::to_bits));
        args.push(0);
    }
    let out = gpu.run_wgsl(&wgsl_module(), "t_derived", &[&sel, &args, &ftle, &word]);
    out.chunks(3).map(|c| [c[0], c[1], c[2]]).collect()
}

/// Each case's `n` read through `read` and through the WGSL read side: each component of each within its bound of the
/// f64 reference ([`shape_reference`]), and the two within the sum of their bounds. The bound is first-order; the
/// slack, 1% and `U`, covers its second-order terms.
fn check_shape_twin(gpu: &GpuHarness, read: Read, cases: &[Case]) {
    for (c, gpu_n) in cases.iter().zip(wgsl_n(gpu, cases)) {
        let cpu_n = read(c).n;
        let want = shape_reference(&c.state.r, &c.masses);
        for k in 0..3 {
            let bound = 1.01 * want[k].e + U;
            let (a, g) = (f64::from(cpu_n[k]), f64::from(f32::from_bits(gpu_n[k])));
            assert!(
                (a - want[k].v).abs() <= bound,
                "n[{k}]: Rust {a} is {} from the reference {}, past its bound {bound}, for {c:?}",
                (a - want[k].v).abs(),
                want[k].v
            );
            assert!(
                (g - want[k].v).abs() <= bound,
                "n[{k}]: WGSL {g} is {} from the reference {}, past its bound {bound}, for {c:?}",
                (g - want[k].v).abs(),
                want[k].v
            );
            assert!(
                (a - g).abs() <= 2.0 * bound,
                "n[{k}]: Rust {a} and WGSL {g} differ by more than {}",
                2.0 * bound
            );
        }
    }
}

/// The random cases at the full tier, and two hand configurations: the equilateral triangle 0 → 1 → 2 anticlockwise,
/// `L⁺` at `(0, 0, 1)`, and bodies 0 and 1 coincident, the collision `(−1, 0, 0)` (integrator dd §3.7), with equal
/// masses.
fn shape_cases(seed: u64) -> Vec<Case> {
    let mut out = parity_cases(seed);
    let h = 3f32.sqrt() / 2.0;
    for r in [
        [[0.0, 0.0], [1.0, 0.0], [0.5, h]],
        [[0.25, 0.5], [0.25, 0.5], [-1.0, 0.75]],
    ] {
        let mut c = marching(AT, 50.0);
        c.state.r = r;
        c.masses = [1.0 / 3.0; 3];
        out.push(c);
    }
    out
}

#[test]
fn shape_twin_rust_and_wgsl_agree() {
    let gpu = GpuHarness::new().expect("a GPU device");
    let hand = shape_cases(0);
    let [.., lagrange, collision] = &hand[..] else {
        panic!("the two hand cases");
    };
    for (c, want) in [(lagrange, [0.0, 0.0, 1.0]), (collision, [-1.0, 0.0, 0.0])] {
        let n = generated_read(c).n;
        for k in 0..3 {
            assert!(
                (f64::from(n[k]) - want[k]).abs() <= 1e-6,
                "n {n:?} is not the landmark {want:?}"
            );
        }
    }
    prop::run(&any::<u64>(), |seed| {
        check_shape_twin(&gpu, generated_read, &shape_cases(seed));
        Ok(())
    });
}

negative_control!(
    shape_twin_rust_and_wgsl_agree,
    "a Rust read whose n has its w component negated (the pre-R-14 cross) must fail",
    expected = "n[2]: Rust",
    check_shape_twin(
        &GpuHarness::new().expect("a GPU device"),
        |c| {
            let mut s = generated_read(c);
            s.n[2] = -s.n[2];
            s
        },
        &shape_cases(1)
    )
);

/// The Rust target of the read side (`kernel::payload`'s generated `read_side.rs`, for the kernel and the host),
/// written from the requirements and their sources, not from the implementation: hand-filled stored structs read
/// through `sim_state_from_ftle` / `sim_state_from_base` and compared with references computed here in f64 from the
/// corpus's formulas. - The FTLE: `ftle = (S + ln(δ/δ₀)) / (n·dt_macro)`, the partial renorm interval finalised
/// (payload §5; integrator dd §3.4's Benettin, `δ = ‖x' − x‖` over `(r, p)`), never plain `S/t`. - The two variants:
/// both stored variants unpack into the one `SimState`; with FTLE baked out `ftle` reads the canonical quiet NaN and
/// `ftle_valid` is false; every other member reads the same from both variants. - The substep total (property):
/// `total_substeps`, an exact u32 sum of `N_sub` stored and read back at a random resume step, equals the
/// uninterrupted sum (`horizon_steps × N_max ≤ 2³²−1`, payload §2's dispatch guarantee); the proxy is ⌊log₂ total⌋
/// for totals ≥ 2 and 0 for 0 and 1, over all of u32. - The diffusion: `diffusion = C_ty / C_tt(n)`, `C_tt(n) =
/// h²·n(n²−1)/12`, `n` the sample's own `t_end_step`; NaN and invalid for `n < 2`. - The current drifts, derived at
/// the read (payload §5): `energy_drift = H(r, p) − E_0`, `Lz_drift = L_z(r, p) − Lz_0` (integrator dd §3.5, `G = 1`;
/// decoder dd §3.6), the masses the read's argument: hand-computed configurations, exact in f32, and an f64 reference
/// over random configurations. - `ftle_valid`: its truth table over tier × state × n × completed renorms; `ftle` NaN
/// exactly when it is false. - An absent tier: lowering Part 3a's `0x7FC00000` and unbound word `(0, 0, 0,
/// 0xFE000000)`, which reads as truncated, so no word-derived predicate reads it as valid. - The time fractions:
/// `tm_*_fraction(w, 0) == 0`; `(65535, 65535)` → 1.0 exactly.
mod read_side_variants {
    use kernel::payload::*;
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    /// Lowering Part 3a's values, as the contract writes them.
    const QNAN: u32 = 0x7FC0_0000;
    const UNBOUND: [u32; 4] = [0, 0, 0, 0xFE00_0000];
    const U: f64 = 1.0 / 16_777_216.0;

    /// The read's arguments beside the stored state.
    #[derive(Clone, Copy, Debug)]
    struct Args {
        word: [u32; 4],
        has_word: bool,
        spread: f32,
        has_ensemble: bool,
        masses: [f32; 3],
        params: ReadParams,
    }

    impl Default for Args {
        fn default() -> Self {
            Args {
                word: [0x1234_5678, 0x9abc_def0, 0x0fed_cba9, (5 << 25) | 0x0123],
                has_word: true,
                spread: 0.375,
                has_ensemble: true,
                masses: [1.0, 1.0, 2.0],
                params: ReadParams {
                    dt_macro: 0.125,
                    delta_0: 0.0625,
                    n_renorm: 16,
                    horizon_steps: 1000,
                    delta_sync: 0.125,
                },
            }
        }
    }

    /// A read: the FTLE variant's stored state and the arguments; `ftle_variant` false reads it as `SimStateBase` (the
    /// same state less the shadow).
    type Read = fn(&SimStateFTLE, bool, &Args) -> SimState;

    fn base_of(s: &SimStateFTLE) -> SimStateBase {
        SimStateBase {
            r: s.r,
            p: s.p,
            S: s.S,
            theta: s.theta,
            mean_y: s.mean_y,
            C_ty: s.C_ty,
            E_0: s.E_0,
            Lz_0: s.Lz_0,
            packed_a: s.packed_a,
            packed_b: s.packed_b,
            times: s.times,
            total_substeps: s.total_substeps,
            budget_bits: s.budget_bits,
            dE_reg: s.dE_reg,
            closure_min: s.closure_min,
            closure_step: s.closure_step,
            _reserved: s._reserved,
            coll_floor_bits: s.coll_floor_bits,
            _nhat_lag_0: s._nhat_lag_0,
            _nhat_lag_1: s._nhat_lag_1,
            _nhat_lag_2: s._nhat_lag_2,
            _dmin_d2: s._dmin_d2,
            _march_bits: s._march_bits,
            _tail: [],
        }
    }

    /// The generated reads.
    fn generated(s: &SimStateFTLE, ftle_variant: bool, a: &Args) -> SimState {
        if ftle_variant {
            sim_state_from_ftle(
                s,
                a.word,
                a.has_word,
                a.spread,
                a.has_ensemble,
                a.masses,
                &a.params,
            )
        } else {
            sim_state_from_base(
                &base_of(s),
                a.word,
                a.has_word,
                a.spread,
                a.has_ensemble,
                a.masses,
                &a.params,
            )
        }
    }

    const R0: [[f32; 2]; 3] = [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]];
    const P0: [[f32; 2]; 3] = [[0.0, 1.0], [0.0, -1.0], [0.0, 0.0]];

    /// Hand configuration A (masses 1, 1, 2; see [`drift_cases`]); the shadow off by 0.5 in `x₀`, so `δ = 0.5`,
    /// `δ/δ₀ = 8`; n = 30 (renorms every 16: a partial interval of 14).
    fn sample() -> SimStateFTLE {
        let mut r_sh = R0;
        r_sh[0][0] += 0.5;
        SimStateFTLE {
            r: R0,
            p: P0,
            r_sh,
            p_sh: P0,
            S: 1.75,
            theta: 0.5,
            mean_y: 0.25,
            C_ty: 3.0,
            E_0: -3.25,
            Lz_0: 1.5,
            packed_a: 1,
            packed_b: 0x3c00_3800,
            times: pack_times(30, 7),
            total_substeps: 1000,
            budget_bits: 0,
            dE_reg: 0,
            closure_min: 0.125,
            closure_step: 9,
            _reserved: 0,
            coll_floor_bits: 0,
            _nhat_lag_0: 0.0,
            _nhat_lag_1: 0.0,
            _nhat_lag_2: 0.0,
            _dmin_d2: 0,
            _march_bits: 0,
            _tail: [],
        }
    }

    fn n_of(s: &SimStateFTLE) -> u32 {
        s.times & 0xFFFF
    }

    fn delta(s: &SimStateFTLE) -> f64 {
        let mut sum = 0.0;
        for (a, b) in [(s.r, s.r_sh), (s.p, s.p_sh)] {
            for j in 0..3 {
                for k in 0..2 {
                    let d = f64::from(b[j][k]) - f64::from(a[j][k]);
                    sum += d * d;
                }
            }
        }
        sum.sqrt()
    }

    /// payload §5's finalised FTLE and the magnitude its error scales with.
    fn ftle_ref(s: &SimStateFTLE, a: &Args) -> (f64, f64) {
        let l = (delta(s) / f64::from(a.params.delta_0)).ln();
        let t = f64::from(n_of(s)) * f64::from(a.params.dt_macro);
        (
            (f64::from(s.S) + l) / t,
            (f64::from(s.S).abs() + l.abs() + 1.0) / t,
        )
    }

    /// payload §6: the tier on, not failed (state ≥ 4), n > 0 and n / n_renorm > 0.
    fn ftle_valid_ref(s: &SimStateFTLE, has_ftle: bool, a: &Args) -> bool {
        let n = n_of(s);
        has_ftle && (s.packed_a & 7) < 4 && n > 0 && n / a.params.n_renorm > 0
    }

    fn near(got: f32, want: f64, mag: f64, ops: u32) -> bool {
        let g = f64::from(got);
        g.is_finite() && (g - want).abs() <= f64::from(ops) * U * mag
    }

    // ---------------------------------------------------------------------------------------------------------------
    // The FTLE, finalised

    fn check_ftle_finalised(read: Read) {
        let a = Args::default();
        let mut b = sample();
        b.r_sh[2][1] += 0.25;
        b.p_sh[1][0] -= 0.125;
        b.S = -0.5;
        b.times = pack_times(47, 3);
        for s in [sample(), b] {
            let (want, mag) = ftle_ref(&s, &a);
            let got = read(&s, true, &a);
            assert!(
                got.ftle_valid,
                "a partial-interval sample past its first renorm is valid"
            );
            assert!(
                near(got.ftle, want, mag, 40),
                "ftle is {}, not the finalised (S + ln(δ/δ₀))/(n·dt) = {want}",
                got.ftle
            );
        }
    }

    #[test]
    fn pay021_rust_ftle_finalises_the_partial_interval() {
        check_ftle_finalised(generated);
    }

    negative_control!(
        pay021_rust_ftle_finalises_the_partial_interval,
        "plain S/t, the partial interval dropped, must fail",
        expected = "not the finalised",
        check_ftle_finalised(|s, v, a| {
            let mut out = generated(s, v, a);
            out.ftle = s.S / (n_of(s) as f32 * a.params.dt_macro);
            out
        })
    );

    // ---------------------------------------------------------------------------------------------------------------
    // `ftle_valid`'s truth table and the two variants

    fn check_truth_table(read: Read) {
        for n_renorm in [1u32, 16] {
            let a = Args {
                params: ReadParams {
                    n_renorm,
                    ..Args::default().params
                },
                ..Args::default()
            };
            for variant in [true, false] {
                for state in 0..8 {
                    for n in [0u32, 1, 15, 16, 17, 40, 65535] {
                        let mut s = sample();
                        s.packed_a = state;
                        s.times = pack_times(n, 0);
                        let got = read(&s, variant, &a);
                        let valid = ftle_valid_ref(&s, variant, &a);
                        let ctx = format!("tier {variant} state {state} n {n} n_renorm {n_renorm}");
                        assert_eq!(
                            got.ftle_valid, valid,
                            "ftle_valid is not payload §6's for {ctx}"
                        );
                        if valid {
                            let (want, mag) = ftle_ref(&s, &a);
                            assert!(
                                near(got.ftle, want, mag, 40),
                                "a valid ftle is wrong for {ctx}"
                            );
                        } else {
                            assert_eq!(
                                got.ftle.to_bits(),
                                QNAN,
                                "ftle is not the canonical quiet NaN when invalid, {ctx}"
                            );
                        }
                        let want = (state <= 2, state == 3, state >= 4, state != 3);
                        assert_eq!(
                            (
                                got.is_resolved_outcome,
                                got.is_running,
                                got.is_failed,
                                got.is_finished
                            ),
                            want,
                            "the sd_is_* predicates for {ctx}"
                        );
                        assert_eq!(got.state, state, "state for {ctx}");
                    }
                }
            }
        }
    }

    #[test]
    fn pay032_rust_ftle_valid_truth_table() {
        check_truth_table(generated);
    }

    negative_control!(
        pay032_rust_ftle_valid_truth_table,
        "an ftle_valid that ignores the completed renorms must fail",
        expected = "ftle_valid is not payload §6's",
        check_truth_table(|s, v, a| {
            let mut out = generated(s, v, a);
            out.ftle_valid = v && (s.packed_a & 7) < 4 && n_of(s) > 0;
            out
        })
    );

    /// The two variants of one state read the same in every member but `ftle`, `ftle_valid` and the shadow `r_sh`,
    /// `p_sh`; the no-FTLE read's `ftle` is lowering Part 3a's NaN and `ftle_valid` false, whatever the state. The shadow
    /// is the FTLE tier's stored state (payload §1): the read side reads it from the stored shadow at the FTLE
    /// tier and as NaN at the base tier, where it is absent (lowering Part 3a: "tier features degrade by NaN, not by
    /// struct shape"), so it is left out of the cross-variant comparison, as `ftle` is, and checked on its own here.
    fn check_one_type(read: Read) {
        let a = Args::default();
        for state in [0u32, 1, 3, 4] {
            let mut s = sample();
            s.packed_a = state;
            let f = read(&s, true, &a);
            let b = read(&s, false, &a);
            assert_eq!(
                b.ftle.to_bits(),
                QNAN,
                "with FTLE baked out, ftle is not the canonical quiet NaN"
            );
            assert!(!b.ftle_valid, "with FTLE baked out, ftle_valid is true");
            for (name, base, ftle, stored) in [
                ("r_sh", b.r_sh, f.r_sh, s.r_sh),
                ("p_sh", b.p_sh, f.p_sh, s.p_sh),
            ] {
                for j in 0..3 {
                    for k in 0..2 {
                        assert_eq!(
                            base[j][k].to_bits(),
                            QNAN,
                            "with FTLE baked out, {name}[{j}][{k}] is not the canonical quiet NaN"
                        );
                        assert_eq!(
                            ftle[j][k].to_bits(),
                            stored[j][k].to_bits(),
                            "at the FTLE tier, {name}[{j}][{k}] is not the stored shadow"
                        );
                    }
                }
            }
            let strip = |mut x: SimState| {
                x.ftle = 0.0;
                x.ftle_valid = false;
                x.r_sh = [[0.0; 2]; 3];
                x.p_sh = [[0.0; 2]; 3];
                x
            };
            assert_eq!(
                strip(f),
                strip(b),
                "the two variants read differently outside ftle"
            );
        }
    }

    #[test]
    fn pay026_rust_both_variants_read_one_type() {
        check_one_type(generated);
    }

    negative_control!(
        pay026_rust_both_variants_read_one_type,
        "a baked-out ftle that reads 0.0 must fail",
        expected = "with FTLE baked out, ftle is not the canonical quiet NaN",
        check_one_type(|s, v, a| {
            let mut out = generated(s, v, a);
            if !v {
                out.ftle = 0.0;
            }
            out
        })
    );

    /// A base tier whose shadow reads the stored-looking zero, not NaN, fails.
    #[cfg(feature = "controls")]
    mod pay026_rust_both_variants_read_one_type_shadow {
        use super::*;

        negative_control!(
            pay026_rust_both_variants_read_one_type,
            "a baked-out shadow that reads 0.0 must fail",
            expected = "with FTLE baked out, p_sh[1][0] is not the canonical quiet NaN",
            check_one_type(|s, v, a| {
                let mut out = generated(s, v, a);
                if !v {
                    out.p_sh[1][0] = 0.0;
                }
                out
            })
        );
    }

    // ---------------------------------------------------------------------------------------------------------------
    // An absent tier

    fn check_tier_absent(read: Read) {
        let s = sample();
        for variant in [true, false] {
            let off = Args {
                has_word: false,
                has_ensemble: false,
                ..Args::default()
            };
            let got = read(&s, variant, &off);
            assert_eq!(
                got.ensemble_spread.to_bits(),
                QNAN,
                "ensemble_spread at E = 0 is not the canonical quiet NaN"
            );
            assert_eq!(
                got.word, UNBOUND,
                "an unbound word does not read the sentinel word"
            );
            // the sentinel reads as truncated: no word-derived predicate reads it as valid (payload §3, §6).
            assert!(
                fgw_truncated(got.word),
                "the unbound word does not read as truncated"
            );
            assert!(
                !sd_last_symbol_valid(fgw_length_raw(got.word)),
                "last_symbol is valid on the unbound word"
            );
            let on = Args::default();
            let got = read(&s, variant, &on);
            assert_eq!(got.word, on.word, "a bound word does not read as stored");
            assert_eq!(
                got.ensemble_spread.to_bits(),
                on.spread.to_bits(),
                "E > 0 does not read the spread given"
            );
        }
    }

    #[test]
    fn render013_rust_tier_absent_values() {
        check_tier_absent(generated);
        assert_eq!(CANONICAL_QNAN_BITS, QNAN);
        assert_eq!(canonical_nan().to_bits(), QNAN);
        assert_eq!(FGW_UNBOUND, UNBOUND);
    }

    negative_control!(
        render013_rust_tier_absent_values,
        "an unbound word read as the empty word must fail",
        expected = "an unbound word does not read the sentinel word",
        check_tier_absent(|s, v, a| {
            let mut out = generated(s, v, a);
            if !a.has_word {
                out.word = [0; 4];
            }
            out
        })
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The substep total and its proxy

    /// ⌊log₂ t⌋ for t ≥ 2, 0 for 0 and 1, by repeated halving.
    fn log2_ref(t: u32) -> u32 {
        let mut k = 0;
        let mut v = t;
        while v > 1 {
            v /= 2;
            k += 1;
        }
        k
    }

    /// Accumulates `n_sub` into the stored `total_substeps`, stopping at `resume` and reading the stored struct back
    /// through the read side to continue, as a cached-state resume does; returns the resumed and uninterrupted totals.
    fn resumed(read: Read, n_sub: &[u32], resume: usize) -> (u32, u32) {
        let a = Args::default();
        let mut s = sample();
        s.total_substeps = 0;
        for &k in &n_sub[..resume] {
            s.total_substeps += k;
        }
        let cached = read(&s, true, &a).total_substeps;
        let mut t = cached;
        for &k in &n_sub[resume..] {
            t += k;
        }
        (t, n_sub.iter().sum())
    }

    fn check_resume(read: Read, n_sub: &[u32], resume: usize) -> Result<(), TestCaseError> {
        let (got, want) = resumed(read, n_sub, resume);
        prop_assert_eq!(
            got,
            want,
            "a resumed total_substeps is not the uninterrupted sum"
        );
        let mut s = sample();
        s.total_substeps = want;
        prop_assert_eq!(
            read(&s, true, &Args::default()).total_substeps_log2,
            log2_ref(want),
            "the proxy of the resumed total"
        );
        Ok(())
    }

    /// A march: `horizon` macro-steps of `N_sub ≤ n_max` with `horizon × n_max ≤ 2³²−1` (payload §2), and a resume step.
    fn march() -> impl Strategy<Value = (Vec<u32>, usize)> {
        (1u32..=200, 1u32..=u32::MAX)
            .prop_flat_map(|(horizon, n_max)| {
                let n_max = n_max.min(u32::MAX / horizon);
                proptest::collection::vec(0..=n_max, horizon as usize)
            })
            .prop_flat_map(|v| {
                let len = v.len();
                (Just(v), 0..=len)
            })
    }

    #[test]
    fn pay027_rust_total_substeps_resume() {
        prop::run(&march(), |(v, k)| check_resume(generated, &v, k));
    }

    negative_control!(
        pay027_rust_total_substeps_resume,
        "a total stored as its log proxy (not resumable) must fail",
        expected = "a resumed total_substeps is not the uninterrupted sum",
        prop::run(&march(), |(v, k)| check_resume(
            |s, var, a| {
                let mut out = generated(s, var, a);
                out.total_substeps = 1u32 << total_substeps_log2(s.total_substeps).min(31);
                out
            },
            &v,
            k.max(1)
        ))
    );

    fn check_log2(read: Read, t: u32) -> Result<(), TestCaseError> {
        let mut s = sample();
        s.total_substeps = t;
        let got = read(&s, true, &Args::default());
        prop_assert_eq!(got.total_substeps, t);
        prop_assert_eq!(
            got.total_substeps_log2,
            log2_ref(t),
            "total_substeps_log2({}) is not ⌊log₂⌋",
            t
        );
        Ok(())
    }

    #[test]
    fn pay027_rust_log2_over_u32() {
        for t in [0, 1, 2, 3, u32::MAX] {
            check_log2(generated, t).unwrap();
        }
        for k in 1..32 {
            let p = 1u32 << k;
            for t in [p - 1, p, p.wrapping_add(1)] {
                check_log2(generated, t).unwrap();
            }
        }
        prop::run(&any::<u32>(), |t| check_log2(generated, t));
    }

    negative_control!(
        pay027_rust_log2_over_u32,
        "a ceil-log proxy must fail",
        expected = "is not ⌊log₂⌋",
        for t in [0u32, 1, 2, 3, 5] {
            check_log2(
                |s, v, a| {
                    let mut out = generated(s, v, a);
                    out.total_substeps_log2 =
                        32 - s.total_substeps.saturating_sub(1).leading_zeros();
                    out
                },
                t,
            )
            .unwrap();
        }
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The diffusion

    fn check_diffusion(read: Read) {
        let a = Args::default();
        // the valid cases first; then a latched sample read at two horizons; then n < 2
        for (n, horizon) in [
            (2u32, 1000u32),
            (3, 1000),
            (50, 1000),
            (50, 200),
            (999, 1000),
            (0, 1000),
            (1, 1000),
        ] {
            let mut s = sample();
            s.times = pack_times(n, 0);
            let args = Args {
                params: ReadParams {
                    horizon_steps: horizon,
                    ..a.params
                },
                ..a
            };
            let got = read(&s, true, &args);
            if n < 2 {
                assert_eq!(
                    got.diffusion.to_bits(),
                    QNAN,
                    "diffusion at n = {n} is not the canonical NaN"
                );
                assert!(
                    !got.diffusion_slope_valid,
                    "diffusion_slope_valid at n = {n}"
                );
            } else {
                let h = f64::from(a.params.dt_macro);
                let nf = f64::from(n);
                let want = f64::from(s.C_ty) / (h * h * nf * (nf * nf - 1.0) / 12.0);
                assert!(
                    got.diffusion_slope_valid,
                    "diffusion_slope_valid false at n = {n}"
                );
                assert!(
                near(got.diffusion, want, want.abs(), 10),
                "diffusion at n = {n} is {}, not C_ty / C_tt(n) = {want} with the sample's own n",
                got.diffusion
            );
            }
        }
    }

    #[test]
    fn pay030_rust_diffusion_slope() {
        check_diffusion(generated);
    }

    negative_control!(
        pay030_rust_diffusion_slope,
        "a slope at the horizon, not the sample's own n, must fail",
        expected = "with the sample's own n",
        check_diffusion(|s, v, a| {
            let mut out = generated(s, v, a);
            out.diffusion = diffusion_slope(s.C_ty, a.params.horizon_steps, a.params.dt_macro);
            out
        })
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The time fractions

    fn check_fractions(read: Read) {
        for (te, td, h) in [
            (0u32, 0u32, 0u32),
            (17, 9, 0),
            (65535, 65535, 0),
            (65535, 65535, 65535),
            (1000, 1000, 1000),
            (3, 7, 1000),
            (333, 65535, 65535),
        ] {
            let mut s = sample();
            s.times = pack_times(te, td);
            let a = Args {
                params: ReadParams {
                    horizon_steps: h,
                    ..Args::default().params
                },
                ..Args::default()
            };
            let got = read(&s, true, &a);
            for (step, f, name) in [
                (te, got.t_end_fraction, "tm_t_end_fraction"),
                (td, got.t_dmin_fraction, "tm_t_dmin_fraction"),
            ] {
                if h == 0 {
                    assert_eq!(f.to_bits(), 0, "{name}({step}, 0) is not 0");
                } else if step == h {
                    assert_eq!(f, 1.0, "{name}({step}, {h}) is not exactly 1.0");
                } else {
                    let want = f64::from(step) / f64::from(h);
                    assert!(
                        near(f, want, want, 1),
                        "{name}({step}, {h}) is not step / horizon"
                    );
                }
            }
        }
        assert_eq!(tm_t_end_fraction(pack_times(65535, 0), 65535), 1.0);
        assert_eq!(tm_t_end_fraction(pack_times(12, 0), 0).to_bits(), 0);
    }

    #[test]
    fn render019_rust_time_fraction() {
        check_fractions(generated);
    }

    negative_control!(
        render019_rust_time_fraction,
        "an unguarded division at a zero horizon must fail",
        expected = "is not 0",
        check_fractions(|s, v, a| {
            let mut out = generated(s, v, a);
            out.t_end_fraction = (s.times & 0xFFFF) as f32 / a.params.horizon_steps as f32;
            out
        })
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The current drifts, derived at the read, and orbit_count / retrograde.

    fn hamiltonian(r: [[f32; 2]; 3], p: [[f32; 2]; 3], m: [f32; 3]) -> (f64, f64) {
        let f = f64::from;
        let mut k = 0.0;
        let mut mag = 0.0;
        for i in 0..3 {
            let t = (f(p[i][0]).powi(2) + f(p[i][1]).powi(2)) / (2.0 * f(m[i]));
            k += t;
            mag += t.abs();
        }
        let mut v = 0.0;
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let d = ((f(r[i][0]) - f(r[j][0])).powi(2) + (f(r[i][1]) - f(r[j][1])).powi(2)).sqrt();
            let t = f(m[i]) * f(m[j]) / d;
            v -= t;
            mag += t.abs();
        }
        (k + v, mag)
    }

    fn lz(r: [[f32; 2]; 3], p: [[f32; 2]; 3]) -> (f64, f64) {
        let f = f64::from;
        let mut l = 0.0;
        let mut mag = 0.0;
        for i in 0..3 {
            let a = f(r[i][0]) * f(p[i][1]);
            let b = f(r[i][1]) * f(p[i][0]);
            l += a - b;
            mag += a.abs() + b.abs();
        }
        (l, mag)
    }

    /// Hand-computed configurations (integrator dd §3.5, `G = 1`), `(state, masses, ΔE, ΔLz)`, each exact in f32:
    /// - A: masses (1, 1, 2), r = (1,0), (−1,0), (0,0), p = (0,1), (0,−1), 0: K = ½ + ½ = 1; r₀₁ = 2, r₀₂ = r₁₂ = 1,
    ///   V = −(1/2 + 2 + 2) = −4.5, H = −3.5; L_z = 1·1 + (−1)(−1) = 2. E₀ = −3.25, Lz₀ = 1.5: ΔE = −0.25, ΔLz = 0.5.
    /// - C: A with the momenta reversed: L_z = −2, ΔLz = −3.5 (the sign convention x·p_y − y·p_x).
    /// - D: A with masses (2, 2, 4): K = ¼ + ¼ = ½, V = −(4/2 + 8 + 8) = −18, H = −17.5; E₀ = −3.5: ΔE = −14 (the masses
    ///   are the read's argument, the sample's `ICDescriptor`'s).
    /// - E: masses (1, 1, 1), r = (0,0), (4,0), (0,−2), p = (2,0), (0,−2), (−2,2): K = 2 + 2 + 4 = 8; r₀₁ = 4, r₀₂ = 2,
    ///   r₁₂ = √20 is inexact, so E is checked against the f64 reference, not exactly.
    fn drift_cases() -> Vec<(SimStateFTLE, [f32; 3], f64, f64, bool)> {
        let a = sample();
        let c = SimStateFTLE {
            p: [[0.0, -1.0], [0.0, 1.0], [0.0, 0.0]],
            ..sample()
        };
        let d = SimStateFTLE {
            E_0: -3.5,
            ..sample()
        };
        let e = SimStateFTLE {
            r: [[0.0, 0.0], [4.0, 0.0], [0.0, -2.0]],
            p: [[2.0, 0.0], [0.0, -2.0], [-2.0, 2.0]],
            E_0: 7.0,
            Lz_0: -1.0,
            ..sample()
        };
        let (he, _) = hamiltonian(e.r, e.p, [1.0; 3]);
        let (le, _) = lz(e.r, e.p);
        vec![
            (a, [1.0, 1.0, 2.0], -0.25, 0.5, true),
            (c, [1.0, 1.0, 2.0], -0.25, -3.5, true),
            (d, [2.0, 2.0, 4.0], -14.0, 0.5, true),
            (e, [1.0, 1.0, 1.0], he - 7.0, le + 1.0, false),
        ]
    }

    fn check_drifts(read: Read) {
        for (s, masses, de, dl, exact) in drift_cases() {
            // the f64 reference reproduces the hand values, so they are the formula's
            let (h, hmag) = hamiltonian(s.r, s.p, masses);
            let (l, lmag) = lz(s.r, s.p);
            assert!(
                (h - f64::from(s.E_0) - de).abs() < 1e-12
                    && (l - f64::from(s.Lz_0) - dl).abs() < 1e-12
            );
            for variant in [true, false] {
                let a = Args {
                    masses,
                    ..Args::default()
                };
                let got = read(&s, variant, &a);
                if exact {
                    assert_eq!(
                        f64::from(got.energy_drift),
                        de,
                        "energy_drift is not the hand-computed H(r, p) − E_0"
                    );
                    assert_eq!(
                        f64::from(got.Lz_drift),
                        dl,
                        "Lz_drift is not the hand-computed L_z(r, p) − Lz_0"
                    );
                } else {
                    assert!(
                        near(got.energy_drift, de, hmag + f64::from(s.E_0).abs(), 30),
                        "energy_drift is not the f64 H(r, p) − E_0"
                    );
                    assert!(
                        near(got.Lz_drift, dl, lmag + f64::from(s.Lz_0).abs(), 8),
                        "Lz_drift is not the f64 L_z − Lz_0"
                    );
                }
            }
        }
    }

    #[test]
    fn pay031_rust_current_drift_hand_configurations() {
        check_drifts(generated);
    }

    negative_control!(
        pay031_rust_current_drift_hand_configurations,
        "an energy drift with the sim key's unit masses, not the sample's, must fail",
        expected = "energy_drift is not the hand-computed",
        check_drifts(|s, v, a| {
            let mut out = generated(s, v, a);
            out.energy_drift = energy_drift(s.r, s.p, [1.0, 1.0, 2.0], s.E_0);
            out
        })
    );

    /// A drift configuration: `r`, `p`, the masses, `E_0` and `Lz_0`.
    type Config = ([[f32; 2]; 3], [[f32; 2]; 3], [f32; 3], f32, f32);

    /// Random configurations: separations bounded away from 0, masses in (0.05, 2]; the f32 drift within the forward
    /// error bound of the f64 reference.
    fn config() -> impl Strategy<Value = Config> {
        let v = || {
            [
                [-4.0f32..4.0, -4.0f32..4.0],
                [-4.0f32..4.0, -4.0f32..4.0],
                [-4.0f32..4.0, -4.0f32..4.0],
            ]
        };
        (
            v(),
            v(),
            [0.05f32..2.0, 0.05f32..2.0, 0.05f32..2.0],
            -10.0f32..10.0,
            -10.0f32..10.0,
        )
            .prop_filter("separations ≥ 0.05", |(r, ..)| {
                [(0, 1), (0, 2), (1, 2)].iter().all(|&(i, j)| {
                    let dx = r[i][0] - r[j][0];
                    let dy = r[i][1] - r[j][1];
                    (dx * dx + dy * dy).sqrt() >= 0.05
                })
            })
    }

    fn check_drift_reference(read: Read, (r, p, m, e0, l0): Config) -> Result<(), TestCaseError> {
        let s = SimStateFTLE {
            r,
            p,
            E_0: e0,
            Lz_0: l0,
            ..sample()
        };
        let (h, hmag) = hamiltonian(r, p, m);
        let (l, lmag) = lz(r, p);
        for variant in [true, false] {
            let got = read(
                &s,
                variant,
                &Args {
                    masses: m,
                    ..Args::default()
                },
            );
            prop_assert!(
                near(
                    got.energy_drift,
                    h - f64::from(e0),
                    hmag + f64::from(e0).abs(),
                    30
                ),
                "energy_drift {} is not the f64 H − E_0 {}",
                got.energy_drift,
                h - f64::from(e0)
            );
            prop_assert!(
                near(
                    got.Lz_drift,
                    l - f64::from(l0),
                    lmag + f64::from(l0).abs(),
                    8
                ),
                "Lz_drift {} is not the f64 L_z − Lz_0 {}",
                got.Lz_drift,
                l - f64::from(l0)
            );
        }
        Ok(())
    }

    #[test]
    fn pay031_rust_current_drift_f64_reference() {
        prop::run(&config(), |c| check_drift_reference(generated, c));
    }

    negative_control!(
        pay031_rust_current_drift_f64_reference,
        "a potential with each pair's mass product taken once for all pairs must fail",
        expected = "energy_drift",
        prop::run(&config(), |c| check_drift_reference(
            |s, v, a| {
                let mut out = generated(s, v, a);
                // K − V with V's pairs all weighted m0·m1
                let k: f32 = (0..3)
                    .map(|i| (s.p[i][0] * s.p[i][0] + s.p[i][1] * s.p[i][1]) / (2.0 * a.masses[i]))
                    .sum();
                let v: f32 = [(0, 1), (0, 2), (1, 2)]
                    .iter()
                    .map(|&(i, j)| {
                        let dx = s.r[i][0] - s.r[j][0];
                        let dy = s.r[i][1] - s.r[j][1];
                        a.masses[0] * a.masses[1] / (dx * dx + dy * dy).sqrt()
                    })
                    .sum();
                out.energy_drift = k - v - s.E_0;
                out
            },
            c
        ))
    );

    fn check_winding(read: Read) {
        let tau = std::f64::consts::TAU;
        for t in [0.25f64, -0.25, 3.5 * tau, -2.5 * tau, 10.25 * tau] {
            let s = SimStateFTLE {
                theta: t as f32,
                ..sample()
            };
            let got = read(&s, true, &Args::default());
            let t = f64::from(s.theta);
            assert_eq!(
                got.orbit_count,
                (t.abs() / tau).floor() as u32,
                "orbit_count({t}) is not ⌊|θ|/2π⌋"
            );
            assert_eq!(got.retrograde, t < 0.0, "retrograde({t}) is not θ < 0");
        }
    }

    #[test]
    fn pay031_rust_orbit_count_and_retrograde() {
        check_winding(generated);
    }

    negative_control!(
        pay031_rust_orbit_count_and_retrograde,
        "a winding count of the signed θ must fail",
        expected = "is not ⌊|θ|/2π⌋",
        check_winding(|s, v, a| {
            let mut out = generated(s, v, a);
            out.orbit_count = (s.theta / std::f32::consts::TAU).floor().max(0.0) as u32;
            out
        })
    );
}

/// On the Rust read side (`kernel::payload`'s generated `read_side.rs`), written from the shadow's read rule and
/// lowering Part 3a, not from the implementation: the read-side `SimState` carries the Benettin shadow `r_sh` and
/// `p_sh` at every tier; the FTLE tier reads the stored shadow, every component bit for bit, over any stored bits;
/// the base tier, which stores no shadow, reads every component as the canonical quiet NaN `0x7FC00000`, whatever
/// else it stores. Each test has a registered negative control.
mod shadow_reads {
    use kernel::payload::*;
    use proptest::prelude::*;
    use validation::{negative_control, prop};

    /// Lowering Part 3a's canonical quiet NaN.
    const QNAN: u32 = 0x7FC0_0000;

    /// A stored `SimStateFTLE` with the shadow's twelve components `sh` (bits) and the rest of the state `rest` (bits).
    fn stored(sh: &[u32; 12], rest: &[u32; 12]) -> SimStateFTLE {
        let v = |w: &[u32]| {
            [
                [f32::from_bits(w[0]), f32::from_bits(w[1])],
                [f32::from_bits(w[2]), f32::from_bits(w[3])],
                [f32::from_bits(w[4]), f32::from_bits(w[5])],
            ]
        };
        SimStateFTLE {
            r: v(&rest[0..6]),
            p: v(&rest[6..12]),
            r_sh: v(&sh[0..6]),
            p_sh: v(&sh[6..12]),
            S: 0.5,
            theta: 0.25,
            mean_y: 0.125,
            C_ty: 1.0,
            E_0: -1.0,
            Lz_0: 0.5,
            packed_a: 1,
            packed_b: 0,
            times: pack_times(40, 3),
            total_substeps: 77,
            budget_bits: 0,
            dE_reg: 0,
            closure_min: 0.75,
            closure_step: 5,
            _reserved: 0,
            coll_floor_bits: 0,
            _nhat_lag_0: 0.0,
            _nhat_lag_1: 0.0,
            _nhat_lag_2: 0.0,
            _dmin_d2: 0,
            _march_bits: 0,
            _tail: [],
        }
    }

    fn base_of(s: &SimStateFTLE) -> SimStateBase {
        SimStateBase {
            r: s.r,
            p: s.p,
            S: s.S,
            theta: s.theta,
            mean_y: s.mean_y,
            C_ty: s.C_ty,
            E_0: s.E_0,
            Lz_0: s.Lz_0,
            packed_a: s.packed_a,
            packed_b: s.packed_b,
            times: s.times,
            total_substeps: s.total_substeps,
            budget_bits: s.budget_bits,
            dE_reg: s.dE_reg,
            closure_min: s.closure_min,
            closure_step: s.closure_step,
            _reserved: s._reserved,
            coll_floor_bits: s.coll_floor_bits,
            _nhat_lag_0: s._nhat_lag_0,
            _nhat_lag_1: s._nhat_lag_1,
            _nhat_lag_2: s._nhat_lag_2,
            _dmin_d2: s._dmin_d2,
            _march_bits: s._march_bits,
            _tail: [],
        }
    }

    const PARAMS: ReadParams = ReadParams {
        dt_macro: 0.125,
        delta_0: 0.0625,
        n_renorm: 16,
        horizon_steps: 1000,
        delta_sync: 0.125,
    };

    /// The two tiers' reads of `s`.
    type Reads = fn(&SimStateFTLE) -> (SimState, SimState);

    fn generated(s: &SimStateFTLE) -> (SimState, SimState) {
        let word = [1, 2, 3, 4];
        let masses = [1.0, 1.0, 2.0];
        (
            sim_state_from_ftle(s, word, true, 0.5, true, masses, &PARAMS),
            sim_state_from_base(&base_of(s), word, true, 0.5, true, masses, &PARAMS),
        )
    }

    fn flat(v: [[f32; 2]; 3]) -> [u32; 6] {
        [v[0][0], v[0][1], v[1][0], v[1][1], v[2][0], v[2][1]].map(f32::to_bits)
    }

    /// At the FTLE tier the shadow reads as stored, bit for bit; at the base tier every component is the canonical
    /// quiet NaN.
    fn check_shadow(reads: Reads, sh: [u32; 12], rest: [u32; 12]) -> Result<(), TestCaseError> {
        let s = stored(&sh, &rest);
        let (ftle, base) = reads(&s);
        let got: Vec<u32> = flat(ftle.r_sh).into_iter().chain(flat(ftle.p_sh)).collect();
        prop_assert_eq!(
            &got[..],
            &sh[..],
            "at the FTLE tier the shadow does not read the stored shadow"
        );
        let got: Vec<u32> = flat(base.r_sh).into_iter().chain(flat(base.p_sh)).collect();
        prop_assert!(
            got.iter().all(|&b| b == QNAN),
            "at the base tier the shadow is {:x?}, not the canonical quiet NaN in every component",
            got
        );
        Ok(())
    }

    #[test]
    fn rq228_rust_shadow_reads_stored_or_nan() {
        prop::run(&(any::<[u32; 12]>(), any::<[u32; 12]>()), |(sh, rest)| {
            check_shadow(generated, sh, rest)
        });
    }

    negative_control!(
    rq228_rust_shadow_reads_stored_or_nan,
    "a base tier that reads the state `r` as its shadow resurrects nothing it stores but is not NaN",
    expected = "at the base tier the shadow is",
    prop::run(&(any::<[u32; 12]>(), any::<[u32; 12]>()), |(sh, rest)| {
        check_shadow(
            |s| {
                let (f, mut b) = generated(s);
                b.r_sh = s.r;
                (f, b)
            },
            sh,
            rest,
        )
    })
);

    /// The FTLE tier reading the state's `p` for `p_sh` is caught.
    #[cfg(feature = "controls")]
    mod rq228_rust_shadow_reads_stored_or_nan_ftle {
        use super::*;

        negative_control!(
            rq228_rust_shadow_reads_stored_or_nan,
            "an FTLE-tier `p_sh` read from `p` is not the stored shadow",
            expected = "at the FTLE tier the shadow does not read the stored shadow",
            prop::run(&(any::<[u32; 12]>(), any::<[u32; 12]>()), |(sh, rest)| {
                check_shadow(
                    |s| {
                        let (mut f, b) = generated(s);
                        f.p_sh = s.p;
                        (f, b)
                    },
                    sh,
                    rest,
                )
            })
        );
    }
}
