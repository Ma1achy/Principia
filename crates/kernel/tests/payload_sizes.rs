//! The payload's size facts on the generated payload: `ICDescriptor` is 64 B with its padding a declared member and
//! no stored E₀, and descriptor bits 10–14 hold only `I_max`'s level, bit 15 being the `departed` bit
//! (dd_generation_root §3.1, §3.6; payload §2). With them, the word buffer's
//! `fgw_*` accessors (payload §3's `.w` bit map) and payload §3's frozen continuation table as emitted to Rust,
//! `continuation_index` with 3 in its four `next = inverse(prev)` cells, and total: an input out of range fails
//! a `debug_assert!` in a debug build and reads the masked (`& 3`) or clamped (`min(d, 2)`) cell in a
//! release build.

use std::mem::{offset_of, size_of, size_of_val};
use std::panic::{catch_unwind, AssertUnwindSafe};

use kernel::payload::{
    continuation_index, continuation_symbol, extract, fgw_length_raw, fgw_retained_prefix_length,
    fgw_truncated, inverse, pack_packed_a, predecessor_symbol, DminCounters, ICDescriptor,
    CONTINUATION_INDEX, CONT_SYMBOL, FGW_CAPACITY, FGW_LENGTH_SENTINEL, INVERSE, PACKED_A_RESERVED,
    PREDECESSOR_SYMBOL,
};
use validation::negative_control;

// ---------------------------------------------------------------------------------------------------------------
// ICDescriptor, 64 B, the padding declared, no stored E₀ (generation-root §3.6).

/// The field names of a derived `Debug` rendering, `Name { a: …, b: … }`: each identifier followed by `:`.
fn field_names(debug: &str) -> Vec<String> {
    debug
        .split([' ', '{', ','])
        .filter_map(|t| t.strip_suffix(':'))
        .map(str::to_owned)
        .collect()
}

/// `ICDescriptor`'s size and its padding member's `(offset, size)` are `size` and `pad`, and none of `names` is E₀.
fn check_ic(size: usize, pad: (usize, usize), names: &[String]) {
    assert_eq!(size, 64, "size_of::<ICDescriptor>() is 64 B (R-86)");
    assert_eq!(
        pad,
        (48, 16),
        "ICDescriptor's padding is the declared member `_pad`, 16 B after the twelve f32s (R-86)"
    );
    for e0 in ["E_0", "E0", "E_zero"] {
        assert!(
            !names.iter().any(|n| n == e0),
            "ICDescriptor stores E₀ as `{e0}`; it is derived as K₀ + V₀ (R-86): {names:?}"
        );
    }
}

fn ic_actual() -> (usize, (usize, usize), Vec<String>) {
    let d = ICDescriptor::default();
    let pad = (offset_of!(ICDescriptor, _pad), size_of_val(&d._pad));
    (
        size_of::<ICDescriptor>(),
        pad,
        field_names(&format!("{d:?}")),
    )
}

#[test]
fn payload_sizes_icdescriptor_is_64_bytes_with_declared_padding_and_no_e0() {
    let (size, pad, names) = ic_actual();
    println!("ICDescriptor: {size} B, _pad at {pad:?} (offset, size); fields {names:?}");
    check_ic(size, pad, &names);
}

negative_control!(
    payload_sizes_icdescriptor_is_64_bytes_with_declared_padding_and_no_e0,
    "an ICDescriptor storing E_0 in its padding must fail the E₀ check",
    expected = "ICDescriptor stores E₀ as `E_0`",
    {
        let (size, pad, mut names) = ic_actual();
        names.push("E_0".to_owned());
        check_ic(size, pad, &names)
    }
);

// ---------------------------------------------------------------------------------------------------------------
// Descriptor bits 10–14 hold only the Chazy latch `I_max`'s level and bit 15 the departed bit, each a field;
// `packed_a` has no reserved span left (generation-root §3.1).

/// `packed_a` with every field at its widest, `I_max`'s level `i_max`, as the generated packer writes it.
fn packed_a_full(i_max: u32) -> u32 {
    let counters = DminCounters::new();
    pack_packed_a(
        u32::MAX,
        u32::MAX,
        true,
        u32::MAX,
        u32::MAX,
        i_max,
        true,
        65504.0,
        &counters,
    )
}

/// Bits 10–14 of `w` are `level`, no other field spilling into them, and `packed_a` declares no reserved span.
fn check_reserved(w: u32, level: u32, reserved: &[(u32, u32)]) {
    assert!(
        reserved.is_empty(),
        "packed_a declares no reserved span: {reserved:?}"
    );
    assert_eq!(
        extract(w, 10, 5),
        level,
        "descriptor bits 10–14 are I_max's level {level}: {w:#034b}"
    );
}

#[test]
fn payload_sizes_descriptor_bits_10_to_14_are_zero() {
    let w = packed_a_full(0);
    println!("packed_a, every field at its widest, I_max level 0: {w:#034b}");
    check_reserved(w, 0, &PACKED_A_RESERVED);
    // `I_max` at its widest writes its five bits and no other.
    let wide = packed_a_full(u32::MAX);
    check_reserved(wide, 31, &PACKED_A_RESERVED);
    assert_eq!(
        wide & !0x7c00,
        w & !0x7c00,
        "I_max's write keeps every other bit"
    );
}

negative_control!(
    payload_sizes_descriptor_bits_10_to_14_are_zero,
    "a packed_a with bit 12 set beside level 0 must fail the bits check",
    expected = "descriptor bits 10–14 are I_max's level 0",
    check_reserved(packed_a_full(0) | 1 << 12, 0, &PACKED_A_RESERVED)
);

// ---------------------------------------------------------------------------------------------------------------
// Payload §3's `.w` bit map: `length` in bits 25–31, 0…76 valid, 127 the truncation sentinel.

/// A word whose `.w` holds `length` over a payload of all ones, and `x`, `y`, `z` all ones.
fn word(length: u32) -> [u32; 4] {
    [u32::MAX, u32::MAX, u32::MAX, length << 25 | 0x01ff_ffff]
}

/// `(length_raw, truncated, retained prefix)` of `w`, through the emitted accessors.
fn read(w: [u32; 4]) -> (u32, bool, u32) {
    (
        fgw_length_raw(w),
        fgw_truncated(w),
        fgw_retained_prefix_length(w),
    )
}

fn check_fgw(read: fn([u32; 4]) -> (u32, bool, u32)) {
    assert_eq!(
        (FGW_CAPACITY, FGW_LENGTH_SENTINEL),
        (76, 127),
        "capacity and sentinel"
    );
    for length in [0, 1, 40, 76] {
        assert_eq!(
            read(word(length)),
            (length, false, length),
            "a valid length {length}"
        );
    }
    assert_eq!(
        read(word(127)),
        (127, true, 76),
        "the truncated word reads 127, its prefix 76"
    );
}

#[test]
fn fgw_accessors_read_w_bits_25_to_31() {
    check_fgw(read);
}

negative_control!(
    fgw_accessors_read_w_bits_25_to_31,
    "reading length from element 0 instead of .w must fail the accessor check",
    expected = "a valid length 0",
    check_fgw(|w| read([w[3], w[1], w[2], w[0]]))
);

// ---------------------------------------------------------------------------------------------------------------
// Payload §3's frozen continuation table, as emitted to Rust; the WGSL half is `qa_TASK-M0-13.rs`'s.

/// Payload §3's arrays, as written there.
const INVERSE_3: [u32; 4] = [1, 0, 3, 2];
const CONT_SYMBOL_3: [[u32; 4]; 3] = [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]];
const CONTINUATION_INDEX_3: [[u32; 4]; 4] =
    [[0, 3, 1, 2], [3, 0, 2, 1], [1, 2, 0, 3], [2, 1, 3, 0]];

/// The Rust tables equal payload §3's: `inverse`, `cont_symbol`, `predecessor_symbol == cont_symbol` (each digit is an
/// involution) and `continuation_index` equal to `index`; and the functions read them.
fn check_tables(index: [[u32; 4]; 4]) {
    assert_eq!(INVERSE, INVERSE_3, "inverse differs from payload §3");
    assert_eq!(
        CONT_SYMBOL, CONT_SYMBOL_3,
        "cont_symbol differs from payload §3"
    );
    assert_eq!(
        PREDECESSOR_SYMBOL, CONT_SYMBOL_3,
        "predecessor_symbol is not cont_symbol"
    );
    assert_eq!(
        CONTINUATION_INDEX, index,
        "continuation_index differs from payload §3"
    );
    for prev in 0..4 {
        assert_eq!(inverse(prev), INVERSE_3[prev as usize], "inverse({prev})");
        assert_eq!(
            continuation_index(prev, inverse(prev)),
            3,
            "the inverse cell of {prev} (R-307)"
        );
        for e in 0..3 {
            let next = continuation_symbol(prev, e);
            assert_ne!(
                next,
                inverse(prev),
                "digit {e} continues {prev} with its inverse"
            );
            assert_eq!(
                continuation_index(prev, next),
                e,
                "continuation_index({prev}, {next})"
            );
            assert_eq!(
                predecessor_symbol(next, e),
                prev,
                "predecessor_symbol({next}, {e})"
            );
        }
    }
}

#[test]
fn continuation_table_rust_equals_payload_section_3() {
    println!("continuation_index = {CONTINUATION_INDEX:?}");
    check_tables(CONTINUATION_INDEX_3);
}

negative_control!(
    continuation_table_rust_equals_payload_section_3,
    "continuation_index with 0, not R-307's 3, in its inverse cells must fail the table check",
    expected = "continuation_index differs from payload §3",
    check_tables({
        let mut index = CONTINUATION_INDEX_3;
        for (prev, s) in [(0, 1), (1, 0), (2, 3), (3, 2)] {
            index[prev][s] = 0;
        }
        index
    })
);

// ---------------------------------------------------------------------------------------------------------------
// The table functions are total: a symbol input ≥ 4 fails its `debug_assert!` in a debug build and
// reads the cell at `input & 3` in a release build; a digit ≥ 3 fails its `debug_assert!` and reads the digit-2 cell.
// `continuation_index` returns 3 only in its four inverse cells.

/// The four table functions, so a control can substitute one.
struct Tables {
    inverse: fn(u32) -> u32,
    continuation_symbol: fn(u32, u32) -> u32,
    predecessor_symbol: fn(u32, u32) -> u32,
    continuation_index: fn(u32, u32) -> u32,
}

/// The generated functions.
const GENERATED: Tables = Tables {
    inverse,
    continuation_symbol,
    predecessor_symbol,
    continuation_index,
};

/// Symbol inputs past 3, and digits past 2: the first past the end, each masked residue, and the extremes.
const SYMBOLS_OUT: [u32; 6] = [4, 5, 6, 7, 255, u32::MAX];
const DIGITS_OUT: [u32; 5] = [3, 4, 7, 255, u32::MAX];

/// `call()` given out-of-range input: in a debug build (`debug`) it fails a `debug_assert!` whose message cites
/// `ruling`; in a release build it returns `want`.
fn expect_out_of_range(
    debug: bool,
    what: &str,
    ruling: &str,
    want: u32,
    call: impl FnOnce() -> u32,
) {
    let got = catch_unwind(AssertUnwindSafe(call));
    if debug {
        let payload = got.err().unwrap_or_else(|| {
            panic!("out of range: {what} did not fail its debug_assert! in the debug build")
        });
        let message = payload
            .downcast_ref::<&str>()
            .map(|m| m.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        assert!(
            message.contains(ruling),
            "out of range: {what} failed with {message:?}, not its {ruling} debug_assert!"
        );
    } else {
        assert_eq!(
            got.ok(),
            Some(want),
            "out of range: {what} in the release build reads the wrong cell ({ruling})"
        );
    }
}

/// Each function given each out-of-range input, in the build `debug` names; and `continuation_index` returning 3
/// only in its inverse cells over every pair of symbol inputs this build may call it with.
fn check_out_of_range(t: &Tables, debug: bool) {
    for big in SYMBOLS_OUT {
        let m = (big & 3) as usize;
        expect_out_of_range(
            debug,
            &format!("inverse({big})"),
            "R-321",
            INVERSE_3[m],
            || (t.inverse)(big),
        );
        for e in 0..3u32 {
            let want = CONT_SYMBOL_3[e as usize][m];
            let what = format!("continuation_symbol({big}, {e})");
            expect_out_of_range(debug, &what, "R-321", want, || {
                (t.continuation_symbol)(big, e)
            });
            let what = format!("predecessor_symbol({big}, {e})");
            expect_out_of_range(debug, &what, "R-321", want, || {
                (t.predecessor_symbol)(big, e)
            });
        }
        for s in 0..4u32 {
            let what = format!("continuation_index({big}, {s})");
            let want = CONTINUATION_INDEX_3[m][s as usize];
            expect_out_of_range(debug, &what, "R-321", want, || {
                (t.continuation_index)(big, s)
            });
            let what = format!("continuation_index({s}, {big})");
            let want = CONTINUATION_INDEX_3[s as usize][m];
            expect_out_of_range(debug, &what, "R-321", want, || {
                (t.continuation_index)(s, big)
            });
        }
    }
    for d in DIGITS_OUT {
        for prev in 0..4u32 {
            let want = CONT_SYMBOL_3[2][prev as usize];
            let what = format!("continuation_symbol({prev}, {d})");
            expect_out_of_range(debug, &what, "R-324", want, || {
                (t.continuation_symbol)(prev, d)
            });
            let what = format!("predecessor_symbol({prev}, {d})");
            expect_out_of_range(debug, &what, "R-324", want, || {
                (t.predecessor_symbol)(prev, d)
            });
        }
    }
    let inputs: Vec<u32> = if debug {
        (0..4).collect()
    } else {
        (0..4).chain(SYMBOLS_OUT).collect()
    };
    for &prev in &inputs {
        for &s in &inputs {
            let inverse_cell = s & 3 == INVERSE_3[(prev & 3) as usize];
            assert_eq!(
                (t.continuation_index)(prev, s) == 3,
                inverse_cell,
                "out of range: continuation_index({prev}, {s}) returns 3 outside its inverse cells, or not in one (R-307)"
            );
        }
    }
}

#[test]
fn continuation_table_out_of_range() {
    let debug = cfg!(debug_assertions);
    println!(
        "checking the {} build",
        if debug { "debug" } else { "release" }
    );
    check_out_of_range(&GENERATED, debug);
}

negative_control!(
    continuation_table_out_of_range,
    "inverse returning the last cell past code 3 without a debug_assert! (#99's vetoed item 8) must fail the check in \
     either build",
    expected = "out of range: inverse(4)",
    check_out_of_range(
        &Tables {
            inverse: |s| if s < 4 { inverse(s) } else { INVERSE_3[3] },
            ..GENERATED
        },
        cfg!(debug_assertions)
    )
);

/// On the kernel side, written from the descriptor's layout (dd_generation_root §3.6, payload §2's descriptor table),
/// payload §3's `.w` bit map and frozen continuation table (dd_simstate_payload §3, dd_generation_root §3.3), not
/// from the implementation. Every name, bit position and table value below is transcribed from those sections; the
/// word-buffer round trip follows payload §3's append and decode pseudocode. Each test has a registered negative
/// control.
mod descriptor_and_tables {
    use std::mem::{offset_of, size_of};

    use kernel::payload::*;
    use validation::negative_control;

    // ---------------------------------------------------------------------------------------------------------------
    // ICDescriptor: §3.6's twelve fields, which follow `Real`, then `_pad`, 16 B of declared padding at every width, and
    // the declared `_tail`, empty at each row; E₀ is not stored. At f32 the struct has fourteen members and is 64 B.

    /// Generation-root §3.6's twelve fields, in its order.
    const IC_FIELDS: [&str; 12] = [
        "m0",
        "m1",
        "m2",
        "q_mass",
        "rho_mag",
        "lambda_mag",
        "rho_ratio",
        "rho_angle",
        "K_0",
        "V_0",
        "virial_ratio",
        "r_min_pair_0",
    ];

    /// The member names of a derived `Debug` rendering, `Name { a: …, b: … }`.
    fn debug_members(debug: &str) -> Vec<String> {
        debug
            .split([' ', '{', ','])
            .filter_map(|t| t.strip_suffix(':'))
            .map(str::to_owned)
            .collect()
    }

    /// Whether a member name is a stored E₀: `E0`, `E_0`, `e0`, or any name containing "energy".
    fn stores_energy(name: &str) -> bool {
        let lower = name.to_lowercase();
        (lower.starts_with('e') && lower.contains('0')) || lower.contains("energy")
    }

    /// The struct's members are §3.6's twelve fields in order, then exactly two more, `_pad` and `_tail`, the declared
    /// padding, neither an energy; each field is a 4-byte f32 at `4·i`; `_pad` fills bytes 48..64; `_tail`
    /// is empty at f32, at byte 64; and the struct is 64 B.
    fn check_icdescriptor(
        members: &[String],
        offsets: &[usize],
        pad: (usize, usize),
        tail: (usize, usize),
        size: usize,
    ) {
        assert_eq!(size, 64, "size_of::<ICDescriptor>() is 64 B");
        assert_eq!(
        members.len(),
        14,
        "ICDescriptor has §3.6's twelve fields and two declared padding members, `_pad` and `_tail`, nothing else: \
         {members:?}"
    );
        assert_eq!(
            &members[..12],
            IC_FIELDS.map(str::to_owned).as_slice(),
            "ICDescriptor's fields are §3.6's, in its order"
        );
        for name in &members[12..] {
            assert!(
                !stores_energy(name),
                "ICDescriptor stores E₀ as `{name}`; it is derived as K₀ + V₀"
            );
        }
        assert_eq!(
            &members[12..],
            ["_pad", "_tail"].map(str::to_owned).as_slice(),
            "ICDescriptor's declared padding is §3.6's `_pad` then `_tail`"
        );
        for (i, (&o, name)) in offsets.iter().zip(IC_FIELDS).enumerate() {
            assert_eq!(o, 4 * i, "`{name}` sits at byte {}", 4 * i);
        }
        assert_eq!(
            pad,
            (48, 16),
            "the declared padding fills bytes 48..64, so no byte of the 64 is implicit"
        );
        assert_eq!(
            tail,
            (64, 0),
            "the declared `_tail` is empty at f32, at byte 64 (§3.6)"
        );
    }

    fn ic_offsets() -> Vec<usize> {
        vec![
            offset_of!(ICDescriptor, m0),
            offset_of!(ICDescriptor, m1),
            offset_of!(ICDescriptor, m2),
            offset_of!(ICDescriptor, q_mass),
            offset_of!(ICDescriptor, rho_mag),
            offset_of!(ICDescriptor, lambda_mag),
            offset_of!(ICDescriptor, rho_ratio),
            offset_of!(ICDescriptor, rho_angle),
            offset_of!(ICDescriptor, K_0),
            offset_of!(ICDescriptor, V_0),
            offset_of!(ICDescriptor, virial_ratio),
            offset_of!(ICDescriptor, r_min_pair_0),
        ]
    }

    fn ic_pad() -> (usize, usize) {
        let d = ICDescriptor::default();
        (offset_of!(ICDescriptor, _pad), size_of_val_of(&d._pad))
    }

    fn ic_tail() -> (usize, usize) {
        let d = ICDescriptor::default();
        (offset_of!(ICDescriptor, _tail), size_of_val_of(&d._tail))
    }

    fn size_of_val_of<T>(v: &T) -> usize {
        std::mem::size_of_val(v)
    }

    fn ic_members() -> Vec<String> {
        // Every §3.6 field is an f32: this compiles only if each is.
        let d = ICDescriptor {
            m0: 0.0f32,
            m1: 1.0f32,
            m2: 2.0f32,
            q_mass: 0.0f32,
            rho_mag: 0.0f32,
            lambda_mag: 0.0f32,
            rho_ratio: 0.0f32,
            rho_angle: 0.0f32,
            K_0: 0.5f32,
            V_0: -1.0f32,
            virial_ratio: 0.0f32,
            r_min_pair_0: 0.0f32,
            ..ICDescriptor::default()
        };
        debug_members(&format!("{d:?}"))
    }

    #[test]
    fn payload_sizes_icdescriptor_members_are_section_3_6_and_declared_padding() {
        let members = ic_members();
        println!(
            "ICDescriptor: {} B, members {members:?}",
            size_of::<ICDescriptor>()
        );
        check_icdescriptor(
            &members,
            &ic_offsets(),
            ic_pad(),
            ic_tail(),
            size_of::<ICDescriptor>(),
        );
    }

    negative_control!(
    payload_sizes_icdescriptor_members_are_section_3_6_and_declared_padding,
    "an ICDescriptor with a stored E_0 member beside its padding must fail the member check",
    expected = "ICDescriptor has §3.6's twelve fields and two declared padding members, `_pad` and `_tail`, nothing else",
    {
        let mut members = ic_members();
        members.insert(12, "E_0".to_owned());
        check_icdescriptor(&members, &ic_offsets(), ic_pad(), ic_tail(), size_of::<ICDescriptor>())
    }
);

    negative_control!(
        payload_sizes_icdescriptor_e0_in_place_of_padding,
        "an ICDescriptor whose 16 B `_pad` is an `E0` member, not padding, must fail the E₀ check",
        expected = "ICDescriptor stores E₀ as `E0`",
        {
            let mut members = ic_members();
            members[12] = "E0".to_owned();
            check_icdescriptor(
                &members,
                &ic_offsets(),
                ic_pad(),
                ic_tail(),
                size_of::<ICDescriptor>(),
            )
        }
    );

    negative_control!(
        payload_sizes_icdescriptor_implicit_tail,
        "a 12-byte padding member at 48 leaves 4 implicit bytes and must fail the padding check",
        expected = "the declared padding fills bytes 48..64",
        check_icdescriptor(&ic_members(), &ic_offsets(), (48, 12), ic_tail(), 64)
    );

    negative_control!(
        payload_sizes_icdescriptor_e0_in_place_of_tail,
        "an ICDescriptor whose `_tail` is an `E_0` member, not padding, must fail the E₀ check",
        expected = "ICDescriptor stores E₀ as `E_0`",
        {
            let mut members = ic_members();
            members[13] = "E_0".to_owned();
            check_icdescriptor(
                &members,
                &ic_offsets(),
                ic_pad(),
                ic_tail(),
                size_of::<ICDescriptor>(),
            )
        }
    );

    negative_control!(
    payload_sizes_icdescriptor_padding_misnamed,
    "an ICDescriptor whose second padding member is not §3.6's `_tail` must fail the name check",
    expected = "ICDescriptor's declared padding is §3.6's `_pad` then `_tail`",
    {
        let mut members = ic_members();
        members[13] = "_reserved".to_owned();
        check_icdescriptor(
            &members,
            &ic_offsets(),
            ic_pad(),
            ic_tail(),
            size_of::<ICDescriptor>(),
        )
    }
);

    negative_control!(
    payload_sizes_icdescriptor_nonempty_tail,
    "a 4-byte `_tail` at f32 is tail padding §3.6 says is empty there, and must fail the tail check",
    expected = "the declared `_tail` is empty at f32",
    check_icdescriptor(&ic_members(), &ic_offsets(), ic_pad(), (64, 4), 64)
);

    // ---------------------------------------------------------------------------------------------------------------
    // Descriptor bits 10–14 hold the Chazy latch `I_max` and bit 15 the departed bit (latched once the shape's chord first
    // exceeds the register's `delta_dep`), each a versioned assignment: no pack or setter of `packed_a` writes them but
    // `I_max`'s and the departed bit's own, over every in-range field value and a spread of d_min values.

    /// `d_min` values across binary16's range and its edges: zero, the subnormal floor, normal values, the clamp, beyond
    /// it, and infinity. NaN and negative values, which the debug pack refuses, go through
    /// `set_d_min_release` only.
    const D_MINS: [f32; 9] = [
        0.0,
        5.9604645e-8,
        1.0e-6,
        0.001,
        1.0,
        300.0,
        65504.0,
        1.0e9,
        f32::INFINITY,
    ];

    /// Every word `packed_a`'s pack and setters produce, from zero, over payload §2's full field ranges (state 0–7,
    /// detail 0–3, saturated, dmin_pair 0–3, last_symbol 0–3, `I_max`'s level at 0, 1, 17 and 31, departed) and
    /// [`D_MINS`], each with the `I_max` level and departed value it was produced with (0 and false for every setter but
    /// `set_I_max` and `set_departed(_, true)`).
    fn packed_a_words() -> Vec<(u32, u32, bool)> {
        let c = DminCounters::new();
        let mut out = Vec::new();
        for state in 0..8 {
            for detail in 0..4 {
                for saturated in [false, true] {
                    for dmin_pair in 0..4 {
                        for last_symbol in 0..4 {
                            for level in [0, 1, 17, 31] {
                                for departed in [false, true] {
                                    for d in D_MINS {
                                        out.push((
                                            pack_packed_a(
                                                state,
                                                detail,
                                                saturated,
                                                dmin_pair,
                                                last_symbol,
                                                level,
                                                departed,
                                                d,
                                                &c,
                                            ),
                                            level,
                                            departed,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        for v in [0, 1, 3, 7, 0xff, u32::MAX] {
            out.push((set_state(0, v), 0, false));
            out.push((set_detail(0, v), 0, false));
            out.push((set_dmin_pair(0, v), 0, false));
            out.push((set_last_symbol(0, v), 0, false));
            out.push((set_last_symbol(set_dmin_pair(0, v), v), 0, false));
            out.push((set_I_max(0, v), v & 0x1f, false));
        }
        out.push((set_saturated(0, true), 0, false));
        out.push((set_departed(0, true), 0, true));
        out.push((set_departed(set_departed(0, true), false), 0, false));
        out.push((set_departed(set_I_max(0, 31), true), 31, true));
        for d in D_MINS {
            out.push((set_d_min(0, d, &c), 0, false));
            out.push((set_d_min_release(0, d, &c), 0, false));
        }
        for d in [f32::NAN, -1.0, -0.0, f32::NEG_INFINITY] {
            out.push((set_d_min_release(0, d, &c), 0, false));
        }
        out.push((set_d_min_unset(0), 0, false));
        out
    }

    /// Bits 10–14 hold exactly the requested `I_max` level and bit 15 exactly the requested departed value:
    /// `(w >> 10) & 0x3f` is `level | departed << 5`, so no other field spills into either.
    fn check_reserved_zero(words: &[(u32, u32, bool)]) {
        for &(w, level, departed) in words {
            assert_eq!(
            (w >> 10) & 0x3f,
            level | u32::from(departed) << 5,
            "descriptor bits 10–14 differ from I_max {level}, or bit 15 differs from departed {departed}: \
             {w:#034b}"
        );
        }
    }

    #[test]
    fn payload_sizes_descriptor_bits_10_to_15_never_written() {
        let words = packed_a_words();
        println!("{} packed_a words checked", words.len());
        check_reserved_zero(&words);
    }

    negative_control!(
        payload_sizes_descriptor_bits_10_to_15_never_written,
        "a packer that spills into bit 14, the span's last, must fail the bits check",
        expected = "descriptor bits 10–14 differ from I_max 0",
        check_reserved_zero(
            &packed_a_words()
                .into_iter()
                .map(|(w, l, d)| (w | 1 << 14, l, d))
                .collect::<Vec<_>>()
        )
    );

    negative_control!(
        payload_sizes_descriptor_bit_10,
        "a packer that spills into bit 10, the span's first, must fail the bits check",
        expected = "descriptor bits 10–14 differ from I_max 0",
        check_reserved_zero(&[(
            pack_packed_a(1, 2, true, 3, 3, 0, true, 1.0, &DminCounters::new()) | 1 << 10,
            0,
            true
        )])
    );

    negative_control!(
        payload_sizes_descriptor_bit_15_departed_false,
        "a packer that spills into bit 15 on a departed-false word must fail the bits check",
        expected = "bit 15 differs from departed false",
        check_reserved_zero(&[(
            pack_packed_a(1, 2, true, 3, 3, 0, false, 1.0, &DminCounters::new()) | 1 << 15,
            0,
            false
        )])
    );

    negative_control!(
        payload_sizes_descriptor_bit_15_departed_true,
        "a packer that drops bit 15 on a departed word must fail the bits check",
        expected = "bit 15 differs from departed true",
        check_reserved_zero(&[(
            pack_packed_a(1, 2, true, 3, 3, 0, true, 1.0, &DminCounters::new()) & !(1 << 15),
            0,
            true
        )])
    );

    negative_control!(
        payload_sizes_descriptor_i_max_dropped,
        "a packer that drops `I_max` must fail the bits check",
        expected = "descriptor bits 10–14 differ from I_max 17",
        check_reserved_zero(&[(
            pack_packed_a(1, 2, true, 3, 3, 17, true, 1.0, &DminCounters::new()) & !(0x1f << 10),
            17,
            true
        )])
    );

    // ---------------------------------------------------------------------------------------------------------------
    // Payload §3's `.w` bit map: `length` in `.w` bits 25–31, 0…76 valid, 127 the truncation sentinel, and
    // `fgw_retained_prefix_length = select(length_raw, 76, truncated)`. The capacity is 1 + ⌊(121 − 2)/log₂3⌋.

    /// A small xorshift, so the payload bits vary without a dev-dependency.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn u32(&mut self) -> u32 {
            (self.next() >> 32) as u32
        }
    }

    type Reader = fn([u32; 4]) -> (u32, bool, u32);

    fn read(w: [u32; 4]) -> (u32, bool, u32) {
        (
            fgw_length_raw(w),
            fgw_truncated(w),
            fgw_retained_prefix_length(w),
        )
    }

    /// For every 7-bit `length` and payload bits of zero, all ones and random, the accessors read payload §3's values.
    fn check_fgw(read: Reader) {
        let capacity = 1 + ((121.0 - 2.0) / 3f64.log2()).floor() as u32;
        assert_eq!(
            (FGW_CAPACITY, FGW_LENGTH_SENTINEL),
            (capacity, 127),
            "capacity 1 + ⌊119/log₂3⌋ and sentinel 127 (payload §3)"
        );
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for length in 0..128u32 {
            let mut payloads = vec![[0u32; 4], [u32::MAX, u32::MAX, u32::MAX, 0x01ff_ffff]];
            for _ in 0..16 {
                payloads.push([rng.u32(), rng.u32(), rng.u32(), rng.u32() & 0x01ff_ffff]);
            }
            let expected = (
                length,
                length == 127,
                if length == 127 { 76 } else { length },
            );
            for p in payloads {
                let w = [p[0], p[1], p[2], length << 25 | p[3]];
                assert_eq!(
                    read(w),
                    expected,
                    "length {length} over payload {p:08x?} reads (length_raw, truncated, prefix)"
                );
            }
        }
    }

    #[test]
    fn fgw_accessors_every_length_over_any_payload() {
        check_fgw(read);
    }

    negative_control!(
        fgw_accessors_every_length_over_any_payload,
        "a length read from bits 24–30 of .w must fail the accessor check",
        expected = "reads (length_raw, truncated, prefix)",
        check_fgw(|w| read([w[0], w[1], w[2], w[3] << 1]))
    );

    negative_control!(
        fgw_accessors_sentinel_as_count,
        "a retained prefix that exposes 127 as a crossing count must fail the accessor check",
        expected = "length 127 over payload",
        check_fgw(|w| {
            let (raw, t, _) = read(w);
            (raw, t, raw)
        })
    );

    // ---------------------------------------------------------------------------------------------------------------
    // Payload §3's frozen continuation table, from its letter table (prev → digits 0, 1, 2; the excluded inverse).

    /// Symbol codes `a = 0, A = 1, b = 2, B = 3` (payload §3).
    fn code(c: char) -> u32 {
        match c {
            'a' => 0,
            'A' => 1,
            'b' => 2,
            'B' => 3,
            _ => unreachable!("{c}"),
        }
    }

    /// Payload §3's table rows: `(prev, [digit 0, digit 1, digit 2], excluded)`.
    const LETTER_TABLE: [(char, [char; 3], char); 4] = [
        ('a', ['a', 'b', 'B'], 'A'),
        ('A', ['A', 'B', 'b'], 'a'),
        ('b', ['b', 'a', 'A'], 'B'),
        ('B', ['B', 'A', 'a'], 'b'),
    ];

    /// The tables a check reads: `(inverse, cont_symbol, predecessor_symbol, continuation_index)` as functions.
    #[derive(Clone, Copy)]
    struct Tables {
        inverse: fn(u32) -> u32,
        cont: fn(u32, u32) -> u32,
        pred: fn(u32, u32) -> u32,
        index: fn(u32, u32) -> u32,
    }

    /// The four tables as arrays: `(INVERSE, CONT_SYMBOL, PREDECESSOR_SYMBOL, CONTINUATION_INDEX)`.
    type Arrays = ([u32; 4], [[u32; 4]; 3], [[u32; 4]; 3], [[u32; 4]; 4]);

    const GENERATED: Tables = Tables {
        inverse,
        cont: continuation_symbol,
        pred: predecessor_symbol,
        index: continuation_index,
    };

    /// Every cell of the four tables equals payload §3's letter table, with `continuation_index` its inversion and 3 in
    /// the four `next = inverse(prev)` cells; and the arrays equal the functions.
    fn check_against_letter_table(t: Tables, arrays: Arrays) {
        for (prev, digits, excluded) in LETTER_TABLE {
            let p = code(prev);
            assert_eq!((t.inverse)(p), code(excluded), "inverse({prev})");
            for (e, next) in digits.iter().enumerate() {
                let n = code(*next);
                assert_eq!((t.cont)(p, e as u32), n, "cont_symbol[{e}][{prev}]");
                assert_eq!((t.pred)(n, e as u32), p, "predecessor_symbol[{e}][{next}]");
                assert_eq!(
                    (t.index)(p, n),
                    e as u32,
                    "continuation_index[{prev}][{next}]"
                );
            }
            assert_eq!(
                (t.index)(p, code(excluded)),
                3,
                "continuation_index[{prev}][{excluded}] holds 3, the inverse cell"
            );
        }
        let (inv, cont, pred, index) = arrays;
        for s in 0..4u32 {
            assert_eq!(inv[s as usize], (t.inverse)(s), "INVERSE[{s}]");
            for e in 0..3u32 {
                assert_eq!(
                    cont[e as usize][s as usize],
                    (t.cont)(s, e),
                    "CONT_SYMBOL[{e}][{s}]"
                );
                assert_eq!(
                    pred[e as usize][s as usize],
                    (t.pred)(s, e),
                    "PREDECESSOR_SYMBOL[{e}][{s}]"
                );
            }
            for n in 0..4u32 {
                assert_eq!(
                    index[s as usize][n as usize],
                    (t.index)(s, n),
                    "CONTINUATION_INDEX[{s}][{n}]"
                );
            }
        }
    }

    #[test]
    fn continuation_table_rust_equals_payload_section_3_letter_table() {
        check_against_letter_table(
            GENERATED,
            (INVERSE, CONT_SYMBOL, PREDECESSOR_SYMBOL, CONTINUATION_INDEX),
        );
    }

    negative_control!(
    continuation_table_rust_equals_payload_section_3_letter_table,
    "continuation_index reading 0 in the inverse cells, not's 3, must fail the letter-table check",
    expected = "holds 3, the inverse cell",
    check_against_letter_table(
        Tables {
            index: |p, n| if n == inverse(p) { 0 } else { continuation_index(p, n) },
            ..GENERATED
        },
        (INVERSE, CONT_SYMBOL, PREDECESSOR_SYMBOL, CONTINUATION_INDEX),
    )
);

    negative_control!(
        continuation_table_array_differs_from_function,
        "a CONTINUATION_INDEX array that differs from the function in one cell must fail",
        expected = "CONTINUATION_INDEX[2][3]",
        check_against_letter_table(
            GENERATED,
            (INVERSE, CONT_SYMBOL, PREDECESSOR_SYMBOL, {
                let mut i = CONTINUATION_INDEX;
                i[2][3] = 2;
                i
            })
        )
    );

    /// The continuation table's properties, from the statement: each digit's map is a permutation that never gives
    /// `inverse(prev)`, the three digits cover the three legal continuations, each map is an involution so
    /// `predecessor_symbol == cont_symbol`, and `inverse` is itself an involution with no fixed point.
    fn check_properties(t: Tables) {
        for s in 0..4u32 {
            assert_ne!((t.inverse)(s), s, "inverse({s}) is not {s}");
            assert_eq!(
                (t.inverse)((t.inverse)(s)),
                s,
                "inverse is an involution at {s}"
            );
        }
        for e in 0..3u32 {
            let mut image = [
                (t.cont)(0, e),
                (t.cont)(1, e),
                (t.cont)(2, e),
                (t.cont)(3, e),
            ];
            image.sort();
            assert_eq!(image, [0, 1, 2, 3], "digit {e}'s map is a permutation");
            for s in 0..4u32 {
                assert_eq!(
                    (t.cont)((t.cont)(s, e), e),
                    s,
                    "digit {e}'s map is an involution at {s}"
                );
                assert_eq!(
                    (t.pred)(s, e),
                    (t.cont)(s, e),
                    "predecessor_symbol == cont_symbol at [{e}][{s}]"
                );
            }
        }
        for prev in 0..4u32 {
            let mut legal: Vec<u32> = (0..3).map(|e| (t.cont)(prev, e)).collect();
            legal.sort();
            let mut want: Vec<u32> = (0..4).filter(|&s| s != (t.inverse)(prev)).collect();
            want.sort();
            assert_eq!(
                legal, want,
                "the three digits of {prev} cover its three legal continuations"
            );
        }
    }

    #[test]
    fn continuation_table_rust_properties() {
        check_properties(GENERATED);
    }

    negative_control!(
    continuation_table_rust_properties,
    "a digit-2 map that sends every symbol to its inverse (still an involutive permutation) must fail the property check",
    expected = "cover its three legal continuations",
    check_properties(Tables {
        cont: |p, e| if e == 2 { INVERSE_LETTERS[p as usize] } else { continuation_symbol(p, e) },
        pred: |n, e| if e == 2 { INVERSE_LETTERS[n as usize] } else { predecessor_symbol(n, e) },
        ..GENERATED
    })
);

    // ---------------------------------------------------------------------------------------------------------------
    // End to end: payload §3's append (push, pop, truncate at the cap) and decode, over the generated tables and the
    // `.w` layout, recover the freely-reduced word a reference list keeps; `W` never exceeds 121 bits.

    /// The word as payload §3 holds it: `W` over x, y, z (low 96 bits) and `.w[0:24]`, `length` in `.w[25:31]`.
    fn to_vec4(w: u128, length_raw: u32) -> [u32; 4] {
        assert!(w < 1u128 << 121, "W exceeds the 121-bit payload: {w:#x}");
        [
            w as u32,
            (w >> 32) as u32,
            (w >> 64) as u32,
            ((w >> 96) as u32 & 0x01ff_ffff) | length_raw << 25,
        ]
    }

    /// The generator's state across appends: `W`, `prev` and `length_raw`.
    struct Word {
        w: u128,
        prev: u32,
        length_raw: u32,
    }

    /// Payload §3's append, verbatim.
    fn append(word: &mut Word, s: u32, t: Tables) {
        if word.length_raw == 127 {
        } else if word.length_raw == 0 {
            word.w = s as u128;
            word.prev = s;
            word.length_raw = 1;
        } else if s == (t.inverse)(word.prev) {
            if word.length_raw == 1 {
                word.w = 0;
                word.prev = 4;
                word.length_raw = 0;
            } else {
                let e_last = (word.w % 3) as u32;
                word.w /= 3;
                word.prev = (t.pred)(word.prev, e_last);
                word.length_raw -= 1;
            }
        } else if word.length_raw == 76 {
            word.length_raw = 127;
        } else {
            let e = (t.index)(word.prev, s);
            assert!(
                e < 3,
                "continuation_index({}, {s}) is no digit: {e}",
                word.prev
            );
            word.w = 3 * word.w + e as u128;
            word.prev = s;
            word.length_raw += 1;
        }
    }

    /// Payload §3's decode: pop `length − 1` base-3 digits, the residue is `d₀`, replay forward.
    fn decode(v: [u32; 4], t: Tables) -> Vec<u32> {
        let length = fgw_retained_prefix_length(v);
        if length == 0 {
            return vec![];
        }
        let mut w = v[0] as u128
            | (v[1] as u128) << 32
            | (v[2] as u128) << 64
            | ((v[3] & 0x01ff_ffff) as u128) << 96;
        let mut digits = Vec::new();
        for _ in 0..length - 1 {
            digits.push((w % 3) as u32);
            w /= 3;
        }
        let mut s = w as u32;
        let mut out = vec![s];
        for &e in digits.iter().rev() {
            s = (t.cont)(s, e);
            out.push(s);
        }
        out
    }

    /// Random crossing streams, biased to cancel so pops and pop-to-empty occur, and long enough to reach the cap: the
    /// decoded word equals the freely-reduced reference until truncation, `prev` is its last symbol, and after the cap the
    /// word is truncated with its 76-symbol prefix kept.
    fn check_round_trip(t: Tables) {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        let (mut pops, mut truncations, mut empties) = (0, 0, 0);
        for stream in 0..400 {
            let mut word = Word {
                w: 0,
                prev: 4,
                length_raw: 0,
            };
            let mut reference: Vec<u32> = Vec::new();
            let mut truncated_prefix: Option<Vec<u32>> = None;
            let steps = if stream % 4 == 0 { 400 } else { 60 };
            for _ in 0..steps {
                let r = rng.next();
                let s = match (reference.last(), r % 5) {
                    (Some(&p), 0 | 1) if stream % 2 == 1 => INVERSE_LETTERS[p as usize],
                    _ => ((r >> 8) % 4) as u32,
                };
                if truncated_prefix.is_none() {
                    let reduces = reference
                        .last()
                        .is_some_and(|&p| INVERSE_LETTERS[p as usize] == s);
                    if reduces {
                        reference.pop();
                        pops += 1;
                        if reference.is_empty() {
                            empties += 1;
                        }
                    } else if reference.len() == 76 {
                        truncated_prefix = Some(reference.clone());
                        truncations += 1;
                    } else {
                        reference.push(s);
                    }
                }
                append(&mut word, s, t);
                let v = to_vec4(word.w, word.length_raw);
                match &truncated_prefix {
                    None => {
                        assert_eq!(
                            fgw_length_raw(v),
                            reference.len() as u32,
                            "length after append"
                        );
                        assert!(!fgw_truncated(v), "truncated before the cap");
                        assert_eq!(
                            decode(v, t),
                            reference,
                            "the decoded word is the freely-reduced word"
                        );
                        if let Some(&last) = reference.last() {
                            assert_eq!(
                                word.prev, last,
                                "prev after a pop is the reduced word's last symbol"
                            );
                        }
                    }
                    Some(prefix) => {
                        assert!(fgw_truncated(v), "a push at 76 symbols truncates");
                        assert_eq!(
                            fgw_retained_prefix_length(v),
                            76,
                            "the retained prefix is 76"
                        );
                        assert_eq!(
                            &decode(v, t),
                            prefix,
                            "the truncated word keeps its 76-symbol prefix"
                        );
                    }
                }
            }
        }
        println!("round trip: {pops} pops, {empties} to empty, {truncations} truncations");
        assert!(
            pops > 1000 && empties > 10 && truncations > 10,
            "the streams reach pops, pop-to-empty and the cap"
        );
    }

    /// `inverse` for the reference, from payload §3's letter table's excluded column, independent of the generated one.
    const INVERSE_LETTERS: [u32; 4] = [1, 0, 3, 2];

    #[test]
    fn continuation_table_rust_word_round_trip() {
        check_round_trip(GENERATED);
    }

    negative_control!(
    continuation_table_rust_word_round_trip,
    "a predecessor table that is not cont_symbol's inverse (digits 1 and 2 swapped) must fail the round trip",
    expected = "prev after a pop is the reduced word's last symbol",
    check_round_trip(Tables {
        pred: |n, e| predecessor_symbol(n, [0, 2, 1][e as usize]),
        ..GENERATED
    })
);
}

/// The payload's total table functions, written from payload §3 ("The table functions are total"), not from the
/// implementation: symbol inputs are `debug_assert!`-ed < 4, then masked `& 3`; `continuation_index` returns 3 only
/// in its four inverse cells; the digit is `debug_assert!`-ed < 3, then clamped `min(d, 2)`. The tables below are
/// transcribed from payload §3's frozen arrays. The release half runs under `cargo test --release`; the debug half
/// under `cargo test`. Each check takes its functions as arguments, so each negative control substitutes a function
/// that breaks one rule, and goes red in either build.
mod total_table_functions {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use kernel::payload::{continuation_index, continuation_symbol, inverse, predecessor_symbol};
    use validation::negative_control;

    /// Payload §3: `inverse = [1,0,3,2]`.
    const INV: [u32; 4] = [1, 0, 3, 2];
    /// Payload §3: `cont_symbol[digit][prev]`; each row an involution, so `predecessor_symbol[e] == cont_symbol[e]`.
    const CONT: [[u32; 4]; 3] = [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]];
    /// Payload §3: `continuation_index[prev][next]`, 3 in the four cells where `next = inverse(prev)`.
    const CI: [[u32; 4]; 4] = [[0, 3, 1, 2], [3, 0, 2, 1], [1, 2, 0, 3], [2, 1, 3, 0]];

    /// The four table functions, so a control can substitute one.
    #[derive(Clone, Copy)]
    struct Fns {
        inverse: fn(u32) -> u32,
        continuation_symbol: fn(u32, u32) -> u32,
        predecessor_symbol: fn(u32, u32) -> u32,
        continuation_index: fn(u32, u32) -> u32,
    }

    const GEN: Fns = Fns {
        inverse,
        continuation_symbol,
        predecessor_symbol,
        continuation_index,
    };

    /// Symbol inputs: every code, the first values past 3 (each residue mod 4), powers of two past the table, and the
    /// top of u32.
    fn symbols() -> Vec<u32> {
        let mut v: Vec<u32> = (0..64).collect();
        v.extend([
            255,
            256,
            257,
            1 << 16,
            (1 << 16) + 3,
            1 << 31,
            (1 << 31) + 1,
            u32::MAX - 2,
            u32::MAX - 1,
            u32::MAX,
        ]);
        v
    }

    /// Digit inputs: the three digits, the first values past 2, and the top of u32.
    fn digits() -> Vec<u32> {
        let mut v: Vec<u32> = (0..16).collect();
        v.extend([255, 256, 1 << 31, u32::MAX - 1, u32::MAX]);
        v
    }

    /// The release-build reading: every function reads its table at each symbol `& 3` and each digit
    /// `min(d, 2)`, over in-range and out-of-range inputs alike, so no out-of-range value exists; `continuation_index`
    /// returns 3 exactly in its inverse cells.
    fn check_release(f: Fns) {
        for s in symbols() {
            let m = (s & 3) as usize;
            assert_eq!(
                (f.inverse)(s),
                INV[m],
                "release: inverse({s}) is not the cell at {s} & 3"
            );
            for d in digits() {
                let row = d.min(2) as usize;
                assert_eq!(
                (f.continuation_symbol)(s, d),
                CONT[row][m],
                "release: continuation_symbol({s}, {d}) is not cont_symbol[min({d}, 2)][{s} & 3]"
            );
                assert_eq!(
                (f.predecessor_symbol)(s, d),
                CONT[row][m],
                "release: predecessor_symbol({s}, {d}) is not cont_symbol[min({d}, 2)][{s} & 3]"
            );
            }
            for t in symbols() {
                let n = (t & 3) as usize;
                let got = (f.continuation_index)(s, t);
                assert_eq!(
                    got, CI[m][n],
                    "release: continuation_index({s}, {t}) is not the cell at ({s} & 3, {t} & 3)"
                );
                assert_eq!(
                got == 3,
                n as u32 == INV[m],
                "release: continuation_index({s}, {t}) returns 3 outside the inverse cells, or not in one"
            );
            }
        }
    }

    /// True when `call` panics.
    fn panics(call: impl FnOnce() -> u32) -> bool {
        catch_unwind(AssertUnwindSafe(call)).is_err()
    }

    /// The debug-build reading: every in-range call returns the frozen cell without panicking; a symbol
    /// input ≥ 4, or a digit ≥ 3, fails a `debug_assert!`. The boundaries 3/4 and 2/3 are both probed.
    fn check_debug(f: Fns) {
        let syms_out = [4, 5, 6, 7, 8, 255, 1 << 31, u32::MAX];
        let digs_out = [3, 4, 5, 255, u32::MAX];
        for s in 0..4u32 {
            let m = s as usize;
            assert!(
                !panics(|| (f.inverse)(s)) && (f.inverse)(s) == INV[m],
                "debug: inverse({s}) in range does not return its cell"
            );
            for d in 0..3u32 {
                for (name, g) in [
                    ("continuation_symbol", f.continuation_symbol),
                    ("predecessor_symbol", f.predecessor_symbol),
                ] {
                    assert!(
                        !panics(|| g(s, d)) && g(s, d) == CONT[d as usize][m],
                        "debug: {name}({s}, {d}) in range does not return its cell"
                    );
                }
            }
            for t in 0..4u32 {
                assert!(
                    !panics(|| (f.continuation_index)(s, t))
                        && (f.continuation_index)(s, t) == CI[m][t as usize],
                    "debug: continuation_index({s}, {t}) in range does not return its cell"
                );
            }
        }
        for big in syms_out {
            assert!(
                panics(|| (f.inverse)(big)),
                "debug: inverse({big}) did not fail a debug_assert!"
            );
            for d in 0..3u32 {
                for (name, g) in [
                    ("continuation_symbol", f.continuation_symbol),
                    ("predecessor_symbol", f.predecessor_symbol),
                ] {
                    assert!(
                        panics(|| g(big, d)),
                        "debug: {name}({big}, {d}) did not fail a debug_assert!"
                    );
                }
            }
            for s in 0..4u32 {
                assert!(
                    panics(|| (f.continuation_index)(big, s)),
                    "debug: continuation_index({big}, {s}) did not fail a debug_assert!"
                );
                assert!(
                    panics(|| (f.continuation_index)(s, big)),
                    "debug: continuation_index({s}, {big}) did not fail a debug_assert!"
                );
            }
        }
        for d in digs_out {
            for s in 0..4u32 {
                for (name, g) in [
                    ("continuation_symbol", f.continuation_symbol),
                    ("predecessor_symbol", f.predecessor_symbol),
                ] {
                    assert!(
                        panics(|| g(s, d)),
                        "debug: {name}({s}, {d}) did not fail a debug_assert!"
                    );
                }
            }
        }
    }

    #[test]
    fn continuation_table_out_of_range_release_masks_and_clamps() {
        if cfg!(debug_assertions) {
            println!("debug build: the release reading runs under `cargo test --release`");
            return;
        }
        println!("release build: checking & 3 and min(d, 2)");
        check_release(GEN);
    }

    #[test]
    fn continuation_table_out_of_range_debug_asserts() {
        if !cfg!(debug_assertions) {
            println!("release build: the debug_assert! reading runs under `cargo test`");
            return;
        }
        println!("debug build: checking each debug_assert! and its boundary");
        check_debug(GEN);
    }

    /// The release reading, written from payload §3 without assertions: the base the release controls break one function
    /// of, so each control fails in either build.
    #[cfg(feature = "controls")]
    const RELEASE_REF: Fns = Fns {
        inverse: |s| INV[(s & 3) as usize],
        continuation_symbol: |p, d| CONT[d.min(2) as usize][(p & 3) as usize],
        predecessor_symbol: |n, d| CONT[d.min(2) as usize][(n & 3) as usize],
        continuation_index: |p, s| CI[(p & 3) as usize][(s & 3) as usize],
    };

    /// The debug reading with `assert!`, which holds in either build: the base the debug controls break one
    /// function of.
    #[cfg(feature = "controls")]
    const DEBUG_REF: Fns = Fns {
        inverse: |s| {
            assert!(s < 4);
            INV[s as usize]
        },
        continuation_symbol: |p, d| {
            assert!(p < 4 && d < 3);
            CONT[d as usize][p as usize]
        },
        predecessor_symbol: |n, d| {
            assert!(n < 4 && d < 3);
            CONT[d as usize][n as usize]
        },
        continuation_index: |p, s| {
            assert!(p < 4 && s < 4);
            CI[p as usize][s as usize]
        },
    };

    /// A wrong release reading: 3 for an out-of-range symbol, where the table functions mask it `& 3`.
    #[cfg(feature = "controls")]
    fn ci_returns_3_out_of_range(p: u32, s: u32) -> u32 {
        if p < 4 && s < 4 {
            CI[p as usize][s as usize]
        } else {
            3
        }
    }

    negative_control!(
    continuation_table_out_of_range_release_masks_and_clamps,
    "continuation_index returning 3 for an out-of-range symbol ('s replaced reading) must fail the release check",
    expected = "release: continuation_index(0, 4) is not the cell at",
    check_release(Fns {
        continuation_index: ci_returns_3_out_of_range,
        ..RELEASE_REF
    })
);

    /// A digit read as `d & 3`, not `min(d, 2)`: digit 3, which has no row, reads `prev` unchanged.
    #[cfg(feature = "controls")]
    fn cs_masks_digit(prev: u32, d: u32) -> u32 {
        let d = d & 3;
        if d < 3 {
            CONT[d as usize][(prev & 3) as usize]
        } else {
            prev & 3
        }
    }

    negative_control!(
    continuation_table_release_digit_clamp,
    "continuation_symbol masking its digit `& 3`, not clamping it `min(d, 2)`, must fail the release check",
    expected = "release: continuation_symbol(0, 3) is not cont_symbol[min(3, 2)]",
    check_release(Fns {
        continuation_symbol: cs_masks_digit,
        ..RELEASE_REF
    })
);

    /// A predecessor table that clamps its symbol to 3 rather than masking it.
    #[cfg(feature = "controls")]
    fn ps_clamps_symbol(next: u32, d: u32) -> u32 {
        CONT[d.min(2) as usize][next.min(3) as usize]
    }

    negative_control!(
    continuation_table_release_symbol_mask,
    "predecessor_symbol clamping its symbol to 3, not masking it `& 3`, must fail the release check",
    expected = "release: predecessor_symbol(4, 0) is not cont_symbol",
    check_release(Fns {
        predecessor_symbol: ps_clamps_symbol,
        ..RELEASE_REF
    })
);

    /// `inverse` masking silently, without the debug assertion.
    #[cfg(feature = "controls")]
    fn inverse_without_assert(s: u32) -> u32 {
        INV[(s & 3) as usize]
    }

    negative_control!(
        continuation_table_out_of_range_debug_asserts,
        "inverse masking an out-of-range symbol without a debug_assert! must fail the debug check",
        expected = "debug: inverse(4) did not fail a debug_assert!",
        check_debug(Fns {
            inverse: inverse_without_assert,
            ..DEBUG_REF
        })
    );

    /// A digit assertion off by one: `d < 4`, so digit 3 passes it.
    #[cfg(feature = "controls")]
    fn cs_digit_assert_off_by_one(prev: u32, d: u32) -> u32 {
        assert!(prev < 4 && d < 4);
        CONT[d.min(2) as usize][prev as usize]
    }

    negative_control!(
    continuation_table_debug_digit_boundary,
    "continuation_symbol asserting its digit < 4, not < 3, must fail the debug check at digit 3",
    expected = "debug: continuation_symbol(0, 3) did not fail a debug_assert!",
    check_debug(Fns {
        continuation_symbol: cs_digit_assert_off_by_one,
        ..DEBUG_REF
    })
);

    /// A symbol assertion that refuses the in-range code 3.
    #[cfg(feature = "controls")]
    fn ci_refuses_3(p: u32, s: u32) -> u32 {
        assert!(p < 3 && s < 4);
        CI[p as usize][s as usize]
    }

    negative_control!(
        continuation_table_debug_in_range_untouched,
        "continuation_index refusing the in-range code 3 must fail the debug check",
        expected = "debug: continuation_index(3, 0) in range does not return its cell",
        check_debug(Fns {
            continuation_index: ci_refuses_3,
            ..DEBUG_REF
        })
    );
}
