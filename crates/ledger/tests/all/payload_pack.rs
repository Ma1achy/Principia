//! The Rust emitter's pack/unpack/insert code against payload §2 (REQ-PAY-013, REQ-PAY-015, REQ-PAY-092): each
//! descriptor field's generated extract and insert bits, the reserved bits 10–14 in the static check, `d_min`'s
//! sentinel (R-271), the refusal of a packed word the accessors cannot name (payload §6), and clippy's
//! `too_many_arguments` allowance on a packer past seven arguments and no other.

use ledger::check;
use ledger::gen::{self, rust};
use ledger::layout;
use ledger::schema::{Ledger, Location, Span, Word};
use validation::negative_control;

/// The emitted Rust file for the payload ledger.
fn emitted() -> String {
    let files = gen::generate(&layout(), &[rust::emit]).expect("the payload ledger generates");
    files
        .into_iter()
        .find(|f| f.path.ends_with(rust::PATH))
        .expect("the Rust emitter writes generated.rs")
        .contents
}

/// The last two arguments of the first `call(…)` in the body of `pub fn name(`, a one-line call ending the line (or
/// its line's last `)`): its offset and width.
fn bits_of(contents: &str, name: &str, call: &str) -> (u32, u32) {
    let start = contents
        .find(&format!("pub fn {name}("))
        .unwrap_or_else(|| panic!("no generated `{name}`"));
    let body = &contents[start..];
    let at = body.find(&format!("{call}(")).expect("a call in the body");
    let line = body[at + call.len() + 1..]
        .lines()
        .next()
        .expect("the call's line");
    let args: Vec<&str> = line[..line.rfind(')').expect("closing paren")]
        .split(", ")
        .collect();
    let n = |s: &str| s.trim().parse().expect("a numeric bit argument");
    (n(args[args.len() - 2]), n(args[args.len() - 1]))
}

/// Payload §2's descriptor table: `(field, first bit, width)`.
const TABLE: [(&str, u32, u32); 5] = [
    ("state", 0, 3),
    ("detail", 3, 2),
    ("saturated", 5, 1),
    ("dmin_pair", 6, 2),
    ("last_symbol", 8, 2),
];

/// Each field's generated `sd_<field>` extracts, and `set_<field>` inserts, exactly `table`'s bits.
fn check_table(contents: &str, table: &[(&str, u32, u32)]) {
    for &(field, offset, width) in table {
        let get = bits_of(contents, &format!("sd_{field}"), "extract");
        let set = bits_of(contents, &format!("set_{field}"), "insert");
        assert_eq!(
            (get, set),
            ((offset, width), (offset, width)),
            "`{field}`: generated (extract, insert) (offset, width) against payload §2"
        );
    }
}

#[test]
fn descriptor_table_generated_bits_match_payload_section_2() {
    check_table(&emitted(), &TABLE);
}

negative_control!(
    descriptor_table_generated_bits_match_payload_section_2,
    "`dmin_pair` at bits 7–8 is not payload §2's table, so the check must fail",
    expected = "`dmin_pair`: generated (extract, insert)",
    check_table(&emitted(), &[("dmin_pair", 7, 2)])
);

/// `packed_a` in `ledger` reserves no span since R-545 (10–14 `I_max`'s level, 15 the departed bit), and without the
/// `I_max` entry the static check reports bits 10–14 neither covered nor reserved.
fn check_reserved_listed(ledger: &Ledger) {
    let word = |l: &Ledger| -> Word {
        l.words
            .iter()
            .find(|w| w.name == "packed_a")
            .expect("packed_a")
            .clone()
    };
    assert_eq!(
        word(ledger).reserved,
        [],
        "packed_a's reserved spans in the ledger"
    );
    let mut bare = ledger.clone();
    bare.entries.retain(|e| e.name != Some("I_max"));
    let entries = gen::validate(&bare).expect("validates");
    let found = check::check(&bare.words, &entries);
    assert!(
        found
            .iter()
            .any(|f| f.to_string().contains("bits 10–14 are neither covered")),
        "the static check does not report bits 10–14 unreserved: {found:?}"
    );
}

#[test]
fn reserved_bits_listed_as_reserved_by_the_static_check() {
    check_reserved_listed(&layout());
}

negative_control!(
    reserved_bits_listed_as_reserved_by_the_static_check,
    "a ledger reserving bits 10–13 is not payload §2's, so the check must fail",
    expected = "packed_a's reserved spans in the ledger",
    check_reserved_listed(&{
        let mut l = layout();
        l.words[0].reserved = vec![Span {
            offset: 10,
            width: 4,
        }];
        l
    })
);

/// `d_min`'s sentinel in `ledger` is +∞ (R-271).
fn check_dmin_sentinel(ledger: &Ledger) {
    let e = ledger
        .entries
        .iter()
        .find(|e| e.name == Some("d_min"))
        .expect("d_min");
    assert_eq!(e.sentinel, Some(f64::INFINITY), "d_min's sentinel");
}

#[test]
fn dmin_unset_ledger_sentinel_is_inf() {
    check_dmin_sentinel(&layout());
}

negative_control!(
    dmin_unset_ledger_sentinel_is_inf,
    "the 0.0 sentinel R-271 replaced must fail the check",
    expected = "d_min's sentinel",
    check_dmin_sentinel(&{
        let mut l = layout();
        l.entries
            .iter_mut()
            .filter(|e| e.name == Some("d_min"))
            .for_each(|e| e.sentinel = Some(0.0));
        l
    })
);

/// Generation from `ledger` is refused, naming the packed word with no accessor prefix, `name`.
fn check_prefix_refused(ledger: &Ledger, name: &str) {
    let message = match gen::generate(ledger, &[rust::emit]) {
        Ok(_) => String::from("generated"),
        Err(e) => e.to_string(),
    };
    assert!(
        message.contains(&format!("packed word `{name}` has no accessor prefix")),
        "generation not refused naming `{name}`: {message}"
    );
}

#[test]
fn descriptor_table_generation_refuses_a_word_without_a_prefix() {
    let mut l = layout();
    l.words.push(Word {
        name: "packed_c",
        bits: 32,
        reserved: vec![Span {
            offset: 0,
            width: 32,
        }],
    });
    check_prefix_refused(&l, "packed_c");
}

negative_control!(
    descriptor_table_generation_refuses_a_word_without_a_prefix,
    "the payload ledger's own words all have prefixes, so it generates and the check must fail",
    expected = "generation not refused naming `packed_c`",
    check_prefix_refused(&layout(), "packed_c")
);

/// With `dE_max`'s sentinel set to `value`, the Rust emitter writes it as an f32 constant of that value: an
/// `f16-pair` sentinel is a float, finite or not.
fn check_f16_sentinel(value: Option<f64>, line: &str) {
    let mut l = layout();
    l.entries
        .iter_mut()
        .filter(|e| e.name == Some("dE_max"))
        .for_each(|e| e.sentinel = value);
    let files = gen::generate(&l, &[rust::emit]).expect("the ledger generates");
    let contents = &files
        .iter()
        .find(|f| f.path.ends_with(rust::PATH))
        .expect("the Rust emitter writes generated.rs")
        .contents;
    assert!(
        contents.lines().any(|l| l == line),
        "no line `{line}` in the generated file"
    );
}

#[test]
fn f16_pairs_finite_sentinel_is_emitted_as_f32() {
    check_f16_sentinel(Some(1.5), "pub const PB_DE_MAX_SENTINEL: f32 = 1.5;");
}

negative_control!(
    f16_pairs_finite_sentinel_is_emitted_as_f32,
    "the payload ledger gives `dE_max` no sentinel, so no constant is emitted and the check must fail",
    expected = "no line `pub const PB_DE_MAX_SENTINEL: f32 = 1.5;`",
    check_f16_sentinel(None, "pub const PB_DE_MAX_SENTINEL: f32 = 1.5;")
);

/// The non-finite float literals in the Rust source `contents`, comments stripped: each named non-finite constant
/// (`f32::INFINITY`, `f32::NEG_INFINITY`, `f32::NAN` and their f64 forms) and each decimal float literal that is not
/// finite as an f32. naga rejects a non-finite float literal in the kernel (GPU determinism note § "The discipline",
/// rule 4; integrator contract § "Rules the new kernel must hold by construction", rule 4).
fn non_finite_literals(contents: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (n, line) in contents.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        for ty in ["f32", "f64"] {
            for name in ["INFINITY", "NEG_INFINITY", "NAN"] {
                let named = format!("{ty}::{name}");
                if code.match_indices(&named).any(|(i, _)| {
                    !code[i + named.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
                }) {
                    found.push(format!("line {}: {named}", n + 1));
                }
            }
        }
        let chars: Vec<char> = code.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let starts = chars[i].is_ascii_digit()
                && (i == 0
                    || !(chars[i - 1].is_alphanumeric()
                        || chars[i - 1] == '_'
                        || chars[i - 1] == '.'));
            if !starts {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < chars.len() {
                let c = chars[j];
                let exponent_sign = (c == '+' || c == '-') && matches!(chars[j - 1], 'e' | 'E');
                let fraction = c == '.' && chars.get(j + 1).is_some_and(char::is_ascii_digit);
                if c.is_ascii_alphanumeric() || c == '_' || fraction || exponent_sign {
                    j += 1;
                } else {
                    break;
                }
            }
            let token: String = chars[i..j].iter().filter(|&&c| c != '_').collect();
            i = j;
            if token.starts_with("0x") || token.starts_with("0b") || token.starts_with("0o") {
                continue;
            }
            let number = token.trim_end_matches("f32").trim_end_matches("f64");
            if !(number.contains('.') || number.contains(['e', 'E']) || number.len() < token.len())
            {
                continue;
            }
            match number.parse::<f64>() {
                Ok(v) if (v as f32).is_finite() => {}
                _ => found.push(format!("line {}: {token}", n + 1)),
            }
        }
    }
    found
}

/// The generated kernel source holds no non-finite float literal, named or numeric.
fn check_no_non_finite_literal(contents: &str) {
    let found = non_finite_literals(contents);
    assert!(
        found.is_empty(),
        "non-finite float literal in the generated kernel source: {found:?}"
    );
}

#[test]
fn f16_pairs_generated_source_has_no_named_non_finite_float() {
    check_no_non_finite_literal(&emitted());
}

negative_control!(
    f16_pairs_generated_source_has_no_named_non_finite_float,
    "the sentinel emitted as `f32::INFINITY`, as before R-271's bit rule was applied, must fail the check",
    expected = "non-finite float literal in the generated kernel source",
    check_no_non_finite_literal(
        &emitted().replace("f32::from_bits(0x7f80_0000)", "f32::INFINITY")
    )
);

#[test]
fn f16_pairs_generated_source_has_no_overflowing_float_literal() {
    check_no_non_finite_literal(&emitted());
}

negative_control!(
    f16_pairs_generated_source_has_no_overflowing_float_literal,
    "a decimal literal past f32's range, 1e39, is +inf as an f32, so the check must fail",
    expected = "non-finite float literal in the generated kernel source",
    check_no_non_finite_literal(&emitted().replace("65504.0", "1e39"))
);

// ── The packer's `too_many_arguments` allowance ─────────────────────────────────────────────────────────────────────

/// The Rust emitter's file for `ledger`.
fn emitted_from(ledger: &Ledger) -> String {
    let files = gen::generate(ledger, &[rust::emit]).expect("the ledger generates");
    files
        .into_iter()
        .find(|f| f.path.ends_with(rust::PATH))
        .expect("the Rust emitter writes generated.rs")
        .contents
}

/// Whether the packer `pack_{word}` in `contents` carries clippy's `too_many_arguments` allowance, on the line before
/// its signature.
fn packer_allowed(contents: &str, word: &str) -> bool {
    let at = contents
        .find(&format!("pub fn pack_{word}("))
        .unwrap_or_else(|| panic!("no generated `pack_{word}`"));
    contents[..at]
        .lines()
        .last()
        .is_some_and(|l| l.starts_with("#[allow(clippy::too_many_arguments)]"))
}

/// The payload ledger without the departed bit and `I_max`, bits 10–15 reserved again: `packed_a`'s packer takes seven
/// arguments, the six fields and `d_min`'s counters.
fn without_departed() -> Ledger {
    let mut l = layout();
    l.entries
        .retain(|e| e.name != Some("departed") && e.name != Some("I_max"));
    l.words
        .iter_mut()
        .filter(|w| w.name == "packed_a")
        .for_each(|w| {
            w.reserved = vec![Span {
                offset: 10,
                width: 6,
            }]
        });
    l
}

/// The allowance is on a packer of more than seven arguments, clippy's limit, and on no other: `eight`'s `packed_a`
/// takes more (nine today) and has it; `seven`'s takes seven and has none; `packed_b` and `times` take two and have none.
fn check_packer_allowance(eight: &Ledger, seven: &Ledger) {
    let wide = emitted_from(eight);
    assert!(
        packer_allowed(&wide, "packed_a"),
        "`pack_packed_a`, of more than seven arguments, lacks the too_many_arguments allowance"
    );
    for word in ["packed_b", "times"] {
        assert!(
            !packer_allowed(&wide, word),
            "`pack_{word}`, of two arguments, carries the too_many_arguments allowance"
        );
    }
    assert!(
        !packer_allowed(&emitted_from(seven), "packed_a"),
        "`pack_packed_a`, of seven arguments, carries the too_many_arguments allowance"
    );
}

#[test]
fn packer_allowance_past_seven_arguments() {
    check_packer_allowance(&layout(), &without_departed());
}

negative_control!(
    packer_allowance_past_seven_arguments,
    "a packer of seven arguments, at clippy's limit, never carries the allowance",
    expected = "lacks the too_many_arguments allowance",
    check_packer_allowance(&without_departed(), &without_departed())
);

/// Payload §2's `packed_a`: `(field, first bit, width)`, the descriptor, the departed bit at 15, then `d_min`.
const PACKED_A: [(&str, u32, u32); 8] = [
    ("state", 0, 3),
    ("detail", 3, 2),
    ("saturated", 5, 1),
    ("dmin_pair", 6, 2),
    ("last_symbol", 8, 2),
    ("I_max", 10, 5),
    ("departed", 15, 1),
    ("d_min", 16, 16),
];

fn location(ledger: &Ledger, name: &str) -> Option<Location> {
    ledger
        .entries
        .iter()
        .find(|e| e.name == Some(name))
        .and_then(|e| e.location.clone())
}

// Each descriptor field of the ledger sits at payload §2's bits.

/// Each of payload §2's fields sits in `ledger` at the table's `packed_a` bits.
fn check_locations(ledger: &Ledger) {
    for &(field, offset, width) in &PACKED_A {
        assert_eq!(
            location(ledger, field),
            Some(Location::Packed {
                word: "packed_a",
                offset,
                width
            }),
            "`{field}`'s location against payload §2"
        );
    }
}

#[test]
fn descriptor_table_ledger_locations_match_payload_section_2() {
    check_locations(&layout());
}

/// The layout with `dmin_pair` and `last_symbol` exchanged: a valid layout, but not payload §2's.
#[cfg(feature = "controls")]
fn swapped() -> Ledger {
    let mut l = layout();
    for e in l.entries.iter_mut() {
        let to = match e.name {
            Some("dmin_pair") => 8,
            Some("last_symbol") => 6,
            _ => continue,
        };
        if let Some(Location::Packed { offset, .. }) = e.location.as_mut() {
            *offset = to;
        }
    }
    l
}

negative_control!(
    descriptor_table_ledger_locations_match_payload_section_2,
    "dmin_pair and last_symbol exchanged is not payload §2's table, so the location check must fail",
    expected = "`dmin_pair`'s location",
    check_locations(&swapped())
);

// No bit of packed_a is reserved (10–14 are `I_max`'s level, 15 the departed bit), and payload §2's fields tile it
// exactly.

/// `packed_a` in `ledger` reserves no span, and its fields, each where the ledger places it, cover each of the 32 bits
/// exactly once.
fn check_reserved_tiling(ledger: &Ledger) {
    let word = ledger
        .words
        .iter()
        .find(|w| w.name == "packed_a")
        .expect("packed_a");
    assert!(
        word.reserved.is_empty(),
        "packed_a's reserved spans: {:?}",
        word.reserved
    );
    let mut cover = [0u32; 32];
    let spans = PACKED_A
        .iter()
        .filter_map(|&(name, o, w)| {
            matches!(
                location(ledger, name),
                Some(Location::Packed { word: "packed_a", offset, width, .. }) if offset == o && width == w
            )
            .then_some((o, w))
        })
        .chain(word.reserved.iter().map(|s| (s.offset, s.width)));
    for (o, w) in spans {
        for b in o..o + w {
            cover[b as usize] += 1;
        }
    }
    assert_eq!(
        cover, [1; 32],
        "packed_a's fields and reserved spans tile its 32 bits: {cover:?}"
    );
}

#[test]
fn reserved_bits_ledger_reserves_exactly_10_to_15() {
    check_reserved_tiling(&layout());
}

negative_control!(
    reserved_bits_ledger_reserves_exactly_10_to_15,
    "a ledger without `I_max` leaves 10–14 unaccounted, so the tiling check must fail",
    expected = "tile its 32 bits",
    check_reserved_tiling(&{
        let mut l = layout();
        l.entries.retain(|e| e.name != Some("I_max"));
        l
    })
);
