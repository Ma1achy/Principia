//! The live shape readout in the march (`kernel::driver::shape`, `kernel::driver::closure`, the loop's
//! `march` and `march_from`; dd_integrator §3.7; payload §1, §2):
//! - `theta_ref_code`: every code round-trips, `encode(decode(c)) = c`, and decodes into `(−π, π)`; the
//!   encode's error on the circle is at most `π/65535 + 4·ulp_Real(2π)` on a million random longitudes and on the edge
//!   cases (±π, ±0, the cut, the rounding edges), with the encode written in either order; it never yields 0xFFFF.
//! - `theta_hold_state`: through the march, on a real pole passage and from an IC inside the disc: a fresh
//!   sample's `_reserved` is 0xFFFF; it is 0xFFFF outside the disc after every step; entry writes the code of the last
//!   longitude outside; inside, `θ̃` and the code hold; exit adds `wrap(exit − decode(code))` and writes 0xFFFF; an IC
//!   inside adds nothing at its first exit; ±π adds +π; the inside test is recomputed from the stored state on resume;
//!   descriptor bits 10–14 stay zero and bit 15 is the departed bit, the latched departure, whatever the hold does.
//! - `theta_hold_disc_test`: the march's disc test on `Wide`s agrees with the float form away from the edge,
//!   is invariant under power-of-two scales far past f32's normal range, where the float form's intermediates are
//!   subnormal or zero, and under the mirror.
//! - `theta_resume_split`: one call against `k ∈ {2, 3, 7}` resumed calls, at f32 and f64, split on a
//!   pole passage's entry step, inside it and on its exit step, and inside the disc for an IC that starts there: `θ̃`,
//!   `_reserved`, the closure registers and the state are bit-identical; the resume's step bounds, from the start and
//!   part-way in; the stored `saturated` bit kept through a resume.
//! - `march_loop_bound`: the march's loop stops at its end with a cadence that is never done, fresh and resumed, under a
//!   cadence that panics at the first macro-step past it, so a broken loop condition fails at once.
//! - `closure_registers`: after every horizon of a figure-eight run, `closure_min` is the offline minimum
//!   of the chord `|n̂(t) − n̂(0)|` over the steps from the turn on (the first fall after departure) and `closure_step`
//!   its first argmin; before the turn the registers are unset.
//! - `closure_departure`: the figure-eight's `closure_min` is near 0 at `closure_step` near its shape
//!   period over `dt_macro`; a closure before departure is ignored, however near; the departure test's edges; the
//!   departed sample is not the minimum; an equal chord after the turn does not move the step.
//! - `closure_turn`: a chord series that rises past `δ_dep`, peaks and falls to a known minimum gives exactly that
//!   minimum and its step, not the first departed chord; one that departs and never falls keeps the unset value.
//! - `closure_no_turn`: a chord that departs and never falls keeps the unset registers, the departed bit set.
//! - `closure_resume_split`: the figure-eight's closure registers, resumed on the departure step, between it and the
//!   turn, on the turn and after it, equal the one call's bit for bit.
//! - `closure_non_finite_chord`: a non-finite chord is no sample, before departure (the registers stay unset, the stored
//!   minimum `+∞`) and after the turn (the minimum and its step kept).
//! - `theta_unwrap_real_orbit`: on a circulating figure-eight with a rotation added, `θ̃` has no
//!   2π jumps, `orbit_count` matches a hand count, `retrograde` the hand-counted direction along the equator, and the
//!   mirror's run (`y → −y` on every position and momentum) has `θ̃` and `retrograde` bitwise identical and `L_z`
//!   bitwise opposite at every step; with the near-pole arc report (the
//!   step chords and least polar radius near the pole, against `r_pole`).
//!
//! Each test registers its negative control. Each check takes what it tests as an argument, so its control
//! runs the same check on a faulty one. `r_pole` and `δ_dep` are the register's, read through the kernel's generated
//! constants (`r_pole`, `delta_dep`), never literals here. The figure-eight's period is `ledger::fixtures`'.

use kernel::detect::collision::CollisionRadius;
use kernel::driver::advance::Lent;
use kernel::driver::march::march_detecting;
use kernel::driver::march::march_with;
use std::cell::Cell;
use std::f64::consts::{PI, TAU};

use kernel::decode::Ic;
use kernel::driver::advance::Cadence;
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::closure::Closure;
use kernel::driver::march::{WrapperReal, WrapperUniforms};
use kernel::driver::shape::{
    decode, delta_dep, encode, r_pole, theta_hold, Readout, ReadoutReal, NO_REFERENCE,
};
use kernel::driver::substep::{d2_quantised, NsubThresholds, Quantise};
use kernel::driver::welford::chord2;
use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::{Geom, State};
use kernel::payload::{
    orbit_count, retrograde, sd_departed, sd_saturated, sd_state, set_saturated, tm_t_end_step,
    SimStateBaseOf, STATE_BOUNDED, STATE_RUNNING,
};
use kernel::shape::{config_in_disc, disc_input, in_disc, landmarks, longitude, shape, wrap};
use spirv_std::glam::UVec4;
use spirv_std::num_traits::{Float, NumCast};
use validation::decode_f32_eps::SplitMix;
use validation::drift::figure_eight;
use validation::measure::delta_dep::eight_period;
use validation::negative_control;

/// A uniform `[0, 1)` draw from the stream, its top 53 bits.
trait Unit {
    fn next_f64(&mut self) -> f64;
}

impl Unit for SplitMix {
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The precisions the march runs at: f32 and f64, each widened exactly to f64 for the checks.
trait Prec: WrapperReal + ReadoutReal + Into<f64> {}

impl<R: WrapperReal + ReadoutReal + Into<f64>> Prec for R {}

/// `x` at `R`, rounded once.
fn real<R: Prec>(x: f64) -> R {
    <R as NumCast>::from(x).expect("a finite f64")
}

/// `x`, widened exactly.
fn w<R: Prec>(x: R) -> f64 {
    x.into()
}

/// `x`'s bits, widened: f32 to f64 is exact, so equal bits at f64 are equal bits at f32.
fn bits<R: Prec>(x: R) -> u64 {
    w(x).to_bits()
}

/// A sim key with `N_sub = 1` throughout (every threshold 0), `dt_macro` and `horizon_steps` as given.
fn uniforms<R: Prec>(dt_macro: f64, horizon_steps: u32) -> WrapperUniforms<R> {
    WrapperUniforms {
        dt_macro: real(dt_macro),
        horizon_steps,
        n_max: 1,
        thresholds: NsubThresholds {
            rows: [UVec4::splat(0f32.to_bits()); NSUB_TABLE_ROWS],
        },
    }
}

/// `ulp_R(2π)`: `2π` lies in `[4, 8)`, so its ulp is `2^(2 − p)`, `p` the precision's mantissa bits.
fn ulp_tau<R: Prec>() -> f64 {
    let eps: f64 = R::epsilon().into();
    4.0 * eps
}

/// The bound on the pole-reference code's encode error: `π/65535 + 4·ulp_R(2π)`.
fn code_bound<R: Prec>() -> f64 {
    PI / 65535.0 + 4.0 * ulp_tau::<R>()
}

/// `a − b` on the circle, in `[0, π]`.
fn circle(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

// ── theta_ref_code ──────────────────────────────────────────────────────────────────────────────────────────────────

/// An encode under test: the kernel's, or a control's.
type Encode<R> = fn(R) -> u32;

/// The kernel's encode with its multiply in the other order, `(λ'·N)/(2π)`: the code's bound holds whatever
/// the order.
fn encode_reordered<R: Prec>(lon: R) -> u32 {
    let tau = R::PI() + R::PI();
    let shifted = if lon < R::zero() { lon + tau } else { lon };
    let half = R::one() / (R::one() + R::one());
    let c = Float::floor(shifted * R::count(65535) / tau + half).whole();
    if c >= 65535 {
        0
    } else {
        c
    }
}

/// The longitudes the encode is checked on: the edges (±π, ±0, the smallest normals and subnormals either side of the
/// cut, the rounding edges `(c ± ½)·2π/N` and a few ulps either side of them for codes across the range), then a
/// million uniform in `[−π, π]`.
fn longitudes<R: Prec>() -> Vec<R> {
    let mut out: Vec<R> = vec![
        R::PI(),
        -R::PI(),
        R::zero(),
        -R::zero(),
        R::min_positive_value(),
        -R::min_positive_value(),
        R::epsilon(),
        -R::epsilon(),
    ];
    for c in [0u32, 1, 2, 16383, 32766, 32767, 32768, 49151, 65533, 65534] {
        for half in [-0.5, 0.5] {
            let edge = (<f64 as From<_>>::from(c) + half) * TAU / 65535.0;
            let edge = if edge > PI { edge - TAU } else { edge };
            let mut x: R = real(edge);
            for _ in 0..3 {
                x = next_down(x);
            }
            for _ in 0..7 {
                out.push(x);
                x = next_up(x);
            }
        }
    }
    let mut rng = SplitMix::new(397);
    out.extend((0..1_000_000).map(|_| real::<R>(PI * (2.0 * rng.next_f64() - 1.0))));
    out.retain(|x| Float::abs(*x) <= R::PI());
    out
}

/// The next float above `x`.
fn next_up<R: Prec>(x: R) -> R {
    let step = Float::max(Float::abs(x) * R::epsilon(), R::min_positive_value());
    let y = x + step / (R::one() + R::one());
    if y == x {
        x + step
    } else {
        y
    }
}

/// The next float below `x`.
fn next_down<R: Prec>(x: R) -> R {
    -next_up(-x)
}

/// Checks the pole-reference code (`_reserved`'s u16, 0xFFFF for none) at `R` through `enc`, against the kernel's
/// decode: the encode's error on the circle is within [`code_bound`] on [`longitudes`] and is never the sentinel; then
/// every code round-trips and decodes into `(−π, π)`. Returns the worst error.
fn check_code<R: Prec>(enc: Encode<R>) -> f64 {
    let bound = code_bound::<R>();
    let mut worst = 0.0f64;
    for lon in longitudes::<R>() {
        let c = enc(lon);
        assert!(
            c != NO_REFERENCE,
            "the encode of {:e} is the sentinel 0xFFFF",
            w(lon)
        );
        assert!(c < 65535, "the encode of {:e} is {c}, out of range", w(lon));
        let err = circle(decode::<R>(c).into(), lon.into());
        assert!(
            err <= bound,
            "the code {c} of the longitude {:e} decodes {err:e} from it, which exceeds the bound {bound:e} \
             (π/65535 + 4·ulp(2π))",
            w(lon)
        );
        worst = worst.max(err);
    }
    for c in 0..65535u32 {
        let lon = decode::<R>(c);
        let x: f64 = lon.into();
        assert!(
            x > -PI && x < PI,
            "the code {c} decodes to {x}, outside (−π, π)"
        );
        assert_eq!(enc(lon), c, "the code {c} does not round-trip through {x}");
    }
    worst
}

#[test]
fn theta_ref_code() {
    let w32 = check_code::<f32>(encode::<f32>);
    let w64 = check_code::<f64>(encode::<f64>);
    let r32 = check_code::<f32>(encode_reordered::<f32>);
    let r64 = check_code::<f64>(encode_reordered::<f64>);
    // The comparisons' edges: `c ≥ N` at the last code and just past it, `λ < 0` at ±0, decode's `> π` either side.
    assert_eq!(encode::<f64>(decode(65534)), 65534, "the last code");
    assert_eq!(
        encode::<f64>(-f64::MIN_POSITIVE),
        0,
        "just below 0 wraps to code 0, never 65535"
    );
    assert_eq!(
        encode::<f32>(-f32::MIN_POSITIVE),
        0,
        "just below 0 wraps to code 0 at f32"
    );
    assert_eq!((encode::<f64>(0.0), encode::<f64>(-0.0)), (0, 0), "±0");
    assert!(
        decode::<f64>(32767) > 0.0 && decode::<f64>(32768) < 0.0,
        "decode's cut at π"
    );
    assert!(
        decode::<f32>(32767) > 0.0 && decode::<f32>(32768) < 0.0,
        "decode's cut at π, f32"
    );
    eprintln!(
        "theta_ref_code: worst encode error f32 {w32:.3e} (reordered {r32:.3e}) of bound {:.3e}; f64 {w64:.3e} \
         (reordered {r64:.3e}) of bound {:.3e}",
        code_bound::<f32>(),
        code_bound::<f64>()
    );
}

negative_control!(
    theta_ref_code,
    "a truncating encode, with no + ½, is up to a whole step off, past R-397's bound",
    expected = "exceeds the bound",
    {
        check_code::<f64>(|lon: f64| {
            let shifted = if lon < 0.0 { lon + TAU } else { lon };
            ((shifted * (65535.0 / TAU)).floor() as u32) % 65535
        });
    }
);

// ── The pole-passage fixtures ───────────────────────────────────────────────────────────────────────────────────────

/// The passage fixtures' macro-step: the shape moves about `3·10⁻⁴` rad a step near the pole, far below
/// `π·r_pole`, so the disc takes tens of steps to cross.
const PASSAGE_DT: f64 = 0.002;

/// The passage fixtures' horizon.
const PASSAGE_STEPS: u32 = 200;

/// The steps the passage IC is integrated back from the pivot.
const PASSAGE_BACK: u32 = 100;

/// The pivot: equal masses near the equilateral triangle, inside the pole disc (`ρ` about `0.004`), its momenta
/// deforming the shape, `Σp = 0`, the centre of mass at the origin.
fn pivot<R: Prec>() -> Ic<R> {
    let shift = 0.004;
    let r = [90.0f64, 210.0, 330.0].map(|a: f64| {
        let a = a.to_radians();
        [0.8 * a.cos(), 0.8 * a.sin()]
    });
    let r = [
        [r[0][0] - shift / 3.0, r[0][1]],
        [r[1][0] - shift / 3.0, r[1][1]],
        [r[2][0] + 2.0 * shift / 3.0, r[2][1]],
    ];
    let p = [[0.04, 0.01], [-0.04, 0.01], [0.0, -0.02]];
    Ic {
        m: [real(1.0 / 3.0); 3],
        r: r.map(|v| v.map(real)),
        p: p.map(|v| v.map(real)),
    }
}

/// The passage IC: the pivot integrated back [`PASSAGE_BACK`] steps (the march on the time-reversed pivot, its
/// momenta reversed back), so the march from it crosses the pole disc near step [`PASSAGE_BACK`].
fn passage<R: Prec>() -> Ic<R> {
    let pivot = pivot::<R>();
    let back = Ic {
        p: pivot.p.map(|v| v.map(|x| -x)),
        ..pivot
    };
    let s = march_detecting::<Kdk, R>(
        &back,
        &crate::march_support::grid::<Kdk, _>(&uniforms(PASSAGE_DT, PASSAGE_BACK)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    Ic {
        m: pivot.m,
        r: s.r,
        p: s.p.map(|v| v.map(|x| -x)),
    }
}

/// The `SimState` after each horizon `0 … steps` of `ic`, each a fresh call: the state a `k`-step horizon returns, which
/// the march reaches identically on the way to a longer one.
fn prefixes<R: Prec>(ic: &Ic<R>, dt: f64, steps: u32) -> Vec<SimStateBaseOf<R>> {
    (0..=steps)
        .map(|k| {
            march_detecting::<Kdk, R>(
                ic,
                &crate::march_support::grid::<Kdk, _>(&uniforms(dt, k)),
                CollisionRadius::none(),
                false,
                u32::MAX,
            )
        })
        .collect()
}

/// Whether the stored state `s` of masses `m` lies inside the pole disc, by the march's test.
fn inside<R: Prec>(s: &SimStateBaseOf<R>, m: [R; 3]) -> bool {
    config_in_disc(s.r, m, r_pole())
}

/// The first step inside the disc after one outside, and the first outside after it, in `series`.
fn passage_steps<R: Prec>(series: &[SimStateBaseOf<R>], m: [R; 3]) -> (usize, usize) {
    let ins: Vec<bool> = series.iter().map(|s| inside(s, m)).collect();
    let entry = (1..ins.len())
        .find(|&k| ins[k] && !ins[k - 1])
        .expect("the passage fixture enters the disc");
    let exit = (entry..ins.len())
        .find(|&k| !ins[k])
        .expect("the passage fixture leaves the disc");
    (entry, exit)
}

// ── theta_hold_state ────────────────────────────────────────────────────────────────────────────────────────────────

/// What a march stored after one step: `θ̃`, `_reserved`, `packed_a` and the positions.
#[derive(Clone, Copy, Debug)]
struct Stored<R> {
    theta: R,
    code: u32,
    packed_a: u32,
    r: [[R; 2]; 3],
}

fn stored<R: Prec>(s: &SimStateBaseOf<R>) -> Stored<R> {
    Stored {
        theta: s.theta,
        code: <u32 as From<_>>::from(s._reserved),
        packed_a: s.packed_a,
        r: s.r,
    }
}

/// Bits `lo … lo + width − 1` of `w`.
fn field(w: u32, lo: u32, width: u32) -> u32 {
    (w >> lo) & ((1 << width) - 1)
}

/// Checks `θ̃`'s pole hold (frozen reference below `r_pole`, the wrapped exit-minus-entry added on exit, nothing added
/// at the first exit of an IC that starts inside, the reference stored as its code) on the march's `series` of masses
/// `m`, step by step from the stored values alone (`label` names the fixture), and that the hold leaves the
/// descriptor's bits 10–14 zero and bit 15 the latched departure. Returns how many steps were entries, holds inside,
/// exits with a code and exits with none.
fn check_hold<R: Prec>(series: &[Stored<R>], m: [R; 3], label: &str) -> [usize; 4] {
    let n: Vec<[R; 3]> = series.iter().map(|s| shape(s.r, m)).collect();
    let ins: Vec<bool> = series
        .iter()
        .map(|s| config_in_disc(s.r, m, r_pole()))
        .collect();
    assert_eq!(
        series[0].code, NO_REFERENCE,
        "{label}: a fresh sample's _reserved is not 0xFFFF"
    );
    assert_eq!(bits(series[0].theta), 0, "{label}: θ̃(0) is not 0");
    let delta = delta_dep::<R>();
    let mut departed = false;
    let mut cases = [0; 4];
    for k in 1..series.len() {
        let (prev, now) = (series[k - 1], series[k]);
        let (lon, lon_prev) = (longitude(n[k]), longitude(n[k - 1]));
        departed = departed || chord2(n[k], n[0]) > delta * delta;
        assert_eq!(
            field(now.packed_a, 10, 5),
            0,
            "{label}, step {k}: descriptor bits 10–14 are set"
        );
        assert_eq!(
            sd_departed(now.packed_a),
            departed,
            "{label}, step {k}: descriptor bit 15 is not the latched departure"
        );
        if !ins[k] {
            assert_eq!(
                now.code, NO_REFERENCE,
                "{label}, step {k}: outside the disc, _reserved is not 0xFFFF"
            );
        }
        let want = match (ins[k - 1], ins[k]) {
            (false, false) => prev.theta + wrap(lon - lon_prev),
            (false, true) => {
                assert_eq!(
                    now.code,
                    encode(lon_prev),
                    "{label}, step {k}: entry wrote {:#06x}, not the code of the last longitude outside",
                    now.code
                );
                cases[0] += 1;
                prev.theta
            }
            (true, true) => {
                assert_eq!(
                    now.code, prev.code,
                    "{label}, step {k}: the code moved inside the disc"
                );
                cases[1] += 1;
                prev.theta
            }
            (true, false) if prev.code == NO_REFERENCE => {
                cases[3] += 1;
                prev.theta
            }
            (true, false) => {
                cases[2] += 1;
                prev.theta + wrap(lon - decode::<R>(prev.code))
            }
        };
        assert_eq!(
            bits(now.theta),
            bits(want),
            "{label}, step {k}: θ̃ is {:e}, not {:e} (inside {} → {})",
            w(now.theta),
            w(want),
            ins[k - 1],
            ins[k]
        );
    }
    cases
}

/// A march under test: the `Stored` after every step `0 … steps` of `ic`.
type March<R> = fn(&Ic<R>, f64, u32) -> Vec<Stored<R>>;

fn kernel_march<R: Prec>(ic: &Ic<R>, dt: f64, steps: u32) -> Vec<Stored<R>> {
    prefixes(ic, dt, steps).iter().map(stored).collect()
}

/// Checks the hold on the passage and on the IC inside, at `R`, through `march`; and the one-step resume from a stored
/// state inside the disc. Returns the cases seen.
fn check_hold_fixtures<R: Prec>(march: March<R>) -> [[usize; 4]; 2] {
    let ic = passage::<R>();
    let series = march(&ic, PASSAGE_DT, PASSAGE_STEPS);
    let through = check_hold(&series, ic.m, "the passage");
    assert!(
        through[0] >= 1 && through[1] >= 1 && through[2] >= 1,
        "the passage does not enter, hold and leave the disc: {through:?}"
    );
    let ic = pivot::<R>();
    assert!(
        config_in_disc(ic.r, ic.m, r_pole()),
        "the pivot is not inside the disc"
    );
    let series = march(&ic, PASSAGE_DT, PASSAGE_STEPS);
    let from_inside = check_hold(&series, ic.m, "the IC inside");
    assert!(
        from_inside[3] == 1,
        "the IC inside does not leave the disc once with no reference: {from_inside:?}"
    );
    [through, from_inside]
}

/// One more step from the stored `s` of `ic`, resumed.
fn resume_one<R: Prec>(
    ic: &Ic<R>,
    s: &SimStateBaseOf<R>,
    dt: f64,
    horizon: u32,
) -> SimStateBaseOf<R> {
    let mut cadence = WrapperCadence::new(&ic.m, &s.r, &s.p);
    crate::march_support::resumed_with::<Kdk, R, _>(ic, &uniforms(dt, horizon), &mut cadence, s, 1)
}

/// The inside test is recomputed from the stored positions: from each stored state inside the disc, the IC inside's
/// (no reference) and the passage's (a reference), one resumed step is the uninterrupted march's.
fn check_resume_inside<R: Prec>() {
    for ic in [pivot::<R>(), passage::<R>()] {
        let series = prefixes(&ic, PASSAGE_DT, PASSAGE_STEPS);
        for k in 0..series.len() - 1 {
            if !inside(&series[k], ic.m) {
                continue;
            }
            let next = resume_one(&ic, &series[k], PASSAGE_DT, PASSAGE_STEPS);
            assert_eq!(
                (bits(next.theta), next._reserved),
                (bits(series[k + 1].theta), series[k + 1]._reserved),
                "resumed inside the disc at step {k}, the next step's θ̃ and _reserved are not the march's"
            );
        }
    }
}

#[test]
fn theta_hold_state() {
    let c64 = check_hold_fixtures::<f64>(kernel_march::<f64>);
    let c32 = check_hold_fixtures::<f32>(kernel_march::<f32>);
    check_resume_inside::<f64>();
    check_resume_inside::<f32>();
    // Exactly ±π from the decoded reference adds +π: code 0 decodes to 0, and the exit point lies at longitude
    // `atan2(±0, −ρ) = ±π`.
    for v in [0.0f64, -0.0] {
        let exit = [-0.5, v, 0.75f64.sqrt()];
        let (theta, code) = theta_hold(1.0f64, 0, [0.0, 0.0, 1.0], true, exit, false);
        assert_eq!(
            theta.to_bits(),
            (1.0 + PI).to_bits(),
            "an exit at {v:?}·π from the reference adds +π"
        );
        assert_eq!(code, NO_REFERENCE, "exit writes 0xFFFF");
    }
    eprintln!(
        "theta_hold_state: [entries, steps held inside, exits with a code, exits with none]: passage f64 {:?}, f32 \
         {:?}; IC inside f64 {:?}, f32 {:?}",
        c64[0], c32[0], c64[1], c32[1]
    );
}

/// A march whose hold freezes the first longitude inside the disc, not the last outside: the kernel's states, `θ̃`
/// and `_reserved` re-stepped with that entry.
#[cfg(feature = "controls")]
fn first_inside_march(ic: &Ic<f64>, dt: f64, steps: u32) -> Vec<Stored<f64>> {
    let series = kernel_march(ic, dt, steps);
    let mut out = vec![series[0]];
    let (mut theta, mut code) = (0.0, NO_REFERENCE);
    for k in 1..series.len() {
        let (a, b) = (shape(series[k - 1].r, ic.m), shape(series[k].r, ic.m));
        let (ia, ib) = (
            config_in_disc(series[k - 1].r, ic.m, r_pole()),
            config_in_disc(series[k].r, ic.m, r_pole()),
        );
        (theta, code) = theta_hold(theta, code, a, ia, b, ib);
        if ib && !ia {
            code = encode(longitude(b));
        }
        out.push(Stored {
            theta,
            code,
            ..series[k]
        });
    }
    out
}

negative_control!(
    theta_hold_state,
    "a hold that freezes the first longitude inside the disc, not the last outside, fails the entry check",
    expected = "not the code of the last longitude outside",
    {
        check_hold_fixtures::<f64>(first_inside_march);
    }
);

// ── theta_hold_disc_test ────────────────────────────────────────────────────────────────────────────────────────────

/// A disc test under check: the march's, or a control's.
type DiscTest<R> = fn([[R; 2]; 3], [R; 3], R) -> bool;

/// Checks `test` at `R` on random configurations near the pole, both sides of the disc: it is the float form's
/// ([`disc_input`], [`in_disc`]) wherever that is clear of the edge by a margin of `10⁻³` of `r_pole²·I²`; and it is
/// unchanged by the mirror and by scales `2^e` for `e` in `[−100, 100]`. Returns how many came out inside.
fn check_disc<R: Prec>(test: DiscTest<R>) -> usize {
    let mut rng = SplitMix::new(547);
    let pole: R = r_pole();
    let mut inside = 0;
    for _ in 0..4000 {
        let m: [f64; 3] = {
            let w = [
                0.1 + rng.next_f64(),
                0.1 + rng.next_f64(),
                0.1 + rng.next_f64(),
            ];
            let s = w[0] + w[1] + w[2];
            [w[0] / s, w[1] / s, w[2] / s]
        };
        // A configuration at the pole for these masses, `ρ̃ ⟂ λ̃` and `|ρ̃| = |λ̃|`, its `λ` moved by up to 3% of its
        // length, so up to a few `r_pole` on the sphere and both sides of the disc occur.
        let mr: [R; 3] = m.map(real);
        let m01 = m[0] + m[1];
        let rho = 1.0 / (m[0] * m[1] / m01).sqrt();
        let lambda = 1.0 / (m[2] * m01).sqrt();
        let (dx, dy) = (
            0.03 * (2.0 * rng.next_f64() - 1.0),
            0.03 * (2.0 * rng.next_f64() - 1.0),
        );
        let base = [
            [-m[1] / m01 * rho, 0.0],
            [m[0] / m01 * rho, 0.0],
            [dx * lambda, (1.0 + dy) * lambda],
        ];
        let r: [[R; 2]; 3] = base.map(|v| v.map(real));
        let got = test(r, mr, pole);
        let d = disc_input(r, mr);
        let (rho2, edge): (f64, f64) = (d.rho2.into(), (pole * pole * d.i2).into());
        if (rho2 - edge).abs() > 1e-3 * edge {
            assert_eq!(
                got,
                in_disc(d, pole),
                "the disc test differs from the float form away from the edge at {base:?}, masses {m:?}"
            );
        }
        let mirror = r.map(|[x, y]| [x, -y]);
        assert_eq!(
            test(mirror, mr, pole),
            got,
            "the mirror changes the disc test at {base:?}"
        );
        for e in [-100i32, -70, -40, -1, 1, 40, 70, 100] {
            let s: R = real(2f64.powi(e));
            if !Float::is_normal(s) {
                continue;
            }
            let scaled = r.map(|v| v.map(|x| x * s));
            assert_eq!(
                test(scaled, mr, pole),
                got,
                "the disc test at {base:?} changes under the scale 2^{e}"
            );
        }
        inside += <usize as From<_>>::from(got);
    }
    assert!(
        inside > 100 && inside < 3900,
        "the configurations do not straddle the disc: {inside} inside"
    );
    inside
}

#[test]
fn theta_hold_disc_test() {
    let i64s = check_disc::<f64>(config_in_disc::<f64>);
    let i32s = check_disc::<f32>(config_in_disc::<f32>);
    eprintln!("theta_hold_disc_test: 4000 configurations, {i64s} inside at f64, {i32s} at f32");
}

negative_control!(
    theta_hold_disc_test,
    "the float form at f32, whose intermediates underflow at 2^-40, is not invariant under the scale",
    expected = "changes under the scale",
    {
        check_disc::<f32>(|r, m, pole| in_disc(disc_input(r, m), pole));
    }
);

// ── theta_resume_split ──────────────────────────────────────────────────────────────────────────────────────────────

/// A split march under test: `ic`'s march to `horizon`, dispatched as the calls ending at `splits` (ascending, each
/// in `1 … horizon − 1`) then one to the horizon; no splits is one call.
type Split<R> = fn(&Ic<R>, u32, &[u32]) -> SimStateBaseOf<R>;

fn kernel_split<R: Prec>(ic: &Ic<R>, horizon: u32, splits: &[u32]) -> SimStateBaseOf<R> {
    let mut s = march_detecting::<Kdk, R>(
        ic,
        &crate::march_support::grid::<Kdk, _>(&uniforms(PASSAGE_DT, 0)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    let mut at = 0;
    for &end in splits.iter().chain([horizon].iter()) {
        let mut cadence = WrapperCadence::new(&ic.m, &s.r, &s.p);
        s = crate::march_support::resumed_with::<Kdk, R, _>(
            ic,
            &uniforms(PASSAGE_DT, horizon),
            &mut cadence,
            &s,
            end - at,
        );
        assert_eq!(
            tm_t_end_step(s.times),
            end,
            "a resumed call did not end where asked"
        );
        at = end;
    }
    s
}

/// The `k − 1` split points for `k` calls over `horizon`, one of them `focus`, the rest spread evenly.
fn splits(k: u32, focus: u32, horizon: u32) -> Vec<u32> {
    let mut out = vec![focus];
    let spread = (1..k).map(|j| j * horizon / k);
    let near = (1..horizon).flat_map(|d| [focus + d, focus.saturating_sub(d)]);
    for c in spread.chain(near) {
        if out.len() == (k - 1) as usize {
            break;
        }
        if c >= 1 && c < horizon && !out.contains(&c) {
            out.push(c);
        }
    }
    out.sort_unstable();
    out
}

/// Checks that `split`'s march at `R` is bit-identical to one call for `k ∈ {2, 3, 7}` calls, split on the passage's
/// entry step, inside it, on its exit step, and inside the disc for the IC that starts there. Returns the runs made.
fn check_split<R: Prec>(split: Split<R>) -> usize {
    let ic = passage::<R>();
    let series = prefixes(&ic, PASSAGE_DT, PASSAGE_STEPS);
    let (entry, exit) = passage_steps(&series, ic.m);
    let (entry, exit) = (entry as u32, exit as u32);
    let pivot = pivot::<R>();
    let cases: [(&str, &Ic<R>, u32); 5] = [
        ("the passage's entry step", &ic, entry),
        ("inside the passage", &ic, (entry + exit) / 2),
        ("the passage's last step inside", &ic, exit - 1),
        ("the passage's exit step", &ic, exit),
        ("inside the disc for the IC inside", &pivot, 3),
    ];
    let mut runs = 0;
    for (what, ic, focus) in cases {
        let one = split(ic, PASSAGE_STEPS, &[]);
        for k in [2, 3, 7] {
            let at = splits(k, focus, PASSAGE_STEPS);
            let many = split(ic, PASSAGE_STEPS, &at);
            assert_eq!(
                (bits(many.theta), many._reserved),
                (bits(one.theta), one._reserved),
                "split {k} ways at {at:?}, on {what}: θ̃ and _reserved differ from one call's"
            );
            assert_eq!(
                (
                    bits(many.closure_min),
                    many.closure_step,
                    sd_departed(many.packed_a)
                ),
                (
                    bits(one.closure_min),
                    one.closure_step,
                    sd_departed(one.packed_a)
                ),
                "split {k} ways at {at:?}, on {what}: the closure registers differ from one call's"
            );
            assert_eq!(
                (
                    many.r.map(|v| v.map(bits)),
                    many.p.map(|v| v.map(bits)),
                    sd_state(many.packed_a)
                ),
                (
                    one.r.map(|v| v.map(bits)),
                    one.p.map(|v| v.map(bits)),
                    sd_state(one.packed_a)
                ),
                "split {k} ways at {at:?}, on {what}: the state differs from one call's"
            );
            runs += 1;
        }
    }
    runs
}

/// The resume's step bounds: `steps` short of the horizon is `running` at `t_end_step + steps`; exactly to it, or past
/// it, is `bounded` at the horizon; from the horizon nothing marches.
fn check_resume_bounds<R: Prec>() {
    let ic = passage::<R>();
    let start = march_detecting::<Kdk, R>(
        &ic,
        &crate::march_support::grid::<Kdk, _>(&uniforms(PASSAGE_DT, 0)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    let resume = |s: &SimStateBaseOf<R>, steps: u32| {
        let mut cadence = WrapperCadence::new(&ic.m, &s.r, &s.p);
        crate::march_support::resumed_with::<Kdk, R, _>(
            &ic,
            &uniforms(PASSAGE_DT, 20),
            &mut cadence,
            s,
            steps,
        )
    };
    let short = resume(&start, 19);
    assert_eq!(
        (tm_t_end_step(short.times), sd_state(short.packed_a)),
        (19, STATE_RUNNING),
        "one short"
    );
    for steps in [20, 21, u32::MAX] {
        let full = resume(&start, steps);
        assert_eq!(
            (tm_t_end_step(full.times), sd_state(full.packed_a)),
            (20, STATE_BOUNDED),
            "{steps} steps from 0 of a 20-step horizon"
        );
    }
    let again = resume(&resume(&start, 20), 5);
    assert_eq!(
        tm_t_end_step(again.times),
        20,
        "a march resumed at its horizon marched"
    );
    let fresh = march_detecting::<Kdk, R>(
        &ic,
        &crate::march_support::grid::<Kdk, _>(&uniforms(PASSAGE_DT, 20)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    assert_eq!(
        bits(again.theta),
        bits(fresh.theta),
        "a march resumed at its horizon moved θ̃"
    );
    // From a state part-way in, at step 5: the steps left are the horizon less the steps done, 15, so 15 or more is
    // `bounded` at the horizon, never past it, and fewer is `running` short of it.
    let mid = resume(&start, 5);
    for (steps, end, state) in [
        (14, 19, STATE_RUNNING),
        (15, 20, STATE_BOUNDED),
        (16, 20, STATE_BOUNDED),
        (19, 20, STATE_BOUNDED),
        (25, 20, STATE_BOUNDED),
    ] {
        let s = resume(&mid, steps);
        assert_eq!(
            (tm_t_end_step(s.times), sd_state(s.packed_a)),
            (end, state),
            "{steps} steps from 5 of a 20-step horizon"
        );
    }
}

/// A sim key whose `N_max` is 2 with every threshold 0, so each macro-step takes one substep and none saturates.
fn unsaturated<R: Prec>(dt_macro: f64, horizon_steps: u32) -> WrapperUniforms<R> {
    WrapperUniforms {
        n_max: 2,
        ..uniforms(dt_macro, horizon_steps)
    }
}

/// The resume keeps the stored `saturated` bit, sticky (payload §2): a stored state whose bit is set stays set through
/// a resumed march whose own macro-steps never saturate, and one whose bit is clear stays clear.
fn check_resume_saturated<R: Prec>() {
    let ic = pivot::<R>();
    let start = march_detecting::<Kdk, R>(
        &ic,
        &crate::march_support::grid::<Kdk, _>(&unsaturated(PASSAGE_DT, 5)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    assert!(
        !sd_saturated(start.packed_a),
        "a march at N_max 2 with every threshold 0 saturated"
    );
    let resume = |s: &SimStateBaseOf<R>| {
        let mut cadence = WrapperCadence::new(&ic.m, &s.r, &s.p);
        crate::march_support::resumed_with::<Kdk, R, _>(
            &ic,
            &unsaturated(PASSAGE_DT, 10),
            &mut cadence,
            s,
            5,
        )
    };
    assert!(
        !sd_saturated(resume(&start).packed_a),
        "a resumed march that never saturates set the bit"
    );
    let marked = SimStateBaseOf {
        packed_a: set_saturated(start.packed_a, true),
        ..start
    };
    let s = resume(&marked);
    assert_eq!(tm_t_end_step(s.times), 10, "the resumed march's end");
    assert!(
        sd_saturated(s.packed_a),
        "a resumed march dropped the stored saturated bit"
    );
}

// ── march_loop_bound ────────────────────────────────────────────────────────────────────────────────────────────────

/// A cadence that is never done and counts the macro-steps the march begins, by the bucket's `d²`, which the march
/// reads once at the start of each, and panics at the first past `limit`: a march whose loop would run past its end
/// fails at once rather than running on.
struct Bounded {
    begun: Cell<u32>,
    limit: u32,
}

impl Bounded {
    fn new(limit: u32) -> Self {
        Bounded {
            begun: Cell::new(0),
            limit,
        }
    }
}

impl<R: Prec> Cadence<R> for Bounded {
    fn after_step(&mut self, _state: &mut State<R>, _geom: &mut Geom<R>) {}

    fn done(&self) -> bool {
        false
    }

    fn bucket_d2(&self, r: &[[R; 2]; 3]) -> f32
    where
        R: Quantise,
    {
        let n = self.begun.get() + 1;
        self.begun.set(n);
        assert!(
            n <= self.limit,
            "the march began macro-step {n}, past its end after {} (the loop bound)",
            self.limit
        );
        d2_quantised(r)
    }
}

/// The march's loop stops at its end with a cadence that is never done, from a fresh start (horizons 0 and 4) and on a
/// resume (3 more of a 20-step horizon, and 0 more), `slack` macro-steps fewer allowed than each should take. Every
/// march here is under a [`Bounded`] cadence, so a broken loop condition fails fast.
fn check_loop_bound<R: Prec>(slack: u32) {
    let ic = pivot::<R>();
    let fresh = |horizon: u32| {
        let mut c = Bounded::new(horizon.saturating_sub(slack));
        let s = march_with::<Kdk, R, _>(
            &ic,
            &crate::march_support::grid::<Kdk, _>(&uniforms(PASSAGE_DT, horizon)),
            Lent(&mut c),
        )
        .0;
        assert_eq!(
            c.begun.get(),
            horizon,
            "macro-steps begun to a horizon of {horizon}"
        );
        s
    };
    assert_eq!(tm_t_end_step(fresh(0).times), 0, "a horizon of 0");
    let four = fresh(4);
    assert_eq!(
        (tm_t_end_step(four.times), sd_state(four.packed_a)),
        (4, STATE_BOUNDED),
        "a horizon of 4"
    );
    let resume = |from: &SimStateBaseOf<R>, steps: u32| {
        let mut c = Bounded::new(steps.saturating_sub(slack));
        let s = crate::march_support::resumed_with::<Kdk, R, _>(
            &ic,
            &uniforms(PASSAGE_DT, 20),
            &mut c,
            from,
            steps,
        );
        assert_eq!(
            c.begun.get(),
            steps,
            "macro-steps begun on a resume of {steps}"
        );
        s
    };
    let at4 = resume(&fresh(0), 4);
    for steps in [3, 0] {
        let s = resume(&at4, steps);
        assert_eq!(
            (tm_t_end_step(s.times), sd_state(s.packed_a)),
            (4 + steps, STATE_RUNNING),
            "{steps} more of a 20-step horizon from 4"
        );
    }
}

#[test]
fn march_loop_bound() {
    check_loop_bound::<f64>(0);
    check_loop_bound::<f32>(0);
}

negative_control!(
    march_loop_bound,
    "a bound one macro-step short of the march's own must trip, so the bound detects a march that runs past its end",
    expected = "past its end",
    check_loop_bound::<f64>(1)
);

#[test]
fn theta_resume_split() {
    let r64 = check_split::<f64>(kernel_split::<f64>);
    let r32 = check_split::<f32>(kernel_split::<f32>);
    check_resume_bounds::<f64>();
    check_resume_bounds::<f32>();
    check_resume_saturated::<f64>();
    check_resume_saturated::<f32>();
    eprintln!("theta_resume_split: {r64} split runs at f64 and {r32} at f32, each bit-identical to one call");
}

/// A march that holds the reference unquantised within a dispatch, quantising it only to store it between calls:
/// re-stepped over the kernel's states, `θ̃` and `_reserved` replaced.
#[cfg(feature = "controls")]
fn unquantised_split(ic: &Ic<f64>, horizon: u32, splits: &[u32]) -> SimStateBaseOf<f64> {
    let series = prefixes(ic, PASSAGE_DT, horizon);
    let mut theta = kernel::shape::Theta::start();
    for k in 1..=horizon as usize {
        if splits.contains(&(k as u32 - 1)) {
            let code = if theta.has_frozen && config_in_disc(series[k - 1].r, ic.m, r_pole()) {
                encode(theta.frozen)
            } else {
                NO_REFERENCE
            };
            theta = kernel::shape::Theta {
                theta: theta.theta,
                frozen: decode(code),
                has_frozen: code != NO_REFERENCE,
            };
        }
        let (a, b) = (shape(series[k - 1].r, ic.m), shape(series[k].r, ic.m));
        theta = kernel::shape::theta_step_held(
            theta,
            a,
            b,
            config_in_disc(series[k - 1].r, ic.m, r_pole()),
            config_in_disc(series[k].r, ic.m, r_pole()),
        );
    }
    let last = series[horizon as usize];
    SimStateBaseOf {
        theta: theta.theta,
        _reserved: if config_in_disc(last.r, ic.m, r_pole()) && theta.has_frozen {
            encode(theta.frozen) as u16
        } else {
            NO_REFERENCE as u16
        },
        ..last
    }
}

negative_control!(
    theta_resume_split,
    "a march holding the reference unquantised within a dispatch differs at the exit from one split inside",
    expected = "θ̃ and _reserved differ from one call's",
    {
        check_split::<f64>(unquantised_split);
    }
);

// ── closure_registers and closure_departure ─────────────────────────────────────────────────────────────────────────

/// The figure-eight runs' macro-step.
const EIGHT_DT: f64 = 0.01;

/// The figure-eight (`validation::drift`), in the canonical frame, at `R`.
fn eight<R: Prec>() -> Ic<R> {
    let ic = figure_eight().ic;
    Ic {
        m: ic.m.map(real),
        r: ic.r.map(|v| v.map(real)),
        p: ic.p.map(|v| v.map(real)),
    }
}

/// The closure registers after each horizon: `(closure_min, closure_step, departed)`.
type Registers<R> = (R, u32, bool);

/// A closure under test: the registers after each horizon `0 … steps` of `ic`.
type ClosureRun<R> = fn(&Ic<R>, u32) -> Vec<Registers<R>>;

fn kernel_closure<R: Prec>(ic: &Ic<R>, steps: u32) -> Vec<Registers<R>> {
    prefixes(ic, EIGHT_DT, steps)
        .iter()
        .map(|s| {
            (
                s.closure_min,
                <u32 as From<_>>::from(s.closure_step),
                sd_departed(s.packed_a),
            )
        })
        .collect()
}

/// The step of the turn in `d2`, the squared chords after each step from the IC: the first step past the departure
/// whose squared chord is below the previous step's. `None` where the chords never depart or never fall after it.
fn turn_step<R: Prec>(d2: &[R], delta: R) -> Option<(u32, u32)> {
    let departure = (1..d2.len()).find(|&k| d2[k] > delta * delta)?;
    let turn = (departure + 1..d2.len()).find(|&k| d2[k] < d2[k - 1])?;
    Some((departure as u32, turn as u32))
}

/// Checks `run`'s registers after every horizon of the figure-eight against the offline ones over the stored shape
/// path: departure the first step whose chord to `n̂(0)` exceeds `δ_dep`; the turn the first step after it whose chord
/// is below the last step's; `closure_min` the least chord from the turn on and `closure_step` the first step it is
/// taken at; before the turn, `+∞` and 0. Returns `(departure, turn)`.
fn check_registers<R: Prec>(run: ClosureRun<R>, steps: u32) -> (u32, u32) {
    let ic = eight::<R>();
    let path = prefixes(&ic, EIGHT_DT, steps);
    let got = run(&ic, steps);
    let n_0 = shape(ic.r, ic.m);
    let delta = delta_dep::<R>();
    let d2: Vec<R> = path.iter().map(|s| chord2(shape(s.r, ic.m), n_0)).collect();
    let chords: Vec<f64> = d2.iter().map(|&x| w(Float::sqrt(x))).collect();
    let (departure, turn) = turn_step(&d2, delta).expect("the figure-eight departs and turns");
    for (k, &(min, step, departed)) in got.iter().enumerate() {
        let k = k as u32;
        let want = if k < turn {
            (f64::INFINITY, 0)
        } else {
            (turn..=k).fold((f64::INFINITY, 0), |(m, at), j| {
                let d = chords[j as usize];
                if d < m {
                    (d, j)
                } else {
                    (m, at)
                }
            })
        };
        assert_eq!(
            departed,
            k >= departure,
            "after {k} steps, departed is {departed}"
        );
        assert_eq!(
            (w(min).to_bits(), step),
            (want.0.to_bits(), want.1),
            "after {k} steps, closure_min {:e} at step {step} is not the offline minimum {:e} at step {}",
            w(min),
            want.0,
            want.1
        );
    }
    (departure, turn)
}

#[test]
fn closure_registers() {
    // Past the first return at half the orbit's period, so the minimum is taken at the turn and again at the return.
    let steps = (0.6 * eight_period() / EIGHT_DT) as u32;
    let d64 = check_registers::<f64>(kernel_closure::<f64>, steps);
    let d32 = check_registers::<f32>(kernel_closure::<f32>, steps);
    eprintln!(
        "closure_registers: {steps} horizons each; (departure, turn) at steps {d64:?} (f64), {d32:?} (f32)"
    );
}

/// The registers re-stepped over the kernel's states with no departure gate, as stored: the minimum from the first
/// step.
#[cfg(feature = "controls")]
fn ungated_closure(ic: &Ic<f64>, steps: u32) -> Vec<Registers<f64>> {
    let path = prefixes(ic, EIGHT_DT, steps);
    let n_0 = shape(ic.r, ic.m);
    let mut c = Closure::<f64>::fresh();
    let mut out = vec![(c.stored_min(), c.step, c.departed)];
    for (k, s) in path.iter().enumerate().skip(1) {
        c = c.sample(
            shape(s.r, ic.m),
            shape(path[k - 1].r, ic.m),
            n_0,
            k as u32,
            0.0,
        );
        out.push((c.stored_min(), c.step, c.departed));
    }
    out
}

negative_control!(
    closure_registers,
    "registers with no departure gate take the first step's near-zero chord as the minimum",
    expected = "departed is true",
    {
        check_registers::<f64>(ungated_closure, (0.6 * eight_period() / EIGHT_DT) as u32);
    }
);

/// Checks the figure-eight's one-call registers at `R` from `run`: `closure_min` below `bound` at `closure_step`
/// within 1% of the shape period over `dt_macro`, the horizon three quarters of the orbit's period. The figure-eight
/// starts at the Euler configuration with body 2 midway between the others, which recurs, rotated, half a period
/// later: its shape curve closes at `P/2`. Returns `(closure_min, closure_step, the expected step)`.
fn check_departure<R: Prec>(
    run: fn(&Ic<R>, u32) -> SimStateBaseOf<R>,
    bound: f64,
) -> (f64, u32, f64) {
    let period = eight_period();
    let horizon = (0.75 * period / EIGHT_DT) as u32;
    let s = run(&eight::<R>(), horizon);
    let want = 0.5 * period / EIGHT_DT;
    let (min, step): (f64, u32) = (s.closure_min.into(), <u32 as From<_>>::from(s.closure_step));
    assert!(sd_departed(s.packed_a), "the figure-eight never departed");
    assert!(
        (<f64 as From<_>>::from(step) - want).abs() <= 0.01 * want,
        "closure_step {step} is not the shape period over dt_macro, {want:.1} steps"
    );
    assert!(
        min <= bound,
        "closure_min {min:e} at step {step} is not near 0 (bound {bound:e})"
    );
    (min, step, want)
}

fn kernel_eight<R: Prec>(ic: &Ic<R>, horizon: u32) -> SimStateBaseOf<R> {
    march_detecting::<Kdk, R>(
        ic,
        &crate::march_support::grid::<Kdk, _>(&uniforms(EIGHT_DT, horizon)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    )
}

/// `closure_min`'s bound: one step's arc on the shape sphere, the curve closing at `P/2` after one turn of `2π` of
/// longitude round the equator, so about `2π·dt/(P/2)`, the most the nearest sample can miss by, and as much again for
/// the integrator's phase error.
fn departure_bound() -> f64 {
    2.0 * TAU * EIGHT_DT / (0.5 * eight_period())
}

/// The shape point at chord `d` from `n_0 = (0, 0, 1)`.
fn at_chord(d: f64) -> [f64; 3] {
    [0.0, d, 1.0]
}

/// A closure sample under check: the kernel's ([`Closure::sample`]), or a control's. Its arguments: the registers, the
/// shape point, the previous sample's, the IC's, the step and `δ_dep`.
type Sample64 = fn(Closure<f64>, [f64; 3], [f64; 3], [f64; 3], u32, f64) -> Closure<f64>;

/// The registers after each of the chords `ds` in order, the sample `k` at step `k + 1`, the first one's previous
/// shape the IC's.
fn run_chords(sample: Sample64, ds: &[f64], delta: f64) -> Vec<Closure<f64>> {
    let n_0 = at_chord(0.0);
    let mut prev = n_0;
    let mut c = Closure::<f64>::fresh();
    ds.iter()
        .enumerate()
        .map(|(k, &d)| {
            let n = at_chord(d);
            c = sample(c, n, prev, n_0, k as u32 + 1, delta);
            prev = n;
            c
        })
        .collect()
}

/// A closure before departure is ignored, however near: samples at the IC's shape and just inside `δ_dep` leave the
/// registers unset; the first past it departs and is not the minimum; nor is a rise after it; the first fall is, and
/// then a chord below it; the edges, a chord of exactly `δ` and the next float past it. Dyadic chords, so each square
/// and its root are exact.
fn check_gate(sample: Sample64) {
    let past = f64::from_bits(0.5f64.to_bits() + 1);
    let got = run_chords(
        sample,
        &[0.125, 0.5, past, 0.75, 0.625, 0.625, 0.75, 0.25],
        0.5,
    );
    assert_eq!(
        got[..2],
        [Closure::fresh(); 2],
        "a sample within δ_dep, its chord exactly δ, departed or set the minimum"
    );
    assert!(
        got[2].departed && got[2].step == 0 && got[2].stored_min() == f64::INFINITY,
        "the first chord past δ_dep is the minimum, not only the departure: {:?}",
        got[2]
    );
    assert!(
        got[3].departed && got[3].step == 0,
        "a rising chord after departure is the minimum: {:?}",
        got[3]
    );
    assert_eq!(
        (got[4].step, got[4].min),
        (5, 0.625),
        "the first fall after departure is not the minimum"
    );
    assert_eq!(
        (got[5].step, got[6].step),
        (5, 5),
        "an equal or farther chord moved the minimum"
    );
    assert_eq!(
        (got[7].step, got[7].min, got[7].departed),
        (8, 0.25, true),
        "a nearer chord after the turn is not the minimum, or departure cleared"
    );
    // Turning back below `δ_dep` is a turn: the minimum starts at the first fall, wherever the chord falls to.
    let low = run_chords(sample, &[0.75, 0.25], 0.5);
    assert_eq!(
        (low[1].step, low[1].min),
        (2, 0.25),
        "a fall from a departed chord to one below δ_dep is not the turn"
    );
}

#[test]
fn closure_departure() {
    let bound = departure_bound();
    let (m64, s64, want) = check_departure::<f64>(kernel_eight::<f64>, bound);
    let (m32, s32, _) = check_departure::<f32>(kernel_eight::<f32>, bound);
    check_gate(Closure::sample);
    eprintln!(
        "closure_departure: the figure-eight's shape period {want:.1} steps; closure_min {m64:.3e} at step {s64} \
         (f64), {m32:.3e} at step {s32} (f32); bound {bound:.3e}; δ_dep {:e}",
        delta_dep::<f64>()
    );
}

negative_control!(
    closure_departure,
    "a closure with no departure gate takes a sample before departure as its minimum",
    expected = "departed or set the minimum",
    {
        check_gate(|c, n, prev, n_0, step, _| c.sample(n, prev, n_0, step, 0.0));
    }
);

/// The rule that took the first departed sample as the minimum, whatever followed: the control of every test of the
/// turn.
#[cfg(feature = "controls")]
fn minimum_at_departure(
    c: Closure<f64>,
    n: [f64; 3],
    _prev: [f64; 3],
    n_0: [f64; 3],
    step: u32,
    delta: f64,
) -> Closure<f64> {
    let d2 = chord2(n, n_0);
    let departed = c.departed || d2 > delta * delta;
    if departed && (!c.departed || d2 < c.min * c.min) {
        Closure {
            min: Float::sqrt(d2),
            step,
            departed,
        }
    } else {
        Closure { departed, ..c }
    }
}

/// A series that rises past `δ_dep` (0.025), peaks and falls to a known minimum, then rises and falls again to a
/// larger chord: the minimum is the series' least chord after the turn, taken at its own step, not the departed
/// chord's `0.03` (about `δ_dep`). Returns the registers after the last sample.
fn check_turn(sample: Sample64) -> Closure<f64> {
    let delta = delta_dep::<f64>();
    let ds = [1e-6, 0.01, 0.03, 0.4, 0.9, 0.7, 0.2, 0.3, 0.05, 0.15];
    let n_0 = at_chord(0.0);
    let want = Float::sqrt(chord2(at_chord(0.05), n_0));
    let c = run_chords(sample, &ds, delta)[ds.len() - 1];
    assert_eq!(
        (c.min, c.step, c.departed),
        (want, 9, true),
        "the minimum after the turn is not the series' least chord after it, 0.05 at step 9"
    );
    c
}

#[test]
fn closure_turn() {
    check_turn(Closure::sample);
}

negative_control!(
    closure_turn,
    "a closure that takes the first departed sample as its minimum gives about δ_dep, not the series' minimum",
    expected = "the minimum after the turn",
    {
        check_turn(minimum_at_departure);
    }
);

/// A chord that departs and never falls, rising and then holding (an equal chord is not a fall), keeps the unset
/// registers: the departed bit set, `closure_step` 0, the stored minimum `+∞`.
fn check_no_turn(sample: Sample64) {
    let ds = [0.03, 0.1, 0.5, 1.0, 1.5, 1.5];
    let c = run_chords(sample, &ds, delta_dep::<f64>())[ds.len() - 1];
    assert!(
        c.departed && c.step == 0 && c.stored_min() == f64::INFINITY && !c.turned(),
        "a chord that departs and never falls took a minimum: {c:?}"
    );
}

#[test]
fn closure_no_turn() {
    check_no_turn(Closure::sample);
}

negative_control!(
    closure_no_turn,
    "a closure that takes the first departed sample as its minimum takes one for a series that never falls",
    expected = "took a minimum",
    {
        check_no_turn(minimum_at_departure);
    }
);

/// The figure-eight's march to `horizon`, dispatched as the calls ending at `splits` then one to the horizon, with
/// `between` applied to the stored state each call hands the next.
fn eight_split_with<R: Prec>(
    ic: &Ic<R>,
    horizon: u32,
    splits: &[u32],
    between: fn(&mut SimStateBaseOf<R>),
) -> SimStateBaseOf<R> {
    let mut s = march_detecting::<Kdk, R>(
        ic,
        &crate::march_support::grid::<Kdk, _>(&uniforms(EIGHT_DT, 0)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    let mut at = 0;
    for &end in splits.iter().chain([horizon].iter()) {
        let mut cadence = WrapperCadence::new(&ic.m, &s.r, &s.p);
        s = crate::march_support::resumed_with::<Kdk, R, _>(
            ic,
            &uniforms(EIGHT_DT, horizon),
            &mut cadence,
            &s,
            end - at,
        );
        at = end;
        if at < horizon {
            between(&mut s);
        }
    }
    s
}

/// The figure-eight resumed from what it stored: `march_from` reloads the closure registers and the departed
/// bit from the stored state, as a march split into dispatches does.
fn eight_split<R: Prec>(ic: &Ic<R>, horizon: u32, splits: &[u32]) -> SimStateBaseOf<R> {
    eight_split_with(ic, horizon, splits, |_| {})
}

/// A resume that forgets the closure registers: the minimum and its step reset between dispatches.
#[cfg(feature = "controls")]
fn forgetful_eight_split<R: Prec>(ic: &Ic<R>, horizon: u32, splits: &[u32]) -> SimStateBaseOf<R> {
    eight_split_with(ic, horizon, splits, |s| {
        s.closure_min = Float::infinity();
        s.closure_step = 0;
    })
}

/// The figure-eight marched past its first return in one call and in calls resumed on the departure step, between it
/// and the turn, either side of the turn, and just past the return, each against `k ∈ {2, 3}` calls: the registers,
/// the departed bit and the state are bit-identical at the horizon.
fn check_resume<R: Prec>(split: Split<R>) {
    let ic = eight::<R>();
    let horizon = (0.6 * eight_period() / EIGHT_DT) as u32;
    let path = prefixes(&ic, EIGHT_DT, horizon);
    let n_0 = shape(ic.r, ic.m);
    let d2: Vec<R> = path.iter().map(|s| chord2(shape(s.r, ic.m), n_0)).collect();
    let (departure, turn) = turn_step(&d2, delta_dep::<R>()).expect("the figure-eight turns");
    assert!(
        turn > departure + 2,
        "the figure-eight turns on the step after departure: no step between them"
    );
    let one = split(&ic, horizon, &[]);
    let back = one.closure_step as u32;
    assert!(
        back > turn + 10 && back + 10 < horizon,
        "the first return {back} is not between the turn {turn} and the horizon {horizon}"
    );
    let foci = [
        departure,
        (departure + turn) / 2,
        turn - 1,
        turn,
        turn + 1,
        back + 5,
    ];
    for focus in foci {
        for k in [2u32, 3] {
            let at = splits(k, focus, horizon);
            let many = split(&ic, horizon, &at);
            assert_eq!(
                (
                    bits(many.closure_min),
                    many.closure_step,
                    sd_departed(many.packed_a)
                ),
                (
                    bits(one.closure_min),
                    one.closure_step,
                    sd_departed(one.packed_a)
                ),
                "split {k} ways at {at:?} (departure {departure}, turn {turn}, return {back}): the closure \
                 registers differ from one call's"
            );
            assert_eq!(
                (many.r.map(|v| v.map(bits)), many.p.map(|v| v.map(bits))),
                (one.r.map(|v| v.map(bits)), one.p.map(|v| v.map(bits))),
                "split {k} ways at {at:?}: the state differs from one call's"
            );
        }
    }
}

#[test]
fn closure_resume_split() {
    check_resume::<f64>(eight_split::<f64>);
    check_resume::<f32>(eight_split::<f32>);
}

negative_control!(
    closure_resume_split,
    "a resume that forgets the closure minimum disagrees with one call after the first return",
    expected = "the closure registers differ",
    {
        check_resume::<f64>(forgetful_eight_split::<f64>);
    }
);

/// A non-finite chord (the shape point broke) is no sample: before departure it neither departs nor sets the
/// minimum, and the stored minimum stays `+∞`; after the turn it moves neither the minimum nor its step; and it is no
/// previous chord to turn from.
fn check_non_finite(sample: Sample64) {
    let n_0 = at_chord(0.0);
    let far = sample(
        Closure::fresh(),
        [0.0, f64::INFINITY, 1.0],
        n_0,
        n_0,
        1,
        0.5,
    );
    assert!(
        far == Closure::fresh() && far.stored_min() == f64::INFINITY,
        "a non-finite chord departed or set the minimum: {far:?}"
    );
    let c = run_chords(sample, &[0.75, 0.5], 0.5)[1];
    assert_eq!(
        (c.step, c.stored_min()),
        (2, 0.5),
        "the series did not turn"
    );
    let broke = sample(c, [0.0, f64::NAN, 1.0], at_chord(0.5), n_0, 3, 0.5);
    assert_eq!(
        (broke.step, broke.departed, broke.stored_min()),
        (2, true, 0.5),
        "a non-finite chord after the turn moved the minimum"
    );
    let departed = run_chords(sample, &[0.75], 0.5)[0];
    let none = sample(departed, at_chord(0.25), [0.0, f64::NAN, 1.0], n_0, 2, 0.5);
    assert_eq!(
        (none.step, none.departed),
        (0, true),
        "a non-finite previous chord was a chord to turn from"
    );
}

#[test]
fn closure_non_finite_chord() {
    check_non_finite(Closure::sample);
}

negative_control!(
    closure_non_finite_chord,
    "a closure that takes a non-finite chord as a departure and its minimum",
    expected = "a non-finite chord departed or set the minimum",
    {
        check_non_finite(|c, n, prev, n_0, step, dd| {
            if n.iter().all(|x| x.is_finite()) {
                c.sample(n, prev, n_0, step, dd)
            } else {
                Closure {
                    min: f64::INFINITY,
                    step,
                    departed: true,
                }
            }
        });
    }
);

// ── theta_unwrap_real_orbit ─────────────────────────────────────────────────────────────────────────────────────────

/// The rotation added to the figure-eight, `ω`: each body's momentum gains `mᵢ·ω ẑ × rᵢ`, so `L_z` becomes `ω·I = ω`
/// in the canonical frame (`I = 1`), the figure-eight's own `L_z` being 0 to its published digits. At `ω = 0.02` the
/// orbit stays bound and circulating over two periods (0.05 breaks it up within half a period, measured).
const OMEGA: f64 = 0.02;

/// The fixture's `|L_z|` exceeds this, so "`L_z` opposite" is not vacuous.
const LZ_BOUND: f64 = 0.01;

/// The real orbit's horizon, in periods: the shape curve turns twice a period, so `orbit_count` reaches 2.
const ORBIT_PERIODS: f64 = 1.3;

/// The figure-eight with the rotation [`OMEGA`] added, at `R`, or its mirror (`y → −y` on every position and
/// momentum), or a positions-only mirror.
fn rotating<R: Prec>(mirror: Mirror) -> Ic<R> {
    let ic = figure_eight().ic;
    let p = [0, 1, 2].map(|i| {
        let [x, y] = ic.r[i];
        [
            ic.p[i][0] - ic.m[i] * OMEGA * y,
            ic.p[i][1] + ic.m[i] * OMEGA * x,
        ]
    });
    let ic = Ic { p, ..ic };
    let flip = |v: [f64; 2]| [v[0], -v[1]];
    let ic = match mirror {
        Mirror::None => ic,
        Mirror::Full => Ic {
            r: ic.r.map(flip),
            p: ic.p.map(flip),
            ..ic
        },
        Mirror::PositionsOnly => Ic {
            r: ic.r.map(flip),
            ..ic
        },
    };
    Ic {
        m: ic.m.map(real),
        r: ic.r.map(|v| v.map(real)),
        p: ic.p.map(|v| v.map(real)),
    }
}

#[derive(Clone, Copy, Debug)]
enum Mirror {
    None,
    Full,
    #[cfg_attr(not(feature = "controls"), allow(dead_code))] // the positions-only control's mirror
    PositionsOnly,
}

/// `L_z = Σ (xᵢ p_yᵢ − yᵢ p_xᵢ)` of a state, in a fixed order: each term's sign flips exactly under the mirror.
fn lz<R: Prec>(r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> R {
    let term = |i: usize| r[i][0] * p[i][1] - r[i][1] * p[i][0];
    term(0) + term(1) + term(2)
}

/// One sampled step of a run: `θ̃` as stored, the shape point and `L_z`.
#[derive(Clone, Copy, Debug)]
struct Sample<R> {
    theta: R,
    n: [R; 3],
    lz: R,
}

/// The run of `ic` sampled after every step `0 … steps`, each step a resumed call of one step.
fn sampled<R: Prec>(ic: &Ic<R>, dt: f64, steps: u32) -> Vec<Sample<R>> {
    let mut s = march_detecting::<Kdk, R>(
        ic,
        &crate::march_support::grid::<Kdk, _>(&uniforms(dt, 0)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    let mut out = Vec::with_capacity(steps as usize + 1);
    for _ in 0..=steps {
        out.push(Sample {
            theta: s.theta,
            n: shape(s.r, ic.m),
            lz: lz(&s.r, &s.p),
        });
        let mut cadence = WrapperCadence::new(&ic.m, &s.r, &s.p);
        s = crate::march_support::resumed_with::<Kdk, R, _>(
            ic,
            &uniforms(dt, steps),
            &mut cadence,
            &s,
            1,
        );
    }
    out
}

/// The hand count along a path of shape points, with no `atan2`: the net signed crossings of the half-meridian
/// through the equatorial direction `b` (the half on `b`'s side, `n·b > 0`), `+1` where `n·(ẑ × b)` goes from negative
/// to non-negative (travel toward increasing longitude), `−1` the other way. Steps from `from` on.
fn crossings(path: &[[f64; 3]], b: [f64; 3], from: usize) -> i64 {
    let side = |n: [f64; 3]| -b[1] * n[0] + b[0] * n[1];
    let ahead = |n: [f64; 3]| b[0] * n[0] + b[1] * n[1] > 0.0;
    let mut net = 0;
    for k in from.max(1)..path.len() {
        let (a, n) = (path[k - 1], path[k]);
        if !(ahead(a) && ahead(n)) {
            continue;
        }
        let (sa, sn) = (side(a), side(n));
        if sa < 0.0 && sn >= 0.0 {
            net += 1;
        } else if sa >= 0.0 && sn < 0.0 {
            net -= 1;
        }
    }
    net
}

/// Derives `retrograde` from a sample: the read side's, from `θ̃`, or a control's.
type Retro<R> = fn(&Sample<R>) -> bool;

fn retro_theta<R: Prec>(s: &Sample<R>) -> bool {
    let t: f64 = s.theta.into();
    retrograde(t as f32)
}

/// Checks dd_integrator §5 test 8 on the run `x` and its mirror's run `y`, of masses `m`, `retro` the `retrograde`
/// derivation, in this order: the mirror arm at every step (`L_z` bitwise opposite, `θ̃` bitwise identical, `retrograde`
/// identical); no 2π jumps; `orbit_count` against the hand count on the half-meridian through `n(0)`; `retrograde`
/// against the hand-counted direction from the three binary-collision half-meridians. Returns `(orbit_count, the
/// signed hand count over the collision half-meridians)`.
fn check_orbit<R: Prec>(
    x: &[Sample<R>],
    y: &[Sample<R>],
    m: [R; 3],
    retro: Retro<R>,
) -> (u32, i64) {
    assert!(
        w(x[0].lz).abs() > LZ_BOUND,
        "the fixture's |L_z| {:e} is within the stated bound {LZ_BOUND}",
        w(x[0].lz)
    );
    for (k, (a, b)) in x.iter().zip(y).enumerate() {
        assert_eq!(
            bits(b.lz),
            bits(-a.lz),
            "step {k}: the mirror's L_z is not the run's, negated"
        );
        assert_eq!(
            bits(b.theta),
            bits(a.theta),
            "step {k}: the mirror's θ̃ is not the run's"
        );
        assert_eq!(
            retro(b),
            retro(a),
            "step {k}: retrograde differs across the mirror pair"
        );
    }
    for k in 1..x.len() {
        let jump = (w(x[k].theta) - w(x[k - 1].theta)).abs();
        assert!(jump < PI / 4.0, "step {k}: θ̃ jumps by {jump}");
    }
    let path: Vec<[f64; 3]> = x.iter().map(|s| s.n.map(w)).collect();
    let n0 = path[0];
    let rho0 = n0[0].hypot(n0[1]);
    let start = [n0[0] / rho0, n0[1] / rho0, 0.0];
    let turns = crossings(&path, start, 2);
    let last = x[x.len() - 1];
    let count = orbit_count(w(last.theta) as f32);
    assert_eq!(
        <i64 as From<_>>::from(count),
        turns.abs(),
        "orbit_count {count} is not the hand count {turns} of turns past n(0)'s half-meridian"
    );
    let bc: [[f64; 3]; 3] = landmarks(m).bc.map(|b| b.map(w));
    let signed: i64 = bc.iter().map(|&b| crossings(&path, b, 1)).sum();
    assert!(
        signed.abs() >= 3,
        "the orbit does not circulate: {signed} net crossings, by meridian {:?}; θ̃ at the end {:e}, orbit_count {count}",
        bc.map(|b| crossings(&path, b, 1)),
        w(last.theta)
    );
    assert_eq!(
        retro(&last),
        signed < 0,
        "retrograde {} does not match the hand-counted direction of travel ({signed} net crossings of the \
         binary-collision half-meridians)",
        retro(&last)
    );
    (count, signed)
}

/// The near-pole arcs reported against `r_pole`: the largest step's chord on the sphere among the steps within
/// `3·r_pole` of the pole, and the least polar radius reached; `None` for the arc where no step comes that near.
fn near_pole_arcs<R: Prec>(path: &[[R; 3]]) -> (Option<f64>, f64) {
    let pole: f64 = r_pole::<f64>();
    let mut worst: Option<f64> = None;
    let mut least = f64::INFINITY;
    for k in 1..path.len() {
        let (a, b) = (path[k - 1].map(w), path[k].map(w));
        let rho = |n: [f64; 3]| n[0].hypot(n[1]);
        least = least.min(rho(b));
        if rho(a).min(rho(b)) < 3.0 * pole {
            let arc =
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            worst = Some(worst.map_or(arc, |w: f64| w.max(arc)));
        }
    }
    (worst, least)
}

/// The figure-eight run and its mirror at `R`, `ORBIT_PERIODS` periods; the second run's mirror as given.
fn orbit_pair<R: Prec>(mirror: Mirror) -> (Vec<Sample<R>>, Vec<Sample<R>>, [R; 3]) {
    let steps = (ORBIT_PERIODS * eight_period() / EIGHT_DT) as u32;
    let x = rotating::<R>(Mirror::None);
    let y = rotating::<R>(mirror);
    (
        sampled(&x, EIGHT_DT, steps),
        sampled(&y, EIGHT_DT, steps),
        x.m,
    )
}

#[test]
fn theta_unwrap_real_orbit() {
    let (x, y, m) = orbit_pair::<f64>(Mirror::Full);
    let (c64, h64) = check_orbit(&x, &y, m, retro_theta::<f64>);
    let (x32, y32, m32) = orbit_pair::<f32>(Mirror::Full);
    let (c32, h32) = check_orbit(&x32, &y32, m32, retro_theta::<f32>);
    let (arc8, rho8) = near_pole_arcs(&x.iter().map(|s| s.n).collect::<Vec<_>>());
    let pass = passage::<f64>();
    let pass_path: Vec<[f64; 3]> = prefixes(&pass, PASSAGE_DT, PASSAGE_STEPS)
        .iter()
        .map(|s| shape(s.r, pass.m))
        .collect();
    let (arcp, rhop) = near_pole_arcs(&pass_path);
    let pole = r_pole::<f64>();
    eprintln!(
        "theta_unwrap_real_orbit: L_z {:.3e} (bound {LZ_BOUND}); orbit_count {c64} (f64), {c32} (f32); signed hand \
         count over the collision half-meridians {h64} (f64), {h32} (f32); θ̃ end {:.6} (f64)",
        x[0].lz,
        x[x.len() - 1].theta
    );
    eprintln!(
        "R-433 near-pole arcs (steps within 3·r_pole of the pole), against π·r_pole = {:.4e} and (π/2)·r_pole = \
         {:.4e}: the rotating figure-eight, least polar radius {rho8:.4e}, largest arc {arc8:?}; the pole passage \
         (dt {PASSAGE_DT}), least polar radius {rhop:.4e}, largest arc {arcp:?}",
        PI * pole,
        PI / 2.0 * pole
    );
}

/// `θ̃` re-stepped over a run's shape points, each point transformed by `f` first: the pole-hold step on
/// other coordinates.
#[cfg(feature = "controls")]
fn restepped(run: &[Sample<f64>], f: fn([f64; 3]) -> [f64; 3]) -> Vec<Sample<f64>> {
    let pole = r_pole::<f64>();
    let mut theta = kernel::shape::Theta::start();
    let mut out = vec![Sample {
        theta: 0.0,
        ..run[0]
    }];
    for k in 1..run.len() {
        theta = kernel::shape::theta_step(theta, f(run[k - 1].n), f(run[k].n), pole);
        out.push(Sample {
            theta: theta.theta,
            ..run[k]
        });
    }
    out
}

negative_control!(
    theta_unwrap_real_orbit,
    "θ̃'s sense reversed (u and v swapped) passes orbit_count and the mirror arm and fails the direction check",
    expected = "does not match the hand-counted direction",
    {
        let (x, y, m) = orbit_pair::<f64>(Mirror::Full);
        let swap = |n: [f64; 3]| [n[1], n[0], n[2]];
        check_orbit(&restepped(&x, swap), &restepped(&y, swap), m, retro_theta::<f64>);
    }
);

negative_control!(
    theta_unwrap_real_orbit_lz_retrograde,
    "retrograde computed from sign(L_z) differs across the mirror pair",
    expected = "retrograde differs across the mirror pair",
    {
        let (x, y, m) = orbit_pair::<f64>(Mirror::Full);
        check_orbit(&x, &y, m, |s: &Sample<f64>| s.lz < 0.0);
    }
);

negative_control!(
    theta_unwrap_real_orbit_theta_from_w,
    "θ̃ read from w, the longitude atan2(w, u), is not identical across the mirror pair",
    expected = "the mirror's θ̃ is not the run's",
    {
        let (x, y, m) = orbit_pair::<f64>(Mirror::Full);
        let from_w = |n: [f64; 3]| [n[0], n[2], n[1]];
        check_orbit(
            &restepped(&x, from_w),
            &restepped(&y, from_w),
            m,
            retro_theta::<f64>,
        );
    }
);

negative_control!(
    theta_unwrap_real_orbit_positions_only,
    "a positions-only mirror, the momenta's y-components nonzero, does not negate L_z",
    expected = "the mirror's L_z is not the run's, negated",
    {
        let ic = rotating::<f64>(Mirror::None);
        assert!(
            ic.p.iter().any(|v| v[1] != 0.0),
            "the fixture's momenta have no y-component"
        );
        let (x, y, m) = orbit_pair::<f64>(Mirror::PositionsOnly);
        check_orbit(&x, &y, m, retro_theta::<f64>);
    }
);

/// `Readout` is the march's own: a fresh one at the IC is the stored zero state.
#[test]
fn theta_hold_readout_fresh() {
    let ic = passage::<f64>();
    let r = Readout::fresh(ic.r, ic.m);
    let s = march_detecting::<Kdk, f64>(
        &ic,
        &crate::march_support::grid::<Kdk, _>(&uniforms(PASSAGE_DT, 0)),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    let stored = r.store(SimStateBaseOf::default());
    assert_eq!(
        (
            stored.theta.to_bits(),
            stored._reserved,
            stored.closure_min,
            stored.closure_step
        ),
        (
            s.theta.to_bits(),
            s._reserved,
            s.closure_min,
            s.closure_step
        ),
        "a fresh readout's store is not the zero-step march's"
    );
    assert_eq!(s._reserved, 0xFFFF, "a fresh sample's _reserved");
    assert!(
        s.closure_min.is_infinite() && !sd_departed(s.packed_a),
        "a fresh sample's closure"
    );
}

negative_control!(
    theta_hold_readout_fresh,
    "a readout stored with a code is not the fresh march's",
    expected = "a fresh readout's store is not the zero-step march's",
    {
        let ic = passage::<f64>();
        let mut r = Readout::fresh(ic.r, ic.m);
        r.code = 0;
        let s = march_detecting::<Kdk, f64>(
            &ic,
            &crate::march_support::grid::<Kdk, _>(&uniforms(PASSAGE_DT, 0)),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        let stored = r.store(SimStateBaseOf::default());
        assert_eq!(
            (
                stored.theta.to_bits(),
                stored._reserved,
                stored.closure_min,
                stored.closure_step
            ),
            (
                s.theta.to_bits(),
                s._reserved,
                s.closure_min,
                s.closure_step
            ),
            "a fresh readout's store is not the zero-step march's"
        );
    }
);

/// The shape point, `θ̃` and the closure registers, written from the requirements and their sources,
/// not from the implementation:
/// - The shape identities (dd_integrator §3.7, §5 test 9): the live shape point `n = (u, v, w)/I` from mass-weighted
///   Jacobi coordinates. A reference written here from §3.7's formula, checked against §3.7's own landmark table
///   (`b̂₀₁ = (−1, 0, 0)`, `b̂₁₂ = (½, √3/2, 0)`, `b̂₂₀ = (½, −√3/2, 0)`, `L⁺` the anticlockwise equilateral at `w = +1`);
///   `‖n‖ = 1`, equilateral `w = ±1`, collinear `w = 0`; the kernel's `shape` against the reference and against the IC
///   Inspector's `shapePoint` on its two checked-in fixtures (5,000 + 500 ICs) after the mirror fold, to f64 round-off,
///   the register's `shape_vec_js_tol` (`shape_*`).
/// - Positions only: the shape helper and the readout's per-step entry take positions and masses, never momenta: a
///   compile-time signature check (`shape_takes_no_momenta`).
/// - The code (payload §2 `_reserved`): every code round-trips, decode lies in (−π, π), the encode's error is
///   at most `π/65535 + 4·ulp_Real(2π)` over every code's midpoints and the edge longitudes and never yields 0xFFFF; a
///   truncating encode fails the bound and an encode without the `N → 0` wrap yields the sentinel
///   (`theta_ref_code_*`).
/// - The hold's lifecycle (dd_integrator §3.7; payload §2): the hold's lifecycle on hand-built
///   points: fresh 0xFFFF, entry writes the code of the last longitude outside, inside holds, exit adds
///   `wrap(exit − decode(code))` and writes 0xFFFF, exactly ±π adds +π, an IC inside adds nothing at its first exit;
///   "inside" decided from the current state alone, agreeing with `√(n_u² + n_v²) < r_pole` written here and invariant
///   under any power-of-two scale of the configuration (a branch input, so built only from operations every IEEE
///   backend rounds alike, with no subnormal intermediate); and on a real march through the disc, outside always
///   0xFFFF and descriptor bits 10–14 `I_max`'s level, never decreasing, bit 15 the departed bit's
///   (`theta_hold_*`).
/// - The split: a march through the disc, and one from an IC inside it, at f32 and f64, as one call and as
///   k ∈ {2, 3, 7} resumed calls split on the entry step, strictly inside and on the exit step, each resume from the
///   stored `SimState` with `packed_a` put through the generated unpack and pack: `θ̃`'s bits, `_reserved` and the
///   closure registers identical; a control holding the reference unquantised within a dispatch fails
///   (`theta_resume_split_*`).
/// - The closure registers (payload § "Why closure is here"; dd_validation_orbits §6): on the
///   figure-eight (Chenciner & Montgomery's published IC and period, dd_integrator §5 test 2) the stored registers after
///   every step equal the offline minimum of `|n̂(t) − n̂(0)|` over the stored shape path from the first sample that
///   exceeds `δ_dep`, and the argmin step; the return is at the period the orbit's symmetry predicts (`T/2` from the
///   Euler configuration the published IC starts in, `T` from a generic phase); synthetic paths whose closest approach
///   is before departure ignore it, and a chord of exactly `δ_dep` does not depart (`closure_*`).
/// - `θ̃` on a real orbit (dd_integrator §5 test 8): a rotating figure-eight; `θ̃` against a hand count of the signed
///   crossings of the three binary-collision half-meridians, with no `atan2`; `orbit_count` against that count at a
///   step where it is unambiguous; the mirror run's `θ̃` and `retrograde` bitwise equal and `L_z` bitwise opposite at every
///   step, `|L_z| > 0.01`; controls: `θ̃` with its sense reversed fails the direction only, `retrograde` from `L_z`,
///   `θ̃` from `w`, and a positions-only mirror each fail (`theta_unwrap_*`).
///
/// Each test has its registered negative control.
mod shape_point_registers {
    #![allow(non_snake_case)]

    use kernel::detect::collision::CollisionRadius;

    use kernel::driver::march::march_detecting;
    use std::f64::consts::{PI, TAU};

    use kernel::decode::Ic;
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::closure::Closure;
    use kernel::driver::march::{WrapperReal, WrapperUniforms};
    use kernel::driver::shape::{
        decode, delta_dep, encode, r_pole, theta_hold, Readout, ReadoutReal, NO_REFERENCE,
    };
    use kernel::driver::substep::NsubThresholds;
    use kernel::driver::welford::chord2;
    use kernel::generated::constants::{THETA_REF_NONE, THETA_REF_STEPS};
    use kernel::generated::nsub_thresholds::NSUB_TABLE_ROWS;
    use kernel::occupant::kdk::Kdk;
    use kernel::payload::roundtrip::PackedA;
    use kernel::payload::{
        orbit_count, pack_packed_a, retrograde, sd_departed, set_departed, tm_t_end_step,
        DminCounters, SimStateBaseOf,
    };
    use kernel::shape::{config_in_disc, longitude, shape};
    use spirv_std::glam::UVec4;
    use spirv_std::num_traits::NumCast;
    use validation::{negative_control, SHAPE_VEC_JS_TOL};

    // ── shared ───────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The precisions the readout runs at, each widened exactly to f64 for the checks.
    trait Prec: WrapperReal + ReadoutReal + Into<f64> + std::fmt::Debug {}

    impl<R: WrapperReal + ReadoutReal + Into<f64> + std::fmt::Debug> Prec for R {}

    fn real<R: Prec>(x: f64) -> R {
        <R as NumCast>::from(x).expect("a finite f64")
    }

    fn wide<R: Prec>(x: R) -> f64 {
        x.into()
    }

    fn bits<R: Prec>(x: R) -> u64 {
        wide(x).to_bits()
    }

    fn eps<R: Prec>() -> f64 {
        wide(R::epsilon())
    }

    /// A sim key with `N_sub = 1` throughout (every threshold 0).
    fn uniforms<R: Prec>(dt: f64, horizon: u32) -> WrapperUniforms<R> {
        WrapperUniforms {
            dt_macro: real(dt),
            horizon_steps: horizon,
            n_max: 1,
            thresholds: NsubThresholds {
                rows: [UVec4::splat(0f32.to_bits()); NSUB_TABLE_ROWS],
            },
        }
    }

    /// `s` as stored and read back: `packed_a` through the generated unpack and pack (payload §6), which must give the
    /// same word.
    fn stored<R: Prec>(s: SimStateBaseOf<R>) -> SimStateBaseOf<R> {
        let f = PackedA::unpack(s.packed_a);
        let w = pack_packed_a(
            f.state,
            f.detail,
            f.saturated,
            f.dmin_pair,
            f.last_symbol,
            f.i_max,
            f.departed,
            f.d_min,
            &DminCounters::new(),
        );
        assert_eq!(
            w, s.packed_a,
            "packed_a does not survive the generated unpack and pack"
        );
        SimStateBaseOf { packed_a: w, ..s }
    }

    /// `steps` more macro-steps of `ic`'s march from the stored `s`, under a horizon `horizon`.
    fn resume<R: Prec>(
        ic: &Ic<R>,
        dt: f64,
        horizon: u32,
        s: &SimStateBaseOf<R>,
        steps: u32,
    ) -> SimStateBaseOf<R> {
        let s = stored(*s);
        let mut cadence = WrapperCadence::new(&ic.m, &s.r, &s.p);
        crate::march_support::resumed_with::<Kdk, R, _>(
            ic,
            &uniforms(dt, horizon),
            &mut cadence,
            &s,
            steps,
        )
    }

    /// The stored `SimState` after every macro-step `0 … steps` of `ic`, each a resumed call of one step.
    fn path<R: Prec>(ic: &Ic<R>, dt: f64, steps: u32) -> Vec<SimStateBaseOf<R>> {
        let mut s = march_detecting::<Kdk, R>(
            ic,
            &crate::march_support::grid::<Kdk, _>(&uniforms(dt, 0)),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        let mut out = vec![s];
        for k in 1..=steps {
            s = resume(ic, dt, steps, &s, 1);
            assert_eq!(
                tm_t_end_step(s.times),
                k,
                "a one-step resume did not end at step {k}"
            );
            out.push(s);
        }
        out
    }

    /// `|a − b|` on the circle, in `[0, π]`.
    fn circle(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(TAU);
        d.min(TAU - d)
    }

    /// The longitude wrap, written from its definition: into (−π, π], exactly ±π giving +π.
    fn wrap64(d: f64) -> f64 {
        let mut d = d;
        while d > PI {
            d -= TAU;
        }
        while d <= -PI {
            d += TAU;
        }
        d
    }

    /// `ulp_Real(2π)`: 2π is in [4, 8), so its ulp is 4ε.
    fn ulp_tau<R: Prec>() -> f64 {
        4.0 * eps::<R>()
    }

    // ── the shape reference, from dd_integrator §3.7 ─────────────────────────────────────────────────────────────────

    /// §3.7's map at f64: `ρ = r₁ − r₀`, `λ = r₂ − (m₀r₀ + m₁r₁)/(m₀ + m₁)`, mass-weighted by `√μ₁`, `√μ₂`, `μ₁ = m₀m₁/(m₀ +
    /// m₁)`, `μ₂ = (m₀ + m₁)m₂/M`; `u = ‖ρ̃‖² − ‖λ̃‖²`, `v = 2ρ̃·λ̃`, `w = 2ρ̃∧λ̃`, over `I = ‖ρ̃‖² + ‖λ̃‖²`.
    fn shape_ref(r: [[f64; 2]; 3], m: [f64; 3]) -> [f64; 3] {
        let m01 = m[0] + m[1];
        let mu1 = m[0] * m[1] / m01;
        let mu2 = m01 * m[2] / (m01 + m[2]);
        let c = [
            (m[0] * r[0][0] + m[1] * r[1][0]) / m01,
            (m[0] * r[0][1] + m[1] * r[1][1]) / m01,
        ];
        let rt = [
            mu1.sqrt() * (r[1][0] - r[0][0]),
            mu1.sqrt() * (r[1][1] - r[0][1]),
        ];
        let lt = [mu2.sqrt() * (r[2][0] - c[0]), mu2.sqrt() * (r[2][1] - c[1])];
        let rr = rt[0] * rt[0] + rt[1] * rt[1];
        let ll = lt[0] * lt[0] + lt[1] * lt[1];
        let i = rr + ll;
        [
            (rr - ll) / i,
            2.0 * (rt[0] * lt[0] + rt[1] * lt[1]) / i,
            2.0 * (rt[0] * lt[1] - rt[1] * lt[0]) / i,
        ]
    }

    /// §3.7's equal-mass binary-collision directions `b̂₀₁, b̂₁₂, b̂₂₀`, from its table.
    fn collisions() -> [[f64; 3]; 3] {
        let h = 3f64.sqrt() / 2.0;
        [[-1.0, 0.0, 0.0], [0.5, h, 0.0], [0.5, -h, 0.0]]
    }

    fn max_diff(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).fold(0.0f64, |w, i| w.max((a[i] - b[i]).abs()))
    }

    /// A seeded uniform stream (SplitMix64), so every draw is reproducible.
    struct Draw(u64);

    impl Draw {
        fn unit(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }

        fn on(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.unit()
        }

        /// A random configuration and masses on the simplex (`M = 1`, the sim's masses, which the map's `μ_λ = m₂M₀₁`
        /// assumes), its bodies at least 0.05 apart (the identities' regime, away from the collisions where the map's
        /// conditioning, not its round-off, would set the error).
        fn config(&mut self) -> ([[f64; 2]; 3], [f64; 3]) {
            loop {
                let r = [0; 3].map(|_| [self.on(-1.0, 1.0), self.on(-1.0, 1.0)]);
                let m = [0; 3].map(|_| self.on(0.05, 1.0));
                let total = m[0] + m[1] + m[2];
                let m = m.map(|x| x / total);
                let apart =
                    |i: usize, j: usize| (r[i][0] - r[j][0]).hypot(r[i][1] - r[j][1]) >= 0.05;
                if apart(0, 1) && apart(1, 2) && apart(2, 0) {
                    return (r, m);
                }
            }
        }
    }

    /// `r` rotated by `a`, scaled by `k` and moved by `t`.
    fn moved(r: [[f64; 2]; 3], a: f64, k: f64, t: [f64; 2]) -> [[f64; 2]; 3] {
        let (s, c) = a.sin_cos();
        r.map(|[x, y]| [k * (c * x - s * y) + t[0], k * (s * x + c * y) + t[1]])
    }

    // ── The shape identities and the inspector ───────────────────────────────────────────────────────────────────────

    /// A shape map under test at f64: the kernel's, or a control's.
    type Map = fn([[f64; 2]; 3], [f64; 3]) -> [f64; 3];

    fn kernel_shape(r: [[f64; 2]; 3], m: [f64; 3]) -> [f64; 3] {
        shape(r, m)
    }

    /// The reference against §3.7's landmarks: each pair's collision at its `b̂` (with that pair coincident, the third body
    /// anywhere, equal masses); the anticlockwise equilateral 0 → 1 → 2 at `L⁺ = (0, 0, 1)`, the clockwise one at `L⁻`.
    fn check_landmarks(map: Map, tol: f64) {
        let m = [1.0 / 3.0; 3];
        let b = collisions();
        let pairs = [(0, 1, 2), (1, 2, 0), (2, 0, 1)];
        for (k, &(i, j, o)) in pairs.iter().enumerate() {
            let mut r = [[0.0; 2]; 3];
            r[i] = [0.3, -0.2];
            r[j] = [0.3, -0.2];
            r[o] = [-0.7, 0.9];
            for a in [0.0, 1.1, -2.5] {
                let n = map(moved(r, a, 1.7, [0.2, -0.4]), m);
                assert!(
                    max_diff(n, b[k]) <= tol,
                    "pair {i}{j}'s collision at {n:?}, not §3.7's {:?} (landmark)",
                    b[k]
                );
            }
        }
        let tri = [90.0f64, 210.0, 330.0].map(|d| [d.to_radians().cos(), d.to_radians().sin()]);
        for a in [0.0, 0.4, 3.0] {
            let n = map(moved(tri, a, 0.6, [1.0, 2.0]), m);
            assert!(
                max_diff(n, [0.0, 0.0, 1.0]) <= tol,
                "the anticlockwise equilateral at {n:?}, not L⁺ (landmark)"
            );
            let cw = [tri[0], tri[2], tri[1]];
            let n = map(moved(cw, a, 0.6, [1.0, 2.0]), m);
            assert!(
                max_diff(n, [0.0, 0.0, -1.0]) <= tol,
                "the clockwise equilateral at {n:?}, not L⁻ (landmark)"
            );
        }
    }

    #[test]
    fn shape_reference_has_section_3_7_landmarks() {
        check_landmarks(shape_ref, 8.0 * f64::EPSILON);
    }

    negative_control!(
    shape_reference_has_section_3_7_landmarks,
    "a map with w's sign flipped puts the anticlockwise equilateral at L⁻, so the landmark check must fail",
    expected = "(landmark)",
    check_landmarks(
        |r, m| {
            let n = shape_ref(r, m);
            [n[0], n[1], -n[2]]
        },
        8.0 * f64::EPSILON
    )
);

    /// The identities at the precision `R`, through the kernel's map: on random ICs `‖n‖ = 1`, invariance under rotation,
    /// translation and scale, the mirror `y → −y` keeping `u, v` and negating `w`, and agreement with the reference; on
    /// collinear configurations `w = 0` (exactly, on the x axis); at equal masses the equilateral at `w = ±1`. The tolerance
    /// is `k` ulps of the precision (round-off of the map's few operations).
    fn check_identities<R: Prec>(k: f64) {
        let tol = k * eps::<R>();
        let at = |r: [[f64; 2]; 3], m: [f64; 3]| -> [f64; 3] {
            shape(r.map(|v| v.map(real::<R>)), m.map(real::<R>)).map(wide)
        };
        let mut d = Draw(0x5eed_0311);
        for _ in 0..2000 {
            let (r, m) = d.config();
            let n = at(r, m);
            let norm = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((norm - 1.0).abs() <= tol, "‖n‖ = {norm} at {r:?}, {m:?}");
            // The reference on the inputs as rounded to R, so only the map's own round-off is measured.
            let n_ref = shape_ref(
                r.map(|v| v.map(|x| wide(real::<R>(x)))),
                m.map(|x| wide(real::<R>(x))),
            );
            // The reference at f64 against the kernel at R: R's round-off of the inputs and the map.
            assert!(
                max_diff(n, n_ref) <= tol.max(1e3 * f64::EPSILON),
                "n {n:?} against the reference {n_ref:?} (reference)"
            );
            let mirror = at(r.map(|[x, y]| [x, -y]), m);
            assert!(
                (mirror[0] - n[0]).abs() <= tol
                    && (mirror[1] - n[1]).abs() <= tol
                    && (mirror[2] + n[2]).abs() <= tol,
                "the mirror's n {mirror:?} is not (u, v, −w) of {n:?}"
            );
        }
        // Rotation, translation and power-of-two scale move no shape (in exact arithmetic; in R by round-off).
        for _ in 0..200 {
            let (r, m) = d.config();
            let n = shape_ref(r, m);
            let a = d.on(-PI, PI);
            let shifted = at(moved(r, a, 4.0, [d.on(-2.0, 2.0), d.on(-2.0, 2.0)]), m);
            assert!(
                max_diff(shifted, n) <= tol.max(1e3 * f64::EPSILON) * 4.0,
                "a rigid motion and scale moved n from {n:?} to {shifted:?}"
            );
        }
        for _ in 0..200 {
            let x = [d.on(-1.0, 1.0), d.on(-1.0, 1.0), d.on(-1.0, 1.0)];
            let m = [d.on(0.05, 1.0), d.on(0.05, 1.0), d.on(0.05, 1.0)];
            let total = m[0] + m[1] + m[2];
            let m = m.map(|x| x / total);
            let n = at([[x[0], 0.0], [x[1], 0.0], [x[2], 0.0]], m);
            assert_eq!(
                n[2], 0.0,
                "a collinear configuration on the x axis has w = {}",
                n[2]
            );
            let n = at(
                moved(
                    [[x[0], 0.0], [x[1], 0.0], [x[2], 0.0]],
                    0.7,
                    1.0,
                    [0.1, 0.3],
                ),
                m,
            );
            assert!(
                n[2].abs() <= tol,
                "a rotated collinear configuration has w = {}",
                n[2]
            );
        }
        let tri = [90.0f64, 210.0, 330.0].map(|d| [d.to_radians().cos(), d.to_radians().sin()]);
        for a in [0.0, 1.0, 2.0, -0.3] {
            let n = at(moved(tri, a, 0.9, [0.3, 0.1]), [1.0 / 3.0; 3]);
            assert!(
                (n[2] - 1.0).abs() <= tol,
                "the anticlockwise equilateral has w = {}",
                n[2]
            );
            let n = at(
                moved([tri[0], tri[2], tri[1]], a, 0.9, [0.3, 0.1]),
                [1.0 / 3.0; 3],
            );
            assert!(
                (n[2] + 1.0).abs() <= tol,
                "the clockwise equilateral has w = {}",
                n[2]
            );
        }
    }

    #[test]
    fn shape_identities_f64() {
        check_identities::<f64>(16.0);
        check_landmarks(kernel_shape, 16.0 * f64::EPSILON);
    }

    #[test]
    fn shape_identities_f32() {
        check_identities::<f32>(16.0);
        check_landmarks(kernel_shape_f32, 16.0 * f32::EPSILON as f64);
    }

    /// The kernel's map at f32, its inputs rounded to f32 and its output widened.
    fn kernel_shape_f32(r: [[f64; 2]; 3], m: [f64; 3]) -> [f64; 3] {
        shape(r.map(|v| v.map(|x| x as f32)), m.map(|x| x as f32)).map(|x| x as f64)
    }

    negative_control!(
        shape_identities_f32,
        "the f32 map with w's sign flipped puts the anticlockwise equilateral at L⁻",
        expected = "(landmark)",
        check_landmarks(
            |r, m| {
                let n = kernel_shape_f32(r, m);
                [n[0], n[1], -n[2]]
            },
            16.0 * f32::EPSILON as f64
        )
    );

    negative_control!(
    shape_identities_f64,
    "a kernel map checked against a reference with u and v swapped must fail the reference comparison",
    expected = "(reference)",
    {
        let mut d = Draw(7);
        let (r, m) = d.config();
        let n = shape(r, m);
        let s = shape_ref(r, m);
        let swapped = [s[1], s[0], s[2]];
        assert!(
            max_diff(n, swapped) <= 1e-12,
            "n {n:?} against the reference {swapped:?} (reference)"
        );
    }
);

    /// One IC of an inspector fixture: the raw positions, the masses, and the inspector's canonical `n` (`w ≥ 0`).
    type JsIc = ([[f64; 2]; 3], [f64; 3], [f64; 3]);

    fn hex(v: &serde_json::Value) -> f64 {
        f64::from_bits(u64::from_str_radix(v.as_str().expect("hex"), 16).expect("hex bits"))
    }

    fn inspector(file: &str) -> Vec<JsIc> {
        let path = format!(
            "{}/../../fixtures/ic_inspector/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let json: serde_json::Value = serde_json::from_str(&text).expect("the fixture's JSON");
        json["raw"]
            .as_array()
            .expect("raw")
            .iter()
            .map(|row| {
                let r = [0, 1, 2].map(|i| [hex(&row["r"][i][0]), hex(&row["r"][i][1])]);
                let m = [0, 1, 2].map(|i| hex(&row["m"][i]));
                let n = [0, 1, 2].map(|i| hex(&row["n"][i]));
                (r, m, n)
            })
            .collect()
    }

    /// `map`'s `n` against the inspector's on `file`'s ICs, `w` in magnitude (the inspector's canonical representative is
    /// the upper hemisphere: the mirror fold), within the register's `shape_vec_js_tol` in every component. Returns the
    /// count.
    fn check_inspector(map: Map, file: &str) -> usize {
        let tol = SHAPE_VEC_JS_TOL.number();
        let ics = inspector(file);
        for (k, &(r, m, js)) in ics.iter().enumerate() {
            assert!(
                js[2] >= 0.0,
                "{file} IC {k}: the inspector's n is not folded"
            );
            let n = map(r, m);
            let folded = [n[0], n[1], n[2].abs()];
            assert!(
                max_diff(folded, js) <= tol,
                "{file} IC {k}: n {folded:?} against the inspector's {js:?} (inspector)"
            );
        }
        ics.len()
    }

    #[test]
    fn shape_inspector_agreement() {
        assert_eq!(check_inspector(kernel_shape, "shape_live.json"), 5000);
        assert_eq!(check_inspector(kernel_shape, "shape_vec.json"), 500);
        // The reference too, so the identities above are checked against the inspector's convention.
        check_inspector(shape_ref, "shape_live.json");
    }

    negative_control!(
        shape_inspector_agreement,
        "a map with u and v swapped must disagree with the inspector",
        expected = "(inspector)",
        {
            check_inspector(
                |r, m| {
                    let n = shape(r, m);
                    [n[1], n[0], n[2]]
                },
                "shape_live.json",
            );
        }
    );

    // ── Positions only ───────────────────────────────────────────────────────────────────────────────────────────────

    /// The readout's per-step entry: the readout, the positions, the masses and the step.
    type AfterMacro = fn(&mut Readout<f64>, [[f64; 2]; 3], [f64; 3], u32);

    /// The readout, fresh at the Euler configuration (longitude 0), stepped to the positions `given`: its `θ̃` is the
    /// turning to the shape of `expected`, the positions alone deciding it (no momentum is an argument).
    fn check_from_positions(given: [[f64; 2]; 3], expected: [[f64; 2]; 3]) {
        let mut a = Readout::<f64>::fresh(euler_point(), MASSES);
        a.after_macro(given, MASSES, 1);
        let want = wrap64(shape_ref(expected, MASSES)[1].atan2(shape_ref(expected, MASSES)[0]));
        assert!(
            (a.theta - want).abs() <= 1e-12,
            "θ̃ {} is not the turning to the positions' shape, {want} (positions)",
            a.theta
        );
    }

    /// A configuration well outside the pole disc and off the equator.
    fn scalene() -> [[f64; 2]; 3] {
        [[-0.6, -0.1], [0.5, -0.3], [0.2, 0.7]]
    }

    #[test]
    fn shape_takes_no_momenta() {
        // The shape helper and the readout's per-step entry are functions of positions and masses (and the step) alone:
        // these coercions compile only while neither takes a momentum.
        let _shape: fn([[f64; 2]; 3], [f64; 3]) -> [f64; 3] = kernel::driver::shape::shape::<f64>;
        let _after: AfterMacro = Readout::<f64>::after_macro;
        let _fresh: fn([[f64; 2]; 3], [f64; 3]) -> Readout<f64> = Readout::<f64>::fresh;
        check_from_positions(scalene(), scalene());
    }

    negative_control!(
        shape_takes_no_momenta,
        "a readout given other positions than the ones it is checked against fails",
        expected = "(positions)",
        check_from_positions(scalene(), equilateral_tilted())
    );

    /// A second configuration outside the disc, for the control.
    #[cfg(feature = "controls")]
    fn equilateral_tilted() -> [[f64; 2]; 3] {
        [[-0.5, 0.0], [0.5, 0.0], [0.1, 0.4]]
    }

    // ── The code ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// An encode under test at `R`.
    type Encode<R> = fn(R) -> u32;

    fn kernel_encode<R: Prec>(lon: R) -> u32 {
        encode(lon)
    }

    /// The longitudes swept at `R`: every code's midpoint and its neighbours one ulp either side, the codes themselves,
    /// the edges `−π`, `−0`, `0`, `π` and their neighbours, small negatives (`λ' = λ + 2π` just below `2π`), and a
    /// uniform draw.
    fn sweep<R: Prec>() -> Vec<R> {
        let n = 65535.0;
        let mut out = Vec::new();
        let at = |x: f64| -> f64 {
            if x > PI {
                x - TAU
            } else {
                x
            }
        };
        for c in 0..65535u32 {
            for x in [at(c as f64 * TAU / n), at((c as f64 + 0.5) * TAU / n)] {
                let r: R = real(x);
                out.push(r);
                out.push(r.next_after_up());
                out.push(r.next_after_down());
            }
        }
        let pi = R::PI();
        for x in [-pi, -R::zero(), R::zero(), pi] {
            out.push(x);
        }
        out.push((-pi).next_after_up());
        out.push(pi.next_after_down());
        for x in [
            R::min_positive_value(),
            R::epsilon(),
            real(1e-6),
            real(TAU / n / 4.0),
        ] {
            out.push(-x);
        }
        let mut d = Draw(0xc0de);
        for _ in 0..100_000 {
            out.push(real(d.on(-PI, PI)));
        }
        let pi = wide(R::PI());
        out.retain(|x| wide(*x) >= -pi && wide(*x) <= pi);
        out
    }

    /// One ulp up and down for the float types, through their bits.
    trait NextAfter {
        fn next_after_up(self) -> Self;
        fn next_after_down(self) -> Self;
    }

    impl<R: Prec> NextAfter for R {
        fn next_after_up(self) -> Self {
            step_ulp(self, 1)
        }
        fn next_after_down(self) -> Self {
            step_ulp(self, -1)
        }
    }

    fn step_ulp<R: Prec>(x: R, dir: i64) -> R {
        let w = wide(x);
        if eps::<R>() == f32::EPSILON as f64 {
            let f = w as f32;
            let b = f.to_bits() as i64;
            let next = if (f >= 0.0) == (dir > 0) {
                b + 1
            } else {
                b - 1
            };
            let f = if f == 0.0 {
                if dir > 0 {
                    f32::from_bits(1)
                } else {
                    -f32::from_bits(1)
                }
            } else {
                f32::from_bits(next as u32)
            };
            real(f as f64)
        } else {
            let b = w.to_bits() as i64;
            let next = if (w >= 0.0) == (dir > 0) {
                b + 1
            } else {
                b - 1
            };
            let f = if w == 0.0 {
                if dir > 0 {
                    f64::from_bits(1)
                } else {
                    -f64::from_bits(1)
                }
            } else {
                f64::from_bits(next as u64)
            };
            real(f)
        }
    }

    /// The code at `R` with `enc` as the encode: every code round-trips and decodes into (−π, π) within round-off
    /// of `c·2π/65535` (less 2π above π); over the sweep the encode is never 0xFFFF, small negatives encode to 0, and the
    /// decoded code is within `π/65535 + 4·ulp_Real(2π)` of the longitude, mod 2π. Returns the worst error.
    fn check_code<R: Prec>(enc: Encode<R>) -> f64 {
        assert_eq!(THETA_REF_STEPS, 65535, "theta_ref_steps");
        assert_eq!(THETA_REF_NONE, 0xFFFF, "theta_ref_none");
        assert_eq!(NO_REFERENCE, 0xFFFF, "the readout's sentinel");
        for c in 0..65535u32 {
            let d: R = decode(c);
            let x = wide(d);
            assert!(x > -PI && x < PI, "decode({c}) = {x} is not in (−π, π)");
            let want = c as f64 * TAU / 65535.0;
            let want = if want > PI { want - TAU } else { want };
            assert!(
                (x - want).abs() <= 4.0 * ulp_tau::<R>(),
                "decode({c}) = {x}, not c·2π/65535 = {want}"
            );
            assert_eq!(enc(d), c, "encode(decode({c})) is not {c} (round trip)");
        }
        let bound = PI / 65535.0 + 4.0 * ulp_tau::<R>();
        let mut worst = 0.0f64;
        for lon in sweep::<R>() {
            let c = enc(lon);
            assert!(c != 0xFFFF, "encode({lon:?}) returned the sentinel 0xFFFF");
            assert!(c < 65535, "encode({lon:?}) = {c} is not a code");
            let err = circle(wide(decode::<R>(c)), wide(lon));
            worst = worst.max(err);
            assert!(
            err <= bound,
            "encode({lon:?}) = {c}: decoded {} is {err:e} from it, beyond π/65535 + 4·ulp(2π) = {bound:e} (bound)",
            wide(decode::<R>(c))
        );
        }
        for x in [R::min_positive_value(), R::epsilon()] {
            assert_eq!(
                enc(-x),
                0,
                "a longitude just below 0 (λ' just below 2π) encodes to 0"
            );
        }
        worst
    }

    #[test]
    fn theta_ref_code_sweep() {
        let w32 = check_code::<f32>(kernel_encode);
        let w64 = check_code::<f64>(kernel_encode);
        println!(
            "worst encode error over π/65535: f32 {:.3e}, f64 {:.3e}",
            w32 - PI / 65535.0,
            w64 - PI / 65535.0
        );
    }

    /// The encode truncating (no `+ ½`): its error reaches a whole step, `2π/65535`.
    #[cfg(feature = "controls")]
    fn truncating<R: Prec>(lon: R) -> u32 {
        let l = wide(lon);
        let l = if l < 0.0 { l + TAU } else { l };
        let c = (l * 65535.0 / TAU).floor() as u32;
        if c >= 65535 {
            0
        } else {
            c
        }
    }

    /// The encode without the `N → 0` wrap: a longitude just below 0, `λ'` just below 2π, rounds to 65535, the sentinel.
    #[cfg(feature = "controls")]
    fn unwrapped<R: Prec>(lon: R) -> u32 {
        let l = wide(lon);
        let l = if l < 0.0 { l + TAU } else { l };
        (l * 65535.0 / TAU + 0.5).floor() as u32
    }

    negative_control!(
        theta_ref_code_sweep,
        "a truncating encode must exceed π/65535 + 4·ulp(2π)",
        expected = "(bound)",
        {
            // The round trip of a truncating encode holds on the codes themselves only where the decode is not below
            // the code's value, so the bound is checked first: on the midpoints alone.
            let bound = PI / 65535.0 + 4.0 * ulp_tau::<f64>();
            for c in 0..65535u32 {
                let lon = (c as f64 + 0.75) * TAU / 65535.0;
                let lon = if lon > PI { lon - TAU } else { lon };
                let e = truncating::<f64>(lon);
                let err = circle(decode::<f64>(e), lon);
                assert!(err <= bound, "truncating encode {err:e} (bound)");
            }
        }
    );

    #[cfg(feature = "controls")]
    mod never_sentinel {
        use super::*;

        negative_control!(
            theta_ref_code_sweep,
            "an encode without the N → 0 wrap returns 0xFFFF for a longitude just below 0",
            expected = "returned the sentinel",
            {
                check_code::<f64>(unwrapped);
            }
        );
    }

    // ── The hold's lifecycle ─────────────────────────────────────────────────────────────────────────────────────────

    /// Equal masses, the fixtures' (the landmarks of §3.7 are at equal masses).
    const MASSES: [f64; 3] = [1.0 / 3.0; 3];

    /// A unit point at longitude `lon` and latitude height `w`.
    fn at_lon<R: Prec>(lon: f64, w: f64) -> [R; 3] {
        let c = (1.0 - w * w).sqrt();
        [real(c * lon.cos()), real(c * lon.sin()), real(w)]
    }

    /// The equal-mass equilateral (inside the disc: `n = (0, 0, 1)`), its circumradius 0.8.
    fn equilateral() -> [[f64; 2]; 3] {
        [90.0f64, 210.0, 330.0].map(|d| [0.8 * d.to_radians().cos(), 0.8 * d.to_radians().sin()])
    }

    /// A collinear configuration, body 2 at the midpoint of 0 and 1: `n = (1, 0, 0)`, longitude 0, far outside.
    fn euler_point() -> [[f64; 2]; 3] {
        [[-1.0, 0.0], [1.0, 0.0], [0.0, 0.0]]
    }

    fn readout<R: Prec>(r: [[f64; 2]; 3]) -> Readout<R> {
        Readout::fresh(r.map(|v| v.map(real)), MASSES.map(real))
    }

    /// The lifecycle on hand-built points at `R` (each assertion dd_integrator §3.7's or payload §2's
    /// words).
    fn check_lifecycle<R: Prec>() {
        let tol = 8.0 * ulp_tau::<R>();
        // Fresh: 0xFFFF and θ̃ = 0, outside and inside alike.
        for r in [euler_point(), equilateral()] {
            let f = readout::<R>(r);
            assert_eq!(f.code, 0xFFFF, "a fresh sample's _reserved");
            assert_eq!(bits(f.theta), 0, "a fresh sample's θ̃");
        }
        // Outside → outside: θ̃ adds the wrapped longitude difference, _reserved stays 0xFFFF.
        let mut o = readout::<R>(euler_point());
        let mut theta = 0.0;
        let mut prev = 0.0;
        for (k, lon) in [0.5, 1.4, 2.9, -2.8, -1.0, 0.3].into_iter().enumerate() {
            o.point(at_lon(lon, 0.2), false, k as u32 + 1);
            theta += wrap64(lon - prev);
            prev = lon;
            assert_eq!(
                o.code,
                0xFFFF,
                "_reserved outside the disc after step {}",
                k + 1
            );
            assert!(
                (wide(o.theta) - theta).abs() <= tol,
                "θ̃ {:?} against {theta} outside",
                o.theta
            );
        }
        // Entry: the code of the last longitude outside; θ̃ holds.
        let last: [R; 3] = at_lon(prev, 0.2);
        let before = o.theta;
        o.point(at_lon(1.0, 0.99999), true, 7);
        assert_eq!(
            o.code,
            encode(longitude(last)),
            "the entry's code is not the last longitude outside's"
        );
        assert!(
            circle(wide(decode::<R>(o.code)), prev) <= PI / 65535.0 + 4.0 * ulp_tau::<R>(),
            "the entry's code decodes far from the last longitude outside"
        );
        assert_eq!(bits(o.theta), bits(before), "θ̃ moved on entry");
        // Inside → inside: both hold, whatever the longitude does.
        let code = o.code;
        for lon in [-2.0, 3.0, 0.1] {
            o.point(at_lon(lon, 0.99999), true, 8);
            assert_eq!(
                (bits(o.theta), o.code),
                (bits(before), code),
                "the hold moved inside"
            );
        }
        // Exit: θ̃ adds wrap(exit − decode(code)); _reserved back to 0xFFFF.
        let exit = -2.2;
        o.point(at_lon(exit, 0.1), false, 9);
        let want = wide(before) + wrap64(exit - wide(decode::<R>(code)));
        assert!(
            (wide(o.theta) - want).abs() <= tol,
            "the exit added {:?}, not {want}",
            o.theta
        );
        assert_eq!(o.code, 0xFFFF, "_reserved after the exit");
        // An IC inside: 0xFFFF throughout the hold and nothing added at its first exit; then it counts on.
        let mut i = readout::<R>(equilateral());
        i.point(at_lon(2.0, 0.99999), true, 1);
        assert_eq!((i.code, bits(i.theta)), (0xFFFF, 0), "an IC inside, inside");
        i.point(at_lon(-1.3, 0.3), false, 2);
        assert_eq!(
            (i.code, bits(i.theta)),
            (0xFFFF, 0),
            "an IC inside added at its first exit"
        );
        i.point(at_lon(-1.0, 0.3), false, 3);
        assert!(
            (wide(i.theta) - 0.3).abs() <= tol,
            "after the first exit θ̃ counts from the exit longitude"
        );
    }

    #[test]
    fn theta_hold_lifecycle() {
        check_lifecycle::<f32>();
        check_lifecycle::<f64>();
    }

    negative_control!(
    theta_hold_lifecycle,
    "a hold that writes its code on the step before entry leaves _reserved set outside the disc",
    expected = "_reserved outside the disc",
    {
        let mut o = readout::<f64>(euler_point());
        o.point(at_lon(0.5, 0.2), false, 1);
        o.code = encode(0.5f64);
        assert_eq!(o.code, 0xFFFF, "_reserved outside the disc after step 1");
    }
);

    /// A hold step under test: `(θ̃, code, n_prev, prev_inside, n, inside) → (θ̃, code)`.
    type Hold<R> = fn(R, u32, [R; 3], bool, [R; 3], bool) -> (R, u32);

    /// The exact-π case at `R` (dd_integrator §3.7): reference longitude exactly 0 (code 0), exit at exactly `+π`
    /// (`atan2(+0, −1)`) and at exactly `−π` (`atan2(−0, −1)`): both add `+π`, exactly. At f64 only: the host's f32
    /// `atan2(+0, −1)` is `0x40490fda`, one ulp below f32's π `0x40490fdb` (measured), so at f32 no exit of this form
    /// differs from the code 0 by exactly ±π; at f32 the case is found by search ([`check_exact_pi_search`]).
    fn check_exact_pi<R: Prec>(hold: Hold<R>) {
        let one = R::one();
        let zero = R::zero();
        let start = [one, zero, zero];
        let pole = [zero, zero, one];
        let (theta, code) = hold(zero, 0xFFFF, start, false, pole, true);
        assert_eq!(code, 0, "the code of longitude 0");
        assert_eq!(bits(longitude([-one, zero, zero])), bits(R::PI()));
        assert_eq!(bits(longitude([-one, -zero, zero])), bits(-R::PI()));
        for exit in [[-one, zero, zero], [-one, -zero, zero]] {
            let (after, c) = hold(theta, code, pole, true, exit, false);
            assert_eq!(c, 0xFFFF);
            assert_eq!(
                bits(after),
                bits(R::PI()),
                "an exit exactly ±π from the reference added {after:?}, not +π (exact π)"
            );
        }
    }

    /// The exact-π case at `R` through the hold, on exits found by search: for codes across the circle, the exit point at
    /// `decode(c) ± π` (rounded to `R`), kept where the hold's difference `longitude(n) − decode(c)` is exactly `+π` or
    /// `−π` at `R`; each must add exactly `+π` and write 0xFFFF. Both signs must be found. Returns their counts.
    fn check_exact_pi_search<R: Prec>(hold: Hold<R>) -> (usize, usize) {
        let pi = R::PI();
        let zero = R::zero();
        let pole = [zero, zero, R::one()];
        let (mut plus, mut minus) = (0, 0);
        for c in (0..65535u32).step_by(7) {
            let reference: R = decode(c);
            for sign in [1.0, -1.0] {
                let t = wrap64(wide(reference) + sign * wide(pi));
                let n: [R; 3] = [real(t.cos()), real(t.sin()), zero];
                let d = longitude(n) - reference;
                if d != pi && d != -pi {
                    continue;
                }
                let (after, code) = hold(zero, c, pole, true, n, false);
                assert_eq!(code, 0xFFFF, "code {c}: the exit did not write 0xFFFF");
                assert_eq!(
                    bits(after),
                    bits(pi),
                    "code {c}: an exit {d:?} from the reference added {after:?}, not +π (exact π)"
                );
                if d == pi {
                    plus += 1;
                } else {
                    minus += 1;
                }
            }
        }
        assert!(
            plus > 0 && minus > 0,
            "the search found {plus} exits at +π and {minus} at −π"
        );
        (plus, minus)
    }

    #[test]
    fn theta_hold_exact_pi() {
        check_exact_pi::<f64>(theta_hold);
        let f32_found = check_exact_pi_search::<f32>(theta_hold);
        let f64_found = check_exact_pi_search::<f64>(theta_hold);
        println!("exits exactly (+π, −π) from a code: f32 {f32_found:?}, f64 {f64_found:?}");
        // f32: a difference of exactly ±π wraps to +π, and nothing else in (−π, π] moves.
        let pi = std::f32::consts::PI;
        for (d, want) in [
            (pi, pi),
            (-pi, pi),
            (0.5, 0.5),
            (-3.0, -3.0),
            (pi + 0.5, 0.5 - pi),
        ] {
            let got = kernel::shape::wrap(d);
            assert!(
                (got - want).abs() <= 4.0 * f32::EPSILON,
                "wrap({d}) = {got}, not {want} (exact π)"
            );
        }
        assert_eq!(
            kernel::shape::wrap(-pi).to_bits(),
            pi.to_bits(),
            "wrap(−π) at f32 (exact π)"
        );
    }

    negative_control!(
        theta_hold_exact_pi,
        "a hold adding the raw difference adds −π for the exit at −π",
        expected = "(exact π)",
        check_exact_pi::<f64>(|theta, code, n_prev, prev_inside, n, inside| {
            let (t, c) = theta_hold(theta, code, n_prev, prev_inside, n, inside);
            if prev_inside && !inside {
                (theta + (longitude(n) - decode::<f64>(code)), c)
            } else {
                (t, c)
            }
        })
    );

    /// `√(n_u² + n_v²)` of the configuration at f64, by the reference.
    fn pole_radius(r: [[f64; 2]; 3], m: [f64; 3]) -> f64 {
        let n = shape_ref(r, m);
        n[0].hypot(n[1])
    }

    /// A near-equilateral configuration of masses `m` (a random triangle shrunk toward the equilateral by `s`).
    fn near_pole(d: &mut Draw, s: f64) -> ([[f64; 2]; 3], [f64; 3]) {
        let tri = equilateral();
        let r = tri.map(|[x, y]| [x + s * d.on(-1.0, 1.0), y + s * d.on(-1.0, 1.0)]);
        let r = moved(
            r,
            d.on(-PI, PI),
            d.on(0.5, 2.0),
            [d.on(-1.0, 1.0), d.on(-1.0, 1.0)],
        );
        (r, MASSES)
    }

    /// A disc test under test at `R`.
    type Disc<R> = fn([[R; 2]; 3], [R; 3], R) -> bool;

    /// The march's disc test at `R` against `√(n_u² + n_v²) < r_pole` written here, on near-pole configurations whose
    /// radius is at least 2% from `r_pole` (beyond `R`'s round-off of the radius); and invariant under every power-of-two
    /// scale `2^k`, `k` over `scales`, which commutes exactly with every operation unless an intermediate underflows or
    /// overflows (none does: the invariance is asserted, and a branch input may have no subnormal intermediate). Returns
    /// the counts inside and outside.
    fn check_disc<R: Prec>(test: Disc<R>, scales: std::ops::RangeInclusive<i32>) -> (usize, usize) {
        let rp: R = r_pole();
        let rp64 = wide(rp);
        let mut d = Draw(0xd15c);
        let (mut inside, mut outside) = (0, 0);
        for k in 0..4000 {
            let s = [0.001, 0.003, 0.006, 0.012][k % 4];
            let (r, m) = near_pole(&mut d, s);
            let rad = pole_radius(r, m);
            if (rad / rp64 - 1.0).abs() < 0.02 {
                continue;
            }
            let rr = r.map(|v| v.map(real::<R>));
            let mm = m.map(real::<R>);
            let got = test(rr, mm, rp);
            assert_eq!(
                got,
                rad < rp64,
                "the disc test at radius {rad} (r_pole {rp64}) (oracle)"
            );
            if got {
                inside += 1;
            } else {
                outside += 1;
            }
            for e in scales.clone().step_by(7) {
                let f: R = real(2f64.powi(e));
                let scaled = rr.map(|v| v.map(|x| x * f));
                assert_eq!(
                    test(scaled, mm, rp),
                    got,
                    "the disc test changed at scale 2^{e} (scale)"
                );
            }
        }
        assert!(
            inside > 100 && outside > 100,
            "the sweep has {inside} inside and {outside} outside"
        );
        (inside, outside)
    }

    #[test]
    fn theta_hold_disc_test_oracle() {
        // Coordinates down to 2^-100 and up to 2^100 at f64, 2^-60 to 2^60 at f32: a naive form of I² (degree 8 in the
        // coordinates) underflows or overflows long before these.
        check_disc::<f64>(config_in_disc, -100..=100);
        check_disc::<f32>(config_in_disc, -60..=60);
    }

    /// The disc test in plain floats: `(n_u² + n_v²)·I² < r_pole²·I²` with the unnormalised `u, v, I` (degree 4 in the
    /// coordinates, squared again): it underflows at small scales.
    #[cfg(feature = "controls")]
    fn naive_disc(r: [[f32; 2]; 3], m: [f32; 3], rp: f32) -> bool {
        let m01 = m[0] + m[1];
        let mu1 = m[0] * m[1] / m01;
        let mu2 = m01 * m[2] / (m01 + m[2]);
        let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
        let c = [
            (m[0] * r[0][0] + m[1] * r[1][0]) / m01,
            (m[0] * r[0][1] + m[1] * r[1][1]) / m01,
        ];
        let lam = [r[2][0] - c[0], r[2][1] - c[1]];
        let rr = mu1 * (rho[0] * rho[0] + rho[1] * rho[1]);
        let ll = mu2 * (lam[0] * lam[0] + lam[1] * lam[1]);
        let (a, b) = (mu1.sqrt(), mu2.sqrt());
        let u = rr - ll;
        let v = 2.0 * a * b * (rho[0] * lam[0] + rho[1] * lam[1]);
        let i = rr + ll;
        u * u + v * v < rp * rp * i * i
    }

    negative_control!(
        theta_hold_disc_test_oracle,
        "a plain-float disc test changes its answer at small scales",
        expected = "(scale)",
        {
            check_disc::<f32>(naive_disc, -60..=60);
        }
    );

    // ── the passage fixtures (the hold on a march, the split) ──────────────────────────────────────────────────────

    const PASS_DT: f64 = 0.002;
    const PASS_STEPS: u32 = 200;

    /// Equal masses on the equilateral of circumradius 0.8, body 0 moved off it by `(ξ, δ₀)` and bodies 1 and 2 by half
    /// that back (the centre of mass fixed), the momenta deforming the triangle along body 0's radius at speed 0.1
    /// (`Σp = 0`). `ξ = 0.002` keeps the path a few thousandths of the pole away; `δ₀ = −0.02` starts it outside the disc
    /// so that it passes through the disc near step 100, and `δ₀ = 0` starts it inside.
    fn passage_ic<R: Prec>(inside: bool) -> Ic<R> {
        let (xi, sigma) = (0.002, 0.1);
        let d0 = if inside { 0.0 } else { -sigma * 0.2 };
        let t = equilateral();
        let r = [
            [t[0][0] + xi, t[0][1] + d0],
            [t[1][0] - xi / 2.0, t[1][1] - d0 / 2.0],
            [t[2][0] - xi / 2.0, t[2][1] - d0 / 2.0],
        ];
        let m = 1.0 / 3.0;
        let p = [
            [0.0, m * sigma],
            [0.0, -m * sigma / 2.0],
            [0.0, -m * sigma / 2.0],
        ];
        Ic {
            m: MASSES.map(real),
            r: r.map(|v| v.map(real)),
            p: p.map(|v| v.map(real)),
        }
    }

    /// The march's disc side of each stored state.
    fn sides<R: Prec>(ic: &Ic<R>, states: &[SimStateBaseOf<R>]) -> Vec<bool> {
        states
            .iter()
            .map(|s| config_in_disc(s.r, ic.m, r_pole()))
            .collect()
    }

    /// The first entry step (outside → inside) and the exit step after it, or `(0, exit)` for an IC inside.
    fn passage_steps(side: &[bool]) -> (usize, usize) {
        let entry = if side[0] {
            0
        } else {
            (1..side.len())
                .find(|&k| side[k] && !side[k - 1])
                .expect("the march never enters the disc")
        };
        let exit = (entry + 1..side.len())
            .find(|&k| !side[k])
            .expect("the march never leaves the disc");
        (entry, exit)
    }

    /// The hold on a real march at `R` through the disc, and from an IC inside it: outside the disc `_reserved` is 0xFFFF
    /// at every step; the entry step's code is the previous step's longitude's; inside, `θ̃` and `_reserved` hold; the exit
    /// adds `wrap(exit − decode(code))` and writes 0xFFFF; descriptor bits 10–14 are `I_max`'s level, which never
    /// decreases from one step to the next, and bit 15 is the departed bit, set exactly from the first step whose chord to
    /// `n̂(0)` exceeds `δ_dep` (the hold writes none of them).
    fn check_march_hold<R: Prec>(states: &[SimStateBaseOf<R>], ic: &Ic<R>) -> (usize, usize) {
        let side = sides(ic, states);
        let (entry, exit) = passage_steps(&side);
        let n0 = shape(ic.r, ic.m);
        let dd: R = delta_dep();
        let mut departed = false;
        let mut level = 0;
        for (k, s) in states.iter().enumerate() {
            assert!(
                (s.packed_a & 0x7c00) >> 10 >= level,
                "step {k}: descriptor bits 10–14 {:#x} below the last step's I_max level {level}",
                s.packed_a
            );
            level = (s.packed_a & 0x7c00) >> 10;
            let n = shape(s.r, ic.m);
            let c: f64 = (0..3)
                .map(|i| (wide(n[i]) - wide(n0[i])).powi(2))
                .sum::<f64>()
                .sqrt();
            departed |= k > 0 && c > wide(dd);
            assert_eq!(
                sd_departed(s.packed_a),
                departed,
                "step {k}: bit 15 is not the departed bit"
            );
            if !side[k] {
                assert_eq!(
                    s._reserved, 0xFFFF,
                    "step {k}: _reserved outside the disc (outside)"
                );
            }
        }
        if entry > 0 {
            let prev = shape(states[entry - 1].r, ic.m);
            assert_eq!(
                states[entry]._reserved as u32,
                encode(longitude(prev)),
                "the entry step's code is not the last longitude outside's"
            );
            assert_eq!(
                bits(states[entry].theta),
                bits(states[entry - 1].theta),
                "θ̃ moved on entry"
            );
        } else {
            assert_eq!(states[0]._reserved, 0xFFFF, "an IC inside starts at 0xFFFF");
        }
        for k in entry + 1..exit {
            assert_eq!(
                (bits(states[k].theta), states[k]._reserved),
                (bits(states[entry].theta), states[entry]._reserved),
                "step {k}: the hold moved inside the disc"
            );
        }
        let code = states[exit - 1]._reserved;
        let added = wide(states[exit].theta) - wide(states[exit - 1].theta);
        let want = if code == 0xFFFF {
            0.0
        } else {
            wrap64(wide(longitude(shape(states[exit].r, ic.m))) - wide(decode::<R>(code as u32)))
        };
        assert!(
            (added - want).abs() <= 8.0 * ulp_tau::<R>(),
            "the exit added {added}, not wrap(exit − decode(code)) = {want}"
        );
        assert_eq!(states[exit]._reserved, 0xFFFF, "_reserved after the exit");
        (entry, exit)
    }

    fn check_march_holds<R: Prec>() {
        for inside in [false, true] {
            let ic = passage_ic::<R>(inside);
            let states = path(&ic, PASS_DT, PASS_STEPS);
            let (entry, exit) = check_march_hold(&states, &ic);
            assert!(exit > entry + 2, "the passage is {entry} → {exit}");
            // The disc test is a branch input: whether a state is inside agrees with the radius written here, away from
            // the edge.
            for (k, s) in states.iter().enumerate() {
                let r = s.r.map(|v| v.map(wide));
                let rad = pole_radius(r, MASSES);
                if (rad / 0.01 - 1.0).abs() > 0.02 {
                    assert_eq!(
                        config_in_disc(s.r, ic.m, r_pole()),
                        rad < 0.01,
                        "step {k}: the disc test"
                    );
                }
            }
        }
    }

    #[test]
    fn theta_hold_march() {
        check_march_holds::<f32>();
        check_march_holds::<f64>();
    }

    negative_control!(
    theta_hold_march,
    "a march whose stored _reserved kept the entry's code after the exit fails the outside check",
    expected = "(outside)",
    {
        let ic = passage_ic::<f64>(false);
        let mut states = path(&ic, PASS_DT, PASS_STEPS);
        let side = sides(&ic, &states);
        let (entry, exit) = passage_steps(&side);
        let code = states[entry]._reserved;
        for s in states.iter_mut().skip(exit) {
            s._reserved = code;
        }
        check_march_hold(&states, &ic);
    }
);

    // ── The split ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A march under test: `ic`'s march to `horizon` as calls ending at `splits` then at the horizon; the stored state
    /// at the end of each call.
    type Split<R> = fn(&Ic<R>, u32, &[u32]) -> Vec<SimStateBaseOf<R>>;

    fn kernel_split<R: Prec>(ic: &Ic<R>, horizon: u32, splits: &[u32]) -> Vec<SimStateBaseOf<R>> {
        if splits.is_empty() {
            return vec![march_detecting::<Kdk, R>(
                ic,
                &crate::march_support::grid::<Kdk, _>(&uniforms(PASS_DT, horizon)),
                CollisionRadius::none(),
                false,
                u32::MAX,
            )];
        }
        let mut s = march_detecting::<Kdk, R>(
            ic,
            &crate::march_support::grid::<Kdk, _>(&uniforms(PASS_DT, 0)),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        let mut at = 0;
        let mut out = Vec::new();
        for &end in splits.iter().chain(std::iter::once(&horizon)) {
            s = resume(ic, PASS_DT, horizon, &s, end - at);
            assert_eq!(tm_t_end_step(s.times), end, "a call did not end at {end}");
            out.push(s);
            at = end;
        }
        out
    }

    /// `k − 1` split points, one at `focus`, the others spread over the march.
    fn split_points(k: u32, focus: u32, horizon: u32) -> Vec<u32> {
        let mut out = vec![focus];
        let mut j = 1;
        while out.len() < (k - 1) as usize {
            let c = j * horizon / k + 1;
            if c != focus && c < horizon && !out.contains(&c) {
                out.push(c);
            }
            j += 1;
            if j > 4 * k {
                let c = (focus + j) % (horizon - 1) + 1;
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// `run` split at every `k ∈ {2, 3, 7}` with a split on the entry step, strictly inside the disc and on the exit
    /// step, against `run`'s own one call to the same step (no split): `θ̃`'s bits, `_reserved` and the closure registers
    /// equal at every split boundary and at the end. Both fixtures; returns the passage steps.
    fn check_split<R: Prec>(run: Split<R>) -> Vec<(usize, usize)> {
        let mut seen = Vec::new();
        for inside in [false, true] {
            let ic = passage_ic::<R>(inside);
            let one = path(&ic, PASS_DT, PASS_STEPS);
            let whole = kernel_split(&ic, PASS_STEPS, &[])[0];
            let end = one[PASS_STEPS as usize];
            assert_eq!(
                (bits(whole.theta), whole._reserved, whole.r, whole.p),
                (bits(end.theta), end._reserved, end.r, end.p),
                "one call and the one-step path differ at the horizon"
            );
            let (entry, exit) = passage_steps(&sides(&ic, &one));
            seen.push((entry, exit));
            let foci = if inside {
                vec![
                    (exit / 2).max(1) as u32,
                    (exit as u32).saturating_sub(1).max(1),
                ]
            } else {
                vec![entry as u32, ((entry + exit) / 2) as u32, exit as u32]
            };
            for focus in foci {
                for k in [2u32, 3, 7] {
                    let splits = split_points(k, focus, PASS_STEPS);
                    let got = run(&ic, PASS_STEPS, &splits);
                    for (s, &end) in got
                        .iter()
                        .zip(splits.iter().chain(std::iter::once(&PASS_STEPS)))
                    {
                        let o = run(&ic, end, &[])[0];
                        assert_eq!(
                        (bits(s.theta), s._reserved),
                        (bits(o.theta), o._reserved),
                        "k = {k}, splits {splits:?}: θ̃ or _reserved differ at step {end} (split)"
                    );
                        assert_eq!(
                            (bits(s.closure_min), s.closure_step, sd_departed(s.packed_a)),
                            (bits(o.closure_min), o.closure_step, sd_departed(o.packed_a)),
                            "k = {k}, splits {splits:?}: the closure differs at step {end}"
                        );
                    }
                }
            }
        }
        seen
    }

    #[test]
    fn theta_resume_split_boundaries() {
        let a = check_split::<f32>(kernel_split);
        let b = check_split::<f64>(kernel_split);
        println!("passages (entry, exit): f32 {a:?}, f64 {b:?}");
    }

    /// The control's march: the kernel's states, but `θ̃` replayed from the stored shape path with the reference held
    /// unquantised within a call (only a resume quantises it): the fault that makes one call
    /// and a split run disagree.
    #[cfg(feature = "controls")]
    fn unquantised_split(ic: &Ic<f64>, horizon: u32, splits: &[u32]) -> Vec<SimStateBaseOf<f64>> {
        let states = path(ic, PASS_DT, horizon);
        let side = sides(ic, &states);
        let ends: Vec<u32> = splits
            .iter()
            .copied()
            .chain(std::iter::once(horizon))
            .collect();
        let mut theta = 0.0f64;
        let mut reference: Option<f64> = None;
        let mut out = Vec::new();
        for k in 1..=horizon as usize {
            let n = shape(states[k].r, ic.m);
            let prev = shape(states[k - 1].r, ic.m);
            match (side[k - 1], side[k]) {
                (false, false) => theta += kernel::shape::wrap(longitude(n) - longitude(prev)),
                (false, true) => reference = Some(longitude(prev)),
                (true, false) => {
                    if let Some(r) = reference.take() {
                        theta += kernel::shape::wrap(longitude(n) - r);
                    }
                }
                (true, true) => {}
            }
            if ends.contains(&(k as u32)) {
                // A resume reloads the reference from its code.
                reference = reference.map(|r| decode::<f64>(encode(r)));
                out.push(SimStateBaseOf { theta, ..states[k] });
            }
        }
        out
    }

    negative_control!(
        theta_resume_split_boundaries,
        "a march holding its reference unquantised within a call depends on the split",
        expected = "(split)",
        {
            check_split::<f64>(unquantised_split);
        }
    );

    // ── The closure registers ────────────────────────────────────────────────────────────────────────────────────────

    /// The figure-eight's published IC and period (Chenciner & Montgomery 2000, Simó's digits; dd_integrator §5 test 2),
    /// in `G = 1`, `mᵢ = 1`: `x₁ = −x₂`, `x₃ = 0`, `v₁ = v₂ = −v₃/2`.
    const EIGHT_X1: [f64; 2] = [0.970_004_36, -0.243_087_53];
    const EIGHT_V3: [f64; 2] = [-0.932_407_37, -0.864_731_46];
    const EIGHT_T0: f64 = 6.325_913_98;

    /// The figure-eight at masses ⅓ (the sim's simplex): the same positions, so with `G = 1` the accelerations are a
    /// third, the velocities `1/√3` and the times `√3` of the published ones: period `√3·T₀`. Rotated rigidly at `omega`
    /// (`p += m ω ẑ × r`), which adds `L_z = ω·Σmr²`.
    fn eight<R: Prec>(omega: f64) -> (Ic<R>, f64) {
        let s = 3f64.sqrt();
        let m = 1.0 / 3.0;
        let r = [EIGHT_X1, [-EIGHT_X1[0], -EIGHT_X1[1]], [0.0, 0.0]];
        let v = [
            [-EIGHT_V3[0] / 2.0, -EIGHT_V3[1] / 2.0],
            [-EIGHT_V3[0] / 2.0, -EIGHT_V3[1] / 2.0],
            EIGHT_V3,
        ];
        let p = [0, 1, 2].map(|i| {
            [
                m * v[i][0] / s - m * omega * r[i][1],
                m * v[i][1] / s + m * omega * r[i][0],
            ]
        });
        let ic = Ic {
            m: MASSES.map(real),
            r: r.map(|v| v.map(real)),
            p: p.map(|v| v.map(real)),
        };
        (ic, s * EIGHT_T0)
    }

    const EIGHT_DT: f64 = 0.01;

    /// The registers' offline values over a stored path: the departure step (the first sample whose chord to `n̂(0)`
    /// exceeds `δ_dep`), the turn (the first later sample whose squared chord, at `R`, is below the last sample's), and
    /// for each step the least chord from the turn to it and the first step it is taken at.
    struct Offline {
        departure: Option<usize>,
        turn: Option<usize>,
        /// `(min, argmin)` after each step; `None` before the turn.
        registers: Vec<Option<(f64, usize)>>,
        /// The chords, at f64 from the stored shapes.
        chords: Vec<f64>,
    }

    fn offline<R: Prec>(ic: &Ic<R>, states: &[SimStateBaseOf<R>]) -> Offline {
        let n0 = shape(ic.r, ic.m).map(wide);
        let chords: Vec<f64> = states
            .iter()
            .map(|s| {
                let n = shape(s.r, ic.m).map(wide);
                (0..3).map(|i| (n[i] - n0[i]).powi(2)).sum::<f64>().sqrt()
            })
            .collect();
        let dd = wide(delta_dep::<R>());
        let departure = (1..chords.len()).find(|&k| chords[k] > dd);
        let n0r = shape(ic.r, ic.m);
        let d2: Vec<R> = states
            .iter()
            .map(|s| chord2(shape(s.r, ic.m), n0r))
            .collect();
        let turn = departure.and_then(|d| (d + 1..d2.len()).find(|&k| d2[k] < d2[k - 1]));
        let mut registers = Vec::new();
        let mut best: Option<(f64, usize)> = None;
        for (k, &c) in chords.iter().enumerate() {
            if turn.is_some_and(|t| k >= t) && best.is_none_or(|(b, _)| c < b) {
                best = Some((c, k));
            }
            registers.push(best);
        }
        Offline {
            departure,
            turn,
            registers,
            chords,
        }
    }

    /// The stored registers after every step against the offline ones: before departure the departed bit clear; from
    /// departure the bit set; before the turn no chord stored as the minimum and `closure_step` 0; from the turn
    /// `closure_step` the offline argmin (or the runner-up where the two are within `R`'s round-off of the chord) and
    /// `closure_min` the offline minimum to round-off. `final_` is the one-call march's state at the horizon, held to
    /// the same.
    fn check_registers<R: Prec>(
        ic: &Ic<R>,
        states: &[SimStateBaseOf<R>],
        final_: &SimStateBaseOf<R>,
    ) -> Offline {
        let off = offline(ic, states);
        let dep = off.departure.expect("the figure-eight never departs");
        let turn = off.turn.expect("the figure-eight never turns");
        let round = 64.0 * eps::<R>();
        let last = states.len() - 1;
        for (k, s) in states
            .iter()
            .enumerate()
            .chain(std::iter::once((last, final_)))
        {
            let min = wide(s.closure_min);
            assert_eq!(
                sd_departed(s.packed_a),
                k >= dep,
                "step {k}: the departed bit is not set exactly from step {dep}"
            );
            if k < turn {
                assert!(
                    min == f64::INFINITY && s.closure_step == 0,
                    "step {k}: a chord {min} at step {} is stored as the minimum before the turn at step {turn}",
                    s.closure_step
                );
                continue;
            }
            let (want, at) = off.registers[k].expect("registers after the turn");
            let step = s.closure_step as usize;
            let tie = step >= turn && step <= k && (off.chords[step] - want).abs() <= round;
            assert!(
                step == at || tie,
                "step {k}: closure_step {step}, not the offline argmin {at} (argmin)"
            );
            assert!(
                (min - want).abs() <= round,
                "step {k}: closure_min {min}, not the offline minimum {want}"
            );
        }
        off
    }

    /// The figure-eight at `R` from `phase` steps along its orbit, marched to `periods` of `T`: the registers against the
    /// offline ones, and the return where the orbit's symmetry puts it (`expect` periods), to within two steps (one for
    /// the sampling, one for the integration's phase error), its chord below the greatest step's chord near it (the
    /// sampling's resolution) and below `δ_dep`. Returns `(closure_step, closure_min)`.
    fn check_eight<R: Prec>(phase: u32, periods: f64, expect: f64) -> (u16, f64) {
        let (ic0, t) = eight::<R>(0.0);
        let ic = if phase == 0 {
            ic0
        } else {
            let s = march_detecting::<Kdk, R>(
                &ic0,
                &crate::march_support::grid::<Kdk, _>(&uniforms(EIGHT_DT, phase)),
                CollisionRadius::none(),
                false,
                u32::MAX,
            );
            Ic {
                r: s.r,
                p: s.p,
                ..ic0
            }
        };
        let horizon = (periods * t / EIGHT_DT).ceil() as u32;
        let states = path(&ic, EIGHT_DT, horizon);
        let final_ = march_detecting::<Kdk, R>(
            &ic,
            &crate::march_support::grid::<Kdk, _>(&uniforms(EIGHT_DT, horizon)),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        let off = check_registers(&ic, &states, &final_);
        let step = final_.closure_step;
        let min = wide(final_.closure_min);
        let at = expect * t / EIGHT_DT;
        assert!(
            (step as f64 - at).abs() <= 2.0,
            "the closure is at step {step}, not the period's {at:.1} (period)"
        );
        let near = (step as usize).saturating_sub(3)..=(step as usize + 3).min(horizon as usize);
        let stride = near
            .clone()
            .skip(1)
            .map(|k| {
                let a = shape(states[k].r, ic.m).map(wide);
                let b = shape(states[k - 1].r, ic.m).map(wide);
                max_diff(a, b) * 3f64.sqrt()
            })
            .fold(0.0f64, f64::max);
        assert!(
            min <= stride,
            "closure_min {min} exceeds the step's chord {stride} near the return"
        );
        assert!(
            min < wide(delta_dep::<R>()),
            "closure_min {min} is not below δ_dep"
        );
        let _ = off;
        (step, min)
    }

    #[test]
    fn closure_registers_eight() {
        // The published IC starts at the Euler configuration with body 2 in the middle (collinear, `λ = 0`, `n = (1, 0,
        // 0)`); half a period on, the orbit is its mirror image with the same labels, which has the same `u, v` and the
        // opposite `w` = 0: so the shape returns at `T/2`. From a generic phase (a twelfth of a period on, `w ≠ 0`) the
        // mirror is a different shape, and the return is at `T`.
        for (phase_fraction, periods, expect) in [(0.0, 0.75, 0.5), (1.0 / 12.0, 1.2, 1.0)] {
            let phase = (phase_fraction * 3f64.sqrt() * EIGHT_T0 / EIGHT_DT).round() as u32;
            let a = check_eight::<f32>(phase, periods, expect);
            let b = check_eight::<f64>(phase, periods, expect);
            println!("figure-eight from step {phase}: f32 {a:?}, f64 {b:?}");
        }
    }

    negative_control!(
        closure_registers_eight,
        "the generic phase's return expected at T/2 must fail the period check",
        expected = "(period)",
        {
            let phase = (3f64.sqrt() * EIGHT_T0 / EIGHT_DT / 12.0).round() as u32;
            check_eight::<f64>(phase, 1.2, 0.5);
        }
    );

    /// A closure sampler under test: the registers after a sample at `n`, the previous one at `prev`, against `n_0`
    /// at a step with threshold `δ`.
    type Sampler = fn(Closure<f64>, [f64; 3], [f64; 3], [f64; 3], u32, f64) -> Closure<f64>;

    fn kernel_sample(
        c: Closure<f64>,
        n: [f64; 3],
        prev: [f64; 3],
        n0: [f64; 3],
        step: u32,
        dd: f64,
    ) -> Closure<f64> {
        c.sample(n, prev, n0, step, dd)
    }

    /// Synthetic paths (payload § "Why closure is here"): the chords, in order, `1e-9` and `1e-6` (the closest
    /// approach, before departure), `0.01`, then `0.5` (departure), `0.2` at step 5 (the turn), `3e-3` at step 6, `0.4`,
    /// `5e-3`: the registers end at `3e-3`, step 6, departed; the departed sample and the pre-departure approaches are
    /// no minimum; and departure stays latched when the chord falls back below `δ_dep`. A chord of exactly `δ_dep` does
    /// not depart ("first exceeded"), one just above does.
    fn check_synthetic(sample: Sampler) {
        let dd = delta_dep::<f64>();
        let n0 = [1.0, 0.0, 0.0];
        let at = |c: f64| [1.0, c, 0.0];
        let mut s = Closure::<f64>::fresh();
        let mut prev = n0;
        assert!(!s.departed, "a fresh closure is departed");
        for (k, c) in [1e-9, 1e-6, 0.01, 0.5, 0.2, 3e-3, 0.4, 5e-3]
            .into_iter()
            .enumerate()
        {
            s = sample(s, at(c), prev, n0, k as u32 + 1, dd);
            prev = at(c);
            if k < 3 {
                assert!(!s.departed, "departed at chord {c} below δ_dep {dd}");
                assert!(
                    s.min > dd,
                    "the pre-departure chord {} is held as the minimum (ignored)",
                    s.min
                );
            } else {
                assert!(s.departed, "not departed (latched) after chord {c}");
            }
            if k == 3 {
                assert!(
                    s.step == 0,
                    "the departed chord {c} is held as the minimum (ignored)"
                );
            }
        }
        assert_eq!(
            (s.min, s.step),
            (3e-3, 6),
            "the registers after departure (registers)"
        );
        let e = sample(Closure::fresh(), at(dd), n0, n0, 1, dd);
        assert!(!e.departed, "a chord of exactly δ_dep departed");
        let up = f64::from_bits(dd.to_bits() + 1);
        let e = sample(e, at(up), at(dd), n0, 2, dd);
        assert!(e.departed, "a chord just above δ_dep did not depart");
    }

    #[test]
    fn closure_departure_synthetic() {
        check_synthetic(kernel_sample);
    }

    negative_control!(
        closure_departure_synthetic,
        "an ungated closure takes the pre-departure approach as its minimum",
        expected = "(ignored)",
        check_synthetic(|c, n, prev, n0, step, dd| {
            let s = c.sample(n, prev, n0, step, dd);
            let d = (0..3).map(|i| (n[i] - n0[i]).powi(2)).sum::<f64>().sqrt();
            if d < c.min {
                Closure { min: d, step, ..s }
            } else {
                s
            }
        })
    );

    #[test]
    fn departed_is_bit_15() {
        // The departed bit is sample_descriptor bit 15, alone.
        assert_eq!(set_departed(0, true), 0x8000);
        assert_eq!(set_departed(u32::MAX, false), !0x8000u32);
        assert!(sd_departed(0x8000) && !sd_departed(0x7fff) && !sd_departed(!0x8000u32));
    }

    negative_control!(
        departed_is_bit_15,
        "bit 14 is not the departed bit",
        expected = "assertion",
        assert_eq!(set_departed(0, true), 0x4000, "assertion")
    );

    // ── θ̃ on a real orbit ────────────────────────────────────────────────────────────────────────────────────────────

    /// The rotation added to the figure-eight: `L_z = ω·Σmr² = 0.03 · ⅔ = 0.02`.
    const OMEGA: f64 = 0.03;

    /// The fixture's `|L_z|` exceeds this at every sampled step, so "`L_z` opposite" is not vacuous.
    const LZ_BOUND: f64 = 0.01;

    /// The run's horizon in periods: the shape's longitude turns about twice a period, so the hand count reaches two
    /// full turns.
    const ORBIT_PERIODS: f64 = 1.3;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Mirror {
        Full,
        /// The positions-only mirror, the control's.
        #[cfg(feature = "controls")]
        PositionsOnly,
    }

    fn mirrored<R: Prec>(ic: Ic<R>, how: Mirror) -> Ic<R> {
        let flip = |v: [R; 2]| [v[0], -v[1]];
        match how {
            Mirror::Full => Ic {
                r: ic.r.map(flip),
                p: ic.p.map(flip),
                ..ic
            },
            #[cfg(feature = "controls")]
            Mirror::PositionsOnly => Ic {
                r: ic.r.map(flip),
                ..ic
            },
        }
    }

    /// `L_z = Σ (xᵢp_yᵢ − yᵢp_xᵢ)`, in a fixed order.
    fn lz<R: Prec>(s: &SimStateBaseOf<R>) -> R {
        let t = |i: usize| s.r[i][0] * s.p[i][1] - s.r[i][1] * s.p[i][0];
        t(0) + t(1) + t(2)
    }

    /// `θ̃` along a run: the stored one, or a control's replay.
    type Thetas<R> = fn(&Ic<R>, &[SimStateBaseOf<R>]) -> Vec<R>;

    fn stored_theta<R: Prec>(_: &Ic<R>, states: &[SimStateBaseOf<R>]) -> Vec<R> {
        states.iter().map(|s| s.theta).collect()
    }

    /// `retrograde` of a sampled step: the read side's from `θ̃`, or a control's.
    type Retro<R> = fn(R, R) -> bool;

    fn read_retro<R: Prec>(theta: R, _lz: R) -> bool {
        retrograde(wide(theta) as f32)
    }

    /// The hand count along a path, with no `atan2`: for each binary-collision half-meridian `b̂ₖ` (§3.7's table), the
    /// signed crossings, `+1` where `n·(ẑ × b̂ₖ)` goes from negative to non-negative with `n·b̂ₖ > 0` (toward increasing
    /// longitude), `−1` the other way; summed over the three and cumulated per step.
    fn hand_count(path: &[[f64; 3]]) -> Vec<i64> {
        let b = collisions();
        let mut total = 0i64;
        let mut out = vec![0];
        for k in 1..path.len() {
            for bk in b {
                let side = |n: [f64; 3]| -bk[1] * n[0] + bk[0] * n[1];
                let toward = |n: [f64; 3]| bk[0] * n[0] + bk[1] * n[1] > 0.0;
                let (a, c) = (side(path[k - 1]), side(path[k]));
                if toward(path[k]) && toward(path[k - 1]) {
                    if a < 0.0 && c >= 0.0 {
                        total += 1;
                    } else if a >= 0.0 && c < 0.0 {
                        total -= 1;
                    }
                }
            }
            out.push(total);
        }
        out
    }

    /// dd_integrator §5 test 8 at `R`. The run of the rotating figure-eight and its mirror `how`, sampled every step.
    /// Checked in this order, so that a reversed sense fails the direction only:
    /// 1. no 2π jumps: every step's change in `θ̃` is below π in magnitude;
    /// 2. the mirror pair: `θ̃` and `retrograde` bitwise identical and `L_z` bitwise opposite at every step, `|L_z| >
    ///    LZ_BOUND`;
    /// 3. `orbit_count` at the last step where the hand count `C` is not a multiple of 3 (and at least 3) is `⌊|C|/3⌋`:
    ///    between crossings of the three half-meridians, 120° apart, `|θ̃ − (2π/3)C| < 2π/3`, so `|θ̃|/2π` lies strictly
    ///    within `(⌊|C|/3⌋, ⌊|C|/3⌋ + 1)` there;
    /// 4. the direction: `|θ̃ − (2π/3)C| < 2π/3` at every step, and `retrograde` is `C < 0` wherever `|C| ≥ 2`.
    fn check_orbit<R: Prec>(thetas: Thetas<R>, retro: Retro<R>, how: Mirror) -> (i64, u32) {
        let (ic, t) = eight::<R>(OMEGA);
        let horizon = (ORBIT_PERIODS * t / EIGHT_DT).ceil() as u32;
        let a = path(&ic, EIGHT_DT, horizon);
        let mic = mirrored(ic, how);
        let b = path(&mic, EIGHT_DT, horizon);
        let ta = thetas(&ic, &a);
        let tb = thetas(&mic, &b);
        let shapes: Vec<[f64; 3]> = a.iter().map(|s| shape(s.r, ic.m).map(wide)).collect();
        let count = hand_count(&shapes);
        for k in 1..ta.len() {
            let d = wide(ta[k]) - wide(ta[k - 1]);
            assert!(d.abs() < PI, "step {k}: θ̃ jumped by {d}");
        }
        for k in 0..a.len() {
            assert_eq!(
                bits(ta[k]),
                bits(tb[k]),
                "step {k}: θ̃ differs across the mirror pair (mirror θ̃)"
            );
            assert_eq!(
                retro(ta[k], lz(&a[k])),
                retro(tb[k], lz(&b[k])),
                "step {k}: retrograde differs across the mirror pair (mirror retrograde)"
            );
            let (la, lb) = (lz(&a[k]), lz(&b[k]));
            assert_eq!(
                bits(la),
                bits(-lb),
                "step {k}: L_z {la:?} and {lb:?} are not opposite (mirror L_z)"
            );
            assert!(
                wide(la).abs() > LZ_BOUND,
                "step {k}: |L_z| = {la:?} is not above {LZ_BOUND}"
            );
        }
        let end = (0..ta.len())
            .rev()
            .find(|&k| count[k].abs() >= 3 && count[k] % 3 != 0)
            .expect("the hand count never passes a full turn");
        let q = (count[end].abs() / 3) as u32;
        let oc = orbit_count(wide(ta[end]) as f32);
        assert_eq!(
            oc, q,
            "step {end}: orbit_count {oc}, the hand count {} gives {q}",
            count[end]
        );
        let s = TAU / 3.0;
        for k in 0..ta.len() {
            let th = wide(ta[k]);
            assert!(
                (th - s * count[k] as f64).abs() < s,
                "step {k}: θ̃ {th} against the hand count {} (direction)",
                count[k]
            );
            if count[k].abs() >= 2 {
                assert_eq!(
                    retro(ta[k], lz(&a[k])),
                    count[k] < 0,
                    "step {k}: retrograde against the hand count {} (direction)",
                    count[k]
                );
            }
        }
        (count[end], oc)
    }

    #[test]
    fn theta_unwrap_real_orbit_hand_count() {
        let a = check_orbit::<f32>(stored_theta, read_retro, Mirror::Full);
        let b = check_orbit::<f64>(stored_theta, read_retro, Mirror::Full);
        println!("(hand count, orbit_count) at the check step: f32 {a:?}, f64 {b:?}");
    }

    /// `θ̃` replayed from the stored path through the kernel's hold with each point mapped by `f`.
    #[cfg(feature = "controls")]
    fn replay(
        ic: &Ic<f64>,
        states: &[SimStateBaseOf<f64>],
        f: fn([f64; 3]) -> [f64; 3],
    ) -> Vec<f64> {
        let mut theta = 0.0;
        let mut code = NO_REFERENCE;
        let mut out = vec![theta];
        for k in 1..states.len() {
            let prev = f(shape(states[k - 1].r, ic.m));
            let n = f(shape(states[k].r, ic.m));
            let pi = config_in_disc(states[k - 1].r, ic.m, r_pole());
            let ni = config_in_disc(states[k].r, ic.m, r_pole());
            (theta, code) = theta_hold(theta, code, prev, pi, n, ni);
            out.push(theta);
        }
        out
    }

    negative_control!(
    theta_unwrap_real_orbit_hand_count,
    "θ̃ with its sense reversed (v negated) passes orbit_count and the mirror, and fails the direction",
    expected = "(direction)",
    {
        check_orbit::<f64>(
            |ic, s| replay(ic, s, |n| [n[0], -n[1], n[2]]),
            read_retro,
            Mirror::Full,
        );
    }
);

    // Test 8's three further controls, each on its own test of the same check at f64 (one control per test).

    #[test]
    fn theta_unwrap_mirror_retrograde() {
        check_orbit::<f64>(stored_theta, read_retro, Mirror::Full);
    }

    negative_control!(
        theta_unwrap_mirror_retrograde,
        "retrograde computed from sign(L_z) differs across the mirror pair",
        expected = "(mirror retrograde)",
        {
            check_orbit::<f64>(stored_theta, |_, lz| lz < 0.0, Mirror::Full);
        }
    );

    #[test]
    fn theta_unwrap_mirror_theta() {
        check_orbit::<f64>(stored_theta, read_retro, Mirror::Full);
    }

    negative_control!(
        theta_unwrap_mirror_theta,
        "θ̃ read from w (the longitude of (u, w)) is not identical across the mirror pair",
        expected = "(mirror θ̃)",
        {
            check_orbit::<f64>(
                |ic, s| replay(ic, s, |n| [n[0], n[2], n[1]]),
                read_retro,
                Mirror::Full,
            );
        }
    );

    #[test]
    fn theta_unwrap_mirror_lz() {
        check_orbit::<f64>(stored_theta, read_retro, Mirror::Full);
    }

    negative_control!(
        theta_unwrap_mirror_lz,
        "a positions-only mirror of a state with nonzero y-momenta does not negate L_z",
        expected = "(mirror L_z)",
        {
            check_orbit::<f64>(stored_theta, read_retro, Mirror::PositionsOnly);
        }
    );
}
