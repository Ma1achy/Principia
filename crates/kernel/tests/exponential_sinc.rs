//! The shape sphere's exponential sinc, `kernel::Real::sinc`: at
//! f32 it never reads the backend's `sin` near 0, and at f64 its bits do not move.
//! - `exponential_sinc_f64_is_sin_over_r`: at f64 it is `sin(r)/r`, the pinned libm's `sin`, bit for bit, on fuzzed
//!   `r`; an ungated form moves a bit, its control.
//! - `exponential_sinc_f64_map_bits`: `exponential` at f64 is the line's old form, bit for bit, on fuzzed frames and at
//!   `r = 0`.
//! - `exponential_sinc_f32_within_the_bound`: at f32, on the CPU, within `sinc_bound` of the f64 value on fuzzed `r` and
//!   across the cut, printing the worst on each side. `exponential_sinc_f32_exhaustive`, ignored, does so on every f32
//!   below 4 (too slow for CI; `cargo test --release -p kernel --test exponential_sinc -- --ignored`).
//! - `exponential_sinc_backend_sin_of_zero`: with the backend's `sin` emulated as 0 near 0, the measured case, the
//!   old form gives `k = 0` and the new one its value.
//! - `exponential_sinc_cut_boundary`: the cut itself takes `sin(r)/r`, the next `r²` below it the series, `r² = 0` gives
//!   1 exactly, and the generated cut is the register's squared.
//! - `exponential_sinc_f32_map_reads_the_form`: `exponential` at f32 is `cos(r)·n₀ + k·d` with `k` the form on its `‖d‖²`.
//! - `exponential_sinc_fragment_regenerated`: `crates/render/wgsl/decode.wgsl` holds the form's cut and coefficients;
//!   `cargo xtask build-kernel` is what checks the whole file against the source.

use std::thread;

use kernel::chart::shape_sphere::{exponential, sinc_f32, sinc_of};
use kernel::generated::constants::{SINC_CUT2_F32, SINC_SERIES_F32};
use kernel::Real;
use validation::{negative_control, SINC_BOUND, SINC_CUT};

/// The axes the map tests turn into their fuzzed frames.
const FRAME: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// `2⁻¹¹`, the absolute bound WGSL puts on `sin`: a conforming backend may return 0 up to here.
const BACKEND_BOUND: f32 = 1.0 / 2048.0;

/// The measured radius: the failing test's pixel, where the backend's `sin(1.00005e-7)` is read to have returned 0.
const MEASURED_R: f32 = 1.00005e-7;

/// A small seeded generator: the draws repeat from run to run.
struct Draws(u64);

impl Draws {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// In `[0, 1)`.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Log-uniform in `[2^lo, 2^hi)`.
    fn log(&mut self, lo: f64, hi: f64) -> f64 {
        (lo + (hi - lo) * self.unit()).exp2()
    }
}

/// `sin r/r` at f64.
fn truth(r: f32) -> f64 {
    let r = f64::from(r);
    r.sin() / r
}

/// The fuzzed radii: uniform and log-uniform through `(0, 4)`, and the 4096 f32s on each side of the cut.
fn radii() -> Vec<f32> {
    let mut draws = Draws(0x9E37_79B9_7F4A_7C15);
    let mut out = Vec::new();
    for _ in 0..1 << 20 {
        out.push((4.0 * draws.unit()) as f32);
        out.push(draws.log(-40.0, 2.0) as f32);
    }
    let cut = (SINC_CUT.number() as f32).to_bits();
    out.extend(((cut - 4096)..(cut + 4096)).map(f32::from_bits));
    out.retain(|r| *r > 0.0);
    out
}

/// The worst errors, in f32 eps relative to the f64 value, below the cut and from it up.
#[derive(Clone, Copy, Debug, Default)]
struct Worst {
    below: f64,
    above: f64,
}

/// `form(r, r²)` is within `sinc_bound` of the f64 `sin r/r` at each of `rs`; the worst on each side of the cut.
fn check_bound(form: fn(f32, f32) -> f32, rs: impl Iterator<Item = f32>) -> Worst {
    let bound = SINC_BOUND.number();
    let eps = f64::from(f32::EPSILON);
    let mut worst = Worst::default();
    for r in rs {
        let square = r * r;
        let t = truth(r);
        let err = ((f64::from(form(r, square)) - t) / t).abs() / eps;
        assert!(
            err <= bound,
            "at r = {r:e} the f32 sinc is {err} eps from the f64 sin r/r {t:e}, over REQ-DEC-054's {bound}"
        );
        let side = if square < SINC_CUT2_F32 {
            &mut worst.below
        } else {
            &mut worst.above
        };
        *side = side.max(err);
    }
    worst
}

/// The f32 form, through `Real`'s gate.
fn gated(r: f32, square: f32) -> f32 {
    Real::sinc(r, square)
}

/// A one-term series with the form's cut, too short to stay within the bound.
#[cfg(feature = "controls")]
fn short_series(r: f32, square: f32) -> f32 {
    if square < SINC_CUT2_F32 {
        1.0 - square / 6.0
    } else {
        r.sin() / r
    }
}

#[test]
fn exponential_sinc_f32_within_the_bound() {
    let worst = check_bound(gated, radii().into_iter());
    println!("{worst:?}");
    // Both sides are sampled, so the check above read both forms.
    assert!(worst.below > 0.0 && worst.above > 0.0, "{worst:?}");
}

negative_control!(
    exponential_sinc_f32_within_the_bound,
    "a series one term long, at the same cut, must leave REQ-DEC-054's bound",
    expected = "eps from the f64 sin r/r",
    {
        check_bound(short_series, radii().into_iter());
    }
);

/// Every f32 in `(0, 4)`, on as many threads as the machine has.
fn check_every_f32(form: fn(f32, f32) -> f32) -> Worst {
    let end = 4.0f32.to_bits();
    let threads = thread::available_parallelism().map_or(1, |n| n.get() as u32);
    let chunk = end / threads + 1;
    let per = thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|k| {
                s.spawn(move || {
                    let lo = (k * chunk).max(1);
                    let hi = ((k + 1) * chunk).min(end);
                    check_bound(form, (lo..hi).map(f32::from_bits))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a sweep thread panicked"))
            .collect::<Vec<_>>()
    });
    per.into_iter().fold(Worst::default(), |a, b| Worst {
        below: a.below.max(b.below),
        above: a.above.max(b.above),
    })
}

#[test]
#[ignore = "every f32 below 4: run with --release -- --ignored (the module's note)"]
fn exponential_sinc_f32_exhaustive() {
    println!("{:?}", check_every_f32(gated));
}

negative_control!(
    exponential_sinc_f32_exhaustive,
    "the exhaustive sweep's check, on a slice of it, must refuse the short series",
    expected = "eps from the f64 sin r/r",
    {
        check_bound(short_series, (0x3E7F_0000..0x3E80_0000).map(f32::from_bits));
    }
);

/// A form of `sin r/r` at f64, `square` the `r²`, is `sin(r)/r`, bit for bit, on fuzzed `r`.
fn check_f64(form: fn(f64, f64) -> f64) {
    let mut draws = Draws(0xD1B5_4A32_D192_ED03);
    for i in 0..1u32 << 20 {
        let r = if i % 2 == 0 {
            4.0 * draws.unit()
        } else {
            draws.log(-60.0, 2.0)
        };
        if r == 0.0 {
            continue;
        }
        let (got, old) = (form(r, r * r), libm::sin(r) / r);
        assert_eq!(
            got.to_bits(),
            old.to_bits(),
            "at r = {r:e} the f64 sinc {got:e} is not sin(r)/r {old:e}, bit for bit"
        );
    }
}

/// The series and cut with no gate on the precision, at f64: what the gate on the precision keeps out.
#[cfg(feature = "controls")]
fn ungated(r: f64, square: f64) -> f64 {
    if square < f64::from(SINC_CUT2_F32) {
        let [a, b, c] = SINC_SERIES_F32.map(f64::from);
        1.0 + square * (a + square * (b + square * c))
    } else {
        r.sin() / r
    }
}

#[test]
fn exponential_sinc_f64_is_sin_over_r() {
    check_f64(Real::sinc);
}

negative_control!(
    exponential_sinc_f64_is_sin_over_r,
    "the form with no gate on the precision must move an f64 bit",
    expected = "bit for bit",
    check_f64(ungated)
);

/// A frame `(n₀, e₁, e₂)` turned from the axes by `a`, `b`, `c`, so that every component of `d` is in play.
fn frame(a: f64, b: f64, c: f64) -> [[f64; 3]; 3] {
    let turn = |v: [f64; 3]| {
        let (sa, ca) = a.sin_cos();
        let (sb, cb) = b.sin_cos();
        let (sc, cc) = c.sin_cos();
        let v = [ca * v[0] - sa * v[1], sa * v[0] + ca * v[1], v[2]];
        let v = [cb * v[0] + sb * v[2], v[1], cb * v[2] - sb * v[0]];
        [v[0], cc * v[1] - sc * v[2], sc * v[1] + cc * v[2]]
    };
    FRAME.map(turn)
}

/// `exponential`'s plain line at f64 (`sin r/r`, no series), its offset and radius as the map forms them, its `sin`
/// and `cos` the pinned libm's.
fn old_map(n0: [f64; 3], e1: [f64; 3], e2: [f64; 3], s: f64, u: f64, v: f64) -> [f64; 3] {
    let (a, b) = ((u + u - 1.0) * s, (v + v - 1.0) * s);
    let d = [0, 1, 2].map(|i| a * e1[i] + b * e2[i]);
    let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let c = libm::cos(r);
    let k = if r == 0.0 { 1.0 } else { libm::sin(r) / r };
    [0, 1, 2].map(|i| c * n0[i] + k * d[i])
}

/// The exponential map at f64, `(n₀, e₁, e₂, s, u, v)`.
type Map64 = fn([f64; 3], [f64; 3], [f64; 3], f64, f64, f64) -> [f64; 3];

/// `map` at f64 is the line's old form, bit for bit, on fuzzed frames, at `r` of every size and at `r = 0`.
fn check_map_f64(map: Map64) {
    let mut draws = Draws(0xA076_1D64_78BD_642F);
    for i in 0..1u32 << 16 {
        let [n0, e1, e2] = frame(draws.unit() * 6.0, draws.unit() * 6.0, draws.unit() * 6.0);
        let s = draws.log(-30.0, 1.0);
        let (u, v) = if i % 16 == 0 {
            (0.5, 0.5)
        } else {
            (draws.unit(), draws.unit())
        };
        let (got, old) = (map(n0, e1, e2, s, u, v), old_map(n0, e1, e2, s, u, v));
        assert_eq!(
            got.map(f64::to_bits),
            old.map(f64::to_bits),
            "at (u, v) = ({u}, {v}), s = {s:e}, the f64 map {got:?} is not the old form {old:?}, bit for bit"
        );
    }
}

#[test]
fn exponential_sinc_f64_map_bits() {
    check_map_f64(exponential);
    let n0 = [0.6, 0.0, 0.8];
    let at_centre = exponential(n0, [0.0, 1.0, 0.0], [-0.8, 0.0, 0.6], 1.0, 0.5, 0.5);
    assert_eq!(at_centre, n0, "r = 0 gives n₀ exactly");
}

negative_control!(
    exponential_sinc_f64_map_bits,
    "the old map with the ungated form in its k must move an f64 bit",
    expected = "bit for bit",
    check_map_f64(|n0, e1, e2, s, u, v| {
        let (a, b) = ((u + u - 1.0) * s, (v + v - 1.0) * s);
        let d = [0, 1, 2].map(|i| a * e1[i] + b * e2[i]);
        let z = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let r = z.sqrt();
        let k = if r == 0.0 { 1.0 } else { ungated(r, z) };
        [0, 1, 2].map(|i| r.cos() * n0[i] + k * d[i])
    })
);

/// The backend `sin` of the measured case: 0 up to the absolute bound, where a conforming `sin` may be.
fn flat_sin(r: f32) -> f32 {
    if r <= BACKEND_BOUND {
        0.0
    } else {
        r.sin()
    }
}

/// The plain line, `sin r/r` with no series, on the emulated `sin`.
fn old_form(sin_r: f32, r: f32, _square: f32) -> f32 {
    if r == 0.0 {
        1.0
    } else {
        sin_r / r
    }
}

/// `form` on the emulated `sin` is `sin r/r` near 0, within the bound, at the measured radius and through to the bound.
fn check_flat_sin(form: fn(f32, f32, f32) -> f32) {
    let eps = f64::from(f32::EPSILON);
    let mut draws = Draws(0x8BB8_4B93_962E_ACC9);
    let rs = (0..1 << 16).map(|_| draws.log(-24.0, -11.0) as f32);
    for r in [MEASURED_R, BACKEND_BOUND].into_iter().chain(rs) {
        let k = form(flat_sin(r), r, r * r);
        assert!(k != 0.0, "at r = {r:e} the backend's sin of 0 gives k = 0");
        let err = ((f64::from(k) - truth(r)) / truth(r)).abs() / eps;
        assert!(
            err <= SINC_BOUND.number(),
            "at r = {r:e}, k = {k:e}, {err} eps"
        );
    }
}

#[test]
fn exponential_sinc_backend_sin_of_zero() {
    check_flat_sin(sinc_of);
    assert_eq!(
        old_form(flat_sin(MEASURED_R), MEASURED_R, 0.0),
        0.0,
        "the emulated sin is the card's: the old form's k is 0 at RQ-687's radius"
    );
}

negative_control!(
    exponential_sinc_backend_sin_of_zero,
    "the line before R-696, on the backend's sin of 0, must give k = 0",
    expected = "the backend's sin of 0 gives k = 0",
    check_flat_sin(old_form)
);

/// `form`'s boundary: the cut's `r²` itself reads `sin_r`, the next `r²` below it does not, and `r² = 0` gives 1 exactly.
fn check_boundary(form: fn(f32, f32, f32) -> f32) {
    let (r, sin_r) = (SINC_CUT.number() as f32, 0.125);
    let at_cut = form(sin_r, r, SINC_CUT2_F32);
    assert_eq!(
        at_cut,
        sin_r / r,
        "the cut's own r² reads the backend's sin"
    );
    let below = f32::from_bits(SINC_CUT2_F32.to_bits() - 1);
    let k = form(sin_r, r, below);
    assert_eq!(
        k,
        sinc_of(f32::NAN, r, below),
        "below the cut no sin is read"
    );
    assert!(!k.is_nan(), "below the cut no sin is read: {k}");
    assert_eq!(form(f32::NAN, 0.0, 0.0), 1.0, "r² = 0 gives 1 exactly");
}

/// The cut taken at `≤`.
#[cfg(feature = "controls")]
fn cut_inclusive(sin_r: f32, r: f32, square: f32) -> f32 {
    if square <= SINC_CUT2_F32 {
        sinc_of(f32::NAN, r, 0.0)
    } else {
        sin_r / r
    }
}

#[test]
fn exponential_sinc_cut_boundary() {
    check_boundary(sinc_of);
    let cut = SINC_CUT.number();
    assert_eq!(
        f64::from(SINC_CUT2_F32),
        cut * cut,
        "the register's cut, squared"
    );
    assert!(
        SINC_CUT.number() > f64::from(BACKEND_BOUND),
        "above the cut the backend's sin cannot conform and be 0"
    );
}

negative_control!(
    exponential_sinc_cut_boundary,
    "the cut taken at ≤ must be found",
    expected = "the cut's own r² reads the backend's sin",
    check_boundary(cut_inclusive)
);

/// `form(d, r²)`, the map's `k` for offset `d`, is `exponential`'s at f32 on fuzzed frames: the point's bits are
/// `cos(r)·n₀ + k·d` with `d` and `r` formed as the map forms them.
fn check_map_f32(k_of: fn(r: f32, d: [f32; 3]) -> f32) {
    let mut draws = Draws(0xE703_7ED1_A0B4_28DB);
    for _ in 0..1 << 16 {
        let [n0, e1, e2] = frame(draws.unit() * 6.0, draws.unit() * 6.0, draws.unit() * 6.0)
            .map(|v| v.map(|x| x as f32));
        let s = draws.log(-22.0, 1.0) as f32;
        let (u, v) = (draws.unit() as f32, draws.unit() as f32);
        let (a, b) = ((u + u - 1.0) * s, (v + v - 1.0) * s);
        let d = [0, 1, 2].map(|i| a * e1[i] + b * e2[i]);
        let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let (c, k) = (Real::cosine(r), k_of(r, d));
        let want = [0, 1, 2].map(|i| c * n0[i] + k * d[i]);
        let got = exponential(n0, e1, e2, s, u, v);
        assert_eq!(
            got.map(f32::to_bits),
            want.map(f32::to_bits),
            "at r = {r:e} the f32 map {got:?} is not cos(r)·n₀ + k·d {want:?} with the form's k"
        );
    }
}

/// `‖d‖²` as the map forms it for the cut, its `fma` chain.
fn square_of(d: [f32; 3]) -> f32 {
    d[2].mul_add(d[2], d[1].mul_add(d[1], d[0] * d[0]))
}

#[test]
fn exponential_sinc_f32_map_reads_the_form() {
    check_map_f32(|r, d| sinc_f32(r, square_of(d)));
}

negative_control!(
    exponential_sinc_f32_map_reads_the_form,
    "the f32 map compared with the line before R-696 must differ in a bit",
    expected = "with the form's k",
    check_map_f32(|r, _| Real::sine(r) / r)
);

/// The fragment's WGSL holds the form: the cut and each coefficient, written as naga writes an f32.
fn check_fragment(wgsl: &str) {
    for value in [
        SINC_CUT2_F32,
        SINC_SERIES_F32[0],
        SINC_SERIES_F32[1],
        SINC_SERIES_F32[2],
    ] {
        let literal = format!("{value:?}f");
        assert!(
            wgsl.contains(&literal),
            "decode.wgsl holds no {literal}: regenerate it, `cargo xtask build-kernel --bless`"
        );
    }
}

#[test]
fn exponential_sinc_fragment_regenerated() {
    check_fragment(include_str!("../../render/wgsl/decode.wgsl"));
}

negative_control!(
    exponential_sinc_fragment_regenerated,
    "the line before R-696 as WGSL holds none of the form's numbers",
    expected = "regenerate it",
    check_fragment("let k = select((sin(r) / r), 1f, (r == 0f));")
);

/// The exponential sinc, written from the spec (the f32 exponential sinc reads no backend `sin` near 0, at
/// f64 the line's bits do not move, and the series has its cut and bound), not from the implementation. The kernel
/// decode stage's half, the same failure run through the built kernel's WGSL with the backend's `sin` emulated as 0, is
/// in `crates/validation/tests/_gpu.rs` (`flat_sin_keeps_rho_angle_near_the_lambda_pole`).
///
/// - `exponential_sinc_f64_is_the_old_line`: at f64 `exponential` and `ShapeSphere::point` are the plain `sin r/r`
///   line, bit for bit, on fuzzed frames, at `r = 0`, with signed zeros, and at subnormal and large `r`. Control: the
///   form with no gate on the precision moves a bit.
/// - `exponential_sinc_f32_bound`: at f32, within `sinc_bound` of the f64 `sin r/r`, relative, on every f32 within
///   about 20% of the cut, on fuzzed `r` through `(0, 32)` from the subnormals up, and on the neighbours of π, 2π and
///   WGSL's bound, with the `r²` one ulp either side of `r·r`, since the map forms `r²` by another chain than `r`.
///   Control: the same series with the cut at 1 leaves the bound.
/// - `exponential_sinc_series_coefficients`: the coefficients are `−1/3!`, `1/5!`, `−1/7!`, each the nearest f32, and
///   the cut's square is exact at f32. Control: a coefficient one digit off.
/// - `exponential_sinc_reads_no_sin_below_the_cut`: below the cut no value of the backend's `sin`, NaN, an infinity or
///   a wrong number, reaches `k`, on `r` from the measured radius through WGSL's `2⁻¹¹` to the last f32 below the cut.
///   Control: the plain `sin r/r` line.
/// - `exponential_sinc_on_a_conforming_backend`: with the worst `sin` WGSL's absolute `2⁻¹¹` allows, `k` is positive
///   and within `2⁻¹¹/c` of `sin r/r` at every `r` up to 3, so `k` is never the 0 measured on a backend.
///   Control: a cut below WGSL's bound.
/// - `exponential_sinc_f32_point`: at f32 `ShapeSphere::point` on the exponential map is `cos(r)·n₀ + k·d` with `k`
///   the series-and-cut form, on `r` down to where `r²` underflows, and `n₀` exactly at `(½, ½)`. Control: the plain
///   `sin r/r` line.
///
/// **Domain** (pitfalls §10): the sinc and the point it feeds, stateless, on the CPU; the measured backend is emulated.
mod sinc_spec {
    use kernel::chart::shape_sphere::{exponential, sinc_f32, sinc_of};
    use kernel::chart::{ShapeMap, ShapeSphere};
    use kernel::generated::constants::{SINC_CUT2_F32, SINC_SERIES_F32};
    use kernel::Real;
    use validation::{negative_control, SINC_BOUND, SINC_CUT};

    /// WGSL's absolute bound on `sin`, `2⁻¹¹` (the spec's "near 0"; the register's `sinc_cut` note).
    const WGSL_SIN: f32 = 1.0 / 2048.0;

    /// The measured radius, the failing pixel's, where a backend's `sin` read 0.
    const CARD_R: f32 = 1.00005e-7;

    /// A form of the f32 `sin r/r` from the backend's `sin r`: `(sin_r, r, r²)`.
    type FromSin = fn(f32, f32, f32) -> f32;

    /// A form of the f32 `sin r/r` from `(r, r²)`.
    type Form = fn(f32, f32) -> f32;

    /// The exponential map at f64, `(n₀, e₁, e₂, s, u, v)`.
    type Map64 = fn([f64; 3], [f64; 3], [f64; 3], f64, f64, f64) -> [f64; 3];

    /// SplitMix64: seeded, so the draws repeat from run to run.
    struct Draws(u64);

    impl Draws {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        /// In `[0, 1)`.
        fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }

        /// Log-uniform in `[2^lo, 2^hi)`.
        fn log(&mut self, lo: f64, hi: f64) -> f64 {
            (lo + (hi - lo) * self.unit()).exp2()
        }
    }

    /// `sin r/r` at f64, the spec's reference.
    fn truth(r: f32) -> f64 {
        let r = f64::from(r);
        r.sin() / r
    }

    /// `1 − z/3! + z²/5! − z³/7!` at f32, written from the spec's form, with the literals of the factorials.
    fn series(z: f32) -> f32 {
        let (c1, c2, c3) = (-1.0 / 6.0f32, 1.0 / 120.0f32, -1.0 / 5040.0f32);
        z.mul_add(z.mul_add(z.mul_add(c3, c2), c1), 1.0)
    }

    /// `form` is within `sinc_bound` of the f64 `sin r/r` at `r`, `z` its `r²`.
    fn within_bound(form: Form, r: f32, z: f32) {
        let t = truth(r);
        let err = ((f64::from(form(r, z)) - t) / t).abs() / f64::from(f32::EPSILON);
        assert!(
            err <= SINC_BOUND.number(),
            "at r = {r:e}, r² = {z:e}, the f32 sinc is {err} eps from the f64 sin r/r {t:e}"
        );
    }

    /// The neighbours of `x`, `n` f32s each side.
    fn around(x: f32, n: i32) -> impl Iterator<Item = f32> {
        (-n..=n).map(move |k| f32::from_bits(x.to_bits().wrapping_add_signed(k)))
    }

    /// The bound's radii: fuzzed through `(0, 32)` and from the subnormals up, and the neighbours of the places that matter.
    fn radii() -> Vec<f32> {
        use std::f32::consts::PI;
        let mut draws = Draws(0x0123_4567_89AB_CDEF);
        let mut out: Vec<f32> = (0..1 << 18)
            .flat_map(|_| [(32.0 * draws.unit()) as f32, draws.log(-149.0, 5.0) as f32])
            .collect();
        for x in [PI, 2.0 * PI, WGSL_SIN, CARD_R, SINC_CUT.number() as f32] {
            out.extend(around(x, 64));
        }
        out.retain(|r| *r > 0.0);
        out
    }

    /// The bound on `form` at every radius, and on every f32 within about 20% of the cut.
    fn check_bound(form: Form) {
        for r in radii() {
            let z = r * r;
            within_bound(form, r, z);
            if z > 0.0 {
                within_bound(form, r, z.next_up());
                within_bound(form, r, z.next_down());
            }
        }
        let cut = SINC_CUT.number() as f32;
        for bits in (0.8 * cut).to_bits()..(1.2 * cut).to_bits() {
            let r = f32::from_bits(bits);
            within_bound(form, r, r * r);
        }
    }

    /// The series with its cut moved up to `r = 1`, past where four terms hold.
    #[cfg(feature = "controls")]
    fn wide_cut(r: f32, z: f32) -> f32 {
        if z < 1.0 {
            series(z)
        } else {
            Real::sine(r) / r
        }
    }

    #[test]
    fn exponential_sinc_f32_bound() {
        check_bound(sinc_f32);
    }

    negative_control!(
        exponential_sinc_f32_bound,
        "four terms with the cut at 1 must leave's bound",
        expected = "eps from the f64 sin r/r",
        check_bound(wide_cut)
    );

    /// The coefficients are the nearest f32s of the factorials' reciprocals, and the cut's square is exact.
    fn check_coefficients(got: [f32; 3]) {
        let want = [-1.0 / 6.0f64, 1.0 / 120.0, -1.0 / 5040.0].map(|c| c as f32);
        assert_eq!(
            got.map(f32::to_bits),
            want.map(f32::to_bits),
            "the series' coefficients {got:?} are not the nearest f32s {want:?}"
        );
        let cut = SINC_CUT.number();
        assert_eq!(f64::from(SINC_CUT2_F32), cut * cut, "the cut's square");
    }

    #[test]
    fn exponential_sinc_series_coefficients() {
        check_coefficients(SINC_SERIES_F32);
    }

    negative_control!(
        exponential_sinc_series_coefficients,
        "a coefficient one digit off must be found",
        expected = "are not the nearest f32s",
        check_coefficients([SINC_SERIES_F32[0], 0.008_333, SINC_SERIES_F32[2]])
    );

    /// `form` at `r < cut`, on any value of the backend's `sin`, gives the same bits.
    fn check_no_read(form: FromSin) {
        let cut = SINC_CUT.number() as f32;
        let mut draws = Draws(0xFEDC_BA98_7654_3210);
        let fuzzed = (0..1 << 16).map(|_| draws.log(-30.0, -2.0) as f32);
        let edges = around(WGSL_SIN, 8)
            .chain(around(CARD_R, 8))
            .chain([cut.next_down()]);
        for r in fuzzed.chain(edges).filter(|r| r * r < SINC_CUT2_F32) {
            let z = r * r;
            let base = form(0.0, r, z);
            assert!(
                base != 0.0,
                "at r = {r:e} the backend's sin of 0 gives k = 0"
            );
            for sin_r in [f32::NAN, f32::INFINITY, -f32::INFINITY, -1.0, 1.0, 1e30, r] {
                assert_eq!(
                    form(sin_r, r, z).to_bits(),
                    base.to_bits(),
                    "at r = {r:e} the backend's sin, {sin_r:e}, reached k"
                );
            }
        }
    }

    /// The plain `sin r/r` line.
    #[cfg(feature = "controls")]
    fn old_line(sin_r: f32, r: f32, _z: f32) -> f32 {
        sin_r / r
    }

    /// The series-and-cut form with its cut below WGSL's bound on `sin`.
    #[cfg(feature = "controls")]
    fn low_cut(sin_r: f32, r: f32, z: f32) -> f32 {
        if r < WGSL_SIN / 2.0 {
            series(z)
        } else {
            sin_r / r
        }
    }

    #[test]
    fn exponential_sinc_reads_no_sin_below_the_cut() {
        check_no_read(sinc_of);
    }

    negative_control!(
        exponential_sinc_reads_no_sin_below_the_cut,
        "the line before reads the backend's sin at's radius",
        expected = "the backend's sin of 0 gives k = 0",
        check_no_read(old_line)
    );

    /// `form` on the worst `sin` a conforming backend may return, `sin r − 2⁻¹¹` kept at 0 or above, is positive and within
    /// `2⁻¹¹/c` of `sin r/r`, on `r` from below the measured radius to 3, short of π, where `sin r` itself reaches `2⁻¹¹`.
    fn check_conforming(form: FromSin) {
        let c = SINC_CUT.number();
        let allowance = f64::from(WGSL_SIN) / c;
        let mut draws = Draws(0x0F0F_F0F0_3C3C_C3C3);
        for _ in 0..1 << 18 {
            let r = if draws.next() & 1 == 0 {
                draws.log(-25.0, 1.5) as f32
            } else {
                (3.0 * draws.unit()) as f32
            };
            if r == 0.0 {
                continue;
            }
            let worst = (r.sin() - WGSL_SIN).max(0.0);
            let k = form(worst, r, r * r);
            assert!(
                k > 0.0,
                "at r = {r:e} the worst conforming sin gives k = {k:e}"
            );
            let err = (f64::from(k) - truth(r)).abs();
            assert!(
            err <= allowance,
            "at r = {r:e} the worst conforming sin moves k by {err:e}, over 2⁻¹¹/c = {allowance:e}"
        );
        }
    }

    #[test]
    fn exponential_sinc_on_a_conforming_backend() {
        check_conforming(sinc_of);
    }

    negative_control!(
        exponential_sinc_on_a_conforming_backend,
        "a cut below WGSL's bound must let the worst conforming sin set k to 0",
        expected = "the worst conforming sin",
        check_conforming(low_cut)
    );

    /// The plain `sin r/r` line at f64, with `d` and `r` as it formed them, the sinc and all.
    fn line_f64(n0: [f64; 3], e1: [f64; 3], e2: [f64; 3], s: f64, u: f64, v: f64) -> [f64; 3] {
        let (a, b) = ((u + u - 1.0) * s, (v + v - 1.0) * s);
        let d = [0, 1, 2].map(|i| a * e1[i] + b * e2[i]);
        let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        // the pinned libm's `cos` and `sin`, the f64 path's
        let c = libm::cos(r);
        let k = if r == 0.0 { 1.0 } else { libm::sin(r) / r };
        [0, 1, 2].map(|i| c * n0[i] + k * d[i])
    }

    /// The same with the series and cut in its `k` and no gate on the precision.
    #[cfg(feature = "controls")]
    fn ungated_f64(n0: [f64; 3], e1: [f64; 3], e2: [f64; 3], s: f64, u: f64, v: f64) -> [f64; 3] {
        let (a, b) = ((u + u - 1.0) * s, (v + v - 1.0) * s);
        let d = [0, 1, 2].map(|i| a * e1[i] + b * e2[i]);
        let z = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        let r = z.sqrt();
        let c = libm::cos(r);
        let [c1, c2, c3] = SINC_SERIES_F32.map(f64::from);
        let k = if r == 0.0 {
            1.0
        } else if z < f64::from(SINC_CUT2_F32) {
            1.0 + z * (c1 + z * (c2 + z * c3))
        } else {
            libm::sin(r) / r
        };
        [0, 1, 2].map(|i| c * n0[i] + k * d[i])
    }

    /// The f64 map through the chart.
    fn through_point(n0: [f64; 3], e1: [f64; 3], e2: [f64; 3], s: f64, u: f64, v: f64) -> [f64; 3] {
        sphere(n0, e1, e2, s).point(u, v)
    }

    /// The chart on the exponential map, the blocks the map does not read at their defaults.
    fn sphere<P: From<f32> + Copy>(n0: [P; 3], e1: [P; 3], e2: [P; 3], scale: P) -> ShapeSphere<P> {
        let zero = P::from(0.0);
        ShapeSphere {
            map: ShapeMap::Exponential,
            n0,
            e1,
            e2,
            scale,
            inertia: P::from(1.0),
            phase: zero,
            z_mass: [zero; 2],
            z_mom: [zero; 4],
        }
    }

    /// `map` at f64 is the old line, bit for bit, on fuzzed turned frames and at the edges.
    fn check_f64(map: Map64) {
        let same = |n0, e1, e2, s, u, v| {
            let (got, old) = (map(n0, e1, e2, s, u, v), line_f64(n0, e1, e2, s, u, v));
            assert_eq!(
            got.map(f64::to_bits),
            old.map(f64::to_bits),
            "at s = {s:e}, (u, v) = ({u}, {v}): the f64 map {got:?} is not the old line {old:?}, bit for bit"
        );
        };
        let mut draws = Draws(0x1357_9BDF_0246_8ACE);
        for i in 0..1u32 << 17 {
            let (ca, sa) = (draws.unit() * 7.0).sin_cos();
            let (cb, sb) = (draws.unit() * 7.0).sin_cos();
            let n0 = [ca * cb, sa * cb, sb];
            let e1 = [-sa, ca, 0.0];
            let e2 = [-ca * sb, -sa * sb, cb];
            let s = match i % 4 {
                0 => draws.log(-1074.0, 1.0),
                1 => draws.log(-3.0, 20.0),
                _ => draws.log(-30.0, 1.0),
            };
            same(n0, e1, e2, s, draws.unit(), draws.unit());
        }
        // r = 0, with every sign of the zeros, at the centre and at a zero extent.
        for z in [0.0, -0.0] {
            for sign in [1.0, -1.0] {
                let n0 = [sign, z, -z];
                let (e1, e2) = ([z, 1.0, 0.0], [0.0, z, sign]);
                same(n0, e1, e2, 1.0, 0.5, 0.5);
                same(n0, e1, e2, 0.0, 0.25, 0.75);
                same(n0, e1, e2, z, 0.75, 0.25);
            }
        }
    }

    #[test]
    fn exponential_sinc_f64_is_the_old_line() {
        check_f64(exponential);
        check_f64(through_point);
    }

    negative_control!(
        exponential_sinc_f64_is_the_old_line,
        "the form with no gate on the precision must move an f64 bit",
        expected = "bit for bit",
        check_f64(ungated_f64)
    );

    /// The series-and-cut `k`, written from the spec: 1 at `r = 0`, the series below the cut on `z`, `r²` by its `fma`
    /// chain, and the kernel's `sin r/r` from it up.
    fn form_k(r: f32, z: f32) -> f32 {
        if r == 0.0 {
            1.0
        } else if z < SINC_CUT2_F32 {
            series(z)
        } else {
            Real::sine(r) / r
        }
    }

    /// The f32 point is `cos(r)·n₀ + k·d`, `k = k_of(r, r²)`, bit for bit, on fuzzed extents down to where `r²` underflows.
    fn check_point(k_of: Form) {
        let mut draws = Draws(0x2468_ACE0_1357_9BDF);
        for _ in 0..1 << 17 {
            let (sa, ca) = (draws.unit() as f32 * 7.0).sin_cos();
            let n0 = [ca, sa, 0.0];
            let (e1, e2) = ([-sa, ca, 0.0], [0.0, 0.0, 1.0]);
            let s = draws.log(-110.0, 1.0) as f32;
            let (u, v) = (draws.unit() as f32, draws.unit() as f32);
            let (a, b) = ((u + u - 1.0) * s, (v + v - 1.0) * s);
            let d = [0, 1, 2].map(|i| a * e1[i] + b * e2[i]);
            let r = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let z = d[2].mul_add(d[2], d[1].mul_add(d[1], d[0] * d[0]));
            let (c, k) = (Real::cosine(r), k_of(r, z));
            let want = [0, 1, 2].map(|i| c * n0[i] + k * d[i]);
            let got = sphere(n0, e1, e2, s).point(u, v);
            assert_eq!(
                got.map(f32::to_bits),
                want.map(f32::to_bits),
                "at r = {r:e} the f32 point {got:?} is not cos(r)·n₀ + k·d {want:?}"
            );
        }
        let n0 = [0.6, 0.0, 0.8];
        let centre = sphere(n0, [0.0, 1.0, 0.0], [-0.8, 0.0, 0.6], 1.0).point(0.5, 0.5);
        assert_eq!(centre, n0, "r = 0 gives n₀ exactly");
    }

    #[test]
    fn exponential_sinc_f32_point() {
        check_point(form_k);
    }

    negative_control!(
        exponential_sinc_f32_point,
        "the line before must differ from the f32 point in a bit",
        expected = "is not cos(r)·n₀ + k·d",
        check_point(|r, _| if r == 0.0 { 1.0 } else { Real::sine(r) / r })
    );
}
