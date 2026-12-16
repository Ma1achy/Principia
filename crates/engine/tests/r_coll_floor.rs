//! The collision test's floor, recorded with the run (integrator contract Part 7, "The floor's record, defined";
//! dd_simstate_payload §2, `coll_floor_bits`, and §5; R-954, R-973; REQ-EVT-035):
//! - `r_coll_floor_recorded`: a run through dispatch, the kernel's loop and the export decoder, its bodies a binary
//!   whose coordinates stay in `[1, 2)` in `|x|`, where the f32 spacing is `2⁻²³`. At the default `r_coll` = 10⁻³ the
//!   output records that `r_coll` lies above the floor; at `2⁻²⁶`, below the spacing, that it lies below; at 0, that
//!   it lies below; and at `0.75·2⁻²³`, between the spacing at `[0.5, 1)` and at `[1, 2)`, that it lies below. Every
//!   output carries the record, decoded beside the sim key's `r_coll`, bit for bit as defined: the code 18 of `2⁻²³`,
//!   its reserved bits zero.
//!
//! The controls: a recorder that reads `r_coll` alone, taking the floor as the spacing at `[0.5, 1)`, `2⁻²⁴`,
//! misreports the run at `0.75·2⁻²³`; an output that drops the record reads none.
//!
//! **Domain** (pitfalls §10): the record of a short KDK march at f64, whose positions the test bounds; the record's
//! own decisions are `kernel`'s `collision_floor.rs`.

use engine::contract::sim_uniforms::SimUniforms;
use engine::dispatch::validate::validate;
use engine::export::{below_floor, decode, Decoded};
use kernel::decode::Ic;
use kernel::driver::march::march_detecting;
use kernel::occupant::kdk::Kdk;
use kernel::payload::{
    cf_coll_floor, ICDescriptor, ReadParams, SimStateBaseOf, SimStateFTLE, COLL_FLOOR_BITS_RESERVED,
};
use validation::negative_control;

/// The code of the floor `2⁻²³`, the f32 spacing at `|x|` in `[1, 2)`: `−23 + 41`.
const CODE_2_POW_MINUS_23: u32 = 18;

/// The binary: bodies 0 and 1 at `(1.2, ±0.1)` on a circular orbit about `(1.2, 0)`, radius 0.1, so each of their
/// coordinates stays in `[1, 2)` in `|x|`, or below it, for the run; body 2 at rest at `(−2.4, 0)`. Equal masses, zero
/// total momentum.
fn binary() -> Ic<f64> {
    let m = 1.0 / 3.0;
    // The relative speed of a circular orbit at separation 0.2 under the pair's mass, 2m: √(2m/0.2).
    let v = 0.5 * (2.0 * m / 0.2f64).sqrt();
    Ic {
        m: [m; 3],
        r: [[1.2, 0.1], [1.2, -0.1], [-2.4, 0.0]],
        p: [[m * v, 0.0], [-m * v, 0.0], [0.0, 0.0]],
    }
}

/// The run of [`binary`] under the sim key with `r_coll`, over the shortest horizon, 0.4, at `dt_macro` 10⁻³, as
/// dispatch accepts and hands it to the kernel.
fn run(r_coll: f64) -> SimStateBaseOf<f64> {
    let v = validate(&SimUniforms {
        r_coll,
        t_horizon: 0.4,
        dt_macro: 1e-3,
        ..SimUniforms::default()
    })
    .expect("the sim key is accepted");
    let out = march_detecting::<Kdk, f64>(
        &binary(),
        &validation::drift::grid::<Kdk, _>(&v.wrapper_uniforms_f64()),
        v.collision_radius(),
        false,
        u32::MAX,
    );
    let largest = out.r[0]
        .iter()
        .chain(out.r[1].iter())
        .fold(0f64, |a, x| a.max(x.abs()));
    assert!(
        (1.0..2.0).contains(&largest),
        "the binary's largest coordinate left [1, 2): {largest}"
    );
    out
}

/// A run's stored sample at f32, as an output stores it: the f64 run narrowed, its words kept.
type Output = fn(&SimStateBaseOf<f64>) -> SimStateFTLE;

/// The stored sample of `out`, every word kept.
fn stored(out: &SimStateBaseOf<f64>) -> SimStateFTLE {
    let v = |a: [[f64; 2]; 3]| a.map(|p| p.map(|x| x as f32));
    SimStateFTLE {
        r: v(out.r),
        p: v(out.p),
        mean_y: out.mean_y as f32,
        C_ty: out.C_ty as f32,
        E_0: out.E_0 as f32,
        Lz_0: out.Lz_0 as f32,
        packed_a: out.packed_a,
        packed_b: out.packed_b,
        times: out.times,
        total_substeps: out.total_substeps,
        coll_floor_bits: out.coll_floor_bits,
        ..SimStateFTLE::default()
    }
}

/// The output of the run at `r_coll`, decoded by the host export decoder.
fn output(r_coll: f64, out: Output) -> (SimStateFTLE, Decoded) {
    let s = out(&run(r_coll));
    let ic = ICDescriptor {
        m0: 1.0 / 3.0,
        m1: 1.0 / 3.0,
        m2: 1.0 / 3.0,
        ..ICDescriptor::default()
    };
    let params = ReadParams {
        dt_macro: 1e-3,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 400,
        delta_sync: 0.125,
    };
    let d = decode(&s, [0; 4], &ic, &params);
    (s, d)
}

/// What an output reads as its flag: whether `r_coll` lay below the floor, from the sim key's `r_coll` and the
/// decoded output.
type Recorder = fn(f64, &Decoded) -> Option<bool>;

/// Each run's output records whether its `r_coll` lay below the floor, the record carried bit for bit.
fn check(recorder: Recorder, out: Output) {
    let between = 0.75 * 2f64.powi(-23);
    for (r_coll, below) in [
        (SimUniforms::default().r_coll, false),
        (2f64.powi(-26), true),
        (0.0, true),
        (between, true),
    ] {
        let (s, d) = output(r_coll, out);
        assert_eq!(
            recorder(r_coll, &d),
            Some(below),
            "the output at r_coll = {r_coll:e} misreports whether it lay below the floor"
        );
        assert_eq!(
            d.coll_floor, CODE_2_POW_MINUS_23,
            "the output at r_coll = {r_coll:e} does not carry the floor 2⁻²³"
        );
        assert_eq!(
            cf_coll_floor(s.coll_floor_bits),
            d.coll_floor,
            "the decoded record is not the stored one"
        );
        for (offset, width) in COLL_FLOOR_BITS_RESERVED {
            assert_eq!(
                (s.coll_floor_bits >> offset) & ((1u64 << width) - 1) as u32,
                0,
                "a reserved bit of the record is set"
            );
        }
    }
}

#[test]
fn r_coll_floor_recorded() {
    check(|r_coll, d| below_floor(r_coll, d.coll_floor), stored);
}

negative_control!(
    r_coll_floor_recorded,
    "a recorder that reads r_coll alone",
    expected = "misreports whether it lay below the floor",
    check(|r_coll, _| Some(r_coll < 2f64.powi(-24)), stored)
);

negative_control!(
    r_coll_floor_recorded_dropped,
    "an output that drops the record",
    expected = "misreports whether it lay below the floor",
    check(
        |r_coll, d| below_floor(r_coll, d.coll_floor),
        |out| SimStateFTLE {
            coll_floor_bits: 0,
            ..stored(out)
        }
    )
);

/// The flag is exact at the floor, reads nothing for an unwritten code, and is true at `r_coll = 0`.
fn check_flag(flag: fn(f64, u32) -> Option<bool>) {
    let floor = 2f64.powi(-23);
    assert_eq!(
        flag(floor, 18),
        Some(false),
        "r_coll at the floor reads below it"
    );
    assert_eq!(
        flag(floor * (1.0 - f64::EPSILON / 2.0), 18),
        Some(true),
        "r_coll just below the floor reads above it"
    );
    assert_eq!(
        flag(0.0, 1),
        Some(true),
        "r_coll = 0 reads above the least floor"
    );
    assert_eq!(
        flag(2f64.powi(104), 145),
        Some(false),
        "the code 145 is not read"
    );
    assert_eq!(flag(1e-3, 0), None, "the code 0 reads a flag");
    assert_eq!(flag(1e-3, 146), None, "an unwritten code reads a flag");
}

#[test]
fn r_coll_floor_recorded_flag() {
    check_flag(below_floor);
}

negative_control!(
    r_coll_floor_recorded_flag,
    "a flag that reads 146",
    expected = "an unwritten code reads a flag",
    check_flag(|r_coll, code| (code != 0).then(|| r_coll < 2f64.powi(code as i32 - 41)))
);

negative_control!(
    r_coll_floor_recorded_flag_145,
    "a flag that stops at 144",
    expected = "the code 145 is not read",
    check_flag(
        |r_coll, code| (code != 0 && code < 145).then(|| r_coll < 2f64.powi(code as i32 - 41))
    )
);

/// The collision-floor flag follows the pair's coordinates.
/// Each test has its negative controls.
mod floor_flag {
    use engine::contract::sim_uniforms::SimUniforms;
    use engine::dispatch::validate::validate;
    use engine::export::{below_floor, decode, Decoded};
    use kernel::decode::Ic;
    use kernel::driver::march::march_detecting;
    use kernel::occupant::kdk::Kdk;
    use kernel::payload::{
        sd_state, ICDescriptor, ReadParams, SimStateBaseOf, SimStateFTLE, STATE_SIM_FAILED,
    };
    use validation::negative_control;

    const M: f64 = 1.0 / 3.0;

    /// Three equal masses at rest, the pair (0, 1) at `(±0.75 s, 0.6 s)` and body 2 at `(0, −1.2 s)`: the centre of mass
    /// at the origin, the pair (0, 1) the closest (`1.5 s` against `1.95 s`). At `s = 1` the pair's coordinates lie in
    /// `[0.5, 1)`, at `s = 2` in `[1, 2)`; over the short horizon they move by about 1 %.
    fn ic(s: f64) -> Ic<f64> {
        Ic {
            m: [M; 3],
            r: [[0.75 * s, 0.6 * s], [-0.75 * s, 0.6 * s], [0.0, -1.2 * s]],
            p: [[0.0; 2]; 3],
        }
    }

    fn run(ic: &Ic<f64>, r_coll: f64) -> SimStateBaseOf<f64> {
        let v = validate(&SimUniforms {
            r_coll,
            t_horizon: 0.4,
            dt_macro: 1e-3,
            ..SimUniforms::default()
        })
        .expect("the sim key is accepted");
        march_detecting::<Kdk, f64>(
            ic,
            &validation::drift::grid::<Kdk, _>(&v.wrapper_uniforms_f64()),
            v.collision_radius(),
            false,
            u32::MAX,
        )
    }

    /// The run's sample at f32, as the payload stores it.
    fn stored(out: &SimStateBaseOf<f64>) -> SimStateFTLE {
        let v = |a: [[f64; 2]; 3]| a.map(|p| p.map(|x| x as f32));
        SimStateFTLE {
            r: v(out.r),
            p: v(out.p),
            E_0: out.E_0 as f32,
            Lz_0: out.Lz_0 as f32,
            packed_a: out.packed_a,
            packed_b: out.packed_b,
            times: out.times,
            total_substeps: out.total_substeps,
            coll_floor_bits: out.coll_floor_bits,
            ..SimStateFTLE::default()
        }
    }

    fn decoded(s: &SimStateFTLE) -> Decoded {
        let ic = ICDescriptor {
            m0: M as f32,
            m1: M as f32,
            m2: M as f32,
            ..ICDescriptor::default()
        };
        let params = ReadParams {
            dt_macro: 1e-3,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 400,
            delta_sync: 0.125,
        };
        decode(s, [0; 4], &ic, &params)
    }

    /// An output's sample as written: `stored`, or a variant of it.
    type Output = fn(&SimStateBaseOf<f64>) -> SimStateFTLE;

    /// What an output reads as its flag, from the sim key's `r_coll`, the decoded output and the stored sample.
    type Recorder = fn(f64, &Decoded, &SimStateFTLE) -> Option<bool>;

    fn the_flag(r_coll: f64, d: &Decoded, _: &SimStateFTLE) -> Option<bool> {
        below_floor(r_coll, d.coll_floor)
    }

    fn check(recorder: Recorder, output: Output) {
        let between = 1.5 * 2f64.powi(-24);
        // Each r_coll with whether it lies below the floor, in the [0.5, 1) run and in the [1, 2) run.
        let cases = [
            (SimUniforms::default().r_coll, [false, false]),
            (between, [false, true]),
            (2f64.powi(-26), [true, true]),
            (0.0, [true, true]),
        ];
        let bands = [
            ("[0.5, 1)", 1.0, 17, 0.5, 1.0),
            ("[1, 2)", 2.0, 18, 1.0, 2.0),
        ];
        for (i, &(band, scale, code, lo, hi)) in bands.iter().enumerate() {
            for &(r_coll, below) in &cases {
                let want = below[i];
                let out = run(&ic(scale), r_coll);
                // The premise: the pair (0, 1) stays in its band over the run.
                for x in out.r[0].iter().chain(out.r[1].iter()) {
                    assert!(
                        (lo..hi).contains(&x.abs()),
                        "the {band} run's pair left its band: {x}"
                    );
                }
                let s = output(&out);
                let d = decoded(&s);
                assert_eq!(
                    recorder(r_coll, &d, &s),
                    Some(want),
                    "the {band} run at r_coll = {r_coll:e} misreports its flag"
                );
                assert_eq!(
                    d.coll_floor, code,
                    "the {band} run at r_coll = {r_coll:e} does not carry its floor's code"
                );
                assert_eq!(
                    s.coll_floor_bits, code,
                    "the {band} run's stored word is not the code in bits 0-7 over zero"
                );
            }
        }
    }

    #[test]
    fn flag_follows_the_pairs_coordinates() {
        check(the_flag, stored);
    }

    negative_control!(
        flag_follows_the_pairs_coordinates,
        "a flag from r_coll alone, the floor taken as 2^-23",
        expected = "the [0.5, 1) run at r_coll = 8.940696716308594e-8 misreports its flag",
        check(|r_coll, _, _| Some(r_coll < 2f64.powi(-23)), stored)
    );

    negative_control!(
        flag_follows_the_pairs_coordinates_lower,
        "a flag from r_coll alone, the floor taken as 2^-24",
        expected = "the [1, 2) run at r_coll = 8.940696716308594e-8 misreports its flag",
        check(|r_coll, _, _| Some(r_coll < 2f64.powi(-24)), stored)
    );

    negative_control!(
        flag_follows_the_pairs_coordinates_all_bodies,
        "a flag from the largest coordinate of all three bodies, not the pair's",
        expected = "the [0.5, 1) run at r_coll = 8.940696716308594e-8 misreports its flag",
        check(
            |r_coll, _, s| {
                let x = s.r.iter().flatten().fold(0f32, |a, x| a.max(x.abs()));
                let e = ((x.to_bits() >> 23) & 0xff) as i32 - 127;
                Some(r_coll < 2f64.powi(e - 23))
            },
            stored
        )
    );

    negative_control!(
        flag_follows_the_pairs_coordinates_dropped,
        "an output that drops the record",
        expected = "the [0.5, 1) run at r_coll = 1e-3 misreports its flag",
        check(the_flag, |out| SimStateFTLE {
            coll_floor_bits: 0,
            ..stored(out)
        })
    );

    negative_control!(
        flag_follows_the_pairs_coordinates_reserved,
        "an output that writes a reserved bit",
        expected = "stored word is not the code in bits 0-7 over zero",
        check(the_flag, |out| {
            let s = stored(out);
            SimStateFTLE {
                coll_floor_bits: s.coll_floor_bits | (1 << 8),
                ..s
            }
        })
    );

    /// A failed sample: its state `sim_failed`, its record 0, which reads no flag.
    fn check_failed(output: Output) {
        let mut bad = ic(1.0);
        bad.p[0][0] = f64::NAN;
        bad.p[1][0] = f64::NAN;
        let out = run(&bad, 1e-3);
        assert_eq!(
            sd_state(out.packed_a),
            STATE_SIM_FAILED,
            "the non-finite run is not marked sim_failed"
        );
        let s = output(&out);
        let d = decoded(&s);
        assert_eq!(
            (s.coll_floor_bits, d.coll_floor),
            (0, 0),
            "a failed sample records a floor"
        );
        assert_eq!(
            below_floor(1e-3, d.coll_floor),
            None,
            "a failed sample reads a flag"
        );
    }

    #[test]
    fn failed_sample_records_no_floor() {
        check_failed(stored);
    }

    negative_control!(
        failed_sample_records_no_floor,
        "a failed sample that keeps a floor",
        expected = "a failed sample records a floor",
        check_failed(|out| SimStateFTLE {
            coll_floor_bits: 17,
            ..stored(out)
        })
    );
}
