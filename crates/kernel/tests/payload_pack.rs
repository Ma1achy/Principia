//! The generated pack/unpack/insert accessors against dd_simstate_payload §1, §2 and §6: the descriptor's bit ranges,
//! the packed words' raw bits, the state codes, the reserved bits, `roundtrip_ctl` over every bit (pitfalls §9), the
//! binary16 conversion, and `d_min`'s unset value and subnormal floor.

use kernel::payload::roundtrip::{roundtrip_ctl, PackedA};
use kernel::payload::*;
use validation::negative_control;

// The `d_min` packer counts into the caller's frame pair. The tests that don't read the counts pass
// each pack a fresh pair, as a caller starting a frame does, through these two.

/// [`set_d_min`] into a fresh frame pair.
fn set_d_min_frame(w: u32, v: f32) -> u32 {
    set_d_min(w, v, &DminCounters::new())
}

/// [`pack_packed_a`] into a fresh frame pair, `I_max`'s level 0 and the departed bit clear (bits 10–15; their own
/// tests set them).
fn pack_a(
    state: u32,
    detail: u32,
    saturated: bool,
    dmin_pair: u32,
    last_symbol: u32,
    d_min: f32,
) -> u32 {
    pack_packed_a(
        state,
        detail,
        saturated,
        dmin_pair,
        last_symbol,
        0,
        false,
        d_min,
        &DminCounters::new(),
    )
}

// ---------------------------------------------------------------------------------------------------------------
// The `sd_*` accessors, over payload §2's table.

/// Payload §2's descriptor table: `(field, first bit, width)`.
const TABLE: [(&str, u32, u32); 5] = [
    ("state", 0, 3),
    ("detail", 3, 2),
    ("saturated", 5, 1),
    ("dmin_pair", 6, 2),
    ("last_symbol", 8, 2),
];

/// The accessor of `field`, as a u32.
fn accessor(field: &str) -> fn(u32) -> u32 {
    match field {
        "state" => sd_state,
        "detail" => sd_detail,
        "saturated" => |w| u32::from(sd_saturated(w)),
        "dmin_pair" => sd_dmin_pair,
        "last_symbol" => sd_last_symbol,
        _ => panic!("no accessor for `{field}`"),
    }
}

/// Each accessor, over a word with only bit `b` set, for every `b` of the 32, reads that bit where `table` puts it in
/// its field and nothing elsewhere: so it reads exactly its bits, and bits 10–31 decode as zero in every `sd_*`.
fn check_extract(table: &[(&str, u32, u32)]) {
    for &(field, offset, width) in table {
        for b in 0..32 {
            let expected = if (offset..offset + width).contains(&b) {
                1 << (b - offset)
            } else {
                0
            };
            assert_eq!(
                accessor(field)(1 << b),
                expected,
                "sd_{field} on a word with only bit {b} set"
            );
        }
    }
}

#[test]
fn sd_accessors_extract_exactly_their_bits() {
    check_extract(&TABLE);
}

negative_control!(
    sd_accessors_extract_exactly_their_bits,
    "`detail` read as bits 3–5 overlaps `saturated`, so the extract check must fail",
    expected = "sd_detail on a word with only bit 5 set",
    check_extract(&[("detail", 3, 3)])
);

/// `repack` returns every descriptor of bits 0–9 unchanged (with `d_min` = 1.0 in bits 16–31, a valid stored value).
fn check_all_1024(repack: impl Fn(u32) -> u32) {
    let one = 0x3c00 << 16;
    for low in 0..1024u32 {
        let w = one | low;
        assert_eq!(
            repack(w),
            w,
            "descriptor {low:#05x} does not round-trip through pack/unpack"
        );
    }
}

#[test]
fn sd_accessors_round_trip_all_1024_descriptors() {
    check_all_1024(|w| PackedA::unpack(w).pack(&DminCounters::new()));
}

negative_control!(
    sd_accessors_round_trip_all_1024_descriptors,
    "a repack that drops `last_symbol` loses bits 8–9, so the round trip must fail",
    expected = "descriptor 0x100 does not round-trip",
    check_all_1024(|w| set_last_symbol(PackedA::unpack(w).pack(&DminCounters::new()), 0))
);

// ---------------------------------------------------------------------------------------------------------------
// The packed words' bit diagrams (payload §2).

/// Each `(word, packed, expected)` packs to the expected raw bits.
fn check_raw(cases: &[(&str, u32, u32)]) {
    for &(word, packed, expected) in cases {
        assert_eq!(packed, expected, "`{word}` raw bits: {packed:#010x}");
    }
}

/// Payload §2's diagrams at known values: `packed_a` = d_min 1.0 (f16 0x3c00) | state 2, detail 1, saturated,
/// dmin_pair 2, last_symbol 3 (2 + 8 + 32 + 128 + 768 = 0x3aa); `packed_b` = dLz_max 2.0 | dE_max 0.5 in the `log16`
/// form (payload §2): 2.0's f32 bits `0x4000_0000 >> 15 = 0x8000`, less the base `0x1F00`, plus 1, is `0x6101`, and
/// 0.5's `0x7E00` gives `0x5F01`; `times` = t_dmin_step 0xabcd | t_end_step 0x1234.
fn known() -> [(&'static str, u32, u32); 3] {
    [
        ("packed_a", pack_a(2, 1, true, 2, 3, 1.0), 0x3c00_03aa),
        ("packed_b", pack_packed_b(0.5, 2.0), 0x6101_5f01),
        ("times", pack_times(0x1234, 0xabcd), 0xabcd_1234),
    ]
}

#[test]
fn packed_words_pack_to_payload_section_2_bits() {
    check_raw(&known());
    let [(_, a, _), (_, b, _), (_, t, _)] = known();
    assert_eq!(pa_d_min(a), 1.0, "pa_d_min");
    assert_eq!(pa_d_min(a), unpack2x16float(a)[1], "d_min is .y");
    assert_eq!(
        (pb_dE_max(b), pb_dLz_max(b)),
        (0.5, 2.0),
        "pb_dE_max, pb_dLz_max"
    );
    assert_eq!(
        u32::from(f32_to_log16(0.5)) | u32::from(f32_to_log16(2.0)) << 16,
        b,
        "packed_b is two log16 halves (R-632; pack2x16float before)"
    );
    assert_eq!(
        (tm_t_end_step(t), tm_t_dmin_step(t)),
        (0x1234, 0xabcd),
        "tm_t_end_step, tm_t_dmin_step"
    );
}

negative_control!(
    packed_words_pack_to_payload_section_2_bits,
    "`times` with its halves swapped is not payload §2's diagram, so the raw check must fail",
    expected = "`times` raw bits",
    check_raw(&[("times", pack_times(0xabcd, 0x1234), 0xabcd_1234)])
);

// ---------------------------------------------------------------------------------------------------------------
// The state codes and their predicates (payload §2, §6).

/// `(code, resolved outcome, running, failed, finished)`: 0–2 resolved; 3 running; 4–5 failed; 6–7 reserved, decoded
/// as finished and untrusted.
const CODES: [(u32, bool, bool, bool, bool); 8] = [
    (0, true, false, false, true),
    (1, true, false, false, true),
    (2, true, false, false, true),
    (3, false, true, false, false),
    (4, false, false, true, true),
    (5, false, false, true, true),
    (6, false, false, true, true),
    (7, false, false, true, true),
];

/// Each code decodes, and its predicates are as `codes` says, with every other descriptor field set.
fn check_codes(codes: &[(u32, bool, bool, bool, bool)]) {
    for &(code, resolved, running, failed, finished) in codes {
        let w = pack_a(code, 3, true, 3, 3, 1.0);
        assert_eq!(sd_state(w), code, "state {code} decodes");
        let got = (
            sd_is_resolved_outcome(w),
            sd_is_running(w),
            sd_is_failed(w),
            sd_is_finished(w),
        );
        assert_eq!(
            got,
            (resolved, running, failed, finished),
            "state {code}: (resolved, running, failed, finished)"
        );
    }
}

#[test]
fn state_codes_decode_and_6_7_are_finished_and_untrusted() {
    check_codes(&CODES);
}

negative_control!(
    state_codes_decode_and_6_7_are_finished_and_untrusted,
    "reserved code 6 read as trusted breaks the forward-compatibility rule, so the check must fail",
    expected = "state 6: (resolved, running, failed, finished)",
    check_codes(&[(6, false, false, false, true)])
);

// ---------------------------------------------------------------------------------------------------------------
// `packed_a` has no reserved bits left: 10–14 are the Chazy latch `I_max`'s level and 15 the departed bit.

/// `packed_a` with every field at its maximum, `I_max`'s level 31 and the departed bit set.
fn full_a() -> u32 {
    pack_packed_a(7, 3, true, 3, 3, 31, true, 65504.0, &DminCounters::new())
}

/// Every field at its maximum packs bits 0–15 all set, `I_max` reads its level back from bits 10–14, and the ledger
/// declares no reserved span in `packed_a`.
fn check_descriptor_full(w: u32, reserved: &[(u32, u32)]) {
    assert!(
        reserved.is_empty(),
        "packed_a's reserved spans: {reserved:?}"
    );
    assert_eq!(
        extract(w, 0, 16),
        0xffff,
        "bits 0–15 at every field's maximum"
    );
    assert_eq!(sd_I_max(w), 31, "I_max's level read back");
    assert_eq!(extract(w, 10, 5), 31, "I_max in bits 10–14");
}

#[test]
fn descriptor_bits_are_all_spent_with_every_field_at_max() {
    check_descriptor_full(full_a(), &PACKED_A_RESERVED);
}

negative_control!(
    descriptor_bits_are_all_spent_with_every_field_at_max,
    "a packer that drops `I_max` leaves bits 10–14 clear, so the check must fail",
    expected = "bits 0–15 at every field's maximum",
    check_descriptor_full(full_a() & !(0x1f << 10), &PACKED_A_RESERVED)
);

// ---------------------------------------------------------------------------------------------------------------
// `roundtrip_ctl` fails on a contaminated value in any bit (pitfalls §9).

/// `ctl` passes on the clean word and fails on each of its 32 single-bit flips.
fn check_flips(ctl: fn(&PackedA, u32) -> bool, expected: &PackedA) {
    let w = expected.pack(&DminCounters::new());
    assert!(
        ctl(expected, w),
        "the ctl fails on the clean word {w:#010x}"
    );
    for b in 0..32 {
        assert!(
            !ctl(expected, w ^ 1 << b),
            "the ctl passed with bit {b} flipped in {w:#010x}"
        );
    }
}

/// The check pitfalls §9 records, over the unpacked fields it was written for (`I_max`'s level, added since, is not
/// among them): it cannot see a bit no field it compares reads.
fn fields_ctl(expected: &PackedA, observed: u32) -> bool {
    let (a, b) = (
        PackedA::unpack(expected.pack(&DminCounters::new())),
        PackedA::unpack(observed),
    );
    (
        a.state,
        a.detail,
        a.saturated,
        a.dmin_pair,
        a.last_symbol,
        a.departed,
        a.d_min.to_bits(),
    ) == (
        b.state,
        b.detail,
        b.saturated,
        b.dmin_pair,
        b.last_symbol,
        b.departed,
        b.d_min.to_bits(),
    )
}

/// The recorded check itself: `from_bits` masks to bits 2–4 before comparing.
fn from_bits_ctl(expected: &PackedA, observed: u32) -> bool {
    extract(expected.pack(&DminCounters::new()), 2, 3) == extract(observed, 2, 3)
}

fn sample() -> PackedA {
    PackedA {
        state: 1,
        detail: 0,
        saturated: false,
        dmin_pair: 2,
        last_symbol: 1,
        i_max: 0,
        departed: true,
        d_min: 0.25,
    }
}

#[test]
fn roundtrip_ctl_fails_on_every_flipped_bit() {
    check_flips(roundtrip_ctl, &sample());
}

negative_control!(
    roundtrip_ctl_fails_on_every_flipped_bit,
    "a field comparison that does not compare `I_max` cannot see its bits, so the flip check must fail on bit 10",
    expected = "the ctl passed with bit 10 flipped",
    check_flips(fields_ctl, &sample())
);

#[test]
fn roundtrip_ctl_property_every_flip_of_every_descriptor_fails() {
    let fields = (
        0u32..8,
        0u32..4,
        0u32..4,
        0u32..4,
        0u32..4,
        0u32..32,
        1u16..0x7c00,
    );
    validation::prop::run(&fields, |(state, detail, flags, pair, sym, i_max, h)| {
        let expected = PackedA {
            state,
            detail,
            saturated: flags & 1 == 1,
            dmin_pair: pair,
            last_symbol: sym,
            i_max,
            departed: flags & 2 == 2,
            d_min: f16_bits_to_f32(h),
        };
        check_flips(roundtrip_ctl, &expected);
        Ok(())
    });
}

negative_control!(
    roundtrip_ctl_property_every_flip_of_every_descriptor_fails,
    "the recorded from_bits check masks bits 0–1, so the flip check must fail on bit 0",
    expected = "the ctl passed with bit 0 flipped",
    check_flips(from_bits_ctl, &sample())
);

/// `ctl` fails on the contaminated values pitfalls §9 is about: a fork in bits 0–1, which `from_bits` masks off, and
/// one in bits 10–14, `I_max`'s level, which the recorded field comparison does not read.
fn check_contaminated(ctl: fn(&PackedA, u32) -> bool) {
    let clean = sample().pack(&DminCounters::new());
    for contaminated in [
        clean ^ 0b01,
        clean ^ 0b10,
        clean | 1 << 10,
        clean | 0x1f << 10,
    ] {
        assert!(
            !ctl(&sample(), contaminated),
            "the ctl passed on a contaminated value {contaminated:#010x}"
        );
    }
}

#[test]
fn roundtrip_ctl_fails_where_the_recorded_check_passed() {
    let clean = sample().pack(&DminCounters::new());
    assert!(
        from_bits_ctl(&sample(), clean ^ 0b01),
        "the recorded check passes on the fork in bit 0 (pitfalls §9)"
    );
    assert!(
        fields_ctl(&sample(), clean | 1 << 10),
        "a field comparison passes on a contamination of `I_max`'s bits"
    );
    check_contaminated(roundtrip_ctl);
}

negative_control!(
    roundtrip_ctl_fails_where_the_recorded_check_passed,
    "the recorded from_bits check passes on the bit-0 fork, so the contamination check must fail",
    expected = "the ctl passed on a contaminated value",
    check_contaminated(from_bits_ctl)
);

// ---------------------------------------------------------------------------------------------------------------
// f16 pairs through the `pack2x16float` / `unpack2x16float` equivalents.

/// Half an f16 ULP at `x`: 2⁻¹¹·|x| rounded down to a power of two for a normal, 2⁻²⁵ for a subnormal; so within
/// f16 epsilon (2⁻¹⁰) relative, or its subnormal step.
fn half_ulp(x: f32) -> f32 {
    let normal_min = f32::from_bits(0x3880_0000); // 2⁻¹⁴
    if x.abs() < normal_min {
        f32::from_bits(0x3300_0000) // 2⁻²⁵
    } else {
        f32::from_bits((x.abs().to_bits() & 0x7f80_0000) - (11 << 23))
    }
}

/// `[x, y]` packed by `pack` and unpacked by `unpack` is within half an f16 ULP of each.
fn check_pair(pack: fn([f32; 2]) -> u32, unpack: fn(u32) -> [f32; 2], x: f32, y: f32) {
    let back = unpack(pack([x, y]));
    for (v, b) in [(x, back[0]), (y, back[1])] {
        assert!(
            (b - v).abs() <= half_ulp(v),
            "{v:e} came back {b:e}: not within f16 epsilon"
        );
    }
}

/// A finite f32 of magnitude at most 65504 (bits up to 0x477f_e000) with the sign `sign`.
fn finite(bits: u32, sign: u32) -> f32 {
    f32::from_bits(bits | sign << 31)
}

#[test]
fn f16_pairs_round_trip_within_f16_epsilon() {
    let pairs = (0u32..=0x477f_e000, 0u32..2, 0u32..=0x477f_e000, 0u32..2);
    validation::prop::run(&pairs, |(a, sa, b, sb)| {
        check_pair(pack2x16float, unpack2x16float, finite(a, sa), finite(b, sb));
        Ok(())
    });
    for x in [65504.0, -65504.0, 1.0, 0.0, 6.0e-8, 1.0e-4, 0.1] {
        check_pair(pack2x16float, unpack2x16float, x, -x);
    }
}

negative_control!(
    f16_pairs_round_trip_within_f16_epsilon,
    "a pack that scales by 1.01 is off by far more than f16 epsilon, so the pair check must fail",
    expected = "not within f16 epsilon",
    check_pair(
        |v| pack2x16float([v[0] * 1.01, v[1]]),
        unpack2x16float,
        1.0,
        1.0
    )
);

/// Every finite f16 bit pattern survives f16 → f32 → f16 through `to` and `from`, both halves.
fn check_exact(to: fn(u16) -> f32, from: fn(f32) -> u16) {
    for h in 0..=u16::MAX {
        if h & 0x7c00 == 0x7c00 {
            continue;
        }
        assert_eq!(from(to(h)), h, "f16 {h:#06x} does not round-trip");
    }
}

#[test]
fn f16_pairs_every_finite_f16_round_trips_exactly() {
    check_exact(f16_bits_to_f32, f32_to_f16_bits);
    let w = pack2x16float([f16_bits_to_f32(0x0001), f16_bits_to_f32(0xfbff)]);
    assert_eq!(w, 0xfbff_0001, "a subnormal and -65504 pack exactly");
}

negative_control!(
    f16_pairs_every_finite_f16_round_trips_exactly,
    "a conversion that flushes subnormals to zero, as a GPU may, loses 0x0001, so the exact check must fail",
    expected = "f16 0x0001 does not round-trip",
    check_exact(
        |h| if h & 0x7c00 == 0 { 0.0 } else { f16_bits_to_f32(h) },
        f32_to_f16_bits
    )
);

/// Ties round to even and the finite range ends at 65504: 1 + 2⁻¹¹ → 1, 1 + 3·2⁻¹¹ → 1 + 2⁻⁹, 65519 → 65504, and
/// 65520 → +∞ unclamped but 65504 clamped.
fn check_rounding(to_bits: fn(f32) -> u16) {
    let cases = [
        (1.0 + f32::from_bits(0x3a00_0000), 0x3c00),
        (1.0 + 3.0 * f32::from_bits(0x3a00_0000), 0x3c02),
        (65519.0, 0x7bff),
        (65520.0, 0x7c00),
        (clamp_f16(65520.0), 0x7bff),
        (clamp_f16(f32::NEG_INFINITY), 0xfbff),
    ];
    for (x, h) in cases {
        assert_eq!(to_bits(x), h, "{x} converts to {h:#06x}");
    }
}

#[test]
fn f16_pairs_round_to_nearest_even_and_clamp() {
    check_rounding(f32_to_f16_bits);
}

negative_control!(
    f16_pairs_round_to_nearest_even_and_clamp,
    "truncation rounds 1 + 3·2⁻¹¹ down, so the rounding check must fail",
    expected = "converts to 0x3c02",
    check_rounding(|x| f32_to_f16_bits(f32::from_bits(x.to_bits() & !0x1fff)))
);

// ---------------------------------------------------------------------------------------------------------------
// `d_min`'s unset value and subnormal floor.

/// `d_min`'s bits in `w`.
fn d_min_bits(w: u32) -> u32 {
    w >> 16
}

/// `(case, packed_a, d_min bits)`: each word holds the expected bits.
fn check_d_min(cases: &[(&str, u32, u32)]) {
    for &(case, w, bits) in cases {
        assert_eq!(d_min_bits(w), bits, "{case}: d_min bits");
    }
}

/// A failed sample (sim_failed, written unset); an unstepped sample (running, written unset: the value before the first
/// step, written by bits, not seeded as an f32 +∞); an f32 +∞ given to the packer, the unset value, tested by its
/// bits; 1e-9, 0.0 and 2⁻²⁵ below the smallest subnormal; 2⁻²⁴ itself; and 1.0 and 65504 as normals.
fn d_min_cases() -> Vec<(&'static str, u32, u32)> {
    vec![
        (
            "failed",
            set_d_min_unset(pack_a(4, 0, false, 3, 0, 0.5)),
            0x7c00,
        ),
        (
            "unstepped",
            set_d_min_unset(pack_a(3, 0, false, 3, 0, 0.5)),
            0x7c00,
        ),
        ("+inf", pack_a(3, 0, false, 3, 0, f32::INFINITY), 0x7c00),
        ("1e-9", set_d_min_frame(0, 1.0e-9), 0x0001),
        ("0.0", set_d_min_frame(0, 0.0), 0x0001),
        (
            "2^-25",
            set_d_min_frame(0, f32::from_bits(0x3300_0000)),
            0x0001,
        ),
        ("2^-24", set_d_min_frame(0, F16_MIN_SUBNORMAL), 0x0001),
        ("1.0", set_d_min_frame(0, 1.0), 0x3c00),
        ("65504", set_d_min_frame(0, 65504.0), 0x7bff),
        ("1e6", set_d_min_frame(0, 1.0e6), 0x7bff),
    ]
}

#[test]
fn dmin_unset_and_subnormal_bits() {
    check_d_min(&d_min_cases());
    assert_eq!(PA_D_MIN_UNSET, 0x7c00, "the unset bits are f16 +inf");
    assert_eq!(
        PA_D_MIN_SENTINEL,
        f32::INFINITY,
        "the ledger declares d_min's sentinel as +inf"
    );
    assert_eq!(
        u32::from(f32_to_f16_bits(PA_D_MIN_SENTINEL)),
        PA_D_MIN_UNSET,
        "the sentinel's f16 bits are the unset bits"
    );
}

negative_control!(
    dmin_unset_and_subnormal_bits,
    "through the conversion alone 1e-9 rounds to 0x0000, so the d_min check must fail",
    expected = "1e-9: d_min bits",
    check_d_min(&[("1e-9", u32::from(f32_to_f16_bits(1.0e-9)) << 16, 0x0001)])
);

/// `set` stores no valid `d_min` (a non-negative finite f32, or +∞ for unset) as 0x0000.
fn check_never_zero(set: fn(u32, f32) -> u32, bits: u32) {
    let v = f32::from_bits(bits);
    assert_ne!(d_min_bits(set(0, v)), 0, "d_min {v:e} packs to 0x0000");
}

#[test]
fn dmin_unset_property_no_valid_input_packs_to_zero() {
    validation::prop::run(&(0u32..=0x7f80_0000), |bits| {
        check_never_zero(set_d_min_frame, bits);
        Ok(())
    });
    for bits in [0, 1, 0x3300_0000, 0x3380_0000, 0x7f80_0000] {
        check_never_zero(set_d_min_frame, bits);
    }
}

negative_control!(
    dmin_unset_property_no_valid_input_packs_to_zero,
    "the plain clamping packer stores 0.0 as 0x0000, so the check must fail",
    expected = "packs to 0x0000",
    check_never_zero(
        |w, v| insert(w, u32::from(f32_to_f16_bits(clamp_f16(v))), 16, 16),
        0
    )
);

// The packer never stores NaN and never silently rewrites a negative value. Each is a `debug_assert!`
// failure; in release a NaN stores the unset bits and a negative value clamps to the floor, and each case increments
// its telemetry counter, `dmin_nan_unset` or `dmin_negative_floored` (telemetry §2).

/// The release packer counting into a scratch pair, as a `fn(u32, f32) -> u32` for the checks below.
fn release_scratch(w: u32, v: f32) -> u32 {
    set_d_min_release(w, v, &DminCounters::new())
}

/// NaNs of either sign, quiet and signalling, with and without payload bits.
const NANS: [u32; 5] = [
    0x7fc0_0000,
    0x7f80_0001,
    0x7fff_ffff,
    0xffc0_0000,
    0xff80_0001,
];

/// Negative values: the smallest-magnitude f32 subnormal, one below the f16 floor, −2⁻²⁴, −1, −65504, past −65504,
/// −f32::MAX and −∞.
const NEGATIVES: [u32; 8] = [
    0x8000_0001,
    0xb300_0000,
    0xb380_0000,
    0xbf80_0000,
    0xc77f_e000,
    0xd000_0000,
    0xff7f_ffff,
    0xff80_0000,
];

/// The text a caught panic carries. Only the debug-assertion tests use it.
#[cfg(debug_assertions)]
fn panic_text(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("")
}

/// `set` panics on every `d_min` whose f32 bits are in `inputs`, with a message containing `message`. Only the
/// debug-assertion tests use it.
#[cfg(debug_assertions)]
fn check_trips(set: fn(u32, f32) -> u32, inputs: &[u32], message: &str) {
    for &bits in inputs {
        let v = f32::from_bits(bits);
        match std::panic::catch_unwind(|| set(0x0000_03ff, v)) {
            Ok(w) => {
                panic!("d_min {bits:#010x} did not trip the debug assertion: stored {w:#010x}")
            }
            Err(payload) => {
                let text = panic_text(payload.as_ref());
                assert!(
                    text.contains(message),
                    "d_min {bits:#010x} tripped with {text:?}, not {message:?}"
                );
            }
        }
    }
}

#[cfg(debug_assertions)]
#[test]
fn dmin_unset_debug_nan_trips_the_assertion() {
    check_trips(set_d_min_frame, &NANS, "`d_min` is NaN");
    check_trips(
        |w, v| pack_a(sd_state(w), 0, false, 3, 0, v),
        &NANS,
        "`d_min` is NaN",
    );
}

#[cfg(debug_assertions)]
negative_control!(
    dmin_unset_debug_nan_trips_the_assertion,
    "the release path has no assertion, so the trip check must fail on NaN",
    expected = "did not trip the debug assertion",
    check_trips(release_scratch, &NANS, "`d_min` is NaN")
);

#[cfg(debug_assertions)]
#[test]
fn dmin_unset_debug_negative_trips_the_assertion() {
    check_trips(set_d_min_frame, &NEGATIVES, "`d_min` is negative");
    check_trips(
        |w, v| pack_a(sd_state(w), 0, false, 3, 0, v),
        &NEGATIVES,
        "`d_min` is negative",
    );
}

#[cfg(debug_assertions)]
negative_control!(
    dmin_unset_debug_negative_trips_the_assertion,
    "the release path has no assertion, so the trip check must fail on a negative value",
    expected = "did not trip the debug assertion",
    check_trips(release_scratch, &NEGATIVES, "`d_min` is negative")
);

/// `set` stores `want` as `d_min` for every input whose f32 bits are in `inputs`, keeping the descriptor half.
fn check_release(set: fn(u32, f32) -> u32, inputs: &[u32], want: u32) {
    for &bits in inputs {
        for low in [0u32, 0x03ff, 0xffff] {
            let w = set(0x3c00_0000 | low, f32::from_bits(bits));
            assert_eq!(d_min_bits(w), want, "d_min {bits:#010x}: d_min bits");
            assert_eq!(w & 0xffff, low, "d_min {bits:#010x}: descriptor kept");
        }
    }
}

#[test]
fn dmin_unset_release_nan_stores_the_unset_bits() {
    check_release(release_scratch, &NANS, 0x7c00);
    // −0.0 is a zero distance, not a negative value: the floor, silently.
    check_release(release_scratch, &[0x8000_0000], 0x0001);
    check_release(set_d_min_frame, &[0x8000_0000], 0x0001);
}

negative_control!(
    dmin_unset_release_nan_stores_the_unset_bits,
    "through the conversion a NaN stays NaN, so the unset check must fail",
    expected = "d_min bits",
    check_release(
        |w, v| insert(w, u32::from(f32_to_f16_bits(clamp_f16(v))), 16, 16),
        &NANS,
        0x7c00
    )
);

#[test]
fn dmin_unset_release_negative_stores_the_floor() {
    check_release(release_scratch, &NEGATIVES, 0x0001);
}

negative_control!(
    dmin_unset_release_negative_stores_the_floor,
    "through the conversion a negative value keeps its sign, so the floor check must fail",
    expected = "d_min bits",
    check_release(
        |w, v| insert(w, u32::from(f32_to_f16_bits(clamp_f16(v))), 16, 16),
        &NEGATIVES,
        0x0001
    )
);

// The counters. `dmin_nan_unset` counts the packs that stored a NaN as unset, `dmin_negative_floored` the packs
// that clamped a negative value to the floor (telemetry §2), in release builds as well as debug ones; a valid value and
// `roundtrip_ctl`'s repack count neither. They belong to the frame, never to a static: the packer's caller passes in
// its frame's pair and reads it back.

/// A counter packer: `set_d_min`'s and `set_d_min_release`'s signature.
type Counted = fn(u32, f32, &DminCounters) -> u32;

/// [`pack_packed_a`] as a counter packer: `w`'s descriptor fields, repacked with `d_min` = `v` into `counters`.
fn pack_counted(w: u32, v: f32, counters: &DminCounters) -> u32 {
    pack_packed_a(
        sd_state(w),
        sd_detail(w),
        sd_saturated(w),
        sd_dmin_pair(w),
        sd_last_symbol(w),
        sd_I_max(w),
        sd_departed(w),
        v,
        counters,
    )
}

/// For each input whose f32 bits are in `inputs`, `set` over a fresh pair stores `want` as `d_min`, keeps the
/// descriptor half, and leaves the pair at `per_input`; over one shared pair, the counts add up input by input.
fn check_counts(set: Counted, inputs: &[u32], want: u32, per_input: (u32, u32)) {
    let shared = DminCounters::new();
    for (i, &bits) in inputs.iter().enumerate() {
        let v = f32::from_bits(bits);
        let fresh = DminCounters::new();
        let w = set(0x0000_03ff, v, &fresh);
        assert_eq!(d_min_bits(w), want, "d_min {bits:#010x}: d_min bits");
        assert_eq!(w & 0xffff, 0x03ff, "d_min {bits:#010x}: descriptor kept");
        assert_eq!(
            fresh.read(),
            per_input,
            "d_min {bits:#010x}: counters (dmin_nan_unset, dmin_negative_floored)"
        );
        set(0, v, &shared);
        let n = i as u32 + 1;
        assert_eq!(
            shared.read(),
            (per_input.0 * n, per_input.1 * n),
            "after {n} inputs: counters (dmin_nan_unset, dmin_negative_floored)"
        );
    }
}

/// The release packer storing the right bits but counting into a pair of its own, which the caller never sees (a
/// control's packer, so compiled only with them).
#[cfg(feature = "controls")]
fn uncounted(w: u32, v: f32, _: &DminCounters) -> u32 {
    release_scratch(w, v)
}

#[test]
fn dmin_unset_counter_nan_increments_dmin_nan_unset() {
    check_counts(set_d_min_release, &NANS, 0x7c00, (1, 0));
    // Release builds count through the asserting packer and the word packer too (a debug build's assertion fires
    // first).
    #[cfg(not(debug_assertions))]
    {
        check_counts(set_d_min, &NANS, 0x7c00, (1, 0));
        check_counts(pack_counted, &NANS, 0x7c00, (1, 0));
    }
}

negative_control!(
    dmin_unset_counter_nan_increments_dmin_nan_unset,
    "a packer that stores the unset bits but counts nothing, so the counter check must fail",
    expected = "counters (dmin_nan_unset, dmin_negative_floored)",
    check_counts(uncounted, &NANS, 0x7c00, (1, 0))
);

#[test]
fn dmin_unset_counter_negative_increments_dmin_negative_floored() {
    check_counts(set_d_min_release, &NEGATIVES, 0x0001, (0, 1));
    #[cfg(not(debug_assertions))]
    {
        check_counts(set_d_min, &NEGATIVES, 0x0001, (0, 1));
        check_counts(pack_counted, &NEGATIVES, 0x0001, (0, 1));
    }
}

negative_control!(
    dmin_unset_counter_negative_increments_dmin_negative_floored,
    "a packer that stores the floor but counts a negative value as a NaN, so the counter check must fail",
    expected = "counters (dmin_nan_unset, dmin_negative_floored)",
    check_counts(
        |w, v, c| {
            c.increment_nan_unset();
            release_scratch(w, v)
        },
        &NEGATIVES,
        0x0001,
        (0, 1)
    )
);

/// `set` counts nothing for a valid `d_min`: +0.0 and −0.0, below the floor, the floor itself, normals, past 65504,
/// and +∞ (unset), each stored as its expected bits; and over a sample of every non-negative f32 up to +∞.
fn check_valid_uncounted(set: Counted) {
    let cases: [(u32, u32); 9] = [
        (0x0000_0000, 0x0001),
        (0x8000_0000, 0x0001),
        (0x3089_705f, 0x0001),
        (0x3380_0000, 0x0001),
        (0x3f80_0000, 0x3c00),
        (0x477f_e000, 0x7bff),
        (0x4974_2400, 0x7bff),
        (0x7f7f_ffff, 0x7bff),
        (0x7f80_0000, 0x7c00),
    ];
    for (bits, want) in cases {
        check_counts(set, &[bits], want, (0, 0));
    }
    let c = DminCounters::new();
    validation::prop::run(&(0u32..=0x7f80_0000), |bits| {
        set(0, f32::from_bits(bits), &c);
        Ok(())
    });
    assert_eq!(
        c.read(),
        (0, 0),
        "valid d_min: counters (dmin_nan_unset, dmin_negative_floored)"
    );
}

#[test]
fn dmin_unset_counter_valid_values_count_nothing() {
    check_valid_uncounted(set_d_min_release);
    check_valid_uncounted(set_d_min);
    check_valid_uncounted(pack_counted);
}

negative_control!(
    dmin_unset_counter_valid_values_count_nothing,
    "a packer that counts every store as a NaN, so the no-count check must fail",
    expected = "counters (dmin_nan_unset, dmin_negative_floored)",
    check_valid_uncounted(|w, v, c| {
        c.increment_nan_unset();
        release_scratch(w, v)
    })
);

/// `packed_a` words whose `d_min` bits are contaminated with values the packer counts when it stores them: f16 NaNs of
/// either sign, −1.0, −0 with a subnormal (the smallest negative), −65504 and −∞.
const CONTAMINATED_D_MIN: [u32; 6] = [0x7e00, 0xfe00, 0xbc00, 0x8001, 0xfbff, 0xfc00];

/// A caller's frame: it packs `expected` into its pair, then runs `ctl` on every contaminated word. `ctl` fails on each
/// (its repack writes the unset bits or the floor, not the observed bits), and the frame's pair stays as the caller
/// left it: the check observes, it does not store.
fn check_roundtrip_uncounted(ctl: &dyn Fn(&PackedA, u32, &DminCounters) -> bool) {
    let frame = DminCounters::new();
    let good = pack_packed_a(2, 1, true, 0, 3, 17, true, 1.0, &frame);
    let expected = PackedA::unpack(good);
    for h in CONTAMINATED_D_MIN {
        let observed = h << 16 | good & 0xffff;
        assert!(
            !ctl(&expected, observed, &frame),
            "roundtrip_ctl passed d_min bits {h:#06x}"
        );
    }
    assert_eq!(
        frame.read(),
        (0, 0),
        "roundtrip_ctl's repack: counters (dmin_nan_unset, dmin_negative_floored)"
    );
}

#[test]
fn dmin_unset_counter_roundtrip_repack_counts_nothing() {
    // `roundtrip_ctl` takes no pair, so it cannot reach the caller's frame.
    check_roundtrip_uncounted(&|expected, observed, _| roundtrip_ctl(expected, observed));
}

negative_control!(
    dmin_unset_counter_roundtrip_repack_counts_nothing,
    "a parity check whose repack stores through the caller's frame pair counts each contaminated value, so the check \
     must fail",
    expected = "roundtrip_ctl's repack: counters",
    check_roundtrip_uncounted(&|expected, observed, frame| {
        let d_min = PackedA::unpack(observed).d_min;
        let repacked = set_d_min_release(observed & 0xffff, d_min, frame);
        observed == expected.pack(frame) && repacked == observed
    })
);

/// Two frames, each with its own pair: the stores made in one frame are read back from that frame's pair alone, and
/// a new frame's pair starts at zero, so no count leaks between frames through shared state. Each frame's
/// packs count into its own pair, or into `shared` where one is given (a control's program-wide pair).
fn check_frames_separate(set: Counted, shared: Option<&DminCounters>) {
    let frames = [DminCounters::new(), DminCounters::new()];
    let stores: [&[u32]; 2] = [&[0x7fc0_0000, 0xbf80_0000, 0xbf80_0000], &[0x7fc0_0000]];
    for (frame, inputs) in frames.iter().zip(stores) {
        for &bits in inputs {
            set(0, f32::from_bits(bits), shared.unwrap_or(frame));
        }
    }
    assert_eq!(
        frames.each_ref().map(DminCounters::read),
        [(1, 2), (1, 0)],
        "per-frame read-back: counters (dmin_nan_unset, dmin_negative_floored)"
    );
}

#[test]
fn dmin_unset_counter_frames_are_separate() {
    check_frames_separate(set_d_min_release, None);
    #[cfg(not(debug_assertions))]
    {
        check_frames_separate(set_d_min, None);
        check_frames_separate(pack_counted, None);
    }
}

negative_control!(
    dmin_unset_counter_frames_are_separate,
    "packs that all count into one shared pair, as a program-wide static did, leave each frame's read-back at zero, \
     so the check must fail",
    expected = "per-frame read-back",
    check_frames_separate(set_d_min_release, Some(&DminCounters::new()))
);

/// `is_unset` holds exactly when `d_min`'s bits are 0x7c00, over all 65536 of them (descriptor bits set too).
fn check_unset_reads_bits(is_unset: fn(u32) -> bool) {
    for h in 0..=u16::MAX as u32 {
        let w = h << 16 | 0x3ff;
        assert_eq!(is_unset(w), h == 0x7c00, "is_unset on d_min bits {h:#06x}");
    }
}

#[test]
fn dmin_unset_test_reads_bits() {
    check_unset_reads_bits(pa_d_min_is_unset);
}

negative_control!(
    dmin_unset_test_reads_bits,
    "a float test for infinity also takes -inf (0xfc00) as unset, so the bits check must fail",
    expected = "is_unset on d_min bits 0xfc00",
    check_unset_reads_bits(|w| pa_d_min(w).is_infinite())
);

/// `to_bits` sends ±∞ and every value past binary16's range to ±∞ (`0x7c00`, `0xfc00`), and keeps NaN a NaN with its
/// sign and its payload's top ten bits, quieting one whose top ten bits are zero (IEEE 754 binary16; payload §1's
/// clamp is the packers', not the conversion's).
fn check_special(to_bits: fn(f32) -> u16) {
    let cases: [(&str, f32, u16); 10] = [
        ("+inf", f32::INFINITY, 0x7c00),
        ("-inf", f32::NEG_INFINITY, 0xfc00),
        ("65536", 65536.0, 0x7c00),
        ("-65536", -65536.0, 0xfc00),
        ("1e10", 1e10, 0x7c00),
        ("f32::MAX", f32::MAX, 0x7c00),
        ("quiet NaN", f32::from_bits(0x7fc0_0000), 0x7e00),
        ("-quiet NaN", f32::from_bits(0xffc0_0000), 0xfe00),
        ("NaN, all payload bits", f32::from_bits(0x7fff_ffff), 0x7fff),
        (
            "NaN, low payload bit only",
            f32::from_bits(0x7f80_0001),
            0x7e00,
        ),
    ];
    for (name, x, want) in cases {
        assert_eq!(to_bits(x), want, "binary16 bits of {name}");
    }
}

#[test]
fn f16_pairs_infinity_overflow_and_nan_bits() {
    check_special(f32_to_f16_bits);
}

negative_control!(
    f16_pairs_infinity_overflow_and_nan_bits,
    "a conversion that clamps first sends +inf to 65504 (0x7bff), not +inf, so the check must fail",
    expected = "binary16 bits of +inf",
    check_special(|x| f32_to_f16_bits(clamp_f16(x)))
);

/// `fraction(w, 0)` is 0 for any `times` word, and `fraction(w, h)` is `step / h` otherwise (payload §6's guard).
fn check_fraction(fraction: fn(u32, u32) -> f32, step: fn(u32) -> u32) {
    for w in [0, 0x0001_0002, 0xffff_ffff, 0x1234_5678] {
        assert_eq!(fraction(w, 0), 0.0, "fraction of {w:#010x} at horizon 0");
        for h in [1, 7, 65535] {
            assert_eq!(
                fraction(w, h),
                step(w) as f32 / h as f32,
                "fraction of {w:#010x} at horizon {h}"
            );
        }
    }
}

#[test]
fn packed_words_time_fractions_guard_horizon_zero() {
    check_fraction(tm_t_end_fraction, tm_t_end_step);
    check_fraction(tm_t_dmin_fraction, tm_t_dmin_step);
}

negative_control!(
    packed_words_time_fractions_guard_horizon_zero,
    "an unguarded division gives NaN or inf at horizon 0, so the check must fail",
    expected = "at horizon 0",
    check_fraction(|w, h| tm_t_dmin_step(w) as f32 / h as f32, tm_t_dmin_step)
);

// `DminCounters`' fields are private; its methods increment each counter, read the pair and reset it, and the
// workers of a frame share `&DminCounters`.

/// `nan` and `neg`, called `n_nan` and `n_neg` times on a fresh pair, move only their own counter, one per call.
fn check_increments(nan: fn(&DminCounters), neg: fn(&DminCounters), n_nan: u32, n_neg: u32) {
    let c = DminCounters::new();
    for i in 1..=n_nan {
        nan(&c);
        assert_eq!(
            c.read(),
            (i, 0),
            "increment: (dmin_nan_unset, dmin_negative_floored)"
        );
    }
    for i in 1..=n_neg {
        neg(&c);
        assert_eq!(
            c.read(),
            (n_nan, i),
            "increment: (dmin_nan_unset, dmin_negative_floored)"
        );
    }
}

#[test]
fn dmin_unset_counter_methods_increment_their_own_counter() {
    check_increments(
        DminCounters::increment_nan_unset,
        DminCounters::increment_negative_floored,
        3,
        4,
    );
}

negative_control!(
    dmin_unset_counter_methods_increment_their_own_counter,
    "the two increments swapped, each moving the other's counter, so the increment check must fail",
    expected = "increment: (dmin_nan_unset, dmin_negative_floored)",
    check_increments(
        DminCounters::increment_negative_floored,
        DminCounters::increment_nan_unset,
        3,
        4
    )
);

/// `read` gives `(dmin_nan_unset, dmin_negative_floored)` in that order: (0, 0) for a new pair and a default one, and
/// the counts made for pairs incremented unevenly.
fn check_read(read: fn(&DminCounters) -> (u32, u32)) {
    assert_eq!(read(&DminCounters::new()), (0, 0), "read: a new pair");
    assert_eq!(
        read(&DminCounters::default()),
        (0, 0),
        "read: a default pair"
    );
    for (nans, negs) in [(2, 5), (7, 0), (0, 1)] {
        let c = DminCounters::new();
        (0..nans).for_each(|_| c.increment_nan_unset());
        (0..negs).for_each(|_| c.increment_negative_floored());
        assert_eq!(
            read(&c),
            (nans, negs),
            "read: (dmin_nan_unset, dmin_negative_floored)"
        );
    }
}

#[test]
fn dmin_unset_counter_methods_read() {
    check_read(DminCounters::read);
}

negative_control!(
    dmin_unset_counter_methods_read,
    "a read that returns the pair in the wrong order, so the read check must fail",
    expected = "read: (dmin_nan_unset, dmin_negative_floored)",
    check_read(|c| {
        let (nans, negs) = c.read();
        (negs, nans)
    })
);

/// `reset` puts both counts of a used pair back to zero, and the pair counts from zero after it, as a new frame's.
fn check_reset(reset: fn(&mut DminCounters)) {
    let mut c = DminCounters::new();
    (0..3).for_each(|_| c.increment_nan_unset());
    (0..2).for_each(|_| c.increment_negative_floored());
    reset(&mut c);
    assert_eq!(
        c.read(),
        (0, 0),
        "reset: (dmin_nan_unset, dmin_negative_floored)"
    );
    c.increment_negative_floored();
    assert_eq!(
        c.read(),
        (0, 1),
        "reset: (dmin_nan_unset, dmin_negative_floored)"
    );
}

#[test]
fn dmin_unset_counter_methods_reset() {
    check_reset(DminCounters::reset);
}

negative_control!(
    dmin_unset_counter_methods_reset,
    "a reset that leaves the counts in place, so the reset check must fail",
    expected = "reset: (dmin_nan_unset, dmin_negative_floored)",
    check_reset(|_| {})
);

/// Four workers share the frame's `&DminCounters`, each running `count` on it 1000 times; the owner reads back every
/// increment made by every worker.
fn check_workers_share(count: &(dyn Fn(&DminCounters) + Sync)) {
    let frame = DminCounters::new();
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..1000 {
                    count(&frame);
                }
            });
        }
    });
    assert_eq!(
        frame.read(),
        (4000, 4000),
        "shared by workers: (dmin_nan_unset, dmin_negative_floored)"
    );
}

#[test]
fn dmin_unset_counter_methods_shared_by_workers() {
    check_workers_share(&|c| {
        c.increment_nan_unset();
        c.increment_negative_floored();
    });
}

negative_control!(
    dmin_unset_counter_methods_shared_by_workers,
    "workers that count into pairs of their own, not the frame's shared one, so the owner's read-back must fail",
    expected = "shared by workers: (dmin_nan_unset, dmin_negative_floored)",
    check_workers_share(&|_| {
        let own = DminCounters::new();
        own.increment_nan_unset();
        own.increment_negative_floored();
    })
);

/// The payload's packing and accessors, written from their sources (dd_simstate_payload §1, §2, §6;
/// dd_generation_root §3.1, §5; pitfalls §9), not from the implementation. Every bit position, bit pattern and
/// tolerance below is payload §2's table, IEEE 754 binary16, or the figure its section states. Each test has a
/// registered negative control.
mod packing_and_accessors {
    use kernel::payload::roundtrip::{roundtrip_ctl, PackedA};
    use kernel::payload::*;
    use validation::negative_control;

    /// `pack_packed_a` over a fresh frame pair, which a valid `d_min` must leave at `(0, 0)`, `I_max`'s
    /// level 0 and its departed bit clear (bits 10–15; [`check_reserved_zero`] sets each too).
    fn pa(
        state: u32,
        detail: u32,
        saturated: bool,
        dmin_pair: u32,
        last_symbol: u32,
        d_min: f32,
    ) -> u32 {
        let frame = DminCounters::new();
        let w = pack_packed_a(
            state,
            detail,
            saturated,
            dmin_pair,
            last_symbol,
            0,
            false,
            d_min,
            &frame,
        );
        assert_eq!(
            frame.read(),
            (0, 0),
            "pack_packed_a counted a valid d_min {d_min:e}"
        );
        w
    }

    /// `set_d_min` over a fresh frame pair, which a valid `d_min` must leave at `(0, 0)`.
    fn sdm(w: u32, v: f32) -> u32 {
        let frame = DminCounters::new();
        let out = set_d_min(w, v, &frame);
        assert_eq!(
            frame.read(),
            (0, 0),
            "set_d_min counted a valid d_min {v:e}"
        );
        out
    }

    /// `PackedA::pack` over a fresh frame pair.
    fn pk(e: &PackedA) -> u32 {
        let frame = DminCounters::new();
        let w = e.pack(&frame);
        assert_eq!(frame.read(), (0, 0), "PackedA::pack counted a valid d_min");
        w
    }

    /// Payload §2's `sample_descriptor` table: `(field, first bit, width)`.
    const TABLE: [(&str, u32, u32); 5] = [
        ("state", 0, 3),
        ("detail", 3, 2),
        ("saturated", 5, 1),
        ("dmin_pair", 6, 2),
        ("last_symbol", 8, 2),
    ];

    /// The generated `sd_*` accessor for `field`, as a u32.
    fn sd(field: &str, w: u32) -> u32 {
        match field {
            "state" => sd_state(w),
            "detail" => sd_detail(w),
            "saturated" => u32::from(sd_saturated(w)),
            "dmin_pair" => sd_dmin_pair(w),
            "last_symbol" => sd_last_symbol(w),
            _ => unreachable!("{field}"),
        }
    }

    /// The generated `set_*` insert for `field`, `v` as a u32.
    fn set(field: &str, w: u32, v: u32) -> u32 {
        match field {
            "state" => set_state(w, v),
            "detail" => set_detail(w, v),
            "saturated" => set_saturated(w, v != 0),
            "dmin_pair" => set_dmin_pair(w, v),
            "last_symbol" => set_last_symbol(w, v),
            _ => unreachable!("{field}"),
        }
    }

    // ---------------------------------------------------------------------------------------------------------------
    // The `sd_*` accessors extract exactly payload §2's bits; all 1024 values of bits 0–9 round-trip; bits
    // 10–15 decode as zero.

    /// With one bit set at a time over the whole word, each accessor in `table` sees it exactly when it is in its range.
    fn check_single_bits(table: &[(&str, u32, u32)]) {
        for bit in 0..32 {
            let w = 1u32 << bit;
            for &(field, off, width) in table {
                let want = if (off..off + width).contains(&bit) {
                    1 << (bit - off)
                } else {
                    0
                };
                assert_eq!(sd(field, w), want, "sd_{field} on bit {bit} alone");
            }
        }
    }

    #[test]
    fn sd_accessors_each_reads_exactly_its_bits() {
        check_single_bits(&TABLE);
    }

    negative_control!(
        sd_accessors_each_reads_exactly_its_bits,
        "`detail` at bits 3–5 is not payload §2's table, so the single-bit sweep must fail",
        expected = "sd_detail on bit 5 alone",
        check_single_bits(&[("detail", 3, 3)])
    );

    type PackA = fn(u32, u32, bool, u32, u32, f32) -> u32;

    /// Every one of the 1024 values `v` of bits 0–9, split by payload §2's table, packs through `pack` to a word whose
    /// low 16 bits are `v` (so bits 10–15 are zero) and whose accessors return the fields.
    fn check_all_1024(pack: PackA) {
        for v in 0u32..1024 {
            let f: Vec<u32> = TABLE
                .iter()
                .map(|&(_, off, width)| (v >> off) & ((1 << width) - 1))
                .collect();
            let w = pack(f[0], f[1], f[2] == 1, f[3], f[4], 1.0);
            assert_eq!(w & 0xffff, v, "descriptor {v:#05x} packed to {w:#010x}");
            for (i, &(field, _, _)) in TABLE.iter().enumerate() {
                assert_eq!(sd(field, w), f[i], "descriptor {v:#05x}: sd_{field}");
            }
            // Unpacking ignores whatever is above bit 9.
            for high in [0u32, 0xfc00, 0xffff_fc00, 0x7c00_0000] {
                for (i, &(field, _, _)) in TABLE.iter().enumerate() {
                    assert_eq!(sd(field, v | high), f[i], "descriptor {v:#05x}: sd_{field}");
                }
            }
        }
    }

    #[test]
    fn sd_accessors_all_1024_descriptors_round_trip() {
        check_all_1024(pa);
    }

    negative_control!(
    sd_accessors_all_1024_descriptors_round_trip,
    "a packer that swaps dmin_pair and last_symbol is not payload §2's, so the round trip must fail",
    expected = "packed to",
    check_all_1024(|s, d, sat, pair, sym, dm| pa(s, d, sat, sym, pair, dm))
);

    /// Each `set_*` replaces its field's bits and keeps every other bit, over an all-zero and an all-one word; a value
    /// wider than the field is cut to its width (payload §6's Rust `set_last_symbol`: `sym & 0b11`).
    fn check_setters(set: fn(&str, u32, u32) -> u32) {
        for &(field, off, width) in &TABLE {
            let mask = ((1u32 << width) - 1) << off;
            for base in [0u32, u32::MAX, 0xa5a5_a5a5] {
                for v in [0u32, 1, (1 << width) - 1, u32::MAX] {
                    let want = (base & !mask) | ((v << off) & mask);
                    assert_eq!(
                        set(field, base, v),
                        want,
                        "set_{field}({base:#010x}, {v:#x})"
                    );
                }
            }
        }
    }

    #[test]
    fn sd_accessors_setters_keep_every_other_bit() {
        check_setters(set);
    }

    negative_control!(
    sd_accessors_setters_keep_every_other_bit,
    "an OR insert without a mask spills a wide value past its field, so the setter check must fail",
    expected = "set_",
    check_setters(|f, w, v| if f == "last_symbol" {
        w | v << 8
    } else {
        set(f, w, v)
    })
);

    // ---------------------------------------------------------------------------------------------------------------
    // Known values give payload §2's raw words, and the accessors return them.

    /// `(case, got, want)` rows.
    fn check_rows(rows: &[(&str, u32, u32)]) {
        for &(case, got, want) in rows {
            assert_eq!(got, want, "{case}: got {got:#010x}, want {want:#010x}");
        }
    }

    /// Raw words for known values. `packed_a` = d_min(1.0 → 0x3c00) << 16 | last_symbol 3 << 8 | dmin_pair 0 << 6 |
    /// saturated << 5 | detail 1 << 3 | state 2 = 0x3c00_032a. `packed_b` = dLz_max(2.0 → 0x6101) << 16 | dE_max(0.5 →
    /// 0x5F01), the `log16` form's codes (payload §2). `times` = t_dmin_step << 16 | t_end_step.
    fn known_rows() -> Vec<(&'static str, u32, u32)> {
        vec![
            ("packed_a", pa(2, 1, true, 0, 3, 1.0), 0x3c00_032a),
            ("packed_b", pack_packed_b(0.5, 2.0), 0x6101_5f01),
            ("times", pack_times(0x1234, 0xabcd), 0xabcd_1234),
            ("times max end", pack_times(0xffff, 0), 0x0000_ffff),
            ("times max dmin", pack_times(0, 0xffff), 0xffff_0000),
            (
                "set_dE_max keeps high",
                // 1.0 in the `log16` form: f32 bits `0x3F80_0000 >> 15 = 0x7F00`, less `0x1F00`, plus 1.
                set_dE_max(0xabcd_0000, 1.0),
                0xabcd_6001,
            ),
            (
                "set_dLz_max keeps low",
                set_dLz_max(0x0000_1234, 1.0),
                0x6001_1234,
            ),
            ("set_d_min keeps low", sdm(0x0000_03ff, 1.0), 0x3c00_03ff),
            (
                "set_t_end_step keeps high",
                set_t_end_step(0xabcd_0000, 7),
                0xabcd_0007,
            ),
            (
                "set_t_dmin_step keeps low",
                set_t_dmin_step(0x0000_1234, 7),
                0x0007_1234,
            ),
            // Payload §2: the `log16` form holds 1e9 as itself to 2⁻⁹ (code 0x7DDE, its sign in bit 15) and
            // saturates `+∞` at its greatest code, 0x7FFF.
            ("dE_max clamp", set_dE_max(0, 1.0e9), 0x0000_7dde),
            ("dE_max clamp -", set_dE_max(0, -1.0e9), 0x0000_fdde),
            (
                "dLz_max clamp inf",
                set_dLz_max(0, f32::INFINITY),
                0x7fff_0000,
            ),
        ]
    }

    #[test]
    fn packed_words_known_values_and_accessors() {
        check_rows(&known_rows());
        let a = 0x3c00_032a;
        assert_eq!(pa_d_min(a), 1.0, "pa_d_min");
        assert_eq!(
            pa_d_min(a),
            unpack2x16float(a)[1],
            "d_min is .y (payload §2)"
        );
        let b = 0x6101_5f01;
        assert_eq!(pb_dE_max(b), 0.5, "pb_dE_max");
        assert_eq!(pb_dLz_max(b), 2.0, "pb_dLz_max");
        assert_eq!(
            [log16_to_f32(b as u16), log16_to_f32((b >> 16) as u16)],
            [0.5, 2.0],
            "dE_max low, dLz_max high, each log16 (payload §2)"
        );
        let t = 0xabcd_1234;
        assert_eq!(tm_t_end_step(t), 0x1234, "tm_t_end_step");
        assert_eq!(tm_t_dmin_step(t), 0xabcd, "tm_t_dmin_step");
        assert_eq!(
            tm_t_end_fraction(pack_times(50, 25), 100),
            0.5,
            "t_end fraction"
        );
        assert_eq!(
            tm_t_dmin_fraction(pack_times(50, 25), 100),
            0.25,
            "t_dmin fraction"
        );
        assert_eq!(
            tm_t_end_fraction(pack_times(50, 25), 0),
            0.0,
            "fraction guard"
        );
    }

    negative_control!(
        packed_words_known_values_and_accessors,
        "dE_max and dLz_max swapped is not payload §2's packed_b, so the raw-word check must fail",
        expected = "packed_b: got",
        check_rows(&[("packed_b", pack_packed_b(2.0, 0.5), 0x6101_5f01)])
    );

    // ---------------------------------------------------------------------------------------------------------------
    // Codes 0–7 decode; 6 and 7 are finished and untrusted.

    /// Each code 0–7, with every bit above the state set, decodes to itself, and the predicates follow payload §2/§6:
    /// resolved 0–2, running 3, untrusted 4–7, finished all but 3; exactly one of resolved/running/untrusted.
    fn check_codes(failed: fn(u32) -> bool, finished: fn(u32) -> bool) {
        for code in 0u32..8 {
            let w = 0xffff_fff8 | code;
            assert_eq!(sd_state(w), code, "code {code} decodes");
            let (res, run, fail, fin) = (
                sd_is_resolved_outcome(w),
                sd_is_running(w),
                failed(w),
                finished(w),
            );
            assert_eq!(res, code <= 2, "code {code}: resolved");
            assert_eq!(run, code == 3, "code {code}: running");
            assert_eq!(fail, code >= 4, "code {code}: untrusted");
            assert_eq!(fin, code != 3, "code {code}: finished");
            assert_eq!(
                u32::from(res) + u32::from(run) + u32::from(fail),
                1,
                "code {code}: one class"
            );
        }
    }

    #[test]
    fn state_codes_reserved_are_finished_and_untrusted() {
        check_codes(sd_is_failed, sd_is_finished);
    }

    negative_control!(
        state_codes_reserved_are_finished_and_untrusted,
        "a decoder that trusts the reserved codes is not payload §2's, so the code check must fail",
        expected = "code 6: untrusted",
        check_codes(|w| matches!(sd_state(w), 4 | 5), sd_is_finished)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // With every other field at its maximum, `I_max`'s bits 10–14 are its level's alone and bit 15 the
    // departed bit's: no field spills into either. Both are fields (10–14 the Chazy latch `I_max`, 15 the
    // departed bit), so the reserved list is empty.

    /// Every combination of each field at 0 or its maximum, with the largest `d_min`s, leaves bits 10–14 zero through
    /// `pack`, and with the departed bit set too; so does every setter given u32::MAX over a zero word, the departed bit's
    /// included. Bit 15 is set exactly when departed is: a word packed or set with departed false has bits 10–15 zero
    /// (`& 0xfc00 == 0`), one with departed set has `& 0xfc00 == 0x8000`, so no field spills into bit 15 either.
    fn check_reserved_zero(pack: PackA, set: fn(&str, u32, u32) -> u32) {
        for m in 0u32..32 {
            let on = |i: u32, max: u32| if m >> i & 1 == 1 { max } else { 0 };
            for d_min in [65504.0, f32::MAX, f32::INFINITY, 1.0] {
                let w = pack(on(0, 7), on(1, 3), on(2, 1) == 1, on(3, 3), on(4, 3), d_min);
                for (w, departed) in [(w, false), (set_departed(w, true), true)] {
                    assert_eq!(
                    w & 0xfc00,
                    if departed { 0x8000 } else { 0 },
                    "fields {m:#07b} with d_min {d_min}, departed {departed}: bits 10–14 (and bit 15 against \
                     departed) {w:#010x}"
                );
                }
            }
        }
        for &(field, _, _) in &TABLE {
            let w = set(field, 0, u32::MAX);
            assert_eq!(
                w & 0xfc00,
                0,
                "set_{field}(0, MAX): bits 10–14 (and bit 15, departed false) {w:#010x}"
            );
        }
        let w = set_departed(0, true);
        assert_eq!(
            w & 0xfc00,
            0x8000,
            "set_departed(0, true): bits 10–14 (and bit 15, departed set) {w:#010x}"
        );
    }

    #[test]
    fn reserved_bits_zero_with_every_field_at_max() {
        check_reserved_zero(pa, set);
        assert!(
            PACKED_A_RESERVED.is_empty(),
            "packed_a's reserved list: {PACKED_A_RESERVED:?}"
        );
        // `I_max`'s setter given u32::MAX over a zero word writes exactly bits 10–14.
        assert_eq!(set_I_max(0, u32::MAX), 0x7c00, "set_I_max(0, MAX)");
    }

    negative_control!(
        reserved_bits_zero_with_every_field_at_max,
        "an unmasked last_symbol write spills into bit 10, so the reserved check must fail",
        expected = "bits 10–14",
        check_reserved_zero(pa, |f, w, v| if f == "last_symbol" {
            w | v << 8
        } else {
            set(f, w, v)
        })
    );

    negative_control!(
    reserved_bits_bit_15_on_departed_false_word,
    "a setter that spills into bit 15, the departed bit, on a departed-false word must fail the reserved check",
    expected = "bits 10–14 (and bit 15, departed false)",
    check_reserved_zero(pa, |f, w, v| if f == "state" {
        set(f, w, v) | 1 << 15
    } else {
        set(f, w, v)
    })
);

    negative_control!(
        reserved_bits_pack_bit_15_on_departed_false_word,
        "a pack that sets bit 15 with departed false must fail the reserved check",
        expected = "departed false: bits 10–14",
        check_reserved_zero(|s, d, sat, p, l, m| pa(s, d, sat, p, l, m) | 1 << 15, set)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // roundtrip_ctl fails on a flip of any bit, including those an unpack masks off (pitfalls §9).

    type Ctl = fn(&PackedA, u32) -> bool;

    /// `ctl` passes the clean word of `e` and fails every single-bit flip of it, and every non-zero flip pattern in bits
    /// 10–15 (bit 15 the departed bit, which `e` may hold set, so the pattern is flipped, not or-ed in).
    fn check_every_flip(ctl: Ctl, e: &PackedA) {
        let clean = pk(e);
        assert!(ctl(e, clean), "the ctl fails the clean word {clean:#010x}");
        for bit in 0..32 {
            assert!(
                !ctl(e, clean ^ 1 << bit),
                "the ctl passed with bit {bit} flipped"
            );
        }
        for r in 1u32..64 {
            assert!(
                !ctl(e, clean ^ r << 10),
                "the ctl passed with reserved bits {r:#04x}"
            );
        }
    }

    /// A field-by-field comparison after unpacking, over the fields it was written for (`I_max`'s level, added since, is not
    /// among them): it cannot see bits no field it compares reads.
    #[cfg(feature = "controls")]
    fn fields_ctl(e: &PackedA, observed: u32) -> bool {
        let key = |p: PackedA| {
            (
                p.state,
                p.detail,
                p.saturated,
                p.dmin_pair,
                p.last_symbol,
                p.departed,
                p.d_min.to_bits(),
            )
        };
        key(PackedA::unpack(observed)) == key(PackedA::unpack(pk(e)))
    }

    /// Pitfalls §9's recorded check: `from_bits` masks to bits 2–4 and compares there.
    fn from_bits_ctl(e: &PackedA, observed: u32) -> bool {
        (observed >> 2) & 0b111 == (pk(e) >> 2) & 0b111
    }

    fn sample() -> PackedA {
        PackedA {
            state: 2,
            detail: 1,
            saturated: true,
            dmin_pair: 0,
            last_symbol: 3,
            i_max: 0,
            departed: true,
            d_min: 0.75,
        }
    }

    #[test]
    fn roundtrip_ctl_property_every_bit_of_every_word() {
        // d_min over every positive finite f16 value (0x0001–0x7bff) and the unset +inf (0x7c00).
        let fields = (
            0u32..8,
            0u32..4,
            0u32..2,
            0u32..4,
            0u32..4,
            0u32..2,
            0u32..32,
            1u32..=0x7c00,
        );
        validation::prop::run(&fields, |(state, detail, sat, pair, sym, dep, level, h)| {
            let e = PackedA {
                state,
                detail,
                saturated: sat == 1,
                dmin_pair: pair,
                last_symbol: sym,
                i_max: level,
                departed: dep == 1,
                d_min: pa_d_min(h << 16),
            };
            check_every_flip(roundtrip_ctl, &e);
            Ok(())
        });
        check_every_flip(roundtrip_ctl, &sample());
    }

    negative_control!(
    roundtrip_ctl_property_every_bit_of_every_word,
    "a field comparison that does not compare `I_max` cannot see bit 10, so the every-flip check must fail",
    expected = "the ctl passed with bit 10 flipped",
    check_every_flip(fields_ctl, &sample())
);

    /// The recorded pitfalls §9 pass: `ctl` must fail the bit-0 and bit-1 forks `from_bits` masks off.
    fn check_recorded_fork(ctl: Ctl) {
        let clean = pk(&sample());
        for fork in [clean ^ 0b01, clean ^ 0b10, clean ^ 0b11] {
            assert!(
                !ctl(&sample(), fork),
                "the ctl passed the masked fork {fork:#010x}"
            );
        }
    }

    #[test]
    fn roundtrip_ctl_recorded_pitfall_9_pass_now_fails() {
        let clean = pk(&sample());
        // The recorded check does pass the fork (so it is the pitfall, reproduced) ...
        assert!(
            from_bits_ctl(&sample(), clean ^ 0b01),
            "the recorded check did not pass the fork"
        );
        // ... and roundtrip_ctl fails it.
        check_recorded_fork(roundtrip_ctl);
    }

    negative_control!(
        roundtrip_ctl_recorded_pitfall_9_pass_now_fails,
        "the recorded from_bits check masks bits 0–1, so the fork check must fail",
        expected = "the ctl passed the masked fork",
        check_recorded_fork(from_bits_ctl)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // f16 pairs round-trip through the pack2x16float / unpack2x16float equivalents within f16 epsilon over
    // finite values in ±65504.

    /// f16 epsilon, 2⁻¹⁰, at `x`: one f16 ULP for a normal (2⁻¹⁰·2^⌊log₂|x|⌋), the subnormal step 2⁻²⁴ below 2⁻¹⁴.
    fn f16_eps_at(x: f32) -> f32 {
        let min_normal = f32::from_bits(0x3880_0000); // 2⁻¹⁴
        if x.abs() < min_normal {
            f32::from_bits(0x3380_0000) // 2⁻²⁴
        } else {
            f32::from_bits(x.abs().to_bits() & 0x7f80_0000) * f32::from_bits(0x3a80_0000)
            // · 2⁻¹⁰
        }
    }

    fn check_pair(pack: fn([f32; 2]) -> u32, x: f32, y: f32) {
        let back = unpack2x16float(pack([x, y]));
        for (i, (v, b)) in [(x, back[0]), (y, back[1])].into_iter().enumerate() {
            assert!(
                b.is_finite() && (b - v).abs() <= f16_eps_at(v),
                "half {i}: {v:e} came back {b:e}: not within f16 epsilon"
            );
        }
    }

    #[test]
    fn f16_pairs_within_epsilon_over_65504() {
        // Uniform in value, and uniform in bits (which reaches the subnormal and tiny range).
        validation::prop::run(&(-65504.0f32..=65504.0, -65504.0f32..=65504.0), |(x, y)| {
            check_pair(pack2x16float, x, y);
            Ok(())
        });
        let bits = (
            0u32..=0x477f_e000,
            any_sign(),
            0u32..=0x477f_e000,
            any_sign(),
        );
        validation::prop::run(&bits, |(a, sa, b, sb)| {
            check_pair(
                pack2x16float,
                f32::from_bits(a | sa << 31),
                f32::from_bits(b | sb << 31),
            );
            Ok(())
        });
        for x in [
            0.0,
            -0.0,
            65504.0,
            -65504.0,
            1.0e-9,
            3.0e-8,
            6.1e-5,
            1.0 / 3.0,
        ] {
            check_pair(pack2x16float, x, -x);
        }
    }

    fn any_sign() -> std::ops::Range<u32> {
        0..2
    }

    negative_control!(
        f16_pairs_within_epsilon_over_65504,
        "a pack keeping 8 mantissa bits loses 1 + 2⁻⁹, so the epsilon check must fail",
        expected = "not within f16 epsilon",
        check_pair(
            |v| pack2x16float([f32::from_bits(v[0].to_bits() & !0x7fff), v[1]]),
            1.0 + f32::from_bits(0x3b00_0000),
            1.0
        )
    );

    /// IEEE 754 binary16 bit patterns of known values, in both halves.
    fn check_known_f16(pack: fn([f32; 2]) -> u32) {
        let known: [(f32, u32); 10] = [
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (65504.0, 0x7bff),
            (f32::from_bits(0x3880_0000), 0x0400), // 2⁻¹⁴, smallest normal
            (f32::from_bits(0x3380_0000), 0x0001), // 2⁻²⁴, smallest subnormal
            (f32::from_bits(0x387f_c000), 0x03ff), // 2⁻¹⁴ − 2⁻²⁴, largest subnormal
            (0.1, 0x2e66),
            (1.0 / 3.0, 0x3555),
            (-0.0, 0x8000),
        ];
        for (x, h) in known {
            assert_eq!(pack([x, 0.0]) & 0xffff, h, "{x:e} in .x");
            assert_eq!(pack([0.0, x]) >> 16, h, "{x:e} in .y");
            assert_eq!(
                unpack2x16float(h | h << 16),
                [x_as_f16(h, x); 2],
                "{h:#06x} unpacks"
            );
        }
    }

    /// The value of `h` when `x` is exact in binary16, else `x` rounded as IEEE gives it (0.1 and 1/3).
    fn x_as_f16(h: u32, x: f32) -> f32 {
        match h {
            0x2e66 => 1638.0 / 16384.0,
            0x3555 => 1365.0 / 4096.0,
            _ => x,
        }
    }

    #[test]
    fn f16_pairs_known_binary16_patterns() {
        check_known_f16(pack2x16float);
    }

    negative_control!(
        f16_pairs_known_binary16_patterns,
        "a pack with its halves swapped puts 1.0 in .y, so the known-pattern check must fail",
        expected = "in .x",
        check_known_f16(|v| pack2x16float([v[1], v[0]]))
    );

    // ---------------------------------------------------------------------------------------------------------------
    // d_min's unset value is f16 +inf (0x7c00); a valid value below 2⁻²⁴ stores 0x0001; no valid input
    // stores 0x0000; the unset test reads bits; the packer writes both patterns itself.

    type SetDMin = fn(u32, f32) -> u32;

    /// Three named cases store 0x7c00 with the descriptor half untouched:
    /// - a failed sample (states 4, 5), written unset by bits with `set_d_min_unset`;
    /// - an unstepped sample (state 3, before its first step), written unset by bits with `set_d_min_unset`. The unset
    ///   +inf is a stored value written by its bits, not a fold seed (integrator contract § "Rules the new kernel must
    ///   hold by construction", rule 4; PIT-9), so no latch value is modelled here;
    /// - an f32 +inf given to the packer `set` (a plain `f32::INFINITY` input). Through the clamping conversion payload
    ///   §1 requires of valid values, +inf would store 0x7bff: so `set` writes the unset bits itself.
    fn check_unset_written(set: SetDMin) {
        for state in [4u32, 5] {
            let w = set_d_min_unset(pa(state, 2, true, 3, 1, 0.5));
            assert_eq!(w >> 16, 0x7c00, "failed state {state}: d_min bits");
            assert_eq!(
                w & 0xffff,
                pa(state, 2, true, 3, 1, 0.5) & 0xffff,
                "failed state {state}: descriptor kept"
            );
            assert!(pa_d_min_is_unset(w), "failed state {state} reads unset");
        }
        let unstepped = set_d_min_unset(pa(3, 0, false, SD_DMIN_PAIR_SENTINEL, 0, 0.5));
        assert_eq!(unstepped >> 16, 0x7c00, "unstepped: d_min bits");
        assert_eq!(
            unstepped & 0xffff,
            pa(3, 0, false, SD_DMIN_PAIR_SENTINEL, 0, 0.5) & 0xffff,
            "unstepped: descriptor kept"
        );
        assert!(pa_d_min_is_unset(unstepped), "unstepped sample reads unset");
        for low in [0u32, 0x03ff, 0xffff] {
            assert_eq!(
                set_d_min_unset(0x3c00_0000 | low),
                0x7c00_0000 | low,
                "set_d_min_unset"
            );
        }
        for state in [3u32, 4, 5] {
            let w = set(pa(state, 2, true, 3, 1, 0.5), f32::INFINITY);
            assert_eq!(
                w >> 16,
                0x7c00,
                "+inf to the packer, state {state}: d_min bits"
            );
            assert_eq!(
                w & 0xffff,
                pa(state, 2, true, 3, 1, 0.5) & 0xffff,
                "+inf to the packer, state {state}: descriptor kept"
            );
        }
    }

    #[test]
    fn dmin_unset_failed_and_unstepped_store_7c00() {
        check_unset_written(sdm);
    }

    negative_control!(
        dmin_unset_failed_and_unstepped_store_7c00,
        "the clamping conversion stores +inf as 65504 (0x7bff), so the unset check must fail",
        expected = "d_min bits",
        check_unset_written(|w, v| insert(w, u32::from(f32_to_f16_bits(clamp_f16(v))), 16, 16))
    );

    /// Valid inputs below 2⁻²⁴ (0, −0 as zero distance, 1e-9, 2⁻²⁵, the f32 subnormals) store 0x0001; 2⁻²⁴ itself too.
    fn check_floor(set: SetDMin) {
        for v in [
            1.0e-9,
            0.0,
            -0.0,
            f32::from_bits(0x3300_0000),
            f32::from_bits(0x337f_ffff),
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            f32::from_bits(0x3380_0000),
        ] {
            assert_eq!(set(0, v) >> 16, 0x0001, "{v:e}: d_min bits");
        }
        assert_eq!(
            F16_MIN_SUBNORMAL,
            f32::from_bits(0x3380_0000),
            "F16_MIN_SUBNORMAL is 2⁻²⁴"
        );
        assert_eq!(F16_MIN_SUBNORMAL_BITS, 0x0001, "its bits");
    }

    #[test]
    fn dmin_unset_below_smallest_subnormal_stores_0001() {
        check_floor(sdm);
    }

    negative_control!(
        dmin_unset_below_smallest_subnormal_stores_0001,
        "through the conversion alone 1e-9 rounds to 0x0000, so the floor check must fail",
        expected = "d_min bits",
        check_floor(|w, v| insert(w, u32::from(f32_to_f16_bits(clamp_f16(v))), 16, 16))
    );

    /// Over every non-negative f32 bit pattern (finite and +inf), `set` never stores 0x0000, and a finite value never
    /// stores the unset 0x7c00.
    fn check_valid(set: SetDMin, bits: u32) {
        let v = f32::from_bits(bits);
        let h = set(0x0000_03ff, v) >> 16;
        assert_ne!(h, 0x0000, "d_min {v:e} stored 0x0000");
        if v.is_finite() {
            assert_ne!(h, 0x7c00, "finite d_min {v:e} stored as unset");
        }
    }

    #[test]
    fn dmin_unset_property_no_valid_input_stores_zero() {
        validation::prop::run(&(0u32..=0x7f80_0000), |bits| {
            check_valid(sdm, bits);
            Ok(())
        });
        // Around the edges: zero, the f16 subnormal floor, the finite max and the f16 overflow threshold, f32::MAX, +inf.
        for bits in [
            0,
            1,
            0x3300_0000,
            0x337f_ffff,
            0x3380_0000,
            0x3380_0001,
            0x477f_e000,
            0x477f_f000,
            0x7f7f_ffff,
            0x7f80_0000,
        ] {
            check_valid(sdm, bits);
        }
    }

    negative_control!(
    dmin_unset_property_no_valid_input_stores_zero,
    "an unclamped conversion stores f32::MAX as +inf, so the finite-never-unset check must fail",
    expected = "stored as unset",
    check_valid(
        |w, v| insert(w, u32::from(f32_to_f16_bits(v)), 16, 16),
        0x7f7f_ffff
    )
);

    /// `is_unset` holds exactly when bits 16–31 are 0x7c00, whatever the descriptor half: not for −inf (0xfc00), NaNs or
    /// 65504.
    fn check_unset_bits(is_unset: fn(u32) -> bool) {
        for h in 0u32..=0xffff {
            for low in [0u32, 0xffff] {
                let w = h << 16 | low;
                assert_eq!(is_unset(w), h == 0x7c00, "is_unset on d_min bits {h:#06x}");
            }
        }
    }

    #[test]
    fn dmin_unset_test_reads_bits() {
        check_unset_bits(pa_d_min_is_unset);
        assert_eq!(
            PA_D_MIN_SENTINEL.to_bits(),
            0x7f80_0000,
            "the emitted sentinel is +inf, by its bits"
        );
    }

    negative_control!(
        dmin_unset_test_reads_bits,
        "a float test for any infinity takes −inf (0xfc00) as unset, so the bits check must fail",
        expected = "is_unset on d_min bits 0xfc00",
        check_unset_bits(|w| pa_d_min(w).is_infinite())
    );

    /// The unset `d_min` (f16 +inf, 0x7c00, stored by its bits) reads back as f32 +inf, and −inf and NaN halves read
    /// back as themselves: `unpack2x16float` converts every binary16 pattern exactly.
    fn check_non_finite_unpack(unpack: fn(u32) -> [f32; 2]) {
        assert_eq!(
            unpack(PA_D_MIN_UNSET << 16)[1],
            f32::INFINITY,
            "unset d_min reads back"
        );
        assert_eq!(
            unpack(0xfc00_7c00),
            [f32::INFINITY, f32::NEG_INFINITY],
            "±inf halves read back"
        );
        let nan = unpack(0x7e00_fe01);
        assert!(nan[0].is_nan() && nan[1].is_nan(), "NaN halves read back");
    }

    #[test]
    fn dmin_unset_unset_reads_back_as_positive_infinity() {
        check_non_finite_unpack(unpack2x16float);
        assert_eq!(
            pa_d_min(set_d_min_unset(0x03ff)),
            f32::INFINITY,
            "pa_d_min of the unset word"
        );
    }

    negative_control!(
        dmin_unset_unset_reads_back_as_positive_infinity,
        "an unpack that zeroes infinities reads unset as 0.0, so the read-back check must fail",
        expected = "unset d_min reads back",
        check_non_finite_unpack(|w| unpack2x16float(w).map(|x| if x.is_infinite() {
            0.0
        } else {
            x
        }))
    );

    // ---------------------------------------------------------------------------------------------------------------
    // Payload §6's remaining named accessors: `sd_last_symbol_valid` (payload §2: meaningful iff length ≥ 1 and length ≠
    // 127) and `total_substeps_log2` (⌊log₂ total⌋, 0 for total ≤ 1, derived from the exact counter).

    fn check_last_symbol_valid(valid: fn(u32) -> bool) {
        for len in 0u32..=127 {
            assert_eq!(
                valid(len),
                len >= 1 && len != 127,
                "last_symbol valid at length {len}"
            );
        }
    }

    #[test]
    fn sd_accessors_last_symbol_valid_gates_on_word_length() {
        check_last_symbol_valid(sd_last_symbol_valid);
    }

    negative_control!(
    sd_accessors_last_symbol_valid_gates_on_word_length,
    "a gate that trusts a truncated word (127) is not payload §2's, so the validity check must fail",
    expected = "last_symbol valid at length 127",
    check_last_symbol_valid(|len| len >= 1)
);

    /// ⌊log₂ t⌋ by repeated halving, 0 for t ≤ 1.
    fn floor_log2(mut t: u32) -> u32 {
        let mut k = 0;
        while t > 1 {
            t >>= 1;
            k += 1;
        }
        k
    }

    fn check_log2(log2: fn(u32) -> u32) {
        let mut totals = vec![0u32, 1, 2, 3, 4, 1023, 1024, 2047, 2048, u32::MAX];
        totals.extend((0..32).map(|k| 1u32 << k));
        totals.extend((1..32).map(|k| (1u32 << k) - 1));
        for t in totals {
            assert_eq!(log2(t), floor_log2(t), "total_substeps_log2({t})");
        }
    }

    #[test]
    fn sd_accessors_total_substeps_log2_is_floor_log2() {
        check_log2(total_substeps_log2);
    }

    negative_control!(
        sd_accessors_total_substeps_log2_is_floor_log2,
        "32 − clz is ⌊log₂⌋ + 1, so the log2 check must fail",
        expected = "total_substeps_log2(",
        check_log2(|t| 32 - t.leading_zeros())
    );
}

/// The `d_min` store's counters, written from the requirement and telemetry §2, not from the implementation
mod d_min_counters {
    use kernel::payload::roundtrip::{roundtrip_ctl, PackedA};
    use kernel::payload::*;
    use validation::negative_control;

    /// `(dmin_nan_unset, dmin_negative_floored)` as the frame's caller reads them back, cross-checked against the
    /// two atomics as the pair's `Debug` shows them by name, so a `read` that swaps or drops a counter is caught wherever
    /// this is called. The fields are private, so `Debug` is the only view of them besides `read`.
    fn pair(c: &DminCounters) -> (u32, u32) {
        let direct = (
            debug_field(c, "dmin_nan_unset"),
            debug_field(c, "dmin_negative_floored"),
        );
        assert_eq!(
            c.read(),
            direct,
            "DminCounters::read is not (dmin_nan_unset, dmin_negative_floored)"
        );
        direct
    }

    /// The value `c`'s `Debug` gives for the field `name`: the digits after `name: `.
    fn debug_field(c: &DminCounters, name: &str) -> u32 {
        let dbg = format!("{c:?}");
        let key = format!("{name}: ");
        let at = dbg
            .find(&key)
            .unwrap_or_else(|| panic!("DminCounters' Debug has no field {name}: {dbg}"))
            + key.len();
        let digits: String = dbg[at..].chars().take_while(char::is_ascii_digit).collect();
        digits
            .parse()
            .unwrap_or_else(|e| panic!("DminCounters' Debug field {name}: {e}: {dbg}"))
    }

    /// The `d_min` half of a `packed_a` word (payload §2: bits 16–31).
    fn d_min_half(w: u32) -> u32 {
        w >> 16
    }

    /// What the store requires for an f32 input: `(stored f16 bits, counts it adds)`, from the IEEE classification of
    /// the input alone. Only the classes this file's inputs use are listed; a valid value's stored bits are given where
    /// they are fixed (the floor `0x0001`, the unset `0x7C00`) or exact in binary16.
    fn required(bits: u32) -> (u32, (u32, u32)) {
        let v = f32::from_bits(bits);
        if v.is_nan() {
            (0x7c00, (1, 0))
        } else if v < 0.0 {
            (0x0001, (0, 1))
        } else if bits == 0x7f80_0000 {
            (0x7c00, (0, 0))
        } else if v < 2f32.powi(-24) {
            (0x0001, (0, 0))
        } else if v == 1.0 {
            (0x3c00, (0, 0))
        } else if v == 0.5 {
            (0x3800, (0, 0))
        } else if v >= 65504.0 {
            (0x7bff, (0, 0))
        } else {
            panic!("input {bits:#010x} has no listed requirement")
        }
    }

    /// A mixed stream: NaNs and negatives interleaved with valid values, so a packer counting the wrong case, counting
    /// twice, or counting a valid value is caught at the step it does so.
    const STREAM: [u32; 16] = [
        0x3f80_0000, // 1.0
        0x7fc0_0000, // quiet NaN
        0xbf80_0000, // −1.0
        0x8000_0000, // −0.0: a zero distance
        0x0000_0000, // +0.0
        0xff80_0000, // −∞
        0x7f80_0000, // +∞: the unset value itself
        0x7f80_0001, // signalling NaN
        0x8000_0001, // −(smallest f32 subnormal)
        0x3100_0000, // 2⁻²⁹, below the f16 floor
        0x3f00_0000, // 0.5
        0xffc0_0000, // negative quiet NaN
        0x4974_2400, // 1e6, past 65504
        0xc77f_e000, // −65504
        0x7f7f_ffff, // f32::MAX
        0xff7f_ffff, // −f32::MAX
    ];

    type Counted = fn(u32, f32, &DminCounters) -> u32;

    /// `pack_packed_a` as a `d_min` store over `w`'s descriptor half, counting into the caller's `frame`.
    fn pack_store(w: u32, v: f32, frame: &DminCounters) -> u32 {
        pack_packed_a(
            sd_state(w),
            sd_detail(w),
            sd_saturated(w),
            sd_dmin_pair(w),
            sd_last_symbol(w),
            sd_I_max(w),
            sd_departed(w),
            v,
            frame,
        )
    }

    /// Over one fresh frame pair, `set` stores what [`required`] says for each input of [`STREAM`], keeps the descriptor
    /// half, and after every input the pair equals the running tally. `lows` are the descriptor halves to cycle through.
    fn check_stream_over(set: Counted, lows: &[u32]) {
        let c = DminCounters::new();
        assert_eq!(pair(&c), (0, 0), "a new frame's pair starts at zero");
        let mut tally = (0u32, 0u32);
        for (i, &bits) in STREAM.iter().enumerate() {
            let (want, add) = required(bits);
            let low = lows[i % lows.len()];
            let w = set(0x7bff_0000 | low, f32::from_bits(bits), &c);
            assert_eq!(d_min_half(w), want, "input {bits:#010x}: stored d_min bits");
            assert_eq!(w & 0xffff, low, "input {bits:#010x}: descriptor half kept");
            tally = (tally.0 + add.0, tally.1 + add.1);
            assert_eq!(
                pair(&c),
                tally,
                "after input {i} ({bits:#010x}): (dmin_nan_unset, dmin_negative_floored)"
            );
        }
        assert_eq!(
            tally,
            (3, 5),
            "the stream holds three NaNs and five negatives"
        );
    }

    /// [`check_stream_over`] with descriptor halves that exercise every bit of the low half, reserved bits included.
    fn check_stream(set: Counted) {
        check_stream_over(set, &[0x0000, 0x03ff, 0xffff]);
    }

    #[test]
    fn dmin_unset_r288_release_path_stores_and_counts_each_case() {
        check_stream(set_d_min_release);
    }

    /// A release packer that stores the right bits but never counts (its pair is a throwaway).
    #[cfg(feature = "controls")]
    fn stores_only(w: u32, v: f32, _: &DminCounters) -> u32 {
        set_d_min_release(w, v, &DminCounters::new())
    }

    negative_control!(
    dmin_unset_r288_release_path_stores_and_counts_each_case,
    "a packer that stores 0x7C00/0x0001 but increments nothing, so the running tally check must fail",
    expected = "(dmin_nan_unset, dmin_negative_floored)",
    check_stream(stores_only)
);

    // A second control for the same test: counting −0.0 as a negative value (a sign-bit test instead of a comparison).
    negative_control!(
    dmin_unset_r288_release_path_negative_zero_is_not_counted,
    "a packer that counts every sign-bit-set non-NaN input, −0.0 included, so the tally check must fail at −0.0",
    expected = "(dmin_nan_unset, dmin_negative_floored)",
    check_stream(|w, v, c| {
        let out = set_d_min_release(w, v, &DminCounters::new());
        if v.is_nan() {
            c.increment_nan_unset();
        } else if v.is_sign_negative() {
            c.increment_negative_floored();
        }
        out
    })
);

    /// A frame that stored `nans` NaNs and `negs` negatives through the release packer reads back `(nans, negs)` through
    /// `read`, the caller's read-back.
    fn check_read(read: fn(&DminCounters) -> (u32, u32), nans: u32, negs: u32) {
        let c = DminCounters::new();
        for _ in 0..nans {
            set_d_min_release(0, f32::NAN, &c);
        }
        for _ in 0..negs {
            set_d_min_release(0, -1.0, &c);
        }
        assert_eq!(
            read(&c),
            (nans, negs),
            "the caller's read-back: (dmin_nan_unset, dmin_negative_floored)"
        );
    }

    #[test]
    fn dmin_unset_r294_read_returns_nan_then_negative() {
        check_read(DminCounters::read, 0, 0);
        check_read(DminCounters::read, 2, 5);
        check_read(DminCounters::read, 7, 0);
    }

    negative_control!(
        dmin_unset_r294_read_returns_nan_then_negative,
        "a read-back with the counters swapped, so the read-back check must fail",
        expected = "the caller's read-back",
        check_read(
            |c| {
                let (a, b) = c.read();
                (b, a)
            },
            2,
            5
        )
    );

    /// Every bit of the low (descriptor) half, `I_max`'s bits 10–14 and the departed bit 15 included: `set_d_min` stores only
    /// the `d_min` half and
    /// keeps the rest of the word as it was (payload §2).
    const ALL_LOWS: [u32; 3] = [0x0000, 0x03ff, 0xffff];

    /// The descriptor halves `pack_packed_a` can produce: it builds the word from its fields, and every bit of the half
    /// is a field's (`I_max`'s level in 10–14, the `departed` bit in 15), so a `pack_store` round-trip keeps all
    /// sixteen.
    const FIELD_LOWS: [u32; 3] = [0x0000, 0x03ff, 0xffff];

    /// In a release build `set_d_min` and `pack_packed_a` have no assertion and count into the frame pair their caller
    /// passes, exactly as the release packer does. In a debug build they assert first, so only their
    /// valid inputs are exercised here, and those leave the frame's pair at zero. `lows` are the descriptor halves the
    /// store must keep.
    fn check_frame_packer_matches_release(set: Counted, lows: &[u32]) {
        #[cfg(not(debug_assertions))]
        check_stream_over(set, lows);
        #[cfg(debug_assertions)]
        {
            let c = DminCounters::new();
            for &low in lows {
                for &bits in STREAM.iter().filter(|&&b| required(b).1 == (0, 0)) {
                    let w = set(0x7bff_0000 | low, f32::from_bits(bits), &c);
                    assert_eq!(
                        d_min_half(w),
                        required(bits).0,
                        "input {bits:#010x}: stored d_min bits"
                    );
                    assert_eq!(w & 0xffff, low, "input {bits:#010x}: descriptor half kept");
                }
            }
            assert_eq!(
                pair(&c),
                (0, 0),
                "valid inputs: (dmin_nan_unset, dmin_negative_floored)"
            );
        }
    }

    #[test]
    fn dmin_unset_r288_set_d_min_counts_into_the_callers_frame() {
        check_frame_packer_matches_release(set_d_min, &ALL_LOWS);
    }

    #[test]
    fn dmin_unset_r288_pack_packed_a_counts_into_the_callers_frame() {
        check_frame_packer_matches_release(pack_store, &FIELD_LOWS);
    }

    negative_control!(
        dmin_unset_r288_set_d_min_counts_into_the_callers_frame,
        "a packer that counts every store as a NaN, so the pair check must fail",
        expected = "(dmin_nan_unset, dmin_negative_floored)",
        check_frame_packer_matches_release(
            |w, v, c| {
                c.increment_nan_unset();
                set_d_min_release(w, v, &DminCounters::new())
            },
            &ALL_LOWS
        )
    );

    // A second control for `set_d_min`'s check, in both builds: a store that drops bits 10–15 of the descriptor half
    // (`I_max`'s level and the departed bit), so the full-strength descriptor check must fail.
    negative_control!(
        dmin_unset_r288_set_d_min_keeps_reserved_bits,
        "a d_min store that zeroes bits 10–15, so the descriptor-half check must fail",
        expected = "descriptor half kept",
        check_frame_packer_matches_release(|w, v, c| set_d_min(w, v, c) & !0xfc00, &ALL_LOWS)
    );

    negative_control!(
    dmin_unset_r288_pack_packed_a_counts_into_the_callers_frame,
    "a word packer that counts every store as negative in the caller's frame, so the pair check must fail",
    expected = "(dmin_nan_unset, dmin_negative_floored)",
    check_frame_packer_matches_release(
        |w, v, c| {
            c.increment_negative_floored();
            pack_store(w, v, c)
        },
        &FIELD_LOWS
    )
);

    // Release builds only, a second control: a word packer that stores the right bits but counts into a throwaway pair,
    // not the caller's frame. In a debug build the check sees only valid inputs, which count nothing either way.
    #[cfg(not(debug_assertions))]
    negative_control!(
    dmin_unset_r288_pack_packed_a_counts_into_no_other_pair,
    "a packer that counts into a pair of its own, not the caller's frame, so the tally check must fail",
    expected = "(dmin_nan_unset, dmin_negative_floored)",
    check_frame_packer_matches_release(|w, v, _| pack_store(w, v, &DminCounters::new()), &FIELD_LOWS)
);

    /// Debug builds: `store` (with the caller's frame pair) trips its `debug_assert!` for a NaN and for a negative `d_min`
    /// so storage never silently holds either.
    #[cfg(debug_assertions)]
    fn check_debug_asserts(store: Counted) {
        for v in [f32::NAN, -1.0, -f32::MIN_POSITIVE, f32::NEG_INFINITY] {
            let frame = DminCounters::new();
            let tripped = std::panic::catch_unwind(|| store(0, v, &frame)).is_err();
            assert!(
                tripped,
                "d_min {v:e} stored without a debug_assert! failure"
            );
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn dmin_unset_r288_debug_packers_assert_on_nan_and_negative() {
        check_debug_asserts(set_d_min);
        check_debug_asserts(pack_store);
    }

    #[cfg(debug_assertions)]
    negative_control!(
        dmin_unset_r288_debug_packers_assert_on_nan_and_negative,
        "the release packer has no assertion, so the debug-assert check must fail",
        expected = "without a debug_assert! failure",
        check_debug_asserts(set_d_min_release)
    );

    /// Threads sharing one frame's pair, owned by the caller, each storing `PER_THREAD` NaNs and as many
    /// negatives through `set`, leave exactly `THREADS × PER_THREAD` in each counter: an atomic u32 loses no increment
    /// (telemetry §2).
    fn check_concurrent(set: Counted) {
        const THREADS: u32 = 8;
        const PER_THREAD: u32 = 5_000;
        let frame = DminCounters::new();
        std::thread::scope(|s| {
            for t in 0..THREADS {
                let frame = &frame;
                s.spawn(move || {
                    for i in 0..PER_THREAD {
                        let nan = f32::from_bits(0x7fc0_0000 | (t << 8) | (i & 0xff));
                        let neg = -1.0 - i as f32;
                        assert_eq!(d_min_half(set(0, nan, frame)), 0x7c00);
                        assert_eq!(d_min_half(set(0, neg, frame)), 0x0001);
                    }
                });
            }
        });
        assert_eq!(
            pair(&frame),
            (THREADS * PER_THREAD, THREADS * PER_THREAD),
            "concurrent stores: (dmin_nan_unset, dmin_negative_floored)"
        );
    }

    #[test]
    fn dmin_unset_r288_counters_lose_no_concurrent_count() {
        check_concurrent(set_d_min_release);
        #[cfg(not(debug_assertions))]
        {
            check_concurrent(set_d_min);
            check_concurrent(pack_store);
        }
    }

    negative_control!(
    dmin_unset_r288_counters_lose_no_concurrent_count,
    "a packer that drops every NaN count on the odd inputs, so the concurrent total must fall short",
    expected = "concurrent stores: (dmin_nan_unset, dmin_negative_floored)",
    check_concurrent(|w, v, c| {
        let throwaway = DminCounters::new();
        let keep = !v.is_nan() || v.to_bits() & 1 == 0;
        set_d_min_release(w, v, if keep { c } else { &throwaway })
    })
);

    /// Two frames, each with its own pair from its caller: frame 0 stores two NaNs and one negative, frame 1 one
    /// NaN and three negatives, interleaved store by store. Each frame reads back its own counts, and a third, new frame
    /// starts at zero (a frame's counts are its own, never carried over).
    fn check_frames_separate(set: Counted) {
        let frames = [DminCounters::new(), DminCounters::new()];
        let plan: [(usize, f32); 7] = [
            (0, f32::NAN),
            (1, -1.0),
            (1, f32::NAN),
            (0, -2.0),
            (1, -3.0),
            (0, f32::NAN),
            (1, f32::NEG_INFINITY),
        ];
        for (f, v) in plan {
            set(0, v, &frames[f]);
        }
        assert_eq!(
            (pair(&frames[0]), pair(&frames[1])),
            ((2, 1), (1, 3)),
            "each frame's read-back: (dmin_nan_unset, dmin_negative_floored)"
        );
        assert_eq!(
            pair(&DminCounters::new()),
            (0, 0),
            "a new frame starts at zero"
        );
    }

    #[test]
    fn dmin_unset_r294_frames_count_separately() {
        check_frames_separate(set_d_min_release);
        #[cfg(not(debug_assertions))]
        {
            check_frames_separate(set_d_min);
            check_frames_separate(pack_store);
        }
    }

    // The vetoed shape: every store counts into one shared pair, whatever frame the caller passed.
    negative_control!(
    dmin_unset_r294_frames_count_separately,
    "packs that all count into one shared pair, as the vetoed static did, so each frame's read-back check must fail",
    expected = "each frame's read-back",
    {
        let shared = DminCounters::new();
        let frames = [DminCounters::new(), DminCounters::new()];
        let plan: [(usize, f32); 7] = [
            (0, f32::NAN),
            (1, -1.0),
            (1, f32::NAN),
            (0, -2.0),
            (1, -3.0),
            (0, f32::NAN),
            (1, f32::NEG_INFINITY),
        ];
        for (f, v) in plan {
            let _ = &frames[f];
            set_d_min_release(0, v, &shared);
        }
        assert_eq!(
            (pair(&frames[0]), pair(&frames[1])),
            ((2, 1), (1, 3)),
            "each frame's read-back: (dmin_nan_unset, dmin_negative_floored)"
        );
    }
);

    /// `ctl` fails every word whose `d_min` bits hold a value the packer would count (f16 NaNs, negatives) and passes the
    /// clean word, while the caller's frame, which has counted one NaN and one negative of its own, still reads `(1, 1)`:
    /// the check counts into no frame. `ctl` gets the frame so the control can misuse it.
    fn check_repack_counts_nothing(ctl: &dyn Fn(&PackedA, u32, &DminCounters) -> bool) {
        let frame = DminCounters::new();
        set_d_min_release(0, f32::NAN, &frame);
        set_d_min_release(0, -1.0, &frame);
        assert_eq!(pair(&frame), (1, 1), "the frame's own stores");
        let good = pack_packed_a(1, 0, false, 2, 1, 0, false, 0.5, &frame);
        let expected = PackedA::unpack(good);
        for h in [
            0x7c01u32, 0x7e00, 0xfe00, 0xffff, 0x8001, 0xbc00, 0xfbff, 0xfc00,
        ] {
            let observed = (h << 16) | (good & 0xffff);
            assert!(
                !ctl(&expected, observed, &frame),
                "roundtrip_ctl passed a contaminated d_min {h:#06x}"
            );
        }
        assert!(
            ctl(&expected, good, &frame),
            "roundtrip_ctl failed the clean word"
        );
        assert_eq!(
            pair(&frame),
            (1, 1),
            "roundtrip_ctl: the frame's (dmin_nan_unset, dmin_negative_floored)"
        );
    }

    #[test]
    fn dmin_unset_r288_roundtrip_repack_counts_nothing() {
        check_repack_counts_nothing(&|e, w, _| roundtrip_ctl(e, w));
    }

    negative_control!(
    dmin_unset_r288_roundtrip_repack_counts_nothing,
    "a check whose repack stores each observed d_min through the caller's frame, so the unchanged-frame check must fail",
    expected = "roundtrip_ctl: the frame's",
    check_repack_counts_nothing(&|e, w, frame| {
        set_d_min_release(0, pa_d_min(w), frame);
        roundtrip_ctl(e, w)
    })
);

    /// The kernel's sources hold no `static` item ("No mutable statics in the kernel"; an atomic in a plain `static`
    /// is the forbidden shape, so every `static` item counts, not only `static mut`), nor a `thread_local!`. A token
    /// scan: line comments are dropped, and `'static` is a lifetime, not an item.
    fn static_items(path: &str, src: &str) -> Vec<String> {
        let mut found = Vec::new();
        for (n, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let words: Vec<&str> = code
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\'' || c == '!'))
                .collect();
            if words.iter().any(|&w| w == "static" || w == "thread_local!") {
                found.push(format!("{path}:{}: {}", n + 1, line.trim()));
            }
        }
        found
    }

    fn check_no_statics(sources: &[(String, String)]) {
        assert!(!sources.is_empty(), "no kernel sources read");
        let found: Vec<String> = sources
            .iter()
            .flat_map(|(p, s)| static_items(p, s))
            .collect();
        assert!(found.is_empty(), "a static item in the kernel: {found:?}");
    }

    /// Every `.rs` file under `dir`, recursively, as `(path, contents)`.
    fn rust_sources(dir: &std::path::Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                out.extend(rust_sources(&p));
            } else if p.extension().is_some_and(|x| x == "rs") {
                let s = std::fs::read_to_string(&p).unwrap();
                out.push((p.display().to_string(), s));
            }
        }
        out
    }

    #[test]
    fn dmin_unset_r294_kernel_holds_no_static() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let sources = rust_sources(&src);
        assert!(
            sources.iter().any(|(p, _)| p.ends_with("counters.rs")),
            "the scan did not reach payload/counters.rs"
        );
        check_no_statics(&sources);
    }

    negative_control!(
    dmin_unset_r294_kernel_holds_no_static,
    "the vetoed crate-level pair, added to the kernel's sources, so the no-static check must fail",
    expected = "a static item in the kernel",
    {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut sources = rust_sources(&src);
        sources.push((
            "counters.rs (vetoed)".to_owned(),
            "fn f(_: &'static str) {}\npub static DMIN_COUNTERS: DminCounters = DminCounters::new();\n".to_owned(),
        ));
        check_no_statics(&sources);
    }
);

    /// The owner of a frame's pair reuses it for the next frame by resetting it. Frame 1 stores two NaNs and one
    /// negative through `set` and reads back `(2, 1)`; after `reset` the pair reads `(0, 0)`; frame 2 stores one NaN and
    /// three negatives and reads back `(1, 3)`, its own counts only, none carried over from frame 1.
    fn check_reset_reuse(set: Counted, reset: fn(&mut DminCounters)) {
        let mut frame = DminCounters::new();
        for v in [f32::NAN, -1.0, f32::NAN, 0.5] {
            set(0, v, &frame);
        }
        assert_eq!(pair(&frame), (2, 1), "frame 1's read-back");
        reset(&mut frame);
        assert_eq!(
            pair(&frame),
            (0, 0),
            "after reset: (dmin_nan_unset, dmin_negative_floored)"
        );
        for v in [-2.0, f32::NAN, 1.0, f32::NEG_INFINITY, -f32::MIN_POSITIVE] {
            set(0, v, &frame);
        }
        assert_eq!(pair(&frame), (1, 3), "frame 2's read-back after reset");
    }

    #[test]
    fn dmin_unset_r300_reset_reuses_the_pair_for_the_next_frame() {
        check_reset_reuse(set_d_min_release, DminCounters::reset);
        #[cfg(not(debug_assertions))]
        {
            check_reset_reuse(set_d_min, DminCounters::reset);
            check_reset_reuse(pack_store, DminCounters::reset);
        }
    }

    negative_control!(
        dmin_unset_r300_reset_reuses_the_pair_for_the_next_frame,
        "a reset that leaves the counts in place, so the after-reset check must fail",
        expected = "after reset",
        check_reset_reuse(set_d_min_release, |_| {})
    );

    // A second control: a reset that clears only `dmin_nan_unset`.
    negative_control!(
    dmin_unset_r300_reset_clears_both_counters,
    "a reset that clears dmin_nan_unset but keeps dmin_negative_floored, so the after-reset check must fail",
    expected = "after reset",
    check_reset_reuse(set_d_min_release, |c| {
        let (_, negs) = c.read();
        c.reset();
        (0..negs).for_each(|_| c.increment_negative_floored());
    })
);
}

/// The payload's `state` codes on the kernel side, from payload §2's `state` enum (0 escape · 1 bounded · 2 collision
/// · 3 running · 4 sim_failed · 5 decode_failed; codes 6–7 reserved, read as finished and untrusted) and §6's
/// predicates: the generated `STATE_*` constants hold §2's codes, and each predicate classifies every 3-bit code as
/// §2 does. Each test has a registered negative control.
mod state_codes {
    use kernel::payload::*;
    use validation::negative_control;

    /// Payload §2's codes, each constant at its value.
    fn check_codes(got: [u32; 6]) {
        assert_eq!(
            got,
            [0, 1, 2, 3, 4, 5],
            "the STATE_* constants are not payload §2's codes"
        );
    }

    #[test]
    fn state_constants_are_payload_section_2s() {
        check_codes([
            STATE_ESCAPE,
            STATE_BOUNDED,
            STATE_COLLISION,
            STATE_RUNNING,
            STATE_SIM_FAILED,
            STATE_DECODE_FAILED,
        ]);
    }

    negative_control!(
        state_constants_are_payload_section_2s,
        "running and sim_failed exchanged are not §2's codes, so the check must fail",
        expected = "the STATE_* constants are not payload §2's codes",
        check_codes([
            STATE_ESCAPE,
            STATE_BOUNDED,
            STATE_COLLISION,
            STATE_SIM_FAILED,
            STATE_RUNNING,
            STATE_DECODE_FAILED,
        ])
    );

    /// For each 3-bit code: resolved ⇔ 0–2, running ⇔ 3, failed ⇔ 4–7 (sim_failed, decode_failed and the reserved
    /// codes), exactly one of the three.
    fn check_predicates(failed: fn(u32) -> bool) {
        for code in 0..8u32 {
            let w = set_state(0, code);
            assert_eq!(sd_state(w), code, "the state field round-trips");
            let (r, run, f) = (sd_is_resolved_outcome(w), sd_is_running(w), failed(w));
            assert_eq!(r, code <= 2, "code {code}: resolved is not payload §2's");
            assert_eq!(run, code == 3, "code {code}: running is not payload §2's");
            assert_eq!(f, code >= 4, "code {code}: failed is not payload §2's");
            assert_eq!(
                u32::from(r) + u32::from(run) + u32::from(f),
                1,
                "code {code}: not exactly one class"
            );
        }
    }

    #[test]
    fn state_predicates_classify_every_code() {
        check_predicates(sd_is_failed);
    }

    negative_control!(
    state_predicates_classify_every_code,
    "a failed predicate that leaves out the reserved codes 6–7 is not payload §2's, so the check must fail",
    expected = "failed is not payload §2's",
    check_predicates(|w| sd_state(w) == STATE_SIM_FAILED || sd_state(w) == STATE_DECODE_FAILED)
);
}
