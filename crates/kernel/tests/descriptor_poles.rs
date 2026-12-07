//! The descriptor's pole values, selected, never divided (dd_decoder §3.6, "Each producer selects its pole
//! value"; `kernel::decode::descriptor`, `kernel::real::IeeeBits`), natively at f32 and f64:
//! - `ieee_bits`: `or_pos_inf` and `or_neg_inf` give `±∞`'s integer pattern where their condition holds and `self`'s
//!   bits, unchanged, where it doesn't; `non_finite_bits` is true exactly on an exponent field of all ones.
//! - `descriptor_poles`: on `(m, r, p)` built at each pole, `rho_ratio` stores `+∞`'s bits where `‖λ̃‖ = 0`, `V_0`
//!   `−∞`'s wherever a pair separation is 0, and `virial_ratio` 0 there; one step off each pole the quotient is stored,
//!   finite.

use kernel::decode::descriptor::{describe, potential, ratio, virial};
use kernel::decode::Ic;
use kernel::generated::links::LinkReal;
use kernel::payload::{ICDescriptorOf, PayloadReal};
use kernel::real::IeeeBits;
use validation::negative_control;

/// The patterns at one width: `+∞`, `−∞`, and the exponent mask.
trait Bits: LinkReal + IeeeBits + PayloadReal {
    const POS: u64;
    const NEG: u64;
    fn bits(self) -> u64;
    fn of(x: f64) -> Self;
    fn of_bits(bits: u64) -> Self;
    /// The largest finite value's bits, and the smallest positive subnormal's.
    const MAX: u64;
    const TINY: u64;
}

impl Bits for f32 {
    const POS: u64 = 0x7F80_0000;
    const NEG: u64 = 0xFF80_0000;
    const MAX: u64 = 0x7F7F_FFFF;
    const TINY: u64 = 1;
    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }
    fn of(x: f64) -> Self {
        x as f32
    }
    fn of_bits(bits: u64) -> Self {
        f32::from_bits(bits as u32)
    }
}

impl Bits for f64 {
    const POS: u64 = 0x7FF0_0000_0000_0000;
    const NEG: u64 = 0xFFF0_0000_0000_0000;
    const MAX: u64 = 0x7FEF_FFFF_FFFF_FFFF;
    const TINY: u64 = 1;
    fn bits(self) -> u64 {
        self.to_bits()
    }
    fn of(x: f64) -> Self {
        x
    }
    fn of_bits(bits: u64) -> Self {
        f64::from_bits(bits)
    }
}

/// A function `(x, c) → x or ±∞`.
type Select<R> = fn(R, bool) -> R;

/// `pos` and `neg` select `+∞` and `−∞` where `c` and keep every other value's bits, signed zeros and a NaN payload
/// included; `non_finite` holds on all-ones exponents only.
fn check_bits<R: Bits>(pos: Select<R>, neg: Select<R>, non_finite: fn(R) -> bool) {
    let nan = R::POS | 1;
    let keep = [
        0,
        R::NEG & !R::POS,
        1u64 << 20,
        R::TINY,
        R::MAX,
        R::POS,
        R::NEG,
        nan,
    ];
    for b in keep {
        let x = R::of_bits(b);
        assert_eq!(pos(x, false).bits(), b, "or_pos_inf(false) changed {b:#x}");
        assert_eq!(neg(x, false).bits(), b, "or_neg_inf(false) changed {b:#x}");
        assert_eq!(
            pos(x, true).bits(),
            R::POS,
            "or_pos_inf(true) of {b:#x} is not +∞'s bits"
        );
        assert_eq!(
            neg(x, true).bits(),
            R::NEG,
            "or_neg_inf(true) of {b:#x} is not −∞'s bits"
        );
    }
    for (b, want) in [
        (0, false),
        (R::NEG & !R::POS, false),
        (R::of(1.0).bits(), false),
        (R::TINY, false),
        (R::MAX, false),
        (R::MAX | (R::NEG & !R::POS), false),
        (R::POS, true),
        (R::NEG, true),
        (nan, true),
        (R::NEG | 1, true),
    ] {
        assert_eq!(
            non_finite(R::of_bits(b)),
            want,
            "non_finite_bits({b:#x}) at {}",
            R::NAME
        );
    }
}

#[test]
fn ieee_bits() {
    check_bits::<f32>(f32::or_pos_inf, f32::or_neg_inf, f32::non_finite_bits);
    check_bits::<f64>(f64::or_pos_inf, f64::or_neg_inf, f64::non_finite_bits);
}

negative_control!(
    ieee_bits,
    "a non-finite test against the largest finite value, which misses NaN, must fail",
    expected = "non_finite_bits(0x7f800001) at f32",
    check_bits::<f32>(f32::or_pos_inf, f32::or_neg_inf, |x| x.abs() > f32::MAX)
);

/// `nan` holds on an all-ones exponent with a non-zero fraction: not on `±∞`, the pattern just under NaN's least, nor on
/// the largest finite value; on the least NaN, of either sign, and on the greatest.
fn check_nan_bits<R: Bits>(nan: fn(R) -> bool) {
    let sign = R::NEG & !R::POS;
    for (b, want) in [
        (0, false),
        (R::of(1.0).bits(), false),
        (R::MAX, false),
        (R::MAX | sign, false),
        (R::POS, false),
        (R::NEG, false),
        (R::POS | 1, true),
        (R::NEG | 1, true),
        (R::POS | R::MAX, true),
        (R::NEG | R::MAX, true),
    ] {
        assert_eq!(nan(R::of_bits(b)), want, "nan_bits({b:#x}) at {}", R::NAME);
    }
}

#[test]
fn ieee_nan_bits() {
    check_nan_bits::<f32>(f32::nan_bits);
    check_nan_bits::<f64>(f64::nan_bits);
}

negative_control!(
    ieee_nan_bits,
    "the exponent's test alone, which reads `+∞` as NaN, must fail",
    expected = "nan_bits(0x7f800000) at f32",
    check_nan_bits::<f32>(f32::non_finite_bits)
);

/// Equal masses, `r₀ = (−a, 0)`, `r₁ = (a, 0)`, `r₂ = (0, b)`, at rest: `λ = r₂`, so `b = 0` is the `α = 0` pole.
fn ic<R: Bits>(a: f64, b: f64) -> Ic<R> {
    let t = R::of(1.0 / 3.0);
    let z = R::of(0.0);
    Ic {
        m: [t, t, t],
        r: [[R::of(-a), z], [R::of(a), z], [z, R::of(b)]],
        p: [[z, z]; 3],
    }
}

/// The descriptor of `ic` under `d`.
type Describe<R> = fn(&Ic<R>) -> ICDescriptorOf<R>;

/// At each pole the stored bits are the pole's; one step off it, the quotient, finite.
fn check_poles<R: Bits>(d: Describe<R>) {
    let at = R::NAME;
    // ‖λ̃‖ = 0: r₂ at the inner pair's centre of mass.
    let pole = d(&ic::<R>(0.5, 0.0));
    assert_eq!(
        pole.lambda_mag.bits(),
        0,
        "λ̃ is not 0 at the α = 0 pole, {at}"
    );
    assert_eq!(
        pole.rho_ratio.bits(),
        R::POS,
        "rho_ratio is not +∞'s bits where ‖λ̃‖ = 0, {at}"
    );
    let off = d(&ic::<R>(0.5, 1e-3));
    assert!(
        !off.rho_ratio.non_finite_bits()
            && off.rho_ratio.bits() == (off.rho_mag / off.lambda_mag).bits(),
        "rho_ratio is not ‖ρ̃‖/‖λ̃‖ off the pole, {at}"
    );
    // A pair separation 0: r₀ = r₁, the collision pole, for the whole sum.
    let pole = d(&ic::<R>(0.0, 1.0));
    assert_eq!(
        pole.r_min_pair_0.bits(),
        0,
        "r_min_pair_0 is not 0 at the collision pole, {at}"
    );
    assert_eq!(
        pole.V_0.bits(),
        R::NEG,
        "V_0 is not −∞'s bits where a pair separation is 0, {at}"
    );
    assert_eq!(
        pole.virial_ratio.bits(),
        0,
        "virial_ratio is not +0 where V_0 is non-finite, {at}"
    );
    let off = d(&ic::<R>(1e-3, 1.0));
    assert!(
        !off.V_0.non_finite_bits() && off.V_0 < R::of(0.0),
        "V_0 is not a finite negative sum off the pole, {at}"
    );
    assert_eq!(
        off.V_0.bits(),
        potential(&ic::<R>(1e-3, 1.0)).bits(),
        "V_0 is not `potential`, {at}"
    );
    // The selects themselves, on the divisor's sides of 0.
    let one = R::of(1.0);
    assert_eq!(ratio(one, R::of(0.0)).bits(), R::POS, "ratio(1, 0), {at}");
    assert_eq!(
        ratio(one, R::of_bits(R::TINY)).bits(),
        (one / R::of_bits(R::TINY)).bits(),
        "ratio(1, tiny), {at}"
    );
    assert_eq!(
        virial(one, R::of_bits(R::NEG)).bits(),
        0,
        "virial(1, −∞), {at}"
    );
    assert_eq!(
        virial(one, R::of_bits(R::POS | 1)).bits(),
        0,
        "virial(1, NaN), {at}"
    );
    assert_eq!(
        virial(one, R::of(-4.0)).bits(),
        R::of(0.5).bits(),
        "virial(1, −4), {at}"
    );
    assert_eq!(
        virial(one, R::of_bits(R::MAX | (R::NEG & !R::POS))).bits(),
        (R::of(2.0) / R::of_bits(R::MAX)).bits(),
        "virial(1, −MAX), {at}"
    );
}

#[test]
fn descriptor_poles() {
    check_poles::<f32>(describe::<f32>);
    check_poles::<f64>(describe::<f64>);
}

/// `describe` with `V_0` the plain sum, its pole term infinite by `1/0`, not selected.
#[cfg(feature = "controls")]
fn divided<R: Bits>(ic: &Ic<R>) -> ICDescriptorOf<R> {
    let mut d = describe(ic);
    let [r0, r1, _] = ic.r;
    let sep = (r1[0] - r0[0]).abs();
    // At the pole the selected −∞ is replaced by the arithmetic a GPU need not pin: here a finite stand-in.
    if sep == R::of(0.0) {
        d.V_0 = R::of(-1e30);
        d.virial_ratio = (d.K_0 + d.K_0) / d.V_0.abs();
    }
    d
}

negative_control!(
    descriptor_poles,
    "a V_0 that is not −∞'s bits at the collision pole must fail",
    expected = "V_0 is not −∞'s bits where a pair separation is 0, f32",
    check_poles::<f32>(divided::<f32>)
);

/// The decode's shared pieces (the descriptor's poles, the decode-mode bit, the uniform, the `DEGENERATE`
/// tag word, `tanh_sat`), written from the requirements, not from the implementation: the CPU side of the shared
/// source, at f32 and f64. The GPU side is `engine`'s GPU test.
/// - The poles (dd_decoder §3.6, "Each producer selects its pole value"): at the poles the stored values are
///   the IEEE patterns `+∞` (`rho_ratio` where `‖λ̃‖ = 0`), `−∞` (`V_0` wherever any pair separation is 0) and `+0`
///   (`virial_ratio` where `V_0` is non-finite), compared on their bits, never by arithmetic on `∞`; one step off each
///   pole the value is the plain quotient (`pole_*`). The select's own primitive gives exactly the pattern on
///   one side and `self`'s bits, a NaN's payload included, on the other; the bit test is an exponent of all ones
///   (`ieee_bits_*`).
/// - The decode mode (scheduler_contract Part 5, `QuadRequest.flags` bit 0): `DECODE_MODE` is bit 0 of the flags word
///   and nothing else in the word changes it (`decode_mode_bit0`); the chart's parameters, `z₀`, `q₁`, `q₂`,
///   are carried by the uniform, every one of the 24 recoverable from it (`uniform_round_trip`).
/// - The `DEGENERATE` readback tag: every reason, and none, round-trips through its tag word; the words are distinct and
///   no other word decodes (`tag_round_trip`).
/// - `tanh_sat` (dd_generation_root §3.9's `tanh` operator; the requirement's verify detail): `tanh_sat` lies at or
///   above the first argument where `tanh` rounds to ±1, found here by search at each width, and below 43.671875, from
///   which Metal's GPU `tanh` was measured to fail, 0 and then NaN (`tanh_sat_window`).
///
/// **Domain** (pitfalls §10): the decode's stateless pieces, inputs fixed; no trajectory.
///
/// Each test has a registered negative control.
mod shared_decode_pieces {
    use kernel::chart::Latent;
    use kernel::decode::descriptor::{describe, potential, ratio, virial};
    use kernel::decode::{Degenerate, Ic};
    use kernel::generated::constants::tanh_sat;
    use kernel::real::IeeeBits;
    use kernel::stage::decode::{decode_mode, flags, tag, untag, DecodeMode, UniformChart};
    use validation::negative_control;

    const POS32: u32 = 0x7F80_0000;
    const NEG32: u32 = 0xFF80_0000;
    const POS64: u64 = 0x7FF0_0000_0000_0000;
    const NEG64: u64 = 0xFFF0_0000_0000_0000;

    // ── IeeeBits: the select and the bit test, both widths ─────────────────────────────────────────────────────────

    /// Values whose bits the select must pass through untouched: zeros of both signs, a subnormal, ordinary values,
    /// the largest finite, both infinities and NaNs with a payload and a sign.
    fn samples32() -> Vec<f32> {
        vec![
            0.0,
            -0.0,
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            1.0,
            -2.5,
            f32::MAX,
            -f32::MAX,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::from_bits(0x7FC0_1234),
            f32::from_bits(0xFFA0_0001),
        ]
    }

    fn samples64() -> Vec<f64> {
        vec![
            0.0,
            -0.0,
            f64::from_bits(1),
            f64::MIN_POSITIVE,
            1.0,
            -2.5,
            f64::MAX,
            -f64::MAX,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::from_bits(0x7FF8_0000_0000_1234),
            f64::from_bits(0xFFF4_0000_0000_0001),
        ]
    }

    /// `or_pos_inf`/`or_neg_inf` give exactly the pattern when the condition holds and `x`'s own bits when it does not;
    /// `non_finite_bits` holds exactly when the exponent field is all ones.
    fn check_ieee_bits(pos: fn(f32, bool) -> f32, neg: fn(f32, bool) -> f32) {
        for x in samples32() {
            assert_eq!(
                pos(x, true).to_bits(),
                POS32,
                "or_pos_inf({x:?}, true) at f32"
            );
            assert_eq!(
                neg(x, true).to_bits(),
                NEG32,
                "or_neg_inf({x:?}, true) at f32"
            );
            assert_eq!(
                pos(x, false).to_bits(),
                x.to_bits(),
                "or_pos_inf({x:?}, false) changed the bits at f32"
            );
            assert_eq!(
                neg(x, false).to_bits(),
                x.to_bits(),
                "or_neg_inf({x:?}, false) changed the bits at f32"
            );
            assert_eq!(
                x.non_finite_bits(),
                x.to_bits() & POS32 == POS32,
                "non_finite_bits({x:?}) at f32"
            );
        }
        for x in samples64() {
            assert_eq!(
                x.or_pos_inf(true).to_bits(),
                POS64,
                "or_pos_inf({x:?}) at f64"
            );
            assert_eq!(
                x.or_neg_inf(true).to_bits(),
                NEG64,
                "or_neg_inf({x:?}) at f64"
            );
            assert_eq!(
                x.or_pos_inf(false).to_bits(),
                x.to_bits(),
                "or_pos_inf({x:?}, false) at f64"
            );
            assert_eq!(
                x.or_neg_inf(false).to_bits(),
                x.to_bits(),
                "or_neg_inf({x:?}, false) at f64"
            );
            assert_eq!(
                x.non_finite_bits(),
                x.to_bits() & POS64 == POS64,
                "non_finite_bits({x:?}) at f64"
            );
        }
        // The bit test on the boundary: the largest finite is finite, the smallest non-finite pattern is not.
        assert!(!f32::MAX.non_finite_bits() && f32::from_bits(POS32).non_finite_bits());
        assert!(!f64::MAX.non_finite_bits() && f64::from_bits(POS64).non_finite_bits());
    }

    #[test]
    fn ieee_bits_select_and_test() {
        check_ieee_bits(IeeeBits::or_pos_inf, IeeeBits::or_neg_inf);
    }

    negative_control!(
        ieee_bits_select_and_test,
        "a select that keeps a NaN by arithmetic, which quiets its payload, must fail",
        expected = "changed the bits at f32",
        check_ieee_bits(
            |x, c| if c { f32::from_bits(POS32) } else { x + 0.0 },
            IeeeBits::or_neg_inf
        )
    );

    // ── The poles, both sides of each select, both widths ────────────────────────────────────────────────────────

    /// Equal masses at the given positions, with momenta summing to 0.
    fn ic<R: From<f32> + Copy>(r: [[f32; 2]; 3]) -> Ic<R> {
        let t = R::from(1.0 / 3.0);
        Ic {
            m: [t, t, t],
            r: r.map(|v| v.map(R::from)),
            p: [[0.5, 0.0], [-0.25, 0.1], [-0.25, -0.1]].map(|v: [f32; 2]| v.map(R::from)),
        }
    }

    /// The poles' bits through `describe` at both widths and the three helpers on each side of each select.
    fn check_poles(collisions: &[[[f32; 2]; 3]]) {
        // Each pair in turn coincident, and all three: V_0 is −∞'s bits for the whole sum, virial_ratio +0's,
        // r_min_pair_0 0.
        for (k, r) in collisions.iter().enumerate() {
            let d32 = describe::<f32>(&ic(*r));
            let d64 = describe::<f64>(&ic(*r));
            assert_eq!(
                (d32.V_0.to_bits(), d64.V_0.to_bits()),
                (NEG32, NEG64),
                "V_0 is not −∞'s bits at collision {k}"
            );
            assert_eq!(
                (d32.virial_ratio.to_bits(), d64.virial_ratio.to_bits()),
                (0, 0),
                "virial_ratio is not +0's bits at collision {k}"
            );
            assert_eq!(
                (d32.r_min_pair_0, d64.r_min_pair_0),
                (0.0, 0.0),
                "r_min_pair_0 is not 0 at collision {k}"
            );
            assert_eq!(
                potential::<f64>(&ic(*r)).to_bits(),
                NEG64,
                "potential at collision {k}"
            );
            assert_eq!(
                potential::<f32>(&ic(*r)).to_bits(),
                NEG32,
                "potential at collision {k}"
            );
        }
        // ‖λ̃‖ = 0: r₂ at the inner pair's centre of mass, with ‖ρ̃‖ > 0 and with ‖ρ̃‖ = 0 too (0/0 never read).
        for r in [
            [[-0.5, 0.0], [0.5, 0.0], [0.0, 0.0]],
            [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
        ] {
            let d32 = describe::<f32>(&ic(r));
            let d64 = describe::<f64>(&ic(r));
            assert_eq!(d32.lambda_mag, 0.0, "‖λ̃‖ is not 0 at {r:?}");
            assert_eq!(
                (d32.rho_ratio.to_bits(), d64.rho_ratio.to_bits()),
                (POS32, POS64),
                "rho_ratio is not +∞'s bits where ‖λ̃‖ = 0 at {r:?}"
            );
        }
        // One step off each pole: the plain quotients, finite.
        let off = describe::<f64>(&ic([[-1e-3, 0.0], [1e-3, 0.0], [0.0, 1.0]]));
        let (a, b, m) = (f64::from(1e-3f32), 1.0f64, f64::from(1.0f32 / 3.0));
        let want_v = -(m * m) * (1.0 / (2.0 * a) + 2.0 / (a * a + b * b).sqrt());
        assert!(
            off.V_0.is_finite() && (off.V_0 - want_v).abs() <= 1e-12 * want_v.abs(),
            "V_0 one step off the collision is {}, not {want_v}",
            off.V_0
        );
        assert!(off.virial_ratio.is_finite() && off.virial_ratio > 0.0);
        let off = describe::<f32>(&ic([[-0.5, 0.0], [0.5, 0.0], [0.0, 1e-15]]));
        assert!(
            off.lambda_mag > 0.0
                && off.rho_ratio.is_finite()
                && off.rho_ratio == off.rho_mag / off.lambda_mag,
            "rho_ratio one step off ‖λ̃‖ = 0 is {}, not the quotient",
            off.rho_ratio
        );
        // The select follows the divisor as computed: where ‖λ‖² underflows at f32 (λ_y = 10⁻³⁰), ‖λ̃‖ is 0 and the
        // ratio +∞'s bits; at f64 the same λ_y is no pole.
        let under = [[-0.5, 0.0], [0.5, 0.0], [0.0, 1e-30]];
        let (d32, d64) = (describe::<f32>(&ic(under)), describe::<f64>(&ic(under)));
        assert_eq!(
            (d32.lambda_mag == 0.0, d32.rho_ratio.to_bits() == POS32),
            (true, true),
            "rho_ratio at f32 does not follow its own ‖λ̃‖ = {:e}",
            d32.lambda_mag
        );
        assert!(d64.lambda_mag > 0.0 && d64.rho_ratio == d64.rho_mag / d64.lambda_mag);
        // The helpers alone: ratio selects on its divisor, either zero; virial on V_0's bits.
        for (num, den) in [(1.0f64, 0.0), (0.0, 0.0), (f64::NAN, 0.0), (1.0, -0.0)] {
            assert_eq!(
                ratio(num, den).to_bits(),
                POS64,
                "ratio({num}, {den:?}) at f64"
            );
            assert_eq!(
                ratio(num as f32, den as f32).to_bits(),
                POS32,
                "ratio({num}, {den:?}) at f32"
            );
        }
        assert_eq!(ratio(3.0f64, 2.0), 1.5);
        assert_eq!(ratio(f32::MIN_POSITIVE, 4.0), f32::MIN_POSITIVE / 4.0);
        for v in [f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
            assert_eq!(virial(1.0f64, v).to_bits(), 0, "virial(1, {v}) at f64");
            assert_eq!(
                virial(1.0f32, v as f32).to_bits(),
                0,
                "virial(1, {v}) at f32"
            );
        }
        assert_eq!(virial(1.0f64, -4.0), 0.5);
        assert_eq!(virial(1.0f32, -f32::MAX), 2.0 / f32::MAX);
    }

    /// Each of the three pairs coincident, and all three bodies.
    const COLLISIONS: [[[f32; 2]; 3]; 4] = [
        [[0.25, 0.0], [0.25, 0.0], [0.0, 1.0]],
        [[0.25, 0.0], [-0.5, 0.0], [0.25, 0.0]],
        [[0.0, 1.0], [0.25, 0.5], [0.25, 0.5]],
        [[0.1, 0.2], [0.1, 0.2], [0.1, 0.2]],
    ];

    #[test]
    fn pole_bits_both_widths() {
        check_poles(&COLLISIONS);
    }

    negative_control!(
        pole_bits_both_widths,
        "a 'collision' whose pair is 10⁻³ apart is no pole and must fail",
        expected = "V_0 is not −∞'s bits at collision 0",
        check_poles(&[[[0.25, 0.0], [0.251, 0.0], [0.0, 1.0]]])
    );

    // ── DECODE_MODE: bit 0 of the flags word ─────────────────────────────────────────────────────────────────────

    /// `mode_of` reads bit 0 alone: every word's mode is its bit 0's, full on 0, linearised on 1; `flags` round-trips.
    fn check_mode_bit(mode_of: fn(u32) -> DecodeMode) {
        let mut words: Vec<u32> = vec![
            0,
            1,
            2,
            3,
            0xFFFF_FFFE,
            0xFFFF_FFFF,
            0x8000_0000,
            0x8000_0001,
        ];
        words.extend((0..32).flat_map(|b| [1u32 << b, (1u32 << b) | 1, !(1u32 << b)]));
        let mut x: u32 = 0x1234_5678;
        for _ in 0..4096 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            words.push(x);
        }
        for w in words {
            let want = if w & 1 == 0 {
                DecodeMode::Full
            } else {
                DecodeMode::Linearised
            };
            assert_eq!(
                mode_of(w),
                want,
                "flags word {w:#010x}: DECODE_MODE is bit 0"
            );
        }
        for m in [DecodeMode::Full, DecodeMode::Linearised] {
            assert_eq!(mode_of(flags(m)), m, "flags({m:?}) does not read back");
            assert_eq!(flags(m) & !1, 0, "flags({m:?}) sets a bit other than 0");
        }
    }

    #[test]
    fn decode_mode_bit0() {
        check_mode_bit(decode_mode);
    }

    negative_control!(
        decode_mode_bit0,
        "a reader that takes any non-zero word as linearised must fail",
        expected = "DECODE_MODE is bit 0",
        check_mode_bit(|w| if w == 0 {
            DecodeMode::Full
        } else {
            DecodeMode::Linearised
        })
    );

    // ── The uniform carries the chart's parameters ───────────────────────────────────────────────────────────────

    /// Every one of `z₀`, `q₁`, `q₂`'s 24 values, set alone to a distinct value, reads back from the uniform where it was
    /// written, the others 0; and random charts round-trip bit for bit.
    fn check_uniform(read: fn(&Latent<f32>) -> Latent<f32>) {
        for k in 0..24 {
            let mut c = Latent {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            };
            let v = 1.0 + k as f32;
            match k / 8 {
                0 => c.z0[k % 8] = v,
                1 => c.q1[k % 8] = v,
                _ => c.q2[k % 8] = v,
            }
            assert_eq!(
                read(&c),
                c,
                "parameter {k} does not round-trip through the uniform"
            );
        }
        let mut s: u32 = 99;
        let mut next = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f32::from_bits((s >> 9) | 0x3F80_0000) - 1.5
        };
        for _ in 0..64 {
            let c = Latent {
                z0: core::array::from_fn(|_| next() * 1e3),
                q1: core::array::from_fn(|_| next()),
                q2: core::array::from_fn(|_| next()),
            };
            assert_eq!(
                read(&c),
                c,
                "a chart does not round-trip through the uniform"
            );
        }
    }

    #[test]
    fn uniform_round_trip() {
        check_uniform(|c| Latent::<f32>::from_uniform(&c.uniform()));
    }

    negative_control!(
        uniform_round_trip,
        "a uniform reader that swaps q₁ and q₂ must fail",
        expected = "does not round-trip through the uniform",
        check_uniform(|c| {
            let r = Latent::<f32>::from_uniform(&c.uniform());
            Latent {
                z0: r.z0,
                q1: r.q2,
                q2: r.q1,
            }
        })
    );

    // ── The DEGENERATE tag word ──────────────────────────────────────────────────────────────────────────────────

    /// Every reason the type holds, and none.
    ///
    /// The set is closed (dd_decoder §2, "The `DEGENERATE` cause set") and includes `INVARIANT_INFEASIBLE` and
    /// `NO_QUALIFYING_SEED`, so they write tag words too.
    const REASONS: [Option<Degenerate>; 6] = [
        None,
        Some(Degenerate::M01Tiny),
        Some(Degenerate::EnergyInfeasible),
        Some(Degenerate::EnergyUnscalable),
        Some(Degenerate::InvariantInfeasible),
        Some(Degenerate::NoQualifyingSeed),
    ];

    /// Each reason round-trips; the six words are distinct; every other word, 0 … 2¹⁶ and the top of the range, is
    /// refused with the word itself.
    fn check_tags(to: fn(Option<Degenerate>) -> u32) {
        let words: Vec<u32> = REASONS.iter().map(|&r| to(r)).collect();
        for (r, w) in REASONS.iter().zip(&words) {
            assert_eq!(
                untag(*w),
                Ok(*r),
                "{r:?}'s tag word {w} does not round-trip"
            );
        }
        let mut sorted = words.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            REASONS.len(),
            "two reasons share a tag word: {words:?}"
        );
        for w in (0..=u32::from(u16::MAX)).chain(u32::MAX - 1024..=u32::MAX) {
            if !words.contains(&w) {
                assert_eq!(
                    untag(w),
                    Err(w),
                    "word {w:#x} decodes though no reason writes it"
                );
            }
        }
    }

    #[test]
    fn tag_round_trip() {
        check_tags(tag);
    }

    negative_control!(
        tag_round_trip,
        "a tag that writes both η_E reasons as the same word must fail",
        expected = "does not round-trip",
        check_tags(|r| match r {
            Some(Degenerate::EnergyUnscalable) => tag(Some(Degenerate::EnergyInfeasible)),
            other => tag(other),
        })
    );

    // ── tanh_sat's window ────────────────────────────────────────────────────────────────────────────────────────

    /// The least f32 `x > 1` with `tanh(x) = 1` exactly, by bisection on the bit pattern (tanh is monotone).
    fn saturates32() -> f32 {
        let (mut lo, mut hi) = (1.0f32.to_bits(), 100.0f32.to_bits());
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if f32::from_bits(mid).tanh() == 1.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        f32::from_bits(hi)
    }

    /// The least f64 `x > 1` with `tanh(x) = 1` exactly, `tanh` the CPU's own at f64, the pinned pure-software libm's.
    fn saturates64() -> f64 {
        let (mut lo, mut hi) = (1.0f64.to_bits(), 100.0f64.to_bits());
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if libm::tanh(f64::from_bits(mid)) == 1.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        f64::from_bits(hi)
    }

    /// `t` is at or above where `tanh` rounds to ±1 at both widths (and `tanh` is ±1 at `±t`, so the clamp changes no
    /// CPU value), and below 43.671875, the first argument where Metal's GPU `tanh` was measured to fail, 0 and then NaN
    /// (the requirement's verify detail). Both widths' `tanh_sat` are the same number.
    fn check_window(t32: f32, t64: f64) {
        let (s32, s64) = (saturates32(), saturates64());
        println!("tanh rounds to 1 from {s32} at f32 and {s64} at f64; tanh_sat = {t64}");
        assert!(
            t32 >= s32 && t64 >= s64,
            "tanh_sat ({t32}, {t64}) is below where tanh rounds to 1 ({s32} at f32, {s64} at f64)"
        );
        assert_eq!(t32.tanh(), 1.0);
        assert_eq!((-t32).tanh(), -1.0);
        assert_eq!(libm::tanh(t64), 1.0);
        assert_eq!(libm::tanh(-t64), -1.0);
        assert!(
            t64 < 43.671_875,
            "tanh_sat = {t64} is not below 43.671875, Metal's failure"
        );
        assert_eq!(f64::from(t32), t64, "tanh_sat differs between the widths");
    }

    #[test]
    fn tanh_sat_window() {
        check_window(tanh_sat::<f32>(), tanh_sat::<f64>());
    }

    negative_control!(
        tanh_sat_window,
        "a bound of 10, where f64's tanh is not yet 1, must fail",
        expected = "is below where tanh rounds to 1",
        check_window(10.0, 10.0)
    );
}
