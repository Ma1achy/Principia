//! The Welford streaming diffusion (`kernel::driver::welford`; dd_simstate_payload §4; dd_integrator §3.5), and the
//! loop's use of it (`kernel::driver::march`):
//! - `welford_slope_*`: the streaming slope, the f32 co-moments `mean_y` and `C_ty` read through the
//!   ledger's `diffusion_slope`, equals the least-squares slope of `y` on `t` for random series within an f32
//!   tolerance, and the f64 stream equals it to round-off; `n = 0` and `n = 1` read NaN and are invalid, `n = 2` the
//!   first valid fit; the update reads no shared mutable state, so samples updated interleaved, in any order, are bit
//!   for bit the samples updated alone; and the loop streams payload §4's `y`, its `mean_y` and slope those of the
//!   least-squares fit of `y` over the completed macro-steps, a macro-step cut short by `done` taking no sample.
//! - `time_moments_closed_form_*`: `C_tt(n) = h²·n(n² − 1)/12` equals the brute-force `Σ(tᵢ − mean_t)²`,
//!   and `mean_t = (n + 1)·h/2` the brute-force mean, for `n = 0 … 1000`; `δ_t = 0.5·n·h` is `t_n − mean_t(n − 1)`; and
//!   the kernel's f32 `C_tt` is the read side's to the bit for every u16 `n`.
//! - `welford_y_*`: `y` is the squared shape-sphere chord to the IC's shape: 0 at the IC, 4 at the
//!   antipode, in `[0, 4]`, and the function of `(r, m)` through `kernel::shape::shape`.
//!
//! Each test registers its negative control.

use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::driver::advance::Cadence;
use kernel::driver::advance::Lent;
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::march::march_detecting;
use kernel::driver::march::march_with;
use kernel::driver::march::{WrapperReal, WrapperUniforms};
use kernel::driver::substep::NsubThresholds;
use kernel::driver::welford::{self, c_tt, chord2, delta_t, mean_t, Welford};
use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::{Geom, State};
use kernel::payload::{
    diffusion_c_tt, diffusion_slope, diffusion_slope_valid, landing_tick, landings, tm_t_end_step,
    SimStateBaseOf,
};
use kernel::shape::shape;
use proptest::prelude::*;
use spirv_std::glam::UVec4;
use validation::{negative_control, prop};

/// The default landing grid, `Δ_sync` = 1/8, that these records are marched and read on.
const SYNC_QUANTUM: f32 = 0.125;

/// The canonical quiet NaN an invalid fit reads (lowering Part 3a).
const QNAN: u32 = 0x7fc0_0000;

/// The f32 `x` at `R`, exactly.
fn of<R: From<f32>>(x: f32) -> R {
    <R as From<f32>>::from(x)
}

/// A uniform `[0, 1)` stream from `seed` (SplitMix64).
fn stream(seed: u64) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

// ── The streaming slope ─────────────────────────────────────────────────────────────────────────────────────────────

/// One series: the step `h` and the samples `y₁ … y_n` at `tᵢ = i·h`, each in `[0, 4]`, the range of payload §4's `y`.
#[derive(Clone, Debug)]
struct Series {
    h: f32,
    y: Vec<f32>,
}

/// A random series from `seed`: `n` in `[2, 65535]` (a u16 horizon), `h` in `[10⁻³, 10⁻¹]`, and `y` a drift, an
/// oscillation and noise, clamped to `[0, 4]`, of random weights.
fn random_series(seed: u64) -> Series {
    let mut next = stream(seed);
    let n = 2 + (next() * 65534.0) as usize;
    let h = 10f64.powf(-3.0 + 2.0 * next()) as f32;
    let (y0, drift, amp, omega, phase, noise) = (
        4.0 * next(),
        (next() - 0.5) * 8.0 / (n as f64 * f64::from(h)),
        2.0 * next(),
        next() * 200.0,
        6.3 * next(),
        2.0 * next(),
    );
    let y = (1..=n)
        .map(|i| {
            let t = i as f64 * f64::from(h);
            let v = y0 + drift * t + amp * (omega * t + phase).sin() + noise * (next() - 0.5);
            v.clamp(0.0, 4.0) as f32
        })
        .collect();
    Series { h, y }
}

/// The least-squares slope of `ys` on `t` in f64, two-pass, over `tᵢ = i·h`, `i = 1 … n`, and the slope's scale for a
/// stream's rounding, `√(Σyᵢ²/Σ(tᵢ − mean_t)²)`: f32 holds each `y` to its own magnitude, not to its deviation.
fn least_squares(h: f64, ys: &[f64]) -> (f64, f64) {
    let n = ys.len() as f64;
    let t = |i: usize| (i + 1) as f64 * h;
    let mt = (0..ys.len()).map(t).sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let (mut ctt, mut cty, mut yy) = (0.0, 0.0, 0.0);
    for (i, &y) in ys.iter().enumerate() {
        let (dt, dy) = (t(i) - mt, y - my);
        ctt += dt * dt;
        cty += dt * dy;
        yy += y * y;
    }
    (cty / ctt, (yy / ctt).sqrt())
}

/// An update rule: the kernel's ([`Welford::update`]) or a control's faulty one.
type Update<R> = fn(Welford<R>, R, u32, R) -> Welford<R>;

fn kernel_update<R: WrapperReal>(w: Welford<R>, y: R, n: u32, h: R) -> Welford<R> {
    w.update(y, n, h)
}

/// The co-moments after streaming `s` through `update` at `R`.
fn streamed<R: WrapperReal + From<f32>>(s: &Series, update: Update<R>) -> Welford<R> {
    s.y.iter()
        .enumerate()
        .fold(Welford::default(), |w, (i, &y)| {
            update(w, of::<R>(y), i as u32 + 1, of::<R>(s.h))
        })
}

/// The f32 tolerance on a slope streamed over `n` samples, as a fraction of its scale ([`least_squares`]): `n·ε`,
/// `ε = 2⁻²³` (f32's epsilon), the first-order forward-error bound of an `n`-step recurrence such as the running
/// `mean_y` and `C_ty`. The largest error measured, over 600 series of up to 65535 samples, was 0.045 of it.
fn slope_tol(n: u32) -> f64 {
    f64::from(n) * f64::from(f32::EPSILON)
}

/// Checks that `update`'s f32 stream of `s`, read through the ledger's `diffusion_slope` at `n = len(s)`, is the
/// least-squares slope within [`slope_tol`] of its scale, and that the f64 stream is it within `10⁻⁹`.
fn check_slope(s: &Series, update32: Update<f32>, update64: Update<f64>) {
    let n = s.y.len() as u32;
    let ys: Vec<f64> = s.y.iter().map(|&y| f64::from(y)).collect();
    let (want, scale) = least_squares(f64::from(s.h), &ys);
    let w = streamed(s, update32);
    let got = diffusion_slope(w.c_ty, n, s.h);
    assert!(diffusion_slope_valid(n), "n = {n} is not valid");
    let err = (f64::from(got) - want).abs();
    assert!(
        err <= slope_tol(n) * scale,
        "the f32 streaming slope {got} differs from the least-squares slope {want} by {err:e}, over n·ε of its scale \
         {scale} (n = {n}, h = {})",
        s.h
    );
    let w = streamed(s, update64);
    let got = w.c_ty / c_tt(n, f64::from(s.h));
    let err = (got - want).abs();
    assert!(
        err <= 1e-9 * scale,
        "the f64 streaming slope {got} differs from the least-squares slope {want} by {err:e}, over 10⁻⁹ of its scale"
    );
}

#[test]
fn welford_slope_matches_least_squares_random_series() {
    // A series that clamps at 0 or 4 throughout, `y` constant: slope 0, which the stream reads exactly.
    check_slope(
        &Series {
            h: 0.01,
            y: vec![4.0; 3000],
        },
        kernel_update,
        kernel_update,
    );
    prop::run(&any::<u64>(), |seed| {
        check_slope(&random_series(seed), kernel_update, kernel_update);
        Ok(())
    });
}

#[cfg(feature = "controls")]
/// The update with the post-insertion time deviation `t_n − mean_t(n) = (n − 1)·h/2`, which payload §4 rules out.
fn post_insertion<R: WrapperReal + From<f32>>(w: Welford<R>, y: R, n: u32, h: R) -> Welford<R> {
    let one = of::<R>(1.0);
    let mean_y = w.mean_y + (y - w.mean_y) / of::<R>(n as f32);
    let dt = (of::<R>(n as f32) - one) * h / (one + one);
    Welford {
        mean_y,
        c_ty: w.c_ty + dt * (y - mean_y),
    }
}

negative_control!(
    welford_slope_matches_least_squares_random_series,
    "the post-insertion time deviation t_n − mean_t(n), which payload §4 rules out, misses the least-squares slope",
    expected = "differs from the least-squares slope",
    check_slope(
        &Series {
            h: 0.01,
            y: (1..=400).map(|i| (i as f32 * 0.01).min(4.0)).collect(),
        },
        post_insertion,
        post_insertion,
    )
);

/// Checks the sentinel: `n = 0` and `n = 1` read the canonical NaN and are invalid, whatever `C_ty`, and `n = 2`, the
/// first fit, is valid and reads `C_ty / C_tt(2)`, `C_tt(2) = h²/2`.
fn check_sentinel(slope: fn(f32, u32, f32) -> f32) {
    let h = 0.01;
    // One sample: C_ty stays 0; the fit is invalid at n = 0 and n = 1.
    let w = Welford::default().update(1.5, 1, h);
    assert_eq!(w.c_ty, 0.0, "one sample leaves C_ty 0");
    for (n, c_ty) in [(0, 0.0), (1, w.c_ty), (1, 0.25)] {
        assert!(!diffusion_slope_valid(n), "n = {n} is valid");
        let got = slope(c_ty, n, h);
        assert_eq!(got.to_bits(), QNAN, "n = {n} reads {got}, not NaN");
    }
    let w = w.update(2.5, 2, h);
    assert!(diffusion_slope_valid(2), "n = 2 is invalid");
    let got = slope(w.c_ty, 2, h);
    assert!(
        (got - 1.0 / h).abs() <= 1e-3 / h,
        "n = 2's slope {got} is not (2.5 − 1.5)/h"
    );
}

#[test]
fn welford_slope_sentinel_below_two() {
    check_sentinel(diffusion_slope);
}

negative_control!(
    welford_slope_sentinel_below_two,
    "a slope that divides at n = 1, as a −1 sentinel or none would let it, reads no NaN",
    expected = "not NaN",
    check_sentinel(|c_ty, n, h| {
        if n == 0 {
            f32::from_bits(QNAN)
        } else {
            c_ty / diffusion_c_tt(n.max(2), h)
        }
    })
);

/// Checks that `samples` series updated interleaved, round-robin in the order `order` gives, are bit for bit the
/// series each streamed alone: the update reads and writes nothing but its own sample's co-moments and `(y, n, h)`,
/// and the time moments are functions of `(n, h)` only, so no state is shared between samples.
fn check_no_shared_state(series: &[Series], order: &[usize], update: Update<f32>) {
    let alone: Vec<Welford<f32>> = series.iter().map(|s| streamed(s, update)).collect();
    let mut live = vec![Welford::default(); series.len()];
    let steps = series.iter().map(|s| s.y.len()).max().unwrap_or(0);
    for k in 0..steps {
        for &j in order {
            if let Some(&y) = series[j].y.get(k) {
                live[j] = update(live[j], y, k as u32 + 1, series[j].h);
            }
        }
    }
    for (j, (a, b)) in alone.iter().zip(&live).enumerate() {
        assert_eq!(
            (a.mean_y.to_bits(), a.c_ty.to_bits()),
            (b.mean_y.to_bits(), b.c_ty.to_bits()),
            "sample {j} updated interleaved differs from it alone"
        );
    }
}

#[test]
fn welford_slope_no_shared_global_interleaved() {
    let series: Vec<Series> = (0..4)
        .map(|k| {
            let mut s = random_series(17 + k);
            s.y.truncate(500 + 37 * k as usize);
            s
        })
        .collect();
    check_no_shared_state(&series, &[0, 1, 2, 3], kernel_update);
    check_no_shared_state(&series, &[3, 1, 0, 2], kernel_update);
}

#[cfg(feature = "controls")]
thread_local! {
    /// A control's shared mutable time mean, the global payload §4 rules out.
    static SHARED_MEAN_T: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

#[cfg(feature = "controls")]
/// The update with a shared `mean_t`, advanced by every sample's update as an earlier draft's broadcast had it.
fn shared_global(w: Welford<f32>, y: f32, n: u32, h: f32) -> Welford<f32> {
    let dt = SHARED_MEAN_T.with(|m| {
        let old = m.get();
        m.set(old + (n as f32 * h - old) / n as f32);
        n as f32 * h - old
    });
    let mean_y = w.mean_y + (y - w.mean_y) / n as f32;
    Welford {
        mean_y,
        c_ty: w.c_ty + dt * (y - mean_y),
    }
}

negative_control!(
    welford_slope_no_shared_global_interleaved,
    "a shared mutable mean_t, updated by every sample, makes a sample depend on the others",
    expected = "updated interleaved differs from it alone",
    {
        let series: Vec<Series> = (0..4)
            .map(|k| {
                let mut s = random_series(17 + k);
                s.y.truncate(500 + 37 * k as usize);
                s
            })
            .collect();
        SHARED_MEAN_T.with(|m| m.set(0.0));
        check_no_shared_state(&series, &[0, 1, 2, 3], shared_global);
    }
);

// ── The loop streams payload §4's y ──────────────────────────────────────────────────────────────────────────────

/// A sim key with `N_sub = 1` throughout (every threshold 0), `dt_macro` and `horizon_steps` as given.
fn uniforms<R: WrapperReal + From<f32>>(dt_macro: f32, horizon_steps: u32) -> WrapperUniforms<R> {
    WrapperUniforms {
        dt_macro: of::<R>(dt_macro),
        horizon_steps,
        n_max: 1,
        thresholds: NsubThresholds {
            rows: [UVec4::splat(0f32.to_bits()); NSUB_TABLE_ROWS],
        },
    }
}

/// A scalene IC with unequal masses, at rest in its centre-of-mass frame, `Σpᵢ = 0`: a bound, non-collinear start
/// whose shape moves over a few hundred macro-steps.
fn scalene<R: WrapperReal + From<f32>>() -> Ic<R> {
    let f = of::<R>;
    Ic {
        m: [f(0.3), f(0.33), f(0.37)],
        r: [[f(-0.6), f(-0.2)], [f(0.5), f(-0.35)], [f(0.04), f(0.5)]],
        p: [[f(0.05), f(-0.12)], [f(0.08), f(0.1)], [f(-0.13), f(0.02)]],
    }
}

/// The `y` of the loop's state after `k` completed macro-steps: the state a `k`-step horizon returns, which the
/// march reaches identically on the way to a longer one.
fn y_after<R: WrapperReal + From<f32> + Into<f64>>(ic: &Ic<R>, dt: f32, k: u32) -> f64 {
    let s = march_detecting::<Kdk, R>(
        ic,
        &crate::march_support::sync_grid(&uniforms(dt, k)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    welford::y(s.r, ic.m, shape(ic.r, ic.m)).into()
}

/// The macro-steps of `dt` at which the landings of a march of `n` macro-steps complete: landing `k` at tick
/// `⌈kΔ_sync/dt⌉`, the read side's form.
fn landing_steps(dt: f32, n: u32) -> Vec<u32> {
    (1..=landings(n, SYNC_QUANTUM, dt))
        .map(|k| landing_tick(k, SYNC_QUANTUM, dt))
        .collect()
}

/// Checks that the loop's `mean_y` and slope are the mean and the least-squares slope, at spacing `Δ_sync`, of
/// `y_k = ‖n̂(r_k, m) − n̂(r_0, m)‖²` over the landings `k = 1 … n_land`, each taken from the state the run reaching
/// that landing's macro-step returns, within `tol` of the slope's scale; `out` is the run's `SimState` at step `dt`.
fn check_wrapper_streams_y<R: WrapperReal + From<f32> + Into<f64>>(
    out: &SimStateBaseOf<R>,
    ys: &[f64],
    dt: f32,
    tol: f64,
) {
    let h = SYNC_QUANTUM;
    let n = landings(tm_t_end_step(out.times), SYNC_QUANTUM, dt);
    assert_eq!(n as usize, ys.len(), "n_land is not the samples taken");
    let (want, scale) = least_squares(f64::from(h), ys);
    let mean = ys.iter().sum::<f64>() / ys.len() as f64;
    let mean_y: f64 = out.mean_y.into();
    assert!(
        (mean_y - mean).abs() <= tol * 4.0,
        "the wrapper's mean_y {mean_y} is not the mean {mean} of y over the landings"
    );
    let c_ty: f64 = out.C_ty.into();
    let got = c_ty / c_tt(n, f64::from(h));
    assert!(
        (got - want).abs() <= tol * scale,
        "the wrapper's slope {got} is not the least-squares slope {want} of y (scale {scale})"
    );
}

#[test]
fn welford_slope_wrapper_streams_y() {
    let (dt, n) = (0.0125, 320);
    let ic = scalene::<f64>();
    let ys: Vec<f64> = landing_steps(dt, n)
        .into_iter()
        .map(|k| y_after(&ic, dt, k))
        .collect();
    assert!(
        ys.iter().any(|&y| y > 1e-3),
        "the shape does not move, so the test shows nothing"
    );
    check_wrapper_streams_y(
        &march_detecting::<Kdk, f64>(
            &ic,
            &crate::march_support::sync_grid(&uniforms(dt, n)),
            CollisionRadius::none(),
            false,
            u32::MAX,
        ),
        &ys,
        dt,
        1e-9,
    );
    let ic = scalene::<f32>();
    let ys: Vec<f64> = landing_steps(dt, n)
        .into_iter()
        .map(|k| y_after(&ic, dt, k))
        .collect();
    check_wrapper_streams_y(
        &march_detecting::<Kdk, f32>(
            &ic,
            &crate::march_support::sync_grid(&uniforms(dt, n)),
            CollisionRadius::none(),
            false,
            u32::MAX,
        ),
        &ys,
        dt,
        1e-3,
    );
}

negative_control!(
    welford_slope_wrapper_streams_y,
    "a y taken against the IC's shape at the wrong sign (its antipode) misses the wrapper's mean_y",
    expected = "is not the mean",
    {
        let (dt, n) = (0.0125, 320);
        let ic = scalene::<f64>();
        let ys: Vec<f64> = landing_steps(dt, n)
            .into_iter()
            .map(|k| {
                let s = march_detecting::<Kdk, f64>(
                    &ic,
                    &crate::march_support::sync_grid(&uniforms(dt, k)),
                    CollisionRadius::none(),
                    false,
                    u32::MAX,
                );
                chord2(shape(s.r, ic.m), shape(ic.r, ic.m).map(|x| -x))
            })
            .collect();
        check_wrapper_streams_y(
            &march_detecting::<Kdk, f64>(
                &ic,
                &crate::march_support::sync_grid(&uniforms(dt, n)),
                CollisionRadius::none(),
                false,
                u32::MAX,
            ),
            &ys,
            dt,
            1e-9,
        );
    }
);

/// The wrapper's cadence, but `done` after `limit` substeps: a terminal fired part-way through a macro-step.
struct StopAfter<R> {
    inner: WrapperCadence<R>,
    limit: u32,
}

impl<R: WrapperReal> Cadence<R> for StopAfter<R> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.inner.after_step(state, geom);
    }

    fn done(&self) -> bool {
        self.inner.invocations() >= self.limit
    }
}

/// Checks that a run `done` stops part-way through macro-step `stop + 1` (`N_sub = 4`) takes samples for the landings
/// it completed only: at `dt = 1/80` a landing every 10 macro-steps, so the cut, in macro-step 25, is inside the third
/// interval; its `mean_y` and `C_ty` are a two-landing horizon's, bit for bit, and its `t_end_step` the stop's tick
/// inside that interval. The control's horizon one landing longer takes the third landing's sample.
fn check_cut_short(skip_cut: bool) {
    let mut key = uniforms::<f64>(0.0125, 40);
    key.n_max = 4;
    key.thresholds = NsubThresholds {
        rows: [UVec4::splat(f32::MAX.to_bits()); NSUB_TABLE_ROWS],
    };
    let ic = scalene::<f64>();
    let stop = 24;
    let mut cadence = StopAfter {
        inner: WrapperCadence::new(&ic.m, &ic.r, &ic.p),
        limit: 4 * stop + 2,
    };
    let cut = march_with::<Kdk, f64, _>(
        &ic,
        &crate::march_support::sync_grid(&key),
        Lent(&mut cadence),
    )
    .0;
    let mut whole = key;
    whole.horizon_steps = 20 + if skip_cut { 0 } else { 10 };
    let whole = march_detecting::<Kdk, f64>(
        &ic,
        &crate::march_support::sync_grid(&whole),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    let t_end = tm_t_end_step(cut.times);
    assert_eq!(
        t_end, stop,
        "the cut run's t_end_step is not the stop's tick inside the third interval"
    );
    assert_eq!(
        (cut.mean_y.to_bits(), cut.C_ty.to_bits()),
        (whole.mean_y.to_bits(), whole.C_ty.to_bits()),
        "the run cut short took a sample its completed landings did not"
    );
}

#[test]
fn welford_slope_cut_short_step_takes_no_sample() {
    check_cut_short(true);
}

negative_control!(
    welford_slope_cut_short_step_takes_no_sample,
    "the co-moments of a horizon one landing longer, which a sample of the cut interval would give, differ",
    expected = "took a sample its completed landings did not",
    check_cut_short(false)
);

// ── The time moments in closed form ─────────────────────────────────────────────────────────────────────────────────

/// Checks the closed forms against brute force over `tᵢ = i·h`, `i = 1 … n`, for `n = 0 … 1000`: `c_tt` is
/// `Σ(tᵢ − mean)²` within `10⁻¹²` relative (0 for `n < 2`), `mean_t` the mean for `n ≥ 1`, and `delta_t(n)` is
/// `t_n − mean_t(n − 1)`.
fn check_closed_form(c_tt: fn(u32, f64) -> f64) {
    let h = 0.0137;
    for n in 0u32..=1000 {
        let t = |i: u32| f64::from(i) * h;
        let mean = (1..=n).map(t).sum::<f64>() / f64::from(n.max(1));
        let brute = (1..=n).map(|i| (t(i) - mean).powi(2)).sum::<f64>();
        let closed = c_tt(n, h);
        assert!(
            (closed - brute).abs() <= 1e-12 * brute.max(h * h),
            "C_tt({n}) = {closed} is not the brute-force Σ(tᵢ − mean_t)² = {brute}"
        );
        if n >= 1 {
            assert!(
                (mean_t(n, h) - mean).abs() <= 1e-12 * mean,
                "mean_t({n}) = {} is not the brute-force mean {mean}",
                mean_t(n, h)
            );
            assert!(
                (delta_t(n, h) - (t(n) - mean_t(n - 1, h))).abs() <= 1e-12 * t(n),
                "δ_t({n}) is not t_n − mean_t(n − 1)"
            );
        }
    }
    assert_eq!(c_tt(0, h), 0.0, "C_tt(0) is not 0");
    assert_eq!(c_tt(1, h), 0.0, "C_tt(1) is not 0");
}

#[test]
fn time_moments_closed_form_matches_brute_force() {
    check_closed_form(c_tt::<f64>);
}

negative_control!(
    time_moments_closed_form_matches_brute_force,
    "C_tt with n² in place of n² − 1 is not the brute-force sum",
    expected = "is not the brute-force",
    check_closed_form(|n, h| {
        let m = f64::from(n);
        h * h * m * m * m / 12.0
    })
);

/// Checks that the kernel's f32 `C_tt` is `c_tt_read`'s to the bit for every u16 `n`.
fn check_read_side_bits(c_tt_read: fn(u32, f32) -> f32) {
    for h in [1e-3f32, 0.0137, 0.1] {
        for n in 0u32..=65535 {
            assert_eq!(
                c_tt::<f32>(n, h).to_bits(),
                c_tt_read(n, h).to_bits(),
                "C_tt({n}) at h = {h}: the kernel's differs from the read side's"
            );
        }
    }
}

#[test]
fn time_moments_closed_form_kernel_is_the_read_side() {
    check_read_side_bits(diffusion_c_tt);
}

negative_control!(
    time_moments_closed_form_kernel_is_the_read_side,
    "a read side computing C_tt in another order differs in its last bit",
    expected = "the kernel's differs from the read side's",
    check_read_side_bits(|n, h| {
        let m = n as f32;
        (m * m - 1.0) * m * h * h / 12.0
    })
);

// ── y ───────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// A `y`: payload §4's ([`welford::y`]) or a control's faulty one, of the positions, the masses and the IC's shape.
type YFn = fn([[f64; 2]; 3], [f64; 3], [f64; 3]) -> f64;

/// Checks `y`: 0 at the IC's own shape, 4 at its antipode, in `[0, 4]` over random configurations and masses, and
/// `‖n̂(r, m) − n̂₀‖²` through the shape map.
fn check_y(y: YFn) {
    let ic = scalene::<f64>();
    let n_0 = shape(ic.r, ic.m);
    assert_eq!(y(ic.r, ic.m, n_0), 0.0, "y at the IC is not 0");
    // The antipode, checked on the shape point itself.
    let anti = n_0.map(|x| -x);
    assert!(
        (chord2(n_0, anti) - 4.0).abs() <= 1e-12,
        "the antipode is not at 4"
    );
    let mut next = stream(99);
    for _ in 0..2000 {
        let r = [[0f64; 2]; 3].map(|b| b.map(|_| 4.0 * next() - 2.0));
        let w = [next() + 0.05, next() + 0.05, next() + 0.05];
        let total: f64 = w.iter().sum();
        let m = w.map(|x| x / total);
        let v = y(r, m, n_0);
        let want = {
            let n = shape(r, m);
            (0..3).map(|i| (n[i] - n_0[i]).powi(2)).sum::<f64>()
        };
        assert!(
            (-1e-12..=4.0 + 1e-12).contains(&v),
            "y = {v} is outside [0, 4]"
        );
        assert!(
            (v - want).abs() <= 1e-12,
            "y = {v} is not ‖n̂(r, m) − n̂₀‖² = {want}"
        );
    }
}

#[test]
fn welford_y_is_the_shape_chord() {
    check_y(welford::y::<f64>);
}

negative_control!(
    welford_y_is_the_shape_chord,
    "the chord, not its square, is not payload §4's y",
    expected = "is not ‖n̂(r, m) − n̂₀‖²",
    check_y(|r, m, n_0| welford::y(r, m, n_0).sqrt())
);

/// The diffusion sentinel's streaming slope and the shape distance `y`, written from the requirements
/// and their sources (dd_simstate_payload §4; dd_integrator §3.5, §3.7), not from the implementation:
/// - The streaming slope (`welford_slope_*`): the f32 streaming co-moments, read through the read side's
///   `diffusion_slope`, give the least-squares slope of `y` on `t` within an f32 tolerance that is a first-order
///   running round-off bound on the update's own operations (Higham, *Accuracy and Stability of Numerical Algorithms*,
///   §3.3), never a number picked; `n = 0` and `n = 1` read the canonical NaN (an invalid fit reads NaN, no sentinel
///   value), whatever `C_ty` holds; samples streamed concurrently on threads in lockstep, as one dispatch's invocations
///   are, are bit for bit the samples streamed alone, so no shared mutable state enters the update.
/// - The time moments (`time_moments_*`): `C_tt(n) = h²·n(n²−1)/12` and `mean_t = (n+1)h/2` are exactly the
///   brute-force `Σ(tᵢ − mean_t)²` and mean over `tᵢ = i·h` for `n = 0 … 1000` at dyadic `h`, where both are exact in
///   f64; at f32 within the closed form's five roundings; `δ_t = 0.5·n·h` is `t_n − mean_t(n − 1)`.
/// - The shape distance (`y_*`): payload §4's `y = ‖n̂(r, m) − n̂₀‖²` at the shape sphere's landmarks, which
///   dd_integrator §3.7 places independently of the code: `L⁺ = (0, 0, 1)` for the anticlockwise equilateral triangle at
///   equal masses, `L⁻` its mirror, `b̂₀₁ = (−1, 0, 0)` for bodies 0 and 1 coincident at any masses, and every collinear
///   configuration on the equator `w = 0` at any masses; `y` is invariant under rotation, scale and translation (a
///   shape quantity), and in `[0, 4]`.
/// - The declared range, kernel side (`wrapper_mean_y_in_declared_range`): the loop's `mean_y` over real
///   integrations lies in the declared `[0, 4]`, and the read side's slope of the same run is valid and finite.
///
/// **Domain** (pitfalls §10): the update and the time moments are stateless functions of their arguments; the loop
/// test runs real trajectories, which is the regime the range claim is about.
///
/// Each test has its negative control.
mod sentinel_slope {
    use kernel::detect::collision::CollisionRadius;

    use kernel::driver::march::march_detecting;
    use std::sync::Barrier;

    use kernel::decode::Ic;
    use kernel::driver::march::WrapperUniforms;
    use kernel::driver::substep::NsubThresholds;
    use kernel::driver::welford::{self, c_tt, delta_t, mean_t, Welford};
    use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
    use kernel::occupant::kdk::Kdk;
    use kernel::payload::{diffusion_slope, diffusion_slope_valid, tm_t_end_step};
    use spirv_std::glam::UVec4;
    use validation::negative_control;

    /// The canonical quiet NaN (lowering Part 3a).
    const QNAN: u32 = 0x7fc0_0000;

    /// f32's unit roundoff, `2⁻²⁴`.
    const U32: f64 = f32::EPSILON as f64 / 2.0;

    /// A uniform `[0, 1)` stream (SplitMix64), the test's own.
    fn rng(seed: u64) -> impl FnMut() -> f64 {
        let mut s = seed ^ 0x5151_a5a5_0f0f_3c3c;
        move || {
            s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    // ── The streaming slope ─────────────────────────────────────────────────────────────────────────────────────────────

    /// A series: the macro-step `h` and the samples `y₁ … y_n` at `tᵢ = i·h`, each in `[0, 4]` (payload §4's range of `y`).
    struct Series {
        h: f32,
        y: Vec<f32>,
    }

    /// Series of four kinds (a linear trend with noise, a reflected random walk, i.i.d. uniform, a constant) at each of
    /// the lengths and macro-steps below, `n ≥ 2` throughout.
    fn series() -> Vec<Series> {
        let mut next = rng(1313);
        let mut out = Vec::new();
        for &n in &[2usize, 3, 4, 7, 16, 64, 255, 1000] {
            for &h in &[0.01f32, 0.001, 0.05] {
                for kind in 0..4 {
                    let mut y = Vec::with_capacity(n);
                    let (a, b) = (
                        4.0 * next(),
                        (next() - 0.5) * 8.0 / (n as f64 * f64::from(h)),
                    );
                    let mut walk = 4.0 * next();
                    let c = 4.0 * next();
                    for i in 1..=n {
                        let v = match kind {
                            0 => a + b * i as f64 * f64::from(h) + 0.1 * (next() - 0.5),
                            1 => {
                                walk += 0.2 * (next() - 0.5);
                                walk
                            }
                            2 => 4.0 * next(),
                            _ => c,
                        };
                        y.push(v.clamp(0.0, 4.0) as f32);
                    }
                    out.push(Series { h, y });
                }
            }
        }
        out
    }

    /// The least-squares slope of `y` on `t` and its centred co-moment, two-pass in f64 on the f32 samples and times
    /// (`tᵢ = i·h` exact in f64), with the f64 reference's own round-off bound on the slope, `4n·ε₆₄·Σ|tᵢ−t̄||yᵢ−ȳ|/C_tt`.
    fn least_squares(s: &Series) -> (f64, f64, f64) {
        let n = s.y.len() as f64;
        let h = f64::from(s.h);
        let t: Vec<f64> = (1..=s.y.len()).map(|i| i as f64 * h).collect();
        let tm = t.iter().sum::<f64>() / n;
        let ym = s.y.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
        let (mut sty, mut stt, mut mag) = (0.0, 0.0, 0.0);
        for (ti, &yi) in t.iter().zip(&s.y) {
            let (dt, dy) = (ti - tm, f64::from(yi) - ym);
            sty += dt * dy;
            stt += dt * dt;
            mag += (dt * dy).abs();
        }
        (sty / stt, ym, 4.0 * n * f64::EPSILON * mag / stt)
    }

    type Update = fn(Welford<f32>, f32, u32, f32) -> Welford<f32>;

    fn kernel_update(w: Welford<f32>, y: f32, n: u32, h: f32) -> Welford<f32> {
        w.update(y, n, h)
    }

    /// Streams `s` through `update` and, alongside, a first-order running bound on the round-off of the update's
    /// operations (Higham §3.3): per sample, `d = y − m`, `q = d/n`, `m' = m + q` round with error `u|·|` each, the mean's
    /// carried error shrinking by `(1 − 1/n)`; `δ_t = (0.5·n)·h`, `e = y − m'`, `p = δ_t·e`, `c' = c + p` round with
    /// `u|·|` each, the mean's error entering through `δ_t·E_m`. Returns the co-moments and the bounds `(E_m, E_c)`; the
    /// `O(u²)` terms are below `n·u ≤ 6·10⁻⁵` of these and are covered by the caller's `(1 + 10⁻³)`.
    fn stream(s: &Series, update: Update) -> (Welford<f32>, f64, f64) {
        let mut w = Welford::<f32>::default();
        let (mut em, mut ec) = (0.0f64, 0.0f64);
        for (i, &y) in s.y.iter().enumerate() {
            let n = i as u32 + 1;
            let old = w;
            w = update(w, y, n, s.h);
            let d = (f64::from(y) - f64::from(old.mean_y)).abs();
            em = em * (1.0 - 1.0 / f64::from(n))
                + U32 * (2.0 * d / f64::from(n) + f64::from(w.mean_y).abs());
            let dt = 0.5 * f64::from(n) * f64::from(s.h);
            let e = (f64::from(y) - f64::from(w.mean_y)).abs();
            ec += dt * em + U32 * (3.0 * dt * e + f64::from(w.c_ty).abs());
        }
        (w, em, ec)
    }

    /// Checks every series: the mean within `E_m`; the slope read through the read side within
    /// `(E_c/C_tt)(1 + 6u) + 6u|b| + ref`, `6u` the read side's `C_tt` (five roundings) and division, `ref` the f64
    /// reference's own bound, all times `1 + 10⁻³` for the second-order terms.
    fn check_slope(update: Update) {
        for s in series() {
            let n = s.y.len() as u32;
            let (w, em, ec) = stream(&s, update);
            let (b, ym, refb) = least_squares(&s);
            assert!(
                (f64::from(w.mean_y) - ym).abs()
                    <= 1.001 * em + 4.0 * f64::from(n) * f64::EPSILON * 4.0,
                "n = {n}, h = {}: mean_y {} is not the mean {ym} (bound {em:e})",
                s.h,
                w.mean_y
            );
            let got = diffusion_slope(w.c_ty, n, s.h);
            let ctt = f64::from(s.h) * f64::from(s.h) * f64::from(n) * (f64::from(n).powi(2) - 1.0)
                / 12.0;
            let tol = 1.001 * ((ec / ctt) * (1.0 + 6.0 * U32) + 6.0 * U32 * b.abs() + refb);
            assert!(
            (f64::from(got) - b).abs() <= tol,
            "n = {n}, h = {}: the streamed slope {got} is not the least-squares slope {b} (tolerance {tol:e})",
            s.h
        );
        }
    }

    #[test]
    fn welford_slope_matches_least_squares_rounding_bound() {
        check_slope(kernel_update);
    }

    #[cfg(feature = "controls")]
    /// The update with the post-insertion time deviation `t_n − mean_t(n) = (n − 1)h/2`, which payload §4 rules out.
    fn post_insertion(w: Welford<f32>, y: f32, n: u32, h: f32) -> Welford<f32> {
        let mean_y = w.mean_y + (y - w.mean_y) / n as f32;
        Welford {
            mean_y,
            c_ty: w.c_ty + (n as f32 - 1.0) * 0.5 * h * (y - mean_y),
        }
    }

    negative_control!(
        welford_slope_matches_least_squares_rounding_bound,
        "the post-insertion time deviation misses the least-squares slope",
        expected = "is not the least-squares slope",
        check_slope(post_insertion)
    );

    /// Checks that `n = 0` and `n = 1` read the canonical NaN and are invalid for any `C_ty`, through `slope`; that one
    /// streamed sample leaves `mean_y = y` and `C_ty = 0`; and that `n = 2` is valid and finite.
    fn check_nan_below_two(slope: fn(f32, u32, f32) -> f32) {
        for c in [0.0f32, 1.0, -3.5, 1e-30, 7e20] {
            for n in [0u32, 1] {
                assert!(!diffusion_slope_valid(n), "n = {n} is valid");
                let v = slope(c, n, 0.01);
                assert_eq!(v.to_bits(), QNAN, "n = {n}, C_ty = {c} reads {v}, not NaN");
            }
            assert!(diffusion_slope_valid(2), "n = 2 is invalid");
            assert!(slope(c, 2, 0.01).is_finite(), "n = 2 is not a finite slope");
        }
        let w = Welford::<f32>::default().update(2.75, 1, 0.01);
        assert_eq!((w.mean_y, w.c_ty), (2.75, 0.0), "one sample's co-moments");
    }

    #[test]
    fn welford_slope_nan_below_two() {
        check_nan_below_two(diffusion_slope);
    }

    negative_control!(
        welford_slope_nan_below_two,
        "the slope divided with no validity predicate is not NaN at n = 1",
        expected = "not NaN",
        check_nan_below_two(|c, n, h| c / c_tt::<f32>(n, h))
    );

    /// Streams `k` series concurrently, one thread each, in lockstep on a barrier, each through `update`, and checks each
    /// thread's co-moments bit for bit against the same series streamed alone.
    fn check_lockstep(update: Update) {
        let all = series();
        let group: Vec<&Series> = all.iter().filter(|s| s.y.len() == 64).take(6).collect();
        let alone: Vec<Welford<f32>> = group.iter().map(|s| stream(s, update).0).collect();
        let barrier = Barrier::new(group.len());
        let together: Vec<Welford<f32>> = std::thread::scope(|sc| {
            let hs: Vec<_> = group
                .iter()
                .map(|s| {
                    let barrier = &barrier;
                    sc.spawn(move || {
                        let mut w = Welford::<f32>::default();
                        for (i, &y) in s.y.iter().enumerate() {
                            barrier.wait();
                            w = update(w, y, i as u32 + 1, s.h);
                            barrier.wait();
                        }
                        w
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (k, (a, b)) in alone.iter().zip(&together).enumerate() {
            assert_eq!(
                (a.mean_y.to_bits(), a.c_ty.to_bits()),
                (b.mean_y.to_bits(), b.c_ty.to_bits()),
                "series {k} streamed beside others differs from it streamed alone (shared state)"
            );
        }
    }

    #[test]
    fn welford_slope_no_shared_global_lockstep_threads() {
        check_lockstep(kernel_update);
    }

    #[cfg(feature = "controls")]
    static SHARED_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    #[cfg(feature = "controls")]
    /// The earlier draft payload §4 rules out: one shared step count, advanced by every invocation's update.
    fn shared_count(w: Welford<f32>, y: f32, _n: u32, h: f32) -> Welford<f32> {
        let n = SHARED_N.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        w.update(y, n, h)
    }

    negative_control!(
        welford_slope_no_shared_global_lockstep_threads,
        "an update reading one step count shared by all invocations differs in lockstep",
        expected = "(shared state)",
        check_lockstep(shared_count)
    );

    // ── The time moments in closed form ─────────────────────────────────────────────────────────────────────────────────

    /// Checks, for `n = 0 … 1000` and the dyadic `h = 1, 1/4, 1/128`, where every term and sum below is exact in f64,
    /// that `c_tt(n, h)` is exactly the brute-force `Σ(tᵢ − mean)²`, `mean_t(n, h)` exactly the mean (for `n ≥ 1`), and
    /// `delta_t(n, h)` exactly `t_n − mean_t(n − 1)`; and that the f32 `c_tt` is within its five roundings, `5u`
    /// relative, of the exact value.
    fn check_closed_form(ctt: fn(u32, f64) -> f64) {
        for h in [1.0f64, 0.25, 1.0 / 128.0] {
            for n in 0u32..=1000 {
                let t: Vec<f64> = (1..=n).map(|i| f64::from(i) * h).collect();
                let mean = if n == 0 {
                    0.0
                } else {
                    t.iter().sum::<f64>() / f64::from(n)
                };
                let brute: f64 = t.iter().map(|ti| (ti - mean).powi(2)).sum();
                assert_eq!(
                    ctt(n, h),
                    brute,
                    "C_tt({n}, {h}) is not the brute-force sum (closed form)"
                );
                if n >= 1 {
                    assert_eq!(mean_t(n, h), mean, "mean_t({n}, {h}) is not the mean");
                    assert_eq!(
                        delta_t(n, h),
                        f64::from(n) * h - mean_t(n - 1, h),
                        "δ_t({n}, {h}) is not t_n − mean_t(n − 1)"
                    );
                }
                let c32 = f64::from(c_tt::<f32>(n, h as f32));
                assert!(
                    (c32 - brute).abs() <= 5.0 * U32 * brute,
                    "the f32 C_tt({n}, {h}) = {c32} is not within 5u of {brute}"
                );
            }
        }
    }

    #[test]
    fn time_moments_closed_form() {
        check_closed_form(c_tt::<f64>);
    }

    negative_control!(
        time_moments_closed_form,
        "C_tt with n(n² + 1) for n(n² − 1) is not the brute-force sum",
        expected = "(closed form)",
        check_closed_form(|n, h| h * h * f64::from(n) * (f64::from(n).powi(2) + 1.0) / 12.0)
    );

    // ── y at the shape sphere's landmarks ──────────────────────────────────────────────────────────────────────────────

    type YFn = fn([[f64; 2]; 3], [f64; 3], [f64; 3]) -> f64;

    /// The tolerance on an f64 `y`: 256 roundings of quantities at most 4, generous against the shape map's few dozen.
    const TOL_Y: f64 = 256.0 * f64::EPSILON * 4.0;

    const THIRDS: [f64; 3] = [1.0 / 3.0; 3];

    /// The equilateral triangle on the unit circle, bodies 0 → 1 → 2 anticlockwise when `sense = 1`, clockwise at −1.
    fn equilateral(sense: f64) -> [[f64; 2]; 3] {
        let a = |k: f64| {
            let th = sense * k * 2.0 * std::f64::consts::PI / 3.0;
            [th.cos(), th.sin()]
        };
        [a(0.0), a(1.0), a(2.0)]
    }

    /// `r` rotated by `phi`, scaled by `s` and translated by `d`.
    fn moved(r: [[f64; 2]; 3], phi: f64, s: f64, d: [f64; 2]) -> [[f64; 2]; 3] {
        r.map(|[x, y]| {
            [
                s * (phi.cos() * x - phi.sin() * y) + d[0],
                s * (phi.sin() * x + phi.cos() * y) + d[1],
            ]
        })
    }

    fn near(got: f64, want: f64, what: &str) {
        assert!((got - want).abs() <= TOL_Y, "{what}: y = {got}, not {want}");
    }

    /// Checks `y` at the landmarks of dd_integrator §3.7 and its invariances.
    fn check_landmarks(y: YFn) {
        let lp = [0.0, 0.0, 1.0];
        let b01 = [-1.0, 0.0, 0.0];
        // L⁺ is the anticlockwise equilateral triangle at equal masses; its mirror is L⁻, the antipode.
        near(y(equilateral(1.0), THIRDS, lp), 0.0, "L⁺ against L⁺");
        near(y(equilateral(-1.0), THIRDS, lp), 4.0, "L⁻ against L⁺");
        let mut next = rng(73);
        for _ in 0..200 {
            let w = [next() + 0.05, next() + 0.05, next() + 0.05];
            let tot: f64 = w.iter().sum();
            let m = w.map(|x| x / tot);
            // A collinear configuration lies on the equator for any masses: its chord² to a pole is 1 + 1 = 2.
            let xs = [4.0 * next() - 2.0, 4.0 * next() - 2.0, 4.0 * next() - 2.0];
            let (dir, off) = (next() * 6.0, [next(), next()]);
            let line = xs.map(|x| [x * dir.cos() + off[0], x * dir.sin() + off[1]]);
            near(y(line, m, lp), 2.0, "a collinear configuration against L⁺");
            // Bodies 0 and 1 coincident is b̂₀₁ = (−1, 0, 0) for any masses.
            let p = [4.0 * next() - 2.0, 4.0 * next() - 2.0];
            let q = [4.0 * next() - 2.0, 4.0 * next() - 2.0];
            near(y([p, p, q], m, b01), 0.0, "the 0-1 collision against b̂₀₁");
            near(
                y([p, p, q], m, [1.0, 0.0, 0.0]),
                4.0,
                "the 0-1 collision against −b̂₀₁",
            );
            // A shape quantity: rotation, scale and translation leave it.
            let r = [[0f64; 2]; 3].map(|b| b.map(|_| 4.0 * next() - 2.0));
            let n0 = {
                let v = [next() - 0.5, next() - 0.5, next() - 0.5];
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                v.map(|x| x / l)
            };
            let base = y(r, m, n0);
            assert!(
                (-TOL_Y..=4.0 + TOL_Y).contains(&base),
                "y = {base} is outside [0, 4]"
            );
            let r2 = moved(
                r,
                next() * 6.3,
                0.1 + 5.0 * next(),
                [next() - 0.5, next() - 0.5],
            );
            assert!(
                (y(r2, m, n0) - base).abs() <= 1e3 * TOL_Y,
                "y moved under rotation, scale and translation"
            );
        }
    }

    #[test]
    fn y_landmarks() {
        check_landmarks(welford::y::<f64>);
    }

    negative_control!(
        y_landmarks,
        "the chord, unsquared, misses L⁻'s 4 and the equator's 2 against L⁺",
        expected = "against L⁺: y = ",
        check_landmarks(|r, m, n0| welford::y::<f64>(r, m, n0).sqrt())
    );

    // ── Kernel side: the loop's mean_y lies in the declared [0, 4] ───────────────────────────────────────────────────

    /// A sim key with `N_sub = 1` throughout, `dt_macro` and `horizon_steps` as given.
    fn key(dt: f32, horizon: u32) -> WrapperUniforms<f32> {
        WrapperUniforms {
            dt_macro: dt,
            horizon_steps: horizon,
            n_max: 1,
            thresholds: NsubThresholds {
                rows: [UVec4::splat(0f32.to_bits()); NSUB_TABLE_ROWS],
            },
        }
    }

    /// Random bound-ish ICs in their centre-of-mass frame, `Σpᵢ = 0`, unequal masses.
    fn ics() -> Vec<Ic<f32>> {
        let mut next = rng(98);
        (0..12)
            .map(|_| {
                let w = [next() + 0.2, next() + 0.2, next() + 0.2];
                let tot: f64 = w.iter().sum();
                let m = w.map(|x| (x / tot) as f32);
                let mut r = [[0f32; 2]; 3].map(|b| b.map(|_| (2.0 * next() - 1.0) as f32));
                let mut p = [[0f32; 2]; 3].map(|b| b.map(|_| (0.3 * next() - 0.15) as f32));
                let mt: f32 = m.iter().sum();
                for d in 0..2 {
                    let c = (0..3).map(|i| m[i] * r[i][d]).sum::<f32>() / mt;
                    let ps = (0..3).map(|i| p[i][d]).sum::<f32>() / 3.0;
                    for i in 0..3 {
                        r[i][d] -= c;
                        p[i][d] -= ps;
                    }
                }
                Ic { m, r, p }
            })
            .collect()
    }

    fn check_in_range(mean_y: f32, what: &str) {
        assert!(
            mean_y.is_finite() && (0.0..=4.0).contains(&mean_y),
            "{what}: mean_y = {mean_y} is outside the declared [0, 4]"
        );
    }

    #[test]
    fn wrapper_mean_y_in_declared_range() {
        let (dt, horizon) = (0.01f32, 400);
        let mut spread = 0;
        for (k, ic) in ics().iter().enumerate() {
            let out = march_detecting::<Kdk, f32>(
                ic,
                &crate::march_support::grid::<Kdk, _>(&key(dt, horizon)),
                CollisionRadius::none(),
                false,
                u32::MAX,
            );
            let n = tm_t_end_step(out.times);
            check_in_range(out.mean_y, &format!("IC {k}"));
            spread += usize::from(out.mean_y > 1e-3);
            if n >= 2 {
                let b = diffusion_slope(out.C_ty, n, dt);
                assert!(b.is_finite(), "IC {k}: the slope over n = {n} is {b}");
            }
        }
        assert!(
            spread >= 6,
            "only {spread} of 12 runs moved their shape: the range check shows little"
        );
    }

    negative_control!(
        wrapper_mean_y_in_declared_range,
        "y taken against an IC shape not normalised to the unit sphere (3·n̂₀) leaves [0, 4]",
        expected = "outside the declared [0, 4]",
        {
            let ic = &ics()[0];
            let n0 = kernel::shape::shape(ic.r, ic.m).map(|x| 3.0 * x);
            let mut w = Welford::<f32>::default();
            for k in 1..=40u32 {
                let s = march_detecting::<Kdk, f32>(
                    ic,
                    &crate::march_support::grid::<Kdk, _>(&key(0.01, k)),
                    CollisionRadius::none(),
                    false,
                    u32::MAX,
                );
                w = w.update(welford::y(s.r, ic.m, n0), k, 0.01);
            }
            check_in_range(w.mean_y, "control");
        }
    );
}
