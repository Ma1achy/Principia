//! The bring-up check and its f64 narrowing, on the kernel's native writer (colour_composition Appendix A;
//! REQ-TOOL-015; R-973's `coll_floor_bits`, which the pattern leaves zero). The GPU readback (`tests/bringup.rs`) needs
//! the built kernel; this runs `validation::bringup::check` and `narrow` on the CPU, so a fault in either fails here
//! without a GPU.

use kernel::bringup::pattern;
use kernel::payload::SimStateFTLE;
use validation::bringup::{check, narrow};
use validation::negative_control;

/// The samples checked: the first, one per `packed_a` field's period, and one past 2¹⁶ (the 16-bit step fields wrap).
const SAMPLES: [u32; 6] = [0, 1, 7, 17, 65, 70_001];

/// Each sample of `f` checked against Appendix A's pattern.
fn check_all(f: impl Fn(u32) -> SimStateFTLE) {
    for i in SAMPLES {
        check(i, &f(i)).unwrap_or_else(|e| panic!("CPU: {e}"));
    }
}

#[test]
fn bringup_check_native() {
    check_all(pattern::<f32>);
}

#[test]
fn bringup_check_narrowed() {
    check_all(|i| narrow(&pattern::<f64>(i)));
}

negative_control!(
    bringup_check_native,
    "a pattern with a collision-floor code written (R-973) must fail the check, which reads the member as stored",
    expected = "`coll_floor_bits` is 1",
    check_all(|i| SimStateFTLE {
        coll_floor_bits: 1,
        ..pattern::<f32>(i)
    })
);

#[cfg(feature = "controls")]
mod narrowed_control {
    use super::*;

    negative_control!(
        bringup_check_narrowed,
        "a narrowing that writes a default payload in place of the f64 pattern must fail the check",
        expected = "not the bring-up pattern's",
        check_all(|_| SimStateFTLE::default())
    );
}

/// `s` at f64 with collision-floor code `code` written (R-973), narrowed; its code as narrowed.
fn narrowed_code(
    code: u32,
    narrowing: impl Fn(&kernel::payload::SimStateFTLEOf<f64>) -> SimStateFTLE,
) -> u32 {
    let mut s = pattern::<f64>(3);
    s.coll_floor_bits = code;
    narrowing(&s).coll_floor_bits
}

/// The narrowing carries the collision-floor member as stored, every code 0..=255 of its byte and a reserved bit.
fn assert_carries(
    narrowing: impl Fn(&kernel::payload::SimStateFTLEOf<f64>) -> SimStateFTLE + Copy,
) {
    for code in (0..=255).chain([0x100, 0x8000_0091]) {
        let got = narrowed_code(code, narrowing);
        assert_eq!(
            got, code,
            "the narrowing carries `coll_floor_bits` {code:#x} as {got:#x}"
        );
    }
}

#[test]
fn bringup_narrow_carries_coll_floor() {
    assert_carries(narrow);
}

#[cfg(feature = "controls")]
mod carry_control {
    use super::*;

    negative_control!(
        bringup_narrow_carries_coll_floor,
        "a narrowing that zeroes `coll_floor_bits` must fail",
        expected = "the narrowing carries `coll_floor_bits` 0x1 as 0x0",
        assert_carries(|s| SimStateFTLE {
            coll_floor_bits: 0,
            ..narrow(s)
        })
    );
}

/// The bring-up check accepts exactly the specified pattern.
mod pattern_oracle {
    // The file name `qa_TASK-M1-11` gives a crate name that is not snake case.
    #![allow(non_snake_case)]

    use kernel::payload::SimStateFTLE;
    use validation::bringup::check;
    use validation::negative_control;

    /// Sample `i`'s pattern, from Appendix A's table: real slot `k` (ledger member order, `r[b][c]` at `2b + c`) holds
    /// `32·i + k`; `packed_a` by the payload's §2 bits (`state` 0–2, `detail` 3–4, `saturated` 5, `dmin_pair` 6–7,
    /// `last_symbol` 8–9, reserved 10–15 zero, `d_min` unset `0x7c00` in 16–31); `packed_b = 0`; `times` `j` low and
    /// `65535 − j` high, `j = i mod 2¹⁶`; `total_substeps = i`; `closure_step = j`; `_reserved = 0`.
    fn appendix_a(i: u32) -> SimStateFTLE {
        let slot = |k: u32| (32 * i + k) as f32;
        let vectors = |k0: u32| {
            [
                [slot(k0), slot(k0 + 1)],
                [slot(k0 + 2), slot(k0 + 3)],
                [slot(k0 + 4), slot(k0 + 5)],
            ]
        };
        let j = i % 65536;
        SimStateFTLE {
            r: vectors(0),
            p: vectors(6),
            r_sh: vectors(12),
            p_sh: vectors(18),
            S: slot(24),
            theta: slot(25),
            mean_y: slot(26),
            C_ty: slot(27),
            E_0: slot(28),
            Lz_0: slot(29),
            packed_a: (i % 6)
                | ((i / 2 % 4) << 3)
                | ((i / 8 % 2) << 5)
                | ((i / 16 % 4) << 6)
                | ((i / 64 % 4) << 8)
                | (0x7c00 << 16),
            packed_b: 0,
            times: j | ((65535 - j) << 16),
            total_substeps: i,
            closure_min: slot(30),
            closure_step: j as u16,
            _reserved: 0,
            ..SimStateFTLE::default()
        }
    }

    /// A mutable reference to each real slot of `s`, in slot order.
    fn reals(s: &mut SimStateFTLE) -> Vec<&mut f32> {
        let mut out: Vec<&mut f32> = Vec::new();
        for block in [&mut s.r, &mut s.p, &mut s.r_sh, &mut s.p_sh] {
            for pair in block.iter_mut() {
                for x in pair.iter_mut() {
                    out.push(x);
                }
            }
        }
        out.extend([
            &mut s.S,
            &mut s.theta,
            &mut s.mean_y,
            &mut s.C_ty,
            &mut s.E_0,
            &mut s.Lz_0,
            &mut s.closure_min,
        ]);
        out
    }

    /// Every one-place difference from sample `i`'s pattern: each real slot moved to its neighbour's value (`+1`) and to
    /// the next sample's (`+32`), and each bit of each word flipped. Named for the failure message.
    fn perturbations(i: u32) -> Vec<(String, SimStateFTLE)> {
        let mut out = Vec::new();
        for k in 0..31 {
            for d in [1.0, 32.0] {
                let mut s = appendix_a(i);
                *reals(&mut s)[k] += d;
                out.push((format!("real slot {k} + {d}"), s));
            }
        }
        type Word = (&'static str, fn(&mut SimStateFTLE, u32), u32);
        let words: [Word; 8] = [
            ("packed_a", |s, b| s.packed_a ^= 1 << b, 32),
            ("packed_b", |s, b| s.packed_b ^= 1 << b, 32),
            ("times", |s, b| s.times ^= 1 << b, 32),
            ("total_substeps", |s, b| s.total_substeps ^= 1 << b, 32),
            // the budget word and the regularised drift, zero in the pattern (payload §1; TASK-M3-41)
            ("budget_bits", |s, b| s.budget_bits ^= 1 << b, 32),
            ("dE_reg", |s, b| s.dE_reg ^= 1 << b, 32),
            ("closure_step", |s, b| s.closure_step ^= 1 << b, 16),
            ("_reserved", |s, b| s._reserved ^= 1 << b, 16),
        ];
        for (name, flip, bits) in words {
            for b in 0..bits {
                let mut s = appendix_a(i);
                flip(&mut s, b);
                out.push((format!("{name} bit {b}"), s));
            }
        }
        out
    }

    /// `oracle` accepts Appendix A's sample `i` and refuses each of its one-place perturbations.
    fn check_oracle(oracle: fn(u32, &SimStateFTLE) -> Result<(), String>) {
        for i in (0..256).chain([4095, 65535, 65536, 65537, (1 << 19) - 1]) {
            oracle(i, &appendix_a(i))
                .unwrap_or_else(|e| panic!("the oracle refuses Appendix A's sample {i}: {e}"));
            for (what, s) in perturbations(i) {
                assert!(
                    oracle(i, &s).is_err(),
                    "the oracle accepts sample {i} with {what}, not Appendix A's pattern"
                );
            }
        }
    }

    #[test]
    fn qa_bringup_pattern_spirv_oracle() {
        check_oracle(check);
    }

    negative_control!(
        qa_bringup_pattern_spirv_oracle,
        "an oracle blind to _reserved must fail",
        expected = "with _reserved bit",
        check_oracle(|i, s| check(i, &SimStateFTLE { _reserved: 0, ..*s }))
    );
}
