//! The collision test's floor and its record (`kernel::detect::collision`; integrator contract Part 7, "The floor's
//! record, defined"; dd_simstate_payload §2, `coll_floor_bits`):
//! - `collision_floor_code`: a pair's floor code is `clamp(e − 23, −40, 104) + 41`, at each end of the clamp and on
//!   both sides of it, and the code's floor is `2^(code − 41)`.
//! - `collision_floor_pairs`: each pair's code (a pair named by its opposite body) reads the largest exponent field
//!   of its own four coordinates, cast to f32 first, a negative or a `y` coordinate included.
//! - `collision_floor_near`: near firing is strict at `d² = t·t`, holds where the test fires whatever `t`, and holds
//!   without the product from `t ≥ 2⁶⁴`, not at `t` just below it.
//! - `collision_floor_record`: the record is the larger of the near-firing maximum and the `d_min` state's code; a
//!   near-firing state the latch later leaves still counts; states after the test fires do not; the latch's code moves
//!   only where the latch does, never on a tie.
//! - `collision_floor_near_code`: the near-firing maximum alone is the largest near-firing state's code, 0 where none
//!   came near.
//! - `collision_floor_written`: the loop writes the record into `coll_floor`, and 0 for a failed run.
//!
//! **Domain** (pitfalls §10): the definition's decisions on the positions given, identical on every backend given
//! identical positions; the one march, KDK at f64, is short, and shows only that the loop writes what the detector
//! holds.

use kernel::decode::Ic;
use kernel::detect::collision::{
    floor_code_of_exponent, floor_codes, floor_of_code, near_firing, CollisionRadius, Detector,
};
use kernel::driver::march::march_detecting;
use kernel::driver::march::WrapperUniforms;
use kernel::driver::nsub_table::{thresholds, NsubConfig};
use kernel::occupant::kdk::Kdk;
use kernel::payload::{cf_coll_floor, sd_state, STATE_SIM_FAILED};
use validation::negative_control;

/// `2^e` in f32.
fn pow2(e: i32) -> f32 {
    2f32.powi(e)
}

/// The floor code at each end of the clamp, on both sides of it and in the middle, and the floor of a code.
fn check_code(code: fn(i32) -> u32) {
    for (e, want) in [
        (-127, 1),
        (-18, 1),
        (-17, 1),
        (-16, 2),
        (-1, 17),
        (0, 18),
        (1, 19),
        (126, 144),
        (127, 145),
        (128, 145),
    ] {
        assert_eq!(code(e), want, "the floor code of exponent {e} is wrong");
    }
    for (c, e) in [(1, -40), (18, -23), (17, -24), (145, 104)] {
        assert_eq!(floor_of_code(c), pow2(e), "code {c}'s floor is not 2^{e}");
    }
}

#[test]
fn collision_floor_code() {
    check_code(floor_code_of_exponent);
}

negative_control!(
    collision_floor_code,
    "a code with no lower clamp",
    expected = "the floor code of exponent",
    check_code(|e| (e - 23 + 41).clamp(0, 145) as u32)
);

negative_control!(
    collision_floor_code_upper,
    "a code with no upper clamp",
    expected = "the floor code of exponent",
    check_code(|e| ((e - 23).max(-40) + 41) as u32)
);

/// Each pair's code reads its own coordinates' largest exponent, after the f32 cast.
fn check_pairs(codes: fn(&[[f64; 2]; 3]) -> [u32; 3]) {
    // Body 0's largest is |y| = 3 (exponent 1), body 1's 0.75 (exponent −1), body 2's −1.5 (exponent 0).
    let r = [[0.25, -3.0], [0.75, 0.5], [-1.5, 0.125]];
    assert_eq!(
        codes(&r),
        [18, 19, 19],
        "a pair's code is not its own coordinates' largest exponent"
    );
    // 2 − 2⁻³⁰ casts to 2.0 in f32, exponent 1, not 0: the f32 cast decides.
    let r = [[2.0 - 2f64.powi(-30), 0.0], [0.5, 0.0], [0.5, 0.0]];
    assert_eq!(
        codes(&r),
        [17, 19, 19],
        "a pair's code is not read after the f32 cast"
    );
}

#[test]
fn collision_floor_pairs() {
    check_pairs(floor_codes::<f64>);
}

negative_control!(
    collision_floor_pairs,
    "a code that reads x alone",
    expected = "a pair's code is not its own coordinates' largest exponent",
    check_pairs(|r| floor_codes::<f64>(&r.map(|b| [b[0], 0.0])))
);

negative_control!(
    collision_floor_pairs_cast,
    "a code read before the f32 cast",
    expected = "a pair's code is not read after the f32 cast",
    check_pairs(|r| {
        let e = |b: [f64; 2]| {
            let m = b[0].abs().max(b[1].abs());
            if m == 0.0 {
                -127
            } else {
                m.log2().floor() as i32
            }
        };
        let code = |a: [f64; 2], b: [f64; 2]| floor_code_of_exponent(e(a).max(e(b)));
        [code(r[1], r[2]), code(r[2], r[0]), code(r[0], r[1])]
    })
);

/// The near-firing rule.
type Near = fn(f32, u32, &CollisionRadius) -> bool;

/// Near firing is strict at `d² = t·t`, holds where the test fires, and holds without the product from `t ≥ 2⁶⁴`.
fn check_near(near: Near) {
    // r = 0.5, floor 2⁻²³: t = 0.5 + 2⁻²³ exactly, and t·t = 0.25 + 2⁻²³ + 2⁻⁴⁶ rounds to 0.25 + 2⁻²³.
    let radius = CollisionRadius::from_squared(0.25);
    assert_eq!(radius.root(), 0.5, "the root of 0.25 is not 0.5");
    let tt = 0.25 + pow2(-23);
    assert!(
        !near(tt, 18, &radius),
        "near firing is not strict at d² = t·t"
    );
    assert!(
        near(f32::from_bits(tt.to_bits() - 1), 18, &radius),
        "a d² just below t·t is not near firing"
    );
    // A root far below √(r_coll²): t·t is below the threshold, and a firing pair is still near firing.
    let low = CollisionRadius::from_parts(0.25, 0.0);
    assert!(near(0.2, 1, &low), "a firing pair is not near firing");
    assert!(
        !near(0.25, 1, &low),
        "a pair at d² = r_coll² is near firing"
    );
    // t at 2⁶⁴ is near firing without the product, even for a d² of +∞, which no comparison is below; t just below
    // it compares d² with t·t, which +∞ is not below.
    let big = CollisionRadius::from_parts(0.0, pow2(64));
    assert!(near(f32::INFINITY, 1, &big), "t = 2⁶⁴ is not near firing");
    let below = CollisionRadius::from_parts(0.0, f32::from_bits(pow2(64).to_bits() - 1));
    assert!(
        !near(f32::INFINITY, 1, &below),
        "t just below 2⁶⁴ does not compare d² with t·t"
    );
    // At r_coll = 0, near firing is d² < floor²: 2⁻⁴⁶ against 2⁻²³, squared.
    let none = CollisionRadius::none();
    assert!(
        near(pow2(-47), 18, &none),
        "r_coll = 0 is not near firing below the floor"
    );
    assert!(
        !near(pow2(-46), 18, &none),
        "r_coll = 0 is near firing at the floor"
    );
}

#[test]
fn collision_floor_near() {
    check_near(near_firing);
}

negative_control!(
    collision_floor_near,
    "near firing that is not strict",
    expected = "near firing is not strict",
    check_near(|d2, code, radius| {
        let t = radius.root() + floor_of_code(code);
        d2 < radius.squared() || d2 <= t * t
    })
);

negative_control!(
    collision_floor_near_fires,
    "near firing without the firing clause",
    expected = "a firing pair is not near firing",
    check_near(|d2, code, radius| {
        let t = radius.root() + floor_of_code(code);
        t >= pow2(64) || d2 < t * t
    })
);

negative_control!(
    collision_floor_near_overflow,
    "near firing without the 2⁶⁴ clause",
    expected = "t = 2⁶⁴ is not near firing",
    check_near(|d2, code, radius| {
        let t = radius.root() + floor_of_code(code);
        d2 < radius.squared() || d2 < t * t
    })
);

negative_control!(
    collision_floor_near_63,
    "the 2⁶⁴ clause one exponent early",
    expected = "t just below 2⁶⁴ does not compare",
    check_near(|d2, code, radius| {
        let t = radius.root() + floor_of_code(code);
        d2 < radius.squared() || t >= pow2(63) || d2 < t * t
    })
);

/// Three bodies: the pair (0, 1) at `(c, 0)` and `(c + d, 0)`, body 2 far off at `(−4, 0)`.
fn pair_at(c: f32, d: f32) -> [[f32; 2]; 3] {
    [[c, 0.0], [c + d, 0.0], [-4.0, 0.0]]
}

/// What the record reads from a detector.
type Record = fn(&Detector) -> u32;

/// The record over a run of hand-made states.
fn check_record(record: Record) {
    let r = 1e-7f32;
    let radius = CollisionRadius::from_squared(r * r);
    // State A: the pair at 1.5, one f32 spacing apart, 2⁻²³ = 1.19e-7 ≥ r: not firing, but near (code 18).
    let a = pair_at(1.5, pow2(-23));
    // State B: the pair at 10⁻³ (code 8), 1.1e-7 apart: closer than A, so the latch moves, and neither firing nor near.
    let b = pair_at(1e-3, 1.1e-7);
    let mut det = Detector::new(radius, &a);
    assert!(!det.fired(), "state A fires");
    det.observe(&b);
    assert!(!det.fired(), "state B fires");
    assert_eq!(det.latched_code(), 8, "the latch's code is not state B's");
    assert_eq!(
        record(&det),
        18,
        "the record misses a near-firing state the latch left"
    );
    // A run that never comes near: the record is the d_min state's code.
    let far = pair_at(1e-3, 1e-4);
    let det = Detector::new(radius, &far);
    assert_eq!(det.near_code(), 0, "a far pair is near firing");
    assert_eq!(record(&det), 8, "the record is not the d_min state's code");
    // A run that fires at C (code 8) and then meets a near-firing pair at 1.5 (code 18), farther than C: the test no
    // longer reads, so the record stays C's.
    let c = pair_at(1e-3, 5e-8);
    let mut det = Detector::new(radius, &far);
    det.observe(&c);
    assert!(det.fired(), "state C does not fire");
    det.observe(&a);
    assert_eq!(
        record(&det),
        8,
        "the record reads a state after the test fired"
    );
    // A tie with the latched d² (2⁻¹² apart, exactly, in both) at another code (16) keeps the latch and its code.
    let mut det = Detector::new(radius, &pair_at(1e-3, pow2(-12)));
    det.observe(&pair_at(0.25, pow2(-12)));
    assert_eq!(det.latched_code(), 8, "a tie moved the latch's code");
}

#[test]
fn collision_floor_record() {
    check_record(Detector::floor_code);
}

negative_control!(
    collision_floor_record,
    "a record of the d_min state alone",
    expected = "the record misses a near-firing state the latch left",
    check_record(Detector::latched_code)
);

negative_control!(
    collision_floor_record_near,
    "a record of the near-firing states alone",
    expected = "the record is not the d_min state's code",
    check_record(Detector::near_code)
);

/// The near-firing maximum alone, apart from the record: state A's code where A was near firing and the latch then
/// left it, 0 where no state came near.
fn check_near_code(near: Record) {
    let r = 1e-7f32;
    let radius = CollisionRadius::from_squared(r * r);
    let mut det = Detector::new(radius, &pair_at(1.5, pow2(-23)));
    det.observe(&pair_at(1e-3, 1.1e-7));
    assert_eq!(
        near(&det),
        18,
        "the near-firing maximum is not state A's code"
    );
    let det = Detector::new(radius, &pair_at(1e-3, 1e-4));
    assert_eq!(near(&det), 0, "a far pair is near firing");
}

#[test]
fn collision_floor_near_code() {
    check_near_code(Detector::near_code);
}

negative_control!(
    collision_floor_near_code,
    "the d_min state's code read as the near-firing maximum",
    expected = "the near-firing maximum is not state A's code",
    check_near_code(Detector::latched_code)
);

/// The sim key's loop at `dt_macro = 10⁻³` for `h` macro-steps, the default substep law.
fn uniforms(h: u32) -> WrapperUniforms<f64> {
    let law = NsubConfig::DEFAULT;
    WrapperUniforms {
        dt_macro: 1e-3,
        horizon_steps: h,
        n_max: law.n_max,
        thresholds: thresholds(&law).expect("the default substep law generates"),
    }
}

/// What the loop writes into `coll_floor` for a run.
type Write = fn(&Ic<f64>, &WrapperUniforms<f64>, CollisionRadius) -> u32;

/// The loop writes the detector's record, and 0 for a failed run.
fn check_written(write: Write) {
    let third = 1.0 / 3.0;
    // The pair (0, 1) at x = 1.2, 0.2 apart, body 2 at −2.4: the d_min state's pair has its largest |x| in [1, 2).
    let ic = Ic {
        m: [third; 3],
        r: [[1.2, 0.1], [1.2, -0.1], [-2.4, 0.0]],
        p: [[0.0; 2]; 3],
    };
    let radius = CollisionRadius::from_r_coll(1e-3);
    assert_eq!(
        write(&ic, &uniforms(4), radius),
        18,
        "the record written is not 2⁻²³'s code"
    );
    let nan = Ic {
        p: [[f64::NAN, 0.0], [0.0; 2], [0.0; 2]],
        ..ic
    };
    let out = march_detecting::<Kdk, f64>(
        &nan,
        &crate::march_support::grid::<Kdk, _>(&uniforms(4)),
        radius,
        false,
        u32::MAX,
    );
    assert_eq!(
        sd_state(out.packed_a),
        STATE_SIM_FAILED,
        "the NaN run is not sim_failed"
    );
    assert_eq!(
        write(&nan, &uniforms(4), radius),
        0,
        "a failed run's record is not 0"
    );
}

#[test]
fn collision_floor_written() {
    check_written(|ic, u, radius| {
        cf_coll_floor(
            march_detecting::<Kdk, f64>(
                ic,
                &crate::march_support::grid::<Kdk, _>(u),
                radius,
                false,
                u32::MAX,
            )
            .coll_floor_bits,
        )
    });
}

negative_control!(
    collision_floor_written,
    "a failed run's record kept",
    expected = "a failed run's record is not 0",
    check_written(|ic, _, radius| Detector::new(radius, &ic.r).floor_code())
);

/// The collision floor's record, written from its definition (integrator contract Part 7, "The floor's
/// record, defined"), not from the implementation:
/// - A pair's floor at a state is the f32 spacing at the pair's largest coordinate, each position cast to f32 first:
///   `2^c`, `c = clamp(e − 23, −40, 104)`, `e` the largest exponent field of the pair's four coordinates, stored as
///   the code `c + 41`. Pair `k` is the side opposite body `k`. The floor varies with the pair's own
///   coordinates, not the third body's.
/// - The record is the largest code over every pair near firing at every state the test reads, until it fires
///   (`d_quant < r_coll + floor`, strictly, in squared form), and over the `d_min` state, the state and pair the latch
///   holds when the sample is written (so a later, closer `d_min` state replaces the earlier one's code).
/// - The bring-up mode's f32 writer writes the record's word, `coll_floor_bits`, as 0 (code 0, "not recorded";
///   colour_composition Appendix A's row), and the three words after it as 0 too, so a reused buffer keeps no stale
///   word: they are the escape rule's lagged n̂ register `_nhat_lag_0..2`, which the pattern leaves at zero.
///
/// Every figure below is exact in f32: the separations are whole multiples of the spacing at their coordinates, and
/// `r_coll` is a multiple of a power of two whose square f32 holds exactly.
///
/// Each test has its negative controls: a floor or a record built by a rule the definition rules out.
mod record {
    use kernel::detect::collision::{floor_codes, CollisionRadius, Detector};
    use validation::negative_control;

    type Pos = [[f64; 2]; 3];

    /// `2^e`, exact.
    fn p2(e: i32) -> f64 {
        2f64.powi(e)
    }

    // ---------------------------------------------------------------------------------------------------------------
    // A pair's floor.
    // ---------------------------------------------------------------------------------------------------------------

    /// Each pair's floor code at the positions `r`, by pair id (pair `k` opposite body `k`).
    type Codes = fn(&Pos) -> [u32; 3];

    /// The cases, each with its expected codes worked by hand from the definition.
    fn code_cases() -> Vec<(&'static str, Pos, [u32; 3])> {
        vec![
            // Every coordinate in [1, 2): the spacing 2⁻²³, the code −23 + 41 = 18.
            (
                "all in [1, 2)",
                [[1.5, -1.25], [1.0, 1.75], [-1.9, 1.1]],
                [18, 18, 18],
            ),
            // Bodies 0 and 1 in [0.5, 1) (2⁻²⁴, 17), body 2 at 3.0 (2⁻²², 19): pair 2, (0, 1), keeps 17.
            (
                "the pair's own coordinates",
                [[0.75, -0.5], [-0.625, 0.875], [3.0, -0.5]],
                [19, 19, 17],
            ),
            // 1 − 2⁻⁴⁰ rounds to 1.0 in f32 (e = 0, code 18), though its f64 exponent is −1 (code 17).
            (
                "rounded to f32 first",
                [[1.0 - p2(-40), 0.5], [0.5, -0.75], [0.0, 0.5]],
                [17, 18, 18],
            ),
            // The negative coordinates by |x|: pair 0 (1, 2) at 0.4 (e = −2, 16); the others at 3.5 (e = 1, 19).
            (
                "by |x|",
                [[-3.5, -0.1], [0.25, -0.2], [-0.3, 0.4]],
                [16, 19, 19],
            ),
            // Raised to 2⁻⁴⁰: 0 and 2⁻³⁰ give code 1; 2⁻¹⁶ gives c = −39, code 2.
            (
                "raised to 2^-40",
                [[p2(-16), 0.0], [0.0, 0.0], [p2(-30), 0.0]],
                [1, 2, 2],
            ),
            ("all at the origin", [[0.0; 2]; 3], [1, 1, 1]),
            // Capped at 2¹⁰⁴: f32::MAX (e = 127) gives code 145; 2¹⁰⁰ gives c = 77, code 118.
            (
                "capped at 2^104",
                [[f64::from(f32::MAX), 0.0], [0.0, 0.0], [p2(100), 0.0]],
                [118, 145, 145],
            ),
        ]
    }

    fn check_codes(codes: Codes) {
        for (name, r, want) in code_cases() {
            let got = codes(&r);
            assert_eq!(
                got, want,
                "{name}: the pair floors are {got:?}, not {want:?}"
            );
        }
    }

    /// A floor code from an exponent `e`, as the definition forms it.
    #[cfg(feature = "controls")]
    fn code_of(e: i32) -> u32 {
        ((e - 23).clamp(-40, 104) + 41) as u32
    }

    /// The exponent field of an f64, unrounded (a wrong reading: the test casts to f32 first).
    #[cfg(feature = "controls")]
    fn f64_exponent(x: f64) -> i32 {
        ((x.to_bits() >> 52) & 0x7ff) as i32 - 1023
    }

    /// The exponent field of `x` cast to f32.
    #[cfg(feature = "controls")]
    fn f32_exponent(x: f64) -> i32 {
        (((x as f32).to_bits() >> 23) & 0xff) as i32 - 127
    }

    /// Pair floors from per-body exponents by `e_of`, then `code`, pair `k` opposite body `k`.
    #[cfg(feature = "controls")]
    fn pair_codes(r: &Pos, e_of: fn(f64) -> i32, code: fn(i32) -> u32) -> [u32; 3] {
        let e = |b: usize| e_of(r[b][0]).max(e_of(r[b][1]));
        [
            code(e(1).max(e(2))),
            code(e(2).max(e(0))),
            code(e(0).max(e(1))),
        ]
    }

    #[test]
    fn floor_is_each_pairs_f32_spacing() {
        check_codes(floor_codes::<f64>);
    }

    negative_control!(
        floor_is_each_pairs_f32_spacing,
        "a floor read from the f64 coordinates, not cast to f32",
        expected = "rounded to f32 first: the pair floors",
        check_codes(|r| pair_codes(r, f64_exponent, code_of))
    );

    negative_control!(
        floor_is_each_pairs_f32_spacing_all_bodies,
        "a floor taken over all three bodies, not the pair's own coordinates",
        expected = "the pair's own coordinates: the pair floors",
        check_codes(|r| {
            let e = r.iter().flatten().map(|&x| f32_exponent(x)).max().unwrap();
            [code_of(e); 3]
        })
    );

    negative_control!(
        floor_is_each_pairs_f32_spacing_unclamped,
        "a floor not raised to 2^-40",
        expected = "raised to 2^-40: the pair floors",
        check_codes(|r| pair_codes(r, f32_exponent, |e| (e - 23 + 41).clamp(0, 145) as u32))
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The record over a run.
    // ---------------------------------------------------------------------------------------------------------------

    /// A record of the run under `r_coll` over the states `s` (the IC first): the code the sample would store.
    type Recorder = fn(f64, &[Pos]) -> u32;

    /// The detector's record, as the loop writes it.
    fn detector(r_coll: f64, s: &[Pos]) -> Detector {
        let mut d = Detector::new(CollisionRadius::from_r_coll(r_coll), &s[0]);
        for r in &s[1..] {
            d.observe(r);
        }
        d
    }

    fn recorded(r_coll: f64, s: &[Pos]) -> u32 {
        detector(r_coll, s).floor_code()
    }

    /// A scenario: its name, `r_coll`, its states, the record expected after each prefix, and whether it has collided.
    struct Scenario {
        name: &'static str,
        r_coll: f64,
        states: Vec<Pos>,
        want: Vec<u32>,
        fired: bool,
    }

    fn scenarios() -> Vec<Scenario> {
        // Body 2 stays apart from the pair (0, 1), never near firing and never the d_min pair.
        let b2 = [-0.875, -0.75];
        vec![
            // The d_min state counts with nothing near firing: the IC's pair at x ≈ 3 (19), then a farther state at
            // [0.5, 1) (the latch stays), then a closer one at [0.5, 1) (the latch moves, so the record is its 17).
            Scenario {
                name: "dmin_state",
                r_coll: 1e-3,
                states: vec![
                    [[3.0, 0.0], [3.5, 0.0], [-1.5, 2.0]],
                    [[0.75, 0.0], [-0.75, 0.0], [0.0, 0.875]],
                    [[0.75, 0.5], [0.5, 0.5], b2],
                ],
                want: vec![19, 19, 17],
                fired: false,
            },
            // Near firing raises it above the d_min state: r_coll = 15·2⁻²⁴. At x ≈ 3 (floor 2⁻²²) the pair at
            // 16·2⁻²⁴ is not firing (16 > 15) but near (16 < 15 + 4); then at x ≈ 0.75 (floor 2⁻²⁴) the pair at
            // 15·2⁻²⁴ moves the latch (code 17) and does not fire (d² = r_coll², not below). The record keeps 19.
            Scenario {
                name: "near",
                r_coll: 15.0 * p2(-24),
                states: vec![
                    [[3.0, 0.0], [3.0 + 16.0 * p2(-24), 0.0], b2],
                    [[0.75, 0.0], [0.75 + 15.0 * p2(-24), 0.0], b2],
                ],
                want: vec![19, 19],
                fired: false,
            },
            // Read until the test fires: at x ≈ 0.75 the pair at 4·2⁻²⁴ fires (17); then at x ≈ 12 (floor 2⁻²⁰) a pair
            // at 2⁻²⁰ would be near (code 21), but the test no longer reads, and the latch stays at the closer state.
            Scenario {
                name: "after_collision",
                r_coll: 15.0 * p2(-24),
                states: vec![
                    [[0.75, 0.0], [0.75 + 4.0 * p2(-24), 0.0], b2],
                    [[12.0, 0.0], [12.0 + p2(-20), 0.0], b2],
                ],
                want: vec![17, 17],
                fired: true,
            },
            // Strictly below `r_coll + floor`: r_coll = 2⁻²¹ at x ≈ 3 (floor 2⁻²²), the pair at 3·2⁻²² = r_coll +
            // floor exactly, not near; then the latch moves to x ≈ 0.75 at 9·2⁻²⁴ (above r_coll = 8·2⁻²⁴, not near:
            // 9 = 8 + 1). The record is the d_min state's 17.
            Scenario {
                name: "boundary",
                r_coll: p2(-21),
                states: vec![
                    [[3.0, 0.0], [3.0 + 3.0 * p2(-22), 0.0], b2],
                    [[0.75, 0.0], [0.75 + 9.0 * p2(-24), 0.0], b2],
                ],
                want: vec![19, 17],
                fired: false,
            },
        ]
    }

    fn check_record(record: Recorder) {
        for sc in scenarios() {
            // The premise: the scenario collides, or not, as built.
            assert_eq!(
                detector(sc.r_coll, &sc.states).fired(),
                sc.fired,
                "the scenario {} is not built as described",
                sc.name
            );
            for (k, &want) in sc.want.iter().enumerate() {
                let got = record(sc.r_coll, &sc.states[..=k]);
                assert_eq!(
                    got,
                    want,
                    "{}: the record after {} states is {got}, not {want}",
                    sc.name,
                    k + 1
                );
            }
        }
    }

    #[test]
    fn record_is_the_largest_near_firing_and_d_min_state_floor() {
        check_record(recorded);
    }

    negative_control!(
        record_is_the_largest_near_firing_and_d_min_state_floor,
        "a record of the d_min state alone",
        expected = "near: the record",
        check_record(|r, s| detector(r, s).latched_code())
    );

    negative_control!(
        record_is_the_largest_near_firing_and_d_min_state_floor_near_only,
        "a record of the near-firing states alone",
        expected = "dmin_state: the record",
        check_record(|r, s| detector(r, s).near_code())
    );

    negative_control!(
        record_is_the_largest_near_firing_and_d_min_state_floor_every_latch,
        "a record that keeps every d_min state ever latched",
        expected = "dmin_state: the record",
        check_record(|r, s| (1..=s.len()).map(|k| recorded(r, &s[..k])).max().unwrap())
    );

    negative_control!(
        record_is_the_largest_near_firing_and_d_min_state_floor_after_firing,
        "a record that reads near firing after the test fired",
        expected = "after_collision: the record",
        check_record(|r, s| {
            let near = s
                .iter()
                .map(|st| detector(r, std::slice::from_ref(st)).near_code())
                .max()
                .unwrap();
            near.max(detector(r, s).latched_code())
        })
    );

    negative_control!(
        record_is_the_largest_near_firing_and_d_min_state_floor_inclusive,
        "a near-firing test that counts d = r_coll + floor",
        expected = "boundary: the record",
        check_record(|r, s| recorded(r * (1.0 + p2(-10)), s))
    );

    // ---------------------------------------------------------------------------------------------------------------
    // The bring-up mode's f32 writer: the record's word (colour_composition Appendix A's `coll_floor_bits` row; payload
    // §2, code 0 "not recorded", reserved bits 8–31 zero) and the lagged n̂ register's three words after it.
    // ---------------------------------------------------------------------------------------------------------------

    /// The word index, within a sample, of `SimStateFTLE`'s `coll_floor_bits` and of the three members after it, the
    /// lagged n̂ register's.
    fn record_words() -> [(&'static str, usize); 4] {
        use kernel::payload::SimStateFTLE;
        use std::mem::offset_of;
        [
            (
                "coll_floor_bits",
                offset_of!(SimStateFTLE, coll_floor_bits) / 4,
            ),
            ("_nhat_lag_0", offset_of!(SimStateFTLE, _nhat_lag_0) / 4),
            ("_nhat_lag_1", offset_of!(SimStateFTLE, _nhat_lag_1) / 4),
            ("_nhat_lag_2", offset_of!(SimStateFTLE, _nhat_lag_2) / 4),
        ]
    }

    /// Sample `i`, written by `write` into a buffer of `i + 2` samples filled with `0xA5A5A5A5` (a reused buffer's stale
    /// words): Appendix A's row says the record's word is 0 and the pattern leaves the register at zero, so none may keep
    /// the stale word.
    fn check_record_words(write: fn(u32, &mut [u32])) {
        let n = kernel::bringup::words_per_sample();
        for i in [0u32, 1, 7, 65537] {
            let mut buf = vec![0xA5A5_A5A5u32; (i as usize + 2) * n];
            write(i, &mut buf);
            for (name, w) in record_words() {
                let got = buf[i as usize * n + w];
                assert!(
                    got == 0,
                    "sample {i}: `{name}` is {got:#x}, not Appendix A's 0"
                );
            }
        }
    }

    #[test]
    fn bringup_writes_the_record_and_the_register_as_zero() {
        check_record_words(kernel::bringup::write_words);
    }

    /// Sample `i`'s word `w` of `out`, its word index in the buffer.
    #[cfg(feature = "controls")]
    fn word(i: u32, w: usize) -> usize {
        i as usize * kernel::bringup::words_per_sample() + w
    }

    /// The writer with the record's word `skip` left as the buffer held it, as before the fix.
    #[cfg(feature = "controls")]
    fn skipping(skip: usize, i: u32, out: &mut [u32]) {
        let at = word(i, record_words()[skip].1);
        let kept = out[at];
        kernel::bringup::write_words(i, out);
        out[at] = kept;
    }

    #[cfg(feature = "controls")]
    mod skips_floor {
        use super::*;
        negative_control!(
            bringup_writes_the_record_and_the_register_as_zero,
            "a writer that leaves coll_floor_bits stale",
            expected = "`coll_floor_bits` is 0xa5a5a5a5",
            check_record_words(|i, out| skipping(0, i, out))
        );
    }

    #[cfg(feature = "controls")]
    mod skips_lag {
        use super::*;
        negative_control!(
            bringup_writes_the_record_and_the_register_as_zero,
            "a writer that leaves _nhat_lag_2, the last word of what was _pad's place, stale",
            expected = "`_nhat_lag_2` is 0xa5a5a5a5",
            check_record_words(|i, out| skipping(3, i, out))
        );
    }

    #[cfg(feature = "controls")]
    mod nonzero_code {
        use super::*;
        negative_control!(
            bringup_writes_the_record_and_the_register_as_zero,
            "a writer that records a code (18) for the pattern",
            expected = "`coll_floor_bits` is 0x12",
            check_record_words(|i, out| {
                kernel::bringup::write_words(i, out);
                out[word(i, record_words()[0].1)] = 18;
            })
        );
    }
}
