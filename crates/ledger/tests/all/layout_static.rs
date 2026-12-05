//! The static layout check (dd_generation_root §5 test 1, §3.8): in each packed word an overlapping pair, an
//! undeclared uncovered bit and a width too narrow for its range each fail generation, naming the word and the bits;
//! the fixture passes (REQ-GEN-003). The width rules (REQ-GEN-028; R-242 as R-247 and R-248 amend it): a u-bits field
//! holds its range, and an unbounded end fits no width; `f16-pair` and `fixed16` take exactly 16 bits and `f32`
//! exactly 32; a vector at a packed location fails; an `f16-pair` range, wherever it sits, lies within ±65504, and an
//! unbounded end needs `overflow`.

use crate::support;

use ledger::gen;
use ledger::schema::{
    Bound, Consumer, EntryBuilder, FieldType, Ledger, Location, Overflow, Provenance, Range, Scale,
    Span, Word,
};
use support::{check_generates, check_refused_naming, entry, fixture, packed};
use validation::negative_control;
use Bound::{Closed, Unbounded};

/// The fixture with `field` moved to bits `offset .. offset + width` of `word`.
fn moved(field: &str, word: &'static str, offset: u32, width: u32) -> Ledger {
    let mut ledger = fixture();
    entry(&mut ledger, field).location = Some(packed(word, offset, width));
    ledger
}

/// The fixture with `fx_word`'s reserved span cut to `width` bits from bit 6.
fn reserving(width: u32) -> Ledger {
    let mut ledger = fixture();
    ledger.words[0].reserved[0].width = width;
    ledger
}

/// The fixture with `field`'s type set to `ty`.
fn typed(field: &str, ty: FieldType) -> Ledger {
    let mut ledger = fixture();
    entry(&mut ledger, field).ty = Some(ty);
    ledger
}

/// The fixture with `field`'s range set to `lo .. hi`, and its `overflow` to `overflow`.
fn ranged(field: &str, lo: Bound, hi: Bound, overflow: Option<Overflow>) -> Ledger {
    let mut ledger = fixture();
    let e = entry(&mut ledger, field);
    e.range = Some(Range { lo, hi });
    e.overflow = overflow;
    ledger
}

/// `fx_vector` as `vector(f16-pair, 3)`, over `lo .. hi` per component, with `overflow`.
fn f16_vector(lo: Bound, hi: Bound, overflow: Option<Overflow>) -> Ledger {
    let mut ledger = ranged("fx_vector", lo, hi, overflow);
    entry(&mut ledger, "fx_vector").ty = Some(FieldType::Vector {
        component: Box::new(FieldType::F16Pair),
        k: 3,
    });
    ledger
}

fn vector(component: FieldType, k: u32) -> FieldType {
    FieldType::Vector {
        component: Box::new(component),
        k,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// REQ-GEN-003: disjointness and coverage.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn layout_static_fixture_passes() {
    check_generates(&fixture());
}

negative_control!(
    layout_static_fixture_passes,
    "an overlapping pair fails the layout, so the passes check must fail on it",
    expected = "generation refused",
    check_generates(&moved("fx_detail", "fx_word", 2, 2))
);

#[test]
fn layout_static_overlap_names_word_and_bits() {
    // `fx_detail` moved from 3–4 to 2–3 overlaps `fx_enum` (0–2) at bit 2, and leaves bit 4 uncovered.
    check_refused_naming(
        &moved("fx_detail", "fx_word", 2, 2),
        &["word `fx_word`: `fx_enum` and `fx_detail` overlap at bits 2–2"],
    );
    check_refused_naming(
        &moved("fx_flag", "fx_word", 6, 1),
        &["word `fx_word`: `reserved` and `fx_flag` overlap at bits 6–6"],
    );
    // Two fields on exactly the same bits overlap on all of them, and the refusal names both.
    check_refused_naming(
        &moved("fx_detail", "fx_word", 0, 3),
        &["word `fx_word`: `fx_enum` and `fx_detail` overlap at bits 0–2"],
    );
}

negative_control!(
    layout_static_overlap_names_word_and_bits,
    "the fixture's own layout has no overlap, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(&moved("fx_detail", "fx_word", 3, 2), &["overlap"])
);

#[test]
fn layout_static_uncovered_bits_name_word_and_bits() {
    check_refused_naming(
        &reserving(7),
        &["word `fx_word`: bits 13–15 are neither covered by a field nor reserved"],
    );
    // A gap between two fields, with no reserved span near it, is uncovered too.
    check_refused_naming(
        &moved("fx_detail", "fx_word", 2, 2),
        &["word `fx_word`: bits 4–4 are neither covered by a field nor reserved"],
    );
    // A word with no field at all is uncovered throughout.
    let mut empty = fixture();
    empty
        .entries
        .retain(|e| !matches!(e.name, Some("fx_u16" | "fx_derived")));
    check_refused_naming(
        &empty,
        &["word `fx_times`: bits 0–15 are neither covered by a field nor reserved"],
    );
}

negative_control!(
    layout_static_uncovered_bits_name_word_and_bits,
    "the full reserved span covers every bit, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(&reserving(10), &["neither covered"])
);

#[test]
fn layout_static_outside_or_undeclared_word_names_the_field() {
    check_refused_naming(
        &moved("fx_u16", "fx_times", 8, 16),
        &["word `fx_times`: `fx_u16` at bits 8–23 reaches past the word's 16 declared bits"],
    );
    check_refused_naming(
        &moved("fx_flag", "fx_nowhere", 0, 1),
        &["field `fx_flag` is placed in undeclared word `fx_nowhere`"],
    );
}

negative_control!(
    layout_static_outside_or_undeclared_word_names_the_field,
    "bits 0–15 lie inside `fx_times`, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(&moved("fx_u16", "fx_times", 0, 16), &["reaches past"])
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-GEN-028: widths against ranges.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn layout_static_too_narrow_names_word_and_bits() {
    let narrow = "word `fx_word`: `fx_enum` at bits 0–2 is 3 bit(s) wide, too narrow for its range";
    let cases = [
        (Closed(0.0), Closed(8.0), "[0, 8]"),
        (Closed(-1.0), Closed(5.0), "[-1, 5]"),
        (Closed(0.0), Unbounded, "[0, inf)"),
        (Unbounded, Closed(5.0), "(-inf, 5]"),
    ];
    for (lo, hi, range) in cases {
        let ledger = ranged("fx_enum", lo, hi, None);
        check_refused_naming(&ledger, &[&format!("{narrow} {range}")]);
    }
}

negative_control!(
    layout_static_too_narrow_names_word_and_bits,
    "[0, 7] fits 3 bits, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        &ranged("fx_enum", Closed(0.0), Closed(7.0), None),
        &["too narrow"]
    )
);

#[test]
fn layout_static_float_types_take_their_exact_width() {
    let cases = [
        (
            "fx_enum",
            FieldType::Fixed16,
            "`fx_enum` at bits 0–2 is fixed16, which takes exactly 16 bits, not 3",
        ),
        (
            "fx_flag",
            FieldType::F16Pair,
            "`fx_flag` at bits 5–5 is f16-pair, which takes exactly 16 bits, not 1",
        ),
        (
            "fx_u16",
            FieldType::F32,
            "`fx_u16` at bits 0–15 is f32, which takes exactly 32 bits, not 16",
        ),
        (
            "fx_f32",
            FieldType::F16Pair,
            "`fx_f32` at bits 0–31 is f16-pair, which takes exactly 16 bits, not 32",
        ),
    ];
    for (field, ty, message) in cases {
        check_refused_naming(&typed(field, ty), &[message]);
    }
}

negative_control!(
    layout_static_float_types_take_their_exact_width,
    "fixed16 at 16 bits is exact and has no range test, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(&typed("fx_u16", FieldType::Fixed16), &["takes exactly"])
);

#[test]
fn layout_static_vector_at_a_packed_location_fails_naming_its_type() {
    check_refused_naming(
        &typed("fx_u16", vector(FieldType::UBits, 2)),
        &["word `fx_times`: `fx_u16` at bits 0–15 has type vector(u-bits, 2), which the width check does not accept"],
    );
}

negative_control!(
    layout_static_vector_at_a_packed_location_fails_naming_its_type,
    "a vector at a scalar index is not at a packed location, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        &typed("fx_vector", vector(FieldType::UBits, 2)),
        &["does not accept"]
    )
);

#[test]
fn layout_static_f16_range_beyond_65504_fails() {
    let beyond = "f16-pair field `fx_half` has range (0, 70000], beyond f16's finite range ±65504";
    check_refused_naming(
        &ranged("fx_half", Bound::Open(0.0), Closed(70000.0), None),
        &[&format!("word `fx_pair`, bits 0–15: {beyond}")],
    );
    check_refused_naming(
        &f16_vector(Closed(-65505.0), Closed(1.0), None),
        &["entry `fx_vector`: f16-pair field `fx_vector` has range [-65505, 1], beyond"],
    );
}

negative_control!(
    layout_static_f16_range_beyond_65504_fails,
    "±65504 is f16's finite range itself, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        &f16_vector(Closed(-65504.0), Closed(65504.0), None),
        &["beyond"]
    )
);

#[test]
fn layout_static_f16_unbounded_end_without_overflow_fails() {
    check_refused_naming(
        &ranged("fx_half", Bound::Open(0.0), Unbounded, None),
        &["word `fx_pair`, bits 0–15: f16-pair field `fx_half` has an unbounded end in its range (0, inf) and states no `overflow`"],
    );
    check_refused_naming(
        &f16_vector(Unbounded, Closed(1.0), None),
        &["entry `fx_vector`: f16-pair field `fx_vector` has an unbounded end"],
    );
}

negative_control!(
    layout_static_f16_unbounded_end_without_overflow_fails,
    "an unbounded end with `overflow` is allowed, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_refused_naming(
        &ranged(
            "fx_half",
            Bound::Open(0.0),
            Unbounded,
            Some(Overflow::Saturate)
        ),
        &["unbounded end"]
    )
);

#[test]
fn layout_static_f16_unbounded_end_with_overflow_passes() {
    for overflow in [Overflow::Saturate, Overflow::Inf] {
        check_generates(&ranged(
            "fx_half",
            Bound::Open(0.0),
            Unbounded,
            Some(overflow),
        ));
        check_generates(&f16_vector(Unbounded, Unbounded, Some(overflow)));
    }
}

negative_control!(
    layout_static_f16_unbounded_end_with_overflow_passes,
    "without `overflow` an unbounded end fails, so the passes check must fail on it",
    expected = "generation refused",
    check_generates(&ranged("fx_half", Bound::Open(0.0), Unbounded, None))
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-GEN-030: §3.8's `f16` type (R-312), one binary16 value at a packed location of exactly 16 bits, under R-248's
// range rules; never at a scalar index, derived, or a vector's component. The static check is the driver's, before any
// emitter runs, so these generate with no emitter; the generated accessors are `quad_reduction.rs`'s.

/// Generation from `ledger`, the static check alone (no emitter), is refused, naming each of `names`.
fn check_f16_refused(ledger: &Ledger, names: &[&str]) {
    let message = match ledger::gen::generate(ledger, &[]) {
        Ok(_) => panic!("generation was not refused"),
        Err(error) => error.to_string(),
    };
    for name in names {
        assert!(
            message.contains(name),
            "generation refused, but its message does not name `{name}`: {message}"
        );
    }
}

/// Generation from `ledger`, the static check alone, succeeds.
fn check_f16_generates(ledger: &Ledger) {
    if let Err(error) = ledger::gen::generate(ledger, &[]) {
        panic!("generation refused: {error}");
    }
}

/// The fixture with `fx_half` (bits 0–15 of `fx_pair`, over (0, 1000]) typed `f16`, at `location`.
fn f16_at(location: ledger::schema::Location) -> Ledger {
    let mut ledger = typed("fx_half", FieldType::F16);
    entry(&mut ledger, "fx_half").location = Some(location);
    ledger
}

/// The fixture with `fx_half` typed `f16`, over `lo .. hi`, with `overflow`.
fn f16_ranged(lo: Bound, hi: Bound, overflow: Option<Overflow>) -> Ledger {
    let mut ledger = ranged("fx_half", lo, hi, overflow);
    entry(&mut ledger, "fx_half").ty = Some(FieldType::F16);
    ledger
}

#[test]
fn layout_static_f16_type_takes_exactly_16_bits() {
    // `fx_half` cut to 15 bits leaves bit 15 uncovered; widened to 17 it overlaps `fx_fixed` at bit 16.
    check_f16_refused(
        &f16_at(packed("fx_pair", 0, 15)),
        &["word `fx_pair`: `fx_half` at bits 0–14 is f16, which takes exactly 16 bits, not 15"],
    );
    check_f16_refused(
        &f16_at(packed("fx_pair", 0, 17)),
        &["word `fx_pair`: `fx_half` at bits 0–16 is f16, which takes exactly 16 bits, not 17"],
    );
    check_f16_generates(&f16_at(packed("fx_pair", 0, 16)));
}

negative_control!(
    layout_static_f16_type_takes_exactly_16_bits,
    "a 16-bit f16 field generates, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_f16_refused(&f16_at(packed("fx_pair", 0, 16)), &["fx_half"])
);

#[test]
fn layout_static_f16_type_off_a_packed_location_fails() {
    // At a scalar index, and derived; `fx_pair`'s bits 0–15 are then uncovered, which is reported too.
    check_f16_refused(
        &f16_at(ledger::schema::Location::Scalar(9)),
        &["entry `fx_half`: f16 field `fx_half` is not at a packed location"],
    );
    check_f16_refused(
        &f16_at(ledger::schema::Location::Derived {
            from: vec!["fx_u16"],
        }),
        &["entry `fx_half`: f16 field `fx_half` is not at a packed location"],
    );
}

negative_control!(
    layout_static_f16_type_off_a_packed_location_fails,
    "an f16 at its packed location generates, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_f16_refused(&f16_at(packed("fx_pair", 0, 16)), &["fx_half"])
);

#[test]
fn layout_static_f16_type_as_a_vector_component_fails() {
    check_f16_refused(
        &typed("fx_vector", vector(FieldType::F16, 3)),
        &["entry `fx_vector`: vector field `fx_vector` has f16 components"],
    );
}

negative_control!(
    layout_static_f16_type_as_a_vector_component_fails,
    "a vector of f16-pair components, the vector of halves, generates, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_f16_refused(
        &typed("fx_vector", vector(FieldType::F16Pair, 3)),
        &["fx_vector"]
    )
);

#[test]
fn layout_static_f16_type_range_beyond_65504_fails() {
    for (lo, hi, range) in [
        (Bound::Open(0.0), Closed(65505.0), "(0, 65505]"),
        (Closed(-70000.0), Closed(1.0), "[-70000, 1]"),
    ] {
        check_f16_refused(
            &f16_ranged(lo, hi, None),
            &[&format!(
                "word `fx_pair`, bits 0–15: f16 field `fx_half` has range {range}, beyond f16's finite range ±65504"
            )],
        );
    }
}

negative_control!(
    layout_static_f16_type_range_beyond_65504_fails,
    "±65504 is f16's finite range itself, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_f16_refused(
        &f16_ranged(Closed(-65504.0), Closed(65504.0), None),
        &["beyond"]
    )
);

#[test]
fn layout_static_f16_type_unbounded_end_without_overflow_fails() {
    for (lo, hi, range) in [
        (Bound::Open(0.0), Unbounded, "(0, inf)"),
        (Unbounded, Closed(1.0), "(-inf, 1]"),
    ] {
        check_f16_refused(
            &f16_ranged(lo, hi, None),
            &[&format!(
                "word `fx_pair`, bits 0–15: f16 field `fx_half` has an unbounded end in its range {range} and states no `overflow`"
            )],
        );
    }
}

negative_control!(
    layout_static_f16_type_unbounded_end_without_overflow_fails,
    "an unbounded end with `overflow` is allowed, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_f16_refused(
        &f16_ranged(Bound::Open(0.0), Unbounded, Some(Overflow::Inf)),
        &["unbounded end"]
    )
);

#[test]
fn layout_static_f16_type_within_range_or_with_overflow_passes() {
    check_f16_generates(&f16_ranged(Closed(-65504.0), Closed(65504.0), None));
    for overflow in [Overflow::Saturate, Overflow::Inf] {
        check_f16_generates(&f16_ranged(Unbounded, Unbounded, Some(overflow)));
    }
}

negative_control!(
    layout_static_f16_type_within_range_or_with_overflow_passes,
    "without `overflow` an unbounded end fails, so the passes check must fail on it",
    expected = "generation refused",
    check_f16_generates(&f16_ranged(Bound::Open(0.0), Unbounded, None))
);

const F16_MAX: f64 = 65504.0;

/// The citation of these fixtures' own range, which declares it.
const QA_DECLARED: &str =
    "qa fixture: the range under test (dd_generation_root §3.8 `declared(lo, hi, citation)`)";

fn word(name: &'static str, bits: u32, reserved: &[(u32, u32)]) -> Word {
    Word {
        name,
        bits,
        reserved: reserved
            .iter()
            .map(|&(offset, width)| Span { offset, width })
            .collect(),
    }
}

fn at(word: &'static str, offset: u32, width: u32) -> Location {
    Location::Packed {
        word,
        offset,
        width,
    }
}

fn closed(lo: f64, hi: f64) -> Range {
    Range {
        lo: Bound::Closed(lo),
        hi: Bound::Closed(hi),
    }
}

fn field(name: &'static str, location: Location, ty: FieldType, range: Range) -> EntryBuilder {
    EntryBuilder::new(name)
        .location(location)
        .ty(ty)
        .scale(Scale::Lin)
        .range(range)
        .provenance(Provenance::Kernel)
        .consumers(&[Consumer::Render, Consumer::Export, Consumer::Debug])
}

fn ledger_of(words: Vec<Word>, entries: Vec<EntryBuilder>) -> Ledger {
    Ledger { words, entries }
}

/// Generation succeeds.
fn passes(ledger: &Ledger) {
    if let Err(e) = gen::generate(ledger, gen::EMITTERS) {
        panic!("qa: layout refused: {e}");
    }
}

/// Generation is refused, and one line of the message carries every one of `needles` (the word or entry, the field,
/// the bits, ...).
fn refused(ledger: &Ledger, needles: &[&str]) {
    let message = match gen::generate(ledger, gen::EMITTERS) {
        Ok(_) => panic!("qa: layout not refused"),
        Err(e) => e.to_string(),
    };
    assert!(
        message
            .lines()
            .any(|line| needles.iter().all(|n| line.contains(n))),
        "qa: refused, but no line names all of {needles:?}: {message}"
    );
}

/// A 64-bit word with a u-bits field over `range` at bits 0..width, the rest reserved.
fn ubits_in_64(width: u32, range: Range, overflow: Option<Overflow>) -> Ledger {
    let mut e = field("qa_u", at("qa_64", 0, width), FieldType::UBits, range);
    e.overflow = overflow;
    ledger_of(vec![word("qa_64", 64, &[(width, 64 - width)])], vec![e])
}

#[test]
fn layout_static_ubits_width_boundary_is_2_pow_w_minus_1() {
    for w in 1..=32u32 {
        let max = (1u64 << w) - 1;
        passes(&ubits_in_64(w, closed(0.0, max as f64), None));
        refused(
            &ubits_in_64(w, closed(0.0, (max + 1) as f64), None),
            &["qa_64", "qa_u", "0", &(w - 1).to_string()],
        );
    }
}

negative_control!(
    layout_static_ubits_width_boundary_is_2_pow_w_minus_1,
    "[0, 2^8 - 1] fits 8 bits, so the refusal check must fail on it",
    expected = "qa: layout not refused",
    refused(&ubits_in_64(8, closed(0.0, 255.0), None), &["qa_u"])
);

#[test]
fn layout_static_ubits_negative_or_unbounded_end_fits_no_width() {
    // Least value below 0.
    refused(
        &ubits_in_64(8, closed(-1.0, 0.0), None),
        &["qa_64", "qa_u", "0", "7"],
    );
    // An unbounded end fits no width, not even 32 bits...
    let up = Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Unbounded,
    };
    let down = Range {
        lo: Bound::Unbounded,
        hi: Bound::Closed(0.0),
    };
    refused(&ubits_in_64(32, up, None), &["qa_64", "qa_u", "0", "31"]);
    refused(&ubits_in_64(32, down, None), &["qa_64", "qa_u", "0", "31"]);
    // ... and `overflow` (an f16-pair key) does not license it on a u-bits field.
    for o in [Overflow::Saturate, Overflow::Inf] {
        refused(&ubits_in_64(32, up, Some(o)), &["qa_64", "qa_u"]);
    }
}

negative_control!(
    layout_static_ubits_negative_or_unbounded_end_fits_no_width,
    "[0, 2^32 - 1] is bounded and fits 32 bits, so the refusal check must fail on it",
    expected = "qa: layout not refused",
    refused(&ubits_in_64(32, closed(0.0, 4294967295.0), None), &["qa_u"])
);

// float types take their exact width, with no range-against-width test

/// A 64-bit word with a field of type `ty` over `range` at bits 0..width, the rest reserved.
fn typed_in_64(ty: FieldType, width: u32, range: Range) -> Ledger {
    // The range under test is declared, so (−∞, ∞) is not a gap.
    let mut e = field("qa_f", at("qa_64", 0, width), ty, range).cited(QA_DECLARED);
    e.overflow = Some(Overflow::Saturate);
    ledger_of(vec![word("qa_64", 64, &[(width, 64 - width)])], vec![e])
}

fn unbounded() -> Range {
    Range {
        lo: Bound::Unbounded,
        hi: Bound::Unbounded,
    }
}

#[test]
fn layout_static_float_types_take_exactly_their_width() {
    // Ranges no 16- or 32-bit unsigned field could hold: the float types have no range-against-width test.
    let cases = [
        (
            FieldType::F16Pair,
            16,
            closed(-F16_MAX, F16_MAX),
            "f16-pair",
        ),
        (FieldType::Fixed16, 16, closed(-1.0e9, 1.0e9), "fixed16"),
        (FieldType::F32, 32, unbounded(), "f32"),
    ];
    for (ty, exact, range, name) in cases {
        passes(&typed_in_64(ty.clone(), exact, range));
        for width in [1, exact - 1, exact + 1, 2 * exact] {
            refused(
                &typed_in_64(ty.clone(), width, range),
                &["qa_64", "qa_f", name, "0", &(width - 1).to_string()],
            );
        }
    }
    // f16-pair and fixed16 are not interchangeable with f32's 32.
    refused(
        &typed_in_64(FieldType::F32, 16, unbounded()),
        &["qa_f", "f32"],
    );
}

negative_control!(
    layout_static_float_types_take_exactly_their_width,
    "f32 at exactly 32 bits passes whatever its range, so the refusal check must fail on it",
    expected = "qa: layout not refused",
    refused(&typed_in_64(FieldType::F32, 32, unbounded()), &["qa_f"])
);

#[test]
fn layout_static_vector_at_a_packed_location_is_refused_naming_its_type() {
    let components = [
        (FieldType::UBits, 8, closed(0.0, 1.0)),
        (FieldType::F32, 32, closed(-1.0, 1.0)),
        (FieldType::F16Pair, 16, closed(-1.0, 1.0)),
        (FieldType::Fixed16, 16, closed(0.0, 1.0)),
    ];
    for (component, bits, range) in components {
        // k components side by side: the width a packed vector would need if it were allowed.
        let ty = vector(component, 2);
        refused(
            &typed_in_64(ty, 2 * bits, range),
            &["qa_64", "qa_f", "vector"],
        );
    }
}

negative_control!(
    layout_static_vector_at_a_packed_location_is_refused_naming_its_type,
    "a vector at a scalar index is not at a packed location, so the refusal check must fail on it",
    expected = "qa: layout not refused",
    refused(
        &ledger_of(
            vec![],
            vec![field(
                "qa_vec",
                Location::Scalar(0),
                vector(FieldType::F32, 3),
                closed(-1.0, 1.0)
            )]
        ),
        &["qa_vec"]
    )
);

// an f16-pair range lies within ±65504, wherever it sits

/// A ledger holding one field `qa_h` of type `ty` over `range` at `place` (0 packed, 1 scalar index, 2 derived), with
/// `overflow`.
fn f16_pair_at(place: u8, ty: FieldType, range: Range, overflow: Option<Overflow>) -> Ledger {
    let (words, location, mut entries) = match place {
        0 => (vec![word("qa_p", 16, &[])], at("qa_p", 0, 16), vec![]),
        1 => (vec![], Location::Scalar(0), vec![]),
        _ => (
            vec![],
            Location::Derived {
                from: vec!["qa_src"],
            },
            vec![field(
                "qa_src",
                Location::Scalar(0),
                FieldType::F32,
                closed(0.0, 1.0),
            )],
        ),
    };
    // The range under test is declared, so (−∞, ∞) is not a gap.
    let mut e = field("qa_h", location, ty, range).cited(QA_DECLARED);
    e.overflow = overflow;
    entries.push(e);
    ledger_of(words, entries)
}

fn f16_vec() -> FieldType {
    vector(FieldType::F16Pair, 2)
}

#[test]
fn layout_static_f16_range_beyond_65504_is_refused_wherever_it_sits() {
    for place in 0..3 {
        // f16's finite range itself passes, closed or open.
        passes(&f16_pair_at(
            place,
            FieldType::F16Pair,
            closed(-F16_MAX, F16_MAX),
            None,
        ));
        let open = Range {
            lo: Bound::Open(-F16_MAX),
            hi: Bound::Open(F16_MAX),
        };
        passes(&f16_pair_at(place, FieldType::F16Pair, open, None));
        // Just past either end fails, even with `overflow` stated.
        for range in [
            closed(0.0, 65504.5),
            closed(-65505.0, 0.0),
            closed(1.0e6, 2.0e6),
        ] {
            refused(
                &f16_pair_at(place, FieldType::F16Pair, range, None),
                &["qa_h"],
            );
            refused(
                &f16_pair_at(place, FieldType::F16Pair, range, Some(Overflow::Inf)),
                &["qa_h"],
            );
        }
    }
    // Per component for a vector of f16-pair (packed vectors fail anyway, so scalar and derived).
    for place in 1..3 {
        passes(&f16_pair_at(
            place,
            f16_vec(),
            closed(-F16_MAX, F16_MAX),
            None,
        ));
        refused(
            &f16_pair_at(place, f16_vec(), closed(0.0, 70000.0), None),
            &["qa_h"],
        );
    }
    // The packed finding names the word and the bits.
    refused(
        &f16_pair_at(0, FieldType::F16Pair, closed(0.0, 70000.0), None),
        &["qa_p", "qa_h", "0", "15"],
    );
    // fixed16 is not binary16: no ±65504 rule.
    passes(&f16_pair_at(
        0,
        FieldType::Fixed16,
        closed(0.0, 1.0e6),
        None,
    ));
}

negative_control!(
    layout_static_f16_range_beyond_65504_is_refused_wherever_it_sits,
    "[-65504, 65504] is f16's finite range, so the refusal check must fail on it",
    expected = "qa: layout not refused",
    refused(
        &f16_pair_at(1, FieldType::F16Pair, closed(-F16_MAX, F16_MAX), None),
        &["qa_h"]
    )
);

#[test]
fn layout_static_f16_unbounded_end_needs_overflow() {
    let ranges = [
        Range {
            lo: Bound::Closed(0.0),
            hi: Bound::Unbounded,
        },
        Range {
            lo: Bound::Unbounded,
            hi: Bound::Closed(0.0),
        },
        unbounded(),
    ];
    for place in 0..3 {
        for range in ranges {
            refused(
                &f16_pair_at(place, FieldType::F16Pair, range, None),
                &["qa_h"],
            );
            for o in [Overflow::Saturate, Overflow::Inf] {
                passes(&f16_pair_at(place, FieldType::F16Pair, range, Some(o)));
                if place > 0 {
                    passes(&f16_pair_at(place, f16_vec(), range, Some(o)));
                }
            }
            if place > 0 {
                refused(&f16_pair_at(place, f16_vec(), range, None), &["qa_h"]);
            }
        }
        // `overflow` licenses the unbounded end, not a finite end beyond ±65504.
        let mixed = Range {
            lo: Bound::Closed(-70000.0),
            hi: Bound::Unbounded,
        };
        refused(
            &f16_pair_at(place, FieldType::F16Pair, mixed, Some(Overflow::Saturate)),
            &["qa_h"],
        );
    }
    refused(
        &f16_pair_at(0, FieldType::F16Pair, unbounded(), None),
        &["qa_p", "qa_h", "0", "15", "overflow"],
    );
}

negative_control!(
    layout_static_f16_unbounded_end_needs_overflow,
    "an unbounded end with `overflow: inf` stated is allowed, so the refusal check must fail on it",
    expected = "qa: layout not refused",
    refused(
        &f16_pair_at(0, FieldType::F16Pair, unbounded(), Some(Overflow::Inf)),
        &["qa_h"]
    )
);

/// A u-bits field holds integers, so an open end is the next integer inside it: `[0, 2^w)` and `(-1, 2^w - 1]` hold
/// exactly `0 ..= 2^w - 1` and fit `w` bits; `[0, 2^w + 1)` and `(-2, 2^w - 1]` do not.
fn open_ubits(w: u32, lo: Bound, hi: Bound) -> Ledger {
    ubits_in_64(w, Range { lo, hi }, None)
}

#[test]
fn layout_static_ubits_open_ends_hold_the_integers_inside() {
    for w in [1u32, 4, 16] {
        let top = (1u64 << w) as f64;
        passes(&open_ubits(w, Bound::Closed(0.0), Bound::Open(top)));
        passes(&open_ubits(w, Bound::Open(-1.0), Bound::Closed(top - 1.0)));
        passes(&open_ubits(w, Bound::Open(-1.0), Bound::Open(top)));
        refused(
            &open_ubits(w, Bound::Closed(0.0), Bound::Open(top + 1.0)),
            &["qa_64", "qa_u"],
        );
        refused(
            &open_ubits(w, Bound::Open(-2.0), Bound::Closed(top - 1.0)),
            &["qa_64", "qa_u"],
        );
    }
}

negative_control!(
    layout_static_ubits_open_ends_hold_the_integers_inside,
    "(-1, 16) holds 0..=15, which fits 4 bits, so the refusal check must fail on it",
    expected = "qa: layout not refused",
    refused(
        &open_ubits(4, Bound::Open(-1.0), Bound::Open(16.0)),
        &["qa_u"]
    )
);

/// The bits an overlap line names after its first `bits`: each number `a`, or run `a–b` (inclusive), expanded.
fn named_bits(line: &str) -> Vec<u32> {
    let Some((_, rest)) = line.split_once("bits") else {
        return Vec::new();
    };
    let mut bits = Vec::new();
    let tokens = rest.split(|c: char| !(c.is_ascii_digit() || c == '–' || c == '-'));
    for token in tokens.filter(|t| t.chars().any(|c| c.is_ascii_digit())) {
        let mut ends = token
            .split(['–', '-'])
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<u32>().unwrap());
        if let Some(lo) = ends.next() {
            let hi = ends.next().unwrap_or(lo);
            bits.extend(lo..=hi);
        }
    }
    bits
}

fn ubits_at(name: &'static str, offset: u32, width: u32) -> EntryBuilder {
    EntryBuilder::new(name)
        .location(Location::Packed {
            word: "qa_t",
            offset,
            width,
        })
        .ty(FieldType::UBits)
        .scale(Scale::Lin)
        .range(Range {
            lo: Bound::Closed(0.0),
            hi: Bound::Closed(((1u64 << width) - 1) as f64),
        })
        .provenance(Provenance::Kernel)
        .consumers(&[Consumer::Render, Consumer::Export, Consumer::Debug])
}

/// `qa_t` (8 bits, `reserved` spans as given) with fields at the given `(offset, width)`.
fn eight_bit_layout(reserved: &[(u32, u32)], fields: &[(&'static str, u32, u32)]) -> Ledger {
    Ledger {
        words: vec![Word {
            name: "qa_t",
            bits: 8,
            reserved: reserved
                .iter()
                .map(|&(offset, width)| Span { offset, width })
                .collect(),
        }],
        entries: fields.iter().map(|&(n, o, w)| ubits_at(n, o, w)).collect(),
    }
}

/// Generation is refused; every overlap line names word `qa_t`; the overlap lines together name exactly `expected`.
fn overlap_names_exactly(ledger: &Ledger, expected: &[u32]) {
    let message = match gen::generate(ledger, gen::EMITTERS) {
        Ok(_) => panic!("qa: layout not refused"),
        Err(e) => e.to_string(),
    };
    let lines: Vec<&str> = message.lines().filter(|l| l.contains("overlap")).collect();
    assert!(
        !lines.is_empty() && lines.iter().all(|l| l.contains("qa_t")),
        "qa: no overlap line naming the word: {message}"
    );
    let mut named: Vec<u32> = lines.iter().flat_map(|l| named_bits(l)).collect();
    named.sort_unstable();
    named.dedup();
    assert!(
        named == expected,
        "qa: overlap bits named {named:?}, not {expected:?}: {message}"
    );
}

#[test]
fn layout_static_three_way_overlap_names_exactly_the_shared_bits() {
    // `qa_a` 0–7, `qa_b` 2–5, `qa_c` 4–6: bits 2–6 are claimed twice or more; 0–1 and 7 once.
    overlap_names_exactly(
        &eight_bit_layout(&[], &[("qa_a", 0, 8), ("qa_b", 2, 4), ("qa_c", 4, 3)]),
        &[2, 3, 4, 5, 6],
    );
}

negative_control!(
    layout_static_three_way_overlap_names_exactly_the_shared_bits,
    "`qa_c` at 5–7 shares bit 7 too, so the exact-bits check must fail on 2–6",
    expected = "qa: overlap bits named",
    overlap_names_exactly(
        &eight_bit_layout(&[], &[("qa_a", 0, 8), ("qa_b", 2, 4), ("qa_c", 5, 3)]),
        &[2, 3, 4, 5, 6],
    )
);

#[test]
fn layout_static_split_pair_overlap_names_exactly_the_shared_bits() {
    // Reserved bit 3; `qa_a` 0–7 overlaps it at 3, `qa_b` at 1–2 and `qa_c` at 5–6; bits 0, 4 and 7 are `qa_a`'s alone.
    overlap_names_exactly(
        &eight_bit_layout(&[(3, 1)], &[("qa_a", 0, 8), ("qa_b", 1, 2), ("qa_c", 5, 2)]),
        &[1, 2, 3, 5, 6],
    );
}

negative_control!(
    layout_static_split_pair_overlap_names_exactly_the_shared_bits,
    "`qa_c` at 4–6 shares bit 4 too, so the exact-bits check must fail",
    expected = "qa: overlap bits named",
    overlap_names_exactly(
        &eight_bit_layout(&[(3, 1)], &[("qa_a", 0, 8), ("qa_b", 1, 2), ("qa_c", 4, 3)]),
        &[1, 2, 3, 5, 6],
    )
);
// ---------------------------------------------------------------------------------------------------------------
// The f16 type through the whole generation driver (every emitter), on a ledger of the test's own.

fn f16_entry(name: &'static str, location: Location, ty: FieldType, range: Range) -> EntryBuilder {
    EntryBuilder::new(name)
        .location(location)
        .ty(ty)
        .scale(Scale::Lin)
        .range(range)
        .provenance(Provenance::Kernel)
        .consumers(&[Consumer::Debug])
}

fn half_word_at(offset: u32, width: u32) -> Location {
    Location::Packed {
        word: "t_word",
        offset,
        width,
    }
}

/// One 32-bit word: the f16 field `t_half` at `half_at`, with `rest` covering the other bits.
fn half_ledger(
    half_at: Location,
    half_ty: FieldType,
    range: Range,
    overflow: Option<Overflow>,
    rest: Vec<EntryBuilder>,
    reserved: Vec<Span>,
) -> Ledger {
    // The range under test is declared, so (−∞, ∞) is not a gap.
    let mut half =
        f16_entry("t_half", half_at, half_ty, range).cited("fixture: the range under test");
    if let Some(o) = overflow {
        half = half.overflow(o);
    }
    let mut entries = vec![half];
    entries.extend(rest);
    Ledger {
        words: vec![Word {
            name: "t_word",
            bits: 32,
            reserved,
        }],
        entries,
    }
}

fn low_half(range: Range, overflow: Option<Overflow>) -> Ledger {
    half_ledger(
        half_word_at(0, 16),
        FieldType::F16,
        range,
        overflow,
        vec![f16_entry(
            "t_count",
            half_word_at(16, 16),
            FieldType::UBits,
            Range::int(0, 65535),
        )],
        vec![],
    )
}

fn unit() -> Range {
    Range {
        lo: Closed(-1.0),
        hi: Closed(1.0),
    }
}

fn f16_refused(l: &Ledger, why: &str) {
    match ledger::gen::generate(l, ledger::gen::EMITTERS) {
        Ok(_) => panic!("{why}: generation passed"),
        Err(e) => {
            let m = e.to_string();
            assert!(
                m.contains("t_half"),
                "{why}: refused without naming `t_half`: {m}"
            );
        }
    }
}

fn f16_passes(l: &Ledger, why: &str) {
    if let Err(e) = ledger::gen::generate(l, ledger::gen::EMITTERS) {
        panic!("{why}: refused: {e}");
    }
}

/// The refused cases, each by name.
fn bad_cases() -> Vec<(&'static str, Ledger)> {
    let rest15 = vec![f16_entry(
        "t_count",
        half_word_at(16, 16),
        FieldType::UBits,
        Range::int(0, 65535),
    )];
    let rest17 = vec![f16_entry(
        "t_count",
        half_word_at(17, 15),
        FieldType::UBits,
        Range::int(0, 32767),
    )];
    let whole = vec![f16_entry(
        "t_count",
        half_word_at(0, 32),
        FieldType::UBits,
        Range::int(0, 4_294_967_295),
    )];
    vec![
        (
            "15 bits wide",
            half_ledger(
                half_word_at(0, 15),
                FieldType::F16,
                unit(),
                None,
                rest15,
                vec![Span {
                    offset: 15,
                    width: 1,
                }],
            ),
        ),
        (
            "17 bits wide",
            half_ledger(
                half_word_at(0, 17),
                FieldType::F16,
                unit(),
                None,
                rest17,
                vec![],
            ),
        ),
        (
            "at a scalar index",
            half_ledger(
                Location::Scalar(0),
                FieldType::F16,
                unit(),
                None,
                whole.clone(),
                vec![],
            ),
        ),
        (
            "a vector component",
            half_ledger(
                Location::Scalar(0),
                FieldType::Vector {
                    component: Box::new(FieldType::F16),
                    k: 2,
                },
                unit(),
                None,
                whole,
                vec![],
            ),
        ),
        (
            "range above 65504",
            low_half(
                Range {
                    lo: Closed(0.0),
                    hi: Closed(65505.0),
                },
                None,
            ),
        ),
        (
            "range below −65504",
            low_half(
                Range {
                    lo: Closed(-70000.0),
                    hi: Closed(0.0),
                },
                None,
            ),
        ),
        (
            "range above 65504 even with overflow",
            low_half(
                Range {
                    lo: Closed(0.0),
                    hi: Closed(1.0e6),
                },
                Some(Overflow::Saturate),
            ),
        ),
        (
            "unbounded above, no overflow",
            low_half(
                Range {
                    lo: Closed(0.0),
                    hi: Unbounded,
                },
                None,
            ),
        ),
        (
            "unbounded below, no overflow",
            low_half(
                Range {
                    lo: Unbounded,
                    hi: Closed(0.0),
                },
                None,
            ),
        ),
    ]
}

fn good_cases() -> Vec<(&'static str, Ledger)> {
    vec![
        ("16 bits in [−1, 1]", low_half(unit(), None)),
        (
            "16 bits at ±65504 exactly",
            low_half(
                Range {
                    lo: Closed(-65504.0),
                    hi: Closed(65504.0),
                },
                None,
            ),
        ),
        (
            "16 bits in the high half",
            half_ledger(
                half_word_at(16, 16),
                FieldType::F16,
                unit(),
                None,
                vec![f16_entry(
                    "t_count",
                    half_word_at(0, 16),
                    FieldType::UBits,
                    Range::int(0, 65535),
                )],
                vec![],
            ),
        ),
        (
            "unbounded above with saturate",
            low_half(
                Range {
                    lo: Closed(0.0),
                    hi: Unbounded,
                },
                Some(Overflow::Saturate),
            ),
        ),
        (
            "unbounded both ends with inf",
            low_half(
                Range {
                    lo: Unbounded,
                    hi: Unbounded,
                },
                Some(Overflow::Inf),
            ),
        ),
    ]
}

#[test]
fn layout_static_f16_refuses_and_passes_by() {
    for (why, l) in bad_cases() {
        f16_refused(&l, why);
    }
    for (why, l) in good_cases() {
        f16_passes(&l, why);
    }
}

negative_control!(
    layout_static_f16_refuses_and_passes_by,
    "a 16-bit in-range f16 field is not refused, so `refused` fails on it",
    expected = "within range: generation passed",
    f16_refused(&low_half(unit(), None), "within range")
);

negative_control!(
    layout_static_f16_unbounded_with_overflow_passes,
    "the same unbounded field without its overflow is refused, so `passes` fails on it",
    expected = "no overflow: refused",
    f16_passes(
        &low_half(
            Range {
                lo: Closed(0.0),
                hi: Unbounded
            },
            None
        ),
        "no overflow"
    )
);
