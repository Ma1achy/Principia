//! The payload ledger (dd_simstate_payload §0–§1; dd_generation_root §3.1, §3.3a–§3.6; render contract Part 1): the
//! generated Rust structs against the ledger, precision, §3.4's catalogue metadata, the two payload buffers, no
//! per-pair entry, unique names, and the drifts' `floor` (REQ-PAY-002, -005, -007, -010, REQ-GEN-001, REQ-GEN-029,
//! REQ-RENDER-002); the word buffer's `.w` entries and continuation table (payload §3), and §3.7's `QuadReduction`
//! member list; and the checked-in generated WGSL, parsed with naga, against payload §1 (the
//! `SimState` and `ICDescriptor` layouts, the buffers' bindings and read-only access, the unset code tested by bits).

use std::path::Path;

use crate::support;

use ledger::gen::wgsl::{self, WgslMember};
use ledger::gen::{self, rust, Emitter};
use ledger::schema::{
    Bound, Entry, FieldType, Ledger, Location, Member, Overflow, Range, Scale, Storage, Struct,
};
use ledger::{layout, payload};
use naga::{
    AddressSpace, ArraySize, BinaryOperator, Block, Expression, Literal, MathFunction, Module,
    Scalar, ScalarKind, Statement, StorageAccess, TypeInner,
};
use support::{check_generates, check_refused_naming, entry, fixture};
use validation::negative_control;

fn entries() -> Vec<Entry> {
    gen::validate(&layout()).expect("the payload ledger validates")
}

fn find<'a>(entries: &'a [Entry], name: &str) -> &'a Entry {
    entries
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no ledger entry `{name}`"))
}

/// Each struct's `pub name: type,` lines in `generated`, by struct.
fn parsed(generated: &str) -> Vec<(String, Vec<String>)> {
    let mut structs: Vec<(String, Vec<String>)> = Vec::new();
    for line in generated.lines() {
        if let Some(name) = line.strip_prefix("pub struct ") {
            structs.push((name.trim_end_matches(" {").to_owned(), Vec::new()));
        } else if let (Some(field), Some(s)) = (line.strip_prefix("    pub "), structs.last_mut()) {
            s.1.push(field.to_owned());
        }
    }
    structs
}

/// The generated file on disk matches `structs` member by member, and `structs` matches the ledger.
fn check_fields(structs: &[Struct]) {
    let on_disk =
        std::fs::read_to_string(format!("{}/../../{}", crate::manifest_dir(), rust::PATH))
            .expect("read the generated file");
    // A `SimState` struct is declared generic over the `Real`, its f32 members `R` and a declared tail closing it
    // (dd_simstate_payload §1); the others as the ledger stores them.
    let expected: Vec<(String, Vec<String>)> = structs
        .iter()
        .map(|s| {
            let fields = rust::declared_members(s)
                .into_iter()
                .map(|m| format!("{m},"))
                .collect();
            (rust::declared_name(s), fields)
        })
        .collect();
    // `PayloadLayout`, the precision table's row type, is not a payload struct.
    let on_disk: Vec<_> = parsed(&on_disk)
        .into_iter()
        .filter(|(name, _)| name != "PayloadLayout")
        .collect();
    assert_eq!(
        on_disk, expected,
        "generated structs differ from the ledger's"
    );
    let found = rust::check(structs, &layout().words, &entries(), payload::PENDING);
    assert!(
        found.is_empty(),
        "structs differ from the ledger: {found:?}"
    );
}

#[test]
fn payload_fields_generated_structs_match_the_ledger() {
    check_generates(&layout());
    check_fields(&payload::structs());
}

negative_control!(
    payload_fields_generated_structs_match_the_ledger,
    "SimStateFTLE with closure_min as u32 differs from the generated file, so the field check must fail",
    expected = "generated structs differ from the ledger's",
    check_fields(&{
        let mut s = payload::structs();
        s[0].members[16].storage = ledger::schema::Storage::U32;
        s
    })
);

/// With `SimStateFTLE`'s members `i` and `i + 1` swapped, the check finds `count` members off the ledger.
fn check_swapped(i: usize, count: usize) {
    let mut s = payload::structs();
    s[0].members.swap(i, i + 1);
    let found = rust::check(&s, &layout().words, &entries(), payload::PENDING);
    assert_eq!(found.len(), count, "members off the ledger: {found:?}");
}

#[test]
fn payload_fields_check_finds_members_off_their_slots() {
    check_swapped(4, 2);
}

negative_control!(
    payload_fields_check_finds_members_off_their_slots,
    "swapping S and theta moves both, so the check must fail on a count of none",
    expected = "members off the ledger",
    check_swapped(4, 0)
);

/// The payload ledger with `mean_y` at scalar slot `slot`, or without its entry if `slot` is `None`; generation from it
/// is refused, naming each of `names` (dd_generation_root §3.8: "A field without a complete entry fails generation
/// loudly").
fn check_mean_y_refused(slot: Option<u32>, names: &[&str]) {
    let mut ledger = layout();
    match slot {
        Some(slot) => {
            let e = ledger
                .entries
                .iter_mut()
                .find(|e| e.name == Some("mean_y"))
                .expect("the payload ledger has `mean_y`");
            e.location = Some(ledger::schema::Location::Scalar(slot));
        }
        None => ledger.entries.retain(|e| e.name != Some("mean_y")),
    }
    check_refused_naming(&ledger, names);
}

#[test]
fn payload_fields_generation_refuses_a_member_off_its_slot() {
    check_mean_y_refused(
        Some(36),
        &["`SimStateFTLE.mean_y` is at byte 104, not slot 36"],
    );
}

negative_control!(
    payload_fields_generation_refuses_a_member_off_its_slot,
    "mean_y at its own slot 26 is where SimStateFTLE stores it, so generation must not be refused",
    expected = "generation was not refused",
    check_mean_y_refused(Some(26), &["`SimStateFTLE.mean_y`"])
);

#[test]
fn payload_fields_generation_refuses_a_member_with_no_entry() {
    check_mean_y_refused(
        None,
        &[
            "`SimStateFTLE.mean_y` has no ledger entry or word",
            "`SimStateBase.mean_y` has no ledger entry or word",
        ],
    );
}

negative_control!(
    payload_fields_generation_refuses_a_member_with_no_entry,
    "with its entry kept at its own slot, mean_y is tied to the ledger, so generation must not be refused",
    expected = "generation was not refused",
    check_mean_y_refused(
        Some(26),
        &["`SimStateFTLE.mean_y` has no ledger entry or word"]
    )
);

/// Render contract Part 1's `SimState` and `ICDescriptor` field lists, each a ledger entry, word or member.
const PART_1: [&str; 33] = [
    "r",
    "p",
    "r_sh",
    "p_sh",
    "S",
    "theta",
    "mean_y",
    "C_ty",
    "E_0",
    "Lz_0",
    "d_min",
    "dE_max",
    "dLz_max",
    "t_end_step",
    "t_dmin_step",
    "total_substeps",
    "state",
    "detail",
    "saturated",
    "dmin_pair",
    "last_symbol",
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

fn check_subset(names: &[&str]) {
    let entries = entries();
    let missing: Vec<_> = names
        .iter()
        .filter(|n| !entries.iter().any(|e| e.name == **n))
        .collect();
    assert!(
        missing.is_empty(),
        "render contract Part 1 names absent from the ledger: {missing:?}"
    );
}

#[test]
fn payload_fields_render_contract_part_1_is_a_subset() {
    check_subset(&PART_1);
}

negative_control!(
    payload_fields_render_contract_part_1_is_a_subset,
    "rho0_mag is R-22's superseded name, so the subset check must fail on it",
    expected = "render contract Part 1 names absent from the ledger",
    check_subset(&["rho0_mag"])
);

/// Each of `names` is f32 in the ledger, and no generated artefact names bf16.
fn check_f32(names: &[&str]) {
    let entries = entries();
    for name in names {
        let ty = &find(&entries, name).ty;
        let f32s = FieldType::Vector {
            component: Box::new(FieldType::F32),
            k: 6,
        };
        assert!(
            *ty == FieldType::F32 || *ty == f32s,
            "`{name}` is {ty:?}, not f32"
        );
    }
    for file in gen::generate(&layout(), gen::EMITTERS).expect("generates") {
        assert!(
            !file.contents.to_lowercase().contains("bf16"),
            "{} names bf16",
            file.path.display()
        );
    }
}

#[test]
fn payload_precision_hot_fields_are_f32_and_no_bf16() {
    check_f32(&[
        "r", "p", "r_sh", "p_sh", "S", "theta", "mean_y", "C_ty", "E_0", "Lz_0",
    ]);
}

negative_control!(
    payload_precision_hot_fields_are_f32_and_no_bf16,
    "d_min is an f16 latch, so the f32 check must fail on it",
    expected = "`d_min` is F16Pair, not f32",
    check_f32(&["d_min"])
);

fn any() -> Range {
    Range {
        lo: Bound::Unbounded,
        hi: Bound::Unbounded,
    }
}

fn above(lo: Bound) -> Range {
    Range {
        lo,
        hi: Bound::Unbounded,
    }
}

/// §3.4's rows: its name (the ledger's, R-70), scale, range and sentinel.
fn section_3_4() -> Vec<(&'static str, Scale, Range, Option<f64>)> {
    vec![
        ("t_end_step", Scale::Lin, Range::int(0, 65535), None),
        (
            "d_min",
            Scale::Log,
            above(Bound::Open(0.0)),
            Some(f64::INFINITY),
        ),
        ("ftle", Scale::Lin, any(), None),
        ("energy_drift", Scale::Diverging, any(), None),
        ("diffusion", Scale::Lin, any(), None),
        ("dE_max", Scale::Log, above(Bound::Closed(0.0)), None),
        ("Lz_drift", Scale::Diverging, any(), None),
        ("dLz_max", Scale::Log, above(Bound::Closed(0.0)), None),
        ("E_0", Scale::Diverging, any(), None),
        ("Lz_0", Scale::Diverging, any(), None),
        // Unset before departure, `+∞` (RQ-835 (a); dd_generation_root §3.4's row).
        (
            "closure_min",
            Scale::Log,
            above(Bound::Closed(0.0)),
            Some(f64::INFINITY),
        ),
        ("closure_step", Scale::Lin, Range::int(0, 65535), None),
    ]
}

fn check_catalogue(rows: &[(&str, Scale, Range, Option<f64>)]) {
    let entries = entries();
    for (name, scale, range, sentinel) in rows {
        let e = find(&entries, name);
        assert_eq!(
            (e.scale, e.range, e.sentinel),
            (*scale, *range, *sentinel),
            "§3.4 row `{name}`"
        );
    }
    for name in ["d_min", "dE_max", "dLz_max"] {
        assert_eq!(
            find(&entries, name).overflow,
            Some(Overflow::Saturate),
            "`{name}` saturates"
        );
    }
    assert_eq!(
        find(&entries, "ftle").tier_gate,
        Some("ftle_valid"),
        "ftle's tier gate"
    );
}

#[test]
fn catalogue_scalars_match_section_3_4() {
    check_catalogue(&section_3_4());
}

negative_control!(
    catalogue_scalars_match_section_3_4,
    "a sequential-log energy_drift is §6's broken view, so the catalogue check must fail on it",
    expected = "§3.4 row `energy_drift`",
    check_catalogue(&[("energy_drift", Scale::Log, any(), None)])
);

/// `structs` has exactly two payload buffers, `SimState` and `word`, of fixed size, and both `SimState` variants hold
/// the closure fields.
fn check_buffers(structs: &[Struct]) {
    let mut buffers: Vec<_> = structs.iter().filter_map(|s| s.buffer).collect();
    buffers.dedup();
    assert_eq!(buffers, ["SimState", "word"], "payload buffers");
    let sizes: Vec<_> = structs
        .iter()
        .filter(|s| s.buffer.is_some())
        .map(|s| rust::offsets(s).1)
        .collect();
    assert_eq!(sizes, [176, 128, 16], "payload element sizes, fixed in t");
    for s in structs.iter().filter(|s| s.buffer == Some("SimState")) {
        let has = |n: &str| s.members.iter().any(|m| m.name == n);
        assert!(
            has("closure_min") && has("closure_step"),
            "{} lacks the closure fields",
            s.name
        );
    }
}

#[test]
fn payload_buffers_are_simstate_and_word() {
    check_buffers(&payload::structs());
}

negative_control!(
    payload_buffers_are_simstate_and_word,
    "closure in a parallel buffer is a third buffer, so the buffer check must fail on it",
    expected = "payload buffers",
    check_buffers(&{
        let mut s = payload::structs();
        s[3].buffer = Some("closure");
        s
    })
);

/// None of R-38's per-pair names is a ledger entry, word or struct member.
fn check_no_per_pair(ledger: &Ledger, structs: &[Struct]) {
    let mut names: Vec<&str> = ledger.entries.iter().filter_map(|e| e.name).collect();
    names.extend(ledger.words.iter().map(|w| w.name));
    names.extend(
        structs
            .iter()
            .flat_map(|s| s.members.iter().map(|m| m.name)),
    );
    for pair in [
        "enc_01",
        "enc_02",
        "enc_12",
        "encounter_count",
        "dominant_pair",
    ] {
        assert!(!names.contains(&pair), "`{pair}` is in the ledger (R-38)");
    }
}

#[test]
fn no_per_pair_entry_in_the_ledger() {
    check_no_per_pair(&layout(), &payload::structs());
}

negative_control!(
    no_per_pair_entry_in_the_ledger,
    "a dominant_pair entry must fail the per-pair check",
    expected = "`dominant_pair` is in the ledger (R-38)",
    check_no_per_pair(
        &{
            let mut l = layout();
            l.entries[0].name = Some("dominant_pair");
            l
        },
        &payload::structs()
    )
);

/// The fixture with `field` renamed to `to`: generation is refused naming `names`.
fn check_renamed_refused(field: &str, to: &'static str, names: &[&str]) {
    let mut ledger = fixture();
    entry(&mut ledger, field).name = Some(to);
    check_refused_naming(&ledger, names);
}

#[test]
fn gate_refuses_a_name_on_two_entries() {
    check_renamed_refused(
        "fx_detail",
        "fx_enum",
        &["field `fx_enum` has more than one entry"],
    );
    check_renamed_refused(
        "fx_flag",
        "fx_u16",
        &["`from` names `fx_u16`, not exactly one"],
    );
}

negative_control!(
    gate_refuses_a_name_on_two_entries,
    "a fresh name duplicates nothing, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_renamed_refused("fx_detail", "fx_other", &["more than one entry"])
);

/// Each named entry of `entries` carries its `floor` (§3.4, §3.8, R-263).
fn check_floors(entries: &[Entry], floors: &[(&str, &str)]) {
    for &(name, floor) in floors {
        assert_eq!(find(entries, name).floor, Some(floor), "`{name}`'s floor");
    }
}

#[test]
fn payload_floor_drifts_carry_eps_e_and_eps_l() {
    check_floors(
        &entries(),
        &[("energy_drift", "eps_E"), ("Lz_drift", "eps_L")],
    );
}

negative_control!(
    payload_floor_drifts_carry_eps_e_and_eps_l,
    "the floors swapped between the drifts must fail the floor check",
    expected = "`energy_drift`'s floor",
    check_floors(
        &entries(),
        &[("energy_drift", "eps_L"), ("Lz_drift", "eps_E")],
    )
);

/// The payload ledger with `energy_drift`'s `floor` set to `floor`: generation is refused naming `names`.
fn check_floor_refused(floor: &'static str, names: &[&str]) {
    let mut ledger = layout();
    entry(&mut ledger, "energy_drift").floor = Some(floor);
    check_refused_naming(&ledger, names);
}

#[test]
fn payload_floor_gate_refuses_a_ledger_field_or_constant() {
    check_floor_refused(
        "E_0",
        &["field `energy_drift`: `floor` `E_0` names a ledger entry"],
    );
    check_floor_refused(
        "f16_finite_max",
        &["`floor` `f16_finite_max` names a register constant"],
    );
    check_floor_refused("", &["field `energy_drift`: `floor` `` is empty"]);
}

negative_control!(
    payload_floor_gate_refuses_a_ledger_field_or_constant,
    "eps_E is a sim-key parameter, so the gate passes it and the refusal check must fail",
    expected = "generation was not refused",
    check_floor_refused("eps_E", &["floor"])
);

// ---------------------------------------------------------------------------------------------------------------
// REQ-PAY-019: §3.7's QuadReduction member list, ledger data at M0 (R-306): `spread_event` is stored as f16 and there
// is no `ensemble_outcome_agreement` (R-18).

#[test]
fn quad_reduction_spread_event_is_f16_and_no_agreement_member() {
    check_members(payload::QUAD_REDUCTION);
}

negative_control!(
    quad_reduction_spread_event_is_f16_and_no_agreement_member,
    "the member list with `spread_event` typed f32 must fail the check",
    expected = "`spread_event` is one member, stored as f16",
    check_members(
        &payload::QUAD_REDUCTION
            .iter()
            .map(|&m| match m.name {
                "spread_event" => payload::ReductionMember {
                    ty: Some("f32"),
                    ..m
                },
                _ => m,
            })
            .collect::<Vec<_>>()
    )
);

// ---------------------------------------------------------------------------------------------------------------
// Payload §3's `.w` bit map: `payload` in bits 0–24 and `length` in 25–31 of the word `fgw_w`, `length` 0…76 with 127
// its sentinel; and the ledger's continuation table derives payload §3's `continuation_index` (R-307).

/// `(location, range, sentinel)` of `payload` and `length` in `ledger`, each entry built on its own, so an entry
/// generation would refuse (a `length` with no sentinel) is still read.
fn fgw_rows(ledger: &Ledger) -> Vec<(ledger::schema::Location, Range, Option<f64>)> {
    let entries: Vec<Entry> = ledger
        .entries
        .iter()
        .filter(|e| matches!(e.name, Some("payload" | "length")))
        .map(|e| e.build().expect("builds"))
        .collect();
    ["payload", "length"]
        .iter()
        .map(|n| {
            let e = find(&entries, n);
            (e.location.clone(), e.range, e.sentinel)
        })
        .collect()
}

fn check_fgw_w(ledger: &Ledger) {
    use ledger::schema::Location::Packed;
    let expected = vec![
        (
            Packed {
                word: "fgw_w",
                offset: 0,
                width: 25,
            },
            Range::int(0, (1 << 25) - 1),
            None,
        ),
        (
            Packed {
                word: "fgw_w",
                offset: 25,
                width: 7,
            },
            Range::int(0, 76),
            Some(127.0),
        ),
    ];
    assert_eq!(
        fgw_rows(ledger),
        expected,
        "fgw_w's entries differ from payload §3's `.w` bit map"
    );
    assert_eq!(
        payload::continuation_index(),
        [[0, 3, 1, 2], [3, 0, 2, 1], [1, 2, 0, 3], [2, 1, 3, 0]],
        "the derived continuation_index differs from payload §3's (R-307)"
    );
}

#[test]
fn payload_word_w_bit_map_and_continuation_index_match_payload_section_3() {
    check_fgw_w(&layout());
}

negative_control!(
    payload_word_w_bit_map_and_continuation_index_match_payload_section_3,
    "a ledger whose `length` has no sentinel must fail the bit-map check",
    expected = "fgw_w's entries differ from payload §3's `.w` bit map",
    check_fgw_w(&{
        let mut l = layout();
        entry(&mut l, "length").sentinel = None;
        l
    })
);

/// Each of payload §3's four table functions in `source` is emitted, and its body indexes no array: no `[` in it.
/// rust-gpu lowers a runtime array index to an implicit bounds check, a compiler-injected multi-level exit (GPU
/// determinism note § "The discipline", rule 5); the functions are comparison chains over the table's literals.
fn check_table_functions_index_no_array(source: &str) {
    for name in [
        "inverse",
        "continuation_symbol",
        "predecessor_symbol",
        "continuation_index",
    ] {
        let start = source
            .find(&format!(" fn {name}("))
            .unwrap_or_else(|| panic!("`{name}` is not emitted"));
        let open = start + source[start..].find('{').expect("a body");
        let end = open + source[open..].find("\n}\n").expect("the body's end");
        let body = &source[open..end];
        assert!(
            !body.contains('['),
            "`{name}` indexes an array at runtime:\n{body}"
        );
    }
}

#[test]
fn continuation_table_functions_index_no_array() {
    check_table_functions_index_no_array(&rust::continuation());
}

negative_control!(
    continuation_table_functions_index_no_array,
    "a table function that reads its array by a runtime index must fail",
    expected = "`inverse` indexes an array at runtime",
    check_table_functions_index_no_array(
        &rust::continuation().replacen(
            "pub const fn inverse(s: u32) -> u32 {\n",
            "pub const fn inverse(s: u32) -> u32 {\n    INVERSE[s as usize]\n}\n\nconst fn old(s: u32) -> u32 {\n",
            1,
        )
    )
);

/// Generation from `ledger` is refused, its message naming `fgw_w.length` and `what` it lacks (dd_generation_root
/// §3.8: "A field without a complete entry fails generation loudly"), so `FGW_CAPACITY`, `FGW_LENGTH_SENTINEL` and
/// the `fgw_*` accessors are never silently omitted.
fn check_fgw_length_refused(ledger: &Ledger, what: &str) {
    let message = match gen::generate(ledger, gen::EMITTERS) {
        Ok(_) => panic!("generation was not refused with `fgw_w.length` given {what}"),
        Err(error) => error.to_string(),
    };
    assert!(
        message.contains("`fgw_w.length`") && message.contains(what),
        "generation refused `fgw_w.length` given {what}, but its message does not say so: {message}"
    );
}

#[test]
fn payload_fgw_length_incomplete_refuses_generation() {
    check_generates(&layout());
    let mut missing = layout();
    missing.entries.retain(|e| e.name != Some("length"));
    check_fgw_length_refused(&missing, "has no entry");
    let mut open = layout();
    entry(&mut open, "length").range = Some(Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Unbounded,
    });
    check_fgw_length_refused(&open, "has no closed greatest value");
    let mut no_sentinel = layout();
    entry(&mut no_sentinel, "length").sentinel = None;
    check_fgw_length_refused(&no_sentinel, "has no sentinel");
    let direct = rust::fgw(&[]);
    assert!(
        direct.contains("compile_error!(") && direct.contains("`fgw_w.length`"),
        "the fgw emitter, called past the driver without `length`, writes no compile_error naming it: {direct:?}"
    );
}

negative_control!(
    payload_fgw_length_incomplete_refuses_generation,
    "a complete `length`, which generates, must fail the refusal check",
    expected = "generation was not refused with `fgw_w.length` given has no sentinel",
    check_fgw_length_refused(&layout(), "has no sentinel")
);

// The generated file is the ledger's output, byte for byte (the ledger is the single source of truth).

// Render contract Part 1's SimState and ICDescriptor names, each a ledger entry or packed word.

/// Render contract Part 1's `SimState` list (with the closure pair it quotes from payload §1) and `ICDescriptor`'s
/// twelve, as the ledger names them (`θ̃` is `theta`; the shadow is `r_sh`, `p_sh`, payload §1). The
/// `sample_descriptor` is the low half of `packed_a` (payload §2), so its fields stand for it.
const PART_1_AND_WORDS: &[&str] = &[
    "r",
    "p",
    "r_sh",
    "p_sh",
    "S",
    "theta",
    "mean_y",
    "C_ty",
    "E_0",
    "Lz_0",
    "d_min",
    "dE_max",
    "dLz_max",
    "packed_a",
    "packed_b",
    "times",
    "t_end_step",
    "t_dmin_step",
    "total_substeps",
    "state",
    "detail",
    "saturated",
    "dmin_pair",
    "last_symbol",
    "closure_min",
    "closure_step",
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

fn check_part_1(ledger: &Ledger, names: &[&str]) {
    let known: Vec<&str> = ledger
        .entries
        .iter()
        .filter_map(|e| e.name)
        .chain(ledger.words.iter().map(|w| w.name))
        .collect();
    let missing: Vec<&&str> = names.iter().filter(|n| !known.contains(n)).collect();
    assert!(
        missing.is_empty(),
        "render contract Part 1 names not in the ledger: {missing:?}"
    );
}

#[test]
fn payload_fields_part_1_names_are_all_in_the_ledger() {
    check_part_1(&layout(), PART_1_AND_WORDS);
}

negative_control!(
    payload_fields_part_1_names_are_all_in_the_ledger,
    "the ledger without its closure_step entry must fail the Part 1 check",
    expected = "render contract Part 1 names not in the ledger",
    check_part_1(
        &{
            let mut l = layout();
            l.entries.retain(|e| e.name != Some("closure_step"));
            l
        },
        PART_1_AND_WORDS
    )
);

// The interiors of packed_a, packed_b and times at payload §2's bits.

/// Payload §2 / generation-root §3.1: `(name, word, offset, width, type)`.
fn section_2() -> Vec<(&'static str, &'static str, u32, u32, FieldType)> {
    use FieldType::{F16Pair, Log16, UBits};
    vec![
        ("state", "packed_a", 0, 3, UBits),
        ("detail", "packed_a", 3, 2, UBits),
        ("saturated", "packed_a", 5, 1, UBits),
        ("dmin_pair", "packed_a", 6, 2, UBits),
        ("last_symbol", "packed_a", 8, 2, UBits),
        // The Chazy latch's level .
        ("I_max", "packed_a", 10, 5, UBits),
        ("d_min", "packed_a", 16, 16, F16Pair),
        // the Cartesian drift latches in `dE_reg`'s `log16` form
        ("dE_max", "packed_b", 0, 16, Log16),
        ("dLz_max", "packed_b", 16, 16, Log16),
        // the budget word and the regularised drift (payload §2)
        ("budget_exhausted", "budget_bits", 0, 1, UBits),
        ("floor_hits", "budget_bits", 1, 15, UBits),
        ("cap_hits", "budget_bits", 16, 15, UBits),
        ("dE_reg_final", "dE_reg", 0, 16, Log16),
        ("dE_reg_max", "dE_reg", 16, 16, Log16),
        ("t_end_step", "times", 0, 16, UBits),
        ("t_dmin_step", "times", 16, 16, UBits),
        // payload §2's `coll_floor_bits`: bits 0–7 the floor's code
        ("coll_floor", "coll_floor_bits", 0, 8, UBits),
    ]
}

fn check_packed(ledger: &Ledger, rows: &[(&'static str, &'static str, u32, u32, FieldType)]) {
    let entries = gen::validate(ledger).expect("validates");
    for (name, word, offset, width, ty) in rows {
        let e = find(&entries, name);
        let at = Location::Packed {
            word,
            offset: *offset,
            width: *width,
        };
        assert_eq!(
            (&e.location, &e.ty),
            (&at, ty),
            "`{name}` is not at payload §2's bits"
        );
    }
    // No bit of packed_a is reserved 10–14 are `I_max`'s level, 15 is the departed bit.
    let a = ledger
        .words
        .iter()
        .find(|w| w.name == "packed_a")
        .expect("packed_a word");
    let reserved: Vec<(u32, u32)> = a.reserved.iter().map(|s| (s.offset, s.width)).collect();
    assert!(
        reserved.is_empty(),
        "packed_a's reserved bits: {reserved:?}"
    );
    for w in ["packed_a", "packed_b", "times", "coll_floor_bits"] {
        let bits = ledger.words.iter().find(|x| x.name == w).map(|x| x.bits);
        assert_eq!(bits, Some(32), "`{w}` is a u32 (payload §1)");
    }
}

#[test]
fn payload_fields_packed_interiors_match_payload_section_2() {
    check_packed(&layout(), &section_2());
}

negative_control!(
    payload_fields_packed_interiors_match_payload_section_2,
    "dE_max and dLz_max swapped halves must fail the bit check",
    expected = "`dE_max` is not at payload §2's bits",
    check_packed(&layout(), &{
        let mut rows = section_2();
        let at = rows
            .iter()
            .position(|r| r.0 == "dE_max")
            .expect("dE_max's row");
        rows[at].2 = 16;
        rows
    })
);

/// Payload §2: `dmin_pair` stores `3` for unset/invalid ("`3`=unset/invalid; latched"), so its entry must admit 3,
/// in its range or as its sentinel; the payload doc is canonical over generation-root §3.1.
fn check_dmin_pair_unset(e: &Entry) {
    let in_range = matches!(e.range.hi, Bound::Closed(x) if x >= 3.0);
    assert!(
        in_range || e.sentinel == Some(3.0),
        "dmin_pair's stored unset code 3 is neither in its range nor its sentinel: {:?}, sentinel {:?}",
        e.range,
        e.sentinel
    );
}

#[test]
fn payload_fields_dmin_pair_admits_its_unset_code() {
    check_dmin_pair_unset(find(&entries(), "dmin_pair"));
}

negative_control!(
    payload_fields_dmin_pair_admits_its_unset_code,
    "an entry ranged [0, 2] with no sentinel must fail",
    expected = "dmin_pair's stored unset code 3",
    check_dmin_pair_unset(&{
        let mut e = find(&entries(), "dmin_pair").clone();
        e.range = Range::int(0, 2);
        e.sentinel = None;
        e
    })
);

// Exactly two buffers; SimState's members are payload §1's, in order; the word alone moves.

/// Payload §1's `SimStateFTLE` members, in order, with their storage.
fn section_1(ftle: bool) -> Vec<(&'static str, Storage)> {
    let mut m = vec![("r", Storage::Vec2x3), ("p", Storage::Vec2x3)];
    if ftle {
        m.extend([("r_sh", Storage::Vec2x3), ("p_sh", Storage::Vec2x3)]);
    }
    for f in ["S", "theta", "mean_y", "C_ty", "E_0", "Lz_0"] {
        m.push((f, Storage::F32));
    }
    // the budget word and the regularised drift after `total_substeps` (payload §1)
    for u in [
        "packed_a",
        "packed_b",
        "times",
        "total_substeps",
        "budget_bits",
        "dE_reg",
    ] {
        m.push((u, Storage::U32));
    }
    m.extend([
        ("closure_min", Storage::F32),
        ("closure_step", Storage::U16),
        ("_reserved", Storage::U16),
        // the collision floor's record after the u16s (payload §1), then the escape rule's lagged n̂ register, three
        // Reals in place of the 4 B of declared padding that followed the record (payload §1)
        ("coll_floor_bits", Storage::U32),
        ("_nhat_lag_0", Storage::F32),
        ("_nhat_lag_1", Storage::F32),
        ("_nhat_lag_2", Storage::F32),
        // the re-boot's exact `d_min` latch and its march bits (payload §1, "Payload purity")
        ("_dmin_d2", Storage::U32),
        ("_march_bits", Storage::U32),
    ]);
    m
}

fn members(s: &Struct) -> Vec<(&'static str, Storage)> {
    s.members.iter().map(|m| (m.name, m.storage)).collect()
}

fn check_two_buffers(structs: &[Struct]) {
    let mut buffers: Vec<&str> = structs.iter().filter_map(|s| s.buffer).collect();
    buffers.sort_unstable();
    buffers.dedup();
    assert_eq!(
        buffers,
        ["SimState", "word"],
        "the payload's buffers (payload §0)"
    );
    let sim: Vec<&Struct> = structs
        .iter()
        .filter(|s| s.buffer == Some("SimState"))
        .collect();
    let names: Vec<&str> = sim.iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        ["SimStateFTLE", "SimStateBase"],
        "SimState's variants"
    );
    assert_eq!(
        members(sim[0]),
        section_1(true),
        "SimStateFTLE is not payload §1's"
    );
    assert_eq!(
        members(sim[1]),
        section_1(false),
        "SimStateBase is not payload §1's"
    );
    let word: Vec<&Struct> = structs
        .iter()
        .filter(|s| s.buffer == Some("word"))
        .collect();
    assert_eq!(word.len(), 1, "one word-buffer element");
    assert_eq!(
        members(word[0]).iter().map(|m| m.1).collect::<Vec<_>>(),
        [Storage::U32x4],
        "the word buffer's element is one vec4<u32> (§3.3a)"
    );
    assert_eq!(word[0].align, 16, "vec4<u32> is 16-aligned");
    for s in &sim {
        assert_eq!(s.align, 8, "{} is 8-byte aligned", s.name);
    }
}

#[test]
fn payload_buffers_two_buffers_and_simstate_is_section_1() {
    check_two_buffers(&payload::structs());
}

negative_control!(
    payload_buffers_two_buffers_and_simstate_is_section_1,
    "moving closure_min out of SimStateBase into its own buffer must fail",
    expected = "SimStateBase is not payload §1's",
    check_two_buffers(&{
        let mut s = payload::structs();
        let i = s[1]
            .members
            .iter()
            .position(|m| m.name == "closure_min")
            .unwrap();
        s[1].members.remove(i);
        s
    })
);

// The precision rule (payload §1): f16 only for the five latches; closure_min f32.

fn check_precision(entries: &[Entry]) {
    let f32x6 = FieldType::Vector {
        component: Box::new(FieldType::F32),
        k: 6,
    };
    for name in ["r", "p", "r_sh", "p_sh"] {
        assert_eq!(find(entries, name).ty, f32x6, "`{name}` is 12 × f32");
    }
    for name in ["S", "theta", "mean_y", "C_ty", "E_0", "Lz_0", "closure_min"] {
        assert_eq!(find(entries, name).ty, FieldType::F32, "`{name}` is f32");
    }
    let mut f16: Vec<&str> = entries
        .iter()
        .filter(|e| {
            e.ty == FieldType::F16Pair || e.ty == FieldType::Fixed16 || e.ty == FieldType::Log16
        })
        .map(|e| e.name)
        .collect();
    f16.sort_unstable();
    assert_eq!(
        f16,
        ["dE_max", "dE_reg_final", "dE_reg_max", "dLz_max", "d_min"],
        "only the five latches are 16-bit floats, d_min binary16 and the drifts log16 (payload §1)"
    );
}

#[test]
fn payload_precision_rule_of_payload_section_1() {
    check_precision(&entries());
}

negative_control!(
    payload_precision_rule_of_payload_section_1,
    "closure_min as an f16-pair is the width payload §1 rejects",
    expected = "`closure_min` is f32",
    check_precision(&{
        let mut e = entries();
        e.iter_mut().find(|e| e.name == "closure_min").unwrap().ty = FieldType::F16Pair;
        e
    })
);

// §3.4's table, transcribed here independently (`delta_*_max_abs` are `dE_max`, `dLz_max`).

fn open0() -> Range {
    Range {
        lo: Bound::Open(0.0),
        hi: Bound::Unbounded,
    }
}

fn closed0() -> Range {
    Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Unbounded,
    }
}

fn check_3_4(entries: &[Entry], rows: &[(&str, Scale, Option<Range>)]) {
    for (name, scale, lo_range) in rows {
        let e = find(entries, name);
        assert_eq!(e.scale, *scale, "§3.4 `{name}`'s scale");
        if let Some(r) = lo_range {
            assert_eq!(e.range, *r, "§3.4 `{name}`'s range");
        }
        // `d_min`'s unset value, and so its sentinel, is +inf; `closure_min`'s, the minimum of an empty set before
        // departure, is +inf too (payload §1, §2).
        let want = if *name == "d_min" || *name == "closure_min" {
            Some(f64::INFINITY)
        } else {
            None
        };
        assert_eq!(e.sentinel, want, "§3.4 / payload §1 `{name}`'s sentinel");
    }
    for name in ["ftle", "energy_drift", "Lz_drift", "diffusion"] {
        assert!(
            matches!(find(entries, name).location, Location::Derived { .. }),
            "`{name}` is derived at read, not stored (payload §5)"
        );
    }
}

fn rows_3_4() -> Vec<(&'static str, Scale, Option<Range>)> {
    vec![
        ("t_end_step", Scale::Lin, Some(Range::int(0, 65535))),
        ("d_min", Scale::Log, Some(open0())),
        ("ftle", Scale::Lin, None),
        ("energy_drift", Scale::Diverging, None),
        ("diffusion", Scale::Lin, None),
        ("dE_max", Scale::Log, Some(closed0())),
        ("Lz_drift", Scale::Diverging, None),
        ("dLz_max", Scale::Log, Some(closed0())),
        ("E_0", Scale::Diverging, None),
        ("Lz_0", Scale::Diverging, None),
        ("closure_min", Scale::Log, Some(closed0())),
        ("closure_step", Scale::Lin, Some(Range::int(0, 65535))),
    ]
}

#[test]
fn catalogue_scalars_section_3_4_table() {
    check_3_4(&entries(), &rows_3_4());
}

negative_control!(
    catalogue_scalars_section_3_4_table,
    "Lz_drift on a lin scale is not §3.4's diverging",
    expected = "§3.4 `Lz_drift`'s scale",
    check_3_4(&entries(), &[("Lz_drift", Scale::Lin, None)])
);

// The gate accepts `floor` only as a sim-key parameter name (§3.8).

fn check_floor_value_refused(floor: &'static str) {
    let mut ledger = layout();
    let e = ledger
        .entries
        .iter_mut()
        .find(|e| e.name == Some("Lz_drift"))
        .expect("Lz_drift entry");
    e.floor = Some(floor);
    let refused = gen::generate(&ledger, gen::EMITTERS).is_err();
    assert!(refused, "floor `{floor}` was accepted");
}

#[test]
fn payload_floor_refuses_a_packed_word() {
    // `packed_a` is a stored SimState field (payload §1), declared in the ledger as a word, not a sim-key parameter.
    check_floor_value_refused("packed_a");
}

negative_control!(
    payload_floor_refuses_a_packed_word,
    "eps_L is a sim-key parameter, so it is accepted and the refusal check must fail",
    expected = "floor `eps_L` was accepted",
    check_floor_value_refused("eps_L")
);

#[test]
fn payload_floor_refuses_a_number() {
    // §3.8: the floor "is named, not stored"; `1e-6` is eps_L's default value (integrator contract), not a name.
    check_floor_value_refused("1e-6");
}

negative_control!(
    payload_floor_refuses_a_number,
    "eps_L is a sim-key parameter, so it is accepted and the refusal check must fail",
    expected = "floor `eps_L` was accepted",
    check_floor_value_refused("eps_L")
);

fn check_only_the_two_floors(entries: &[Entry]) {
    let mut floored: Vec<(&str, &str)> = entries
        .iter()
        .filter_map(|e| e.floor.map(|f| (e.name, f)))
        .collect();
    floored.sort_unstable();
    assert_eq!(
        floored,
        [("Lz_drift", "eps_L"), ("energy_drift", "eps_E")],
        "the floors are §3.4's two and no others"
    );
}

#[test]
fn payload_floor_only_the_two_drifts() {
    check_only_the_two_floors(&entries());
}

negative_control!(
    payload_floor_only_the_two_drifts,
    "a floor on E_0 is not one of §3.4's",
    expected = "the floors are §3.4's two and no others",
    check_only_the_two_floors(&{
        let mut e = entries();
        e.iter_mut().find(|e| e.name == "E_0").unwrap().floor = Some("eps_E");
        e
    })
);

/// The payload ledger with `name`'s entry changed by `edit`.
fn edited(name: &str, edit: impl FnOnce(&mut ledger::schema::EntryBuilder)) -> Ledger {
    let mut ledger = layout();
    let e = ledger
        .entries
        .iter_mut()
        .find(|e| e.name == Some(name))
        .unwrap_or_else(|| panic!("the payload ledger has `{name}`"));
    edit(e);
    ledger
}

/// Generation from `ledger` with `emitters` is refused, and the refusal names each of `names`.
fn check_refused(ledger: &Ledger, emitters: &[Emitter], names: &[&str]) {
    let message = match gen::generate(ledger, emitters) {
        Ok(_) => panic!("generation was not refused"),
        Err(error) => error.to_string(),
    };
    for name in names {
        assert!(
            message.contains(name),
            "refused, but not naming `{name}`: {message}"
        );
    }
}

// `E_0` is f32 in both variants; a ledger typing it otherwise disagrees with the struct and is refused.
// The emitter is passed as a function pointer taken in this crate, not through `EMITTERS`.

fn check_e0_typed(ty: FieldType) {
    let ledger = edited("E_0", |e| e.ty = Some(ty));
    let own: [Emitter; 1] = [rust::emit];
    check_refused(&ledger, &own, &["`SimStateFTLE.E_0`", "`SimStateBase.E_0`"]);
}

#[test]
fn payload_precision_generation_refuses_a_non_f32_drift_reference() {
    check_e0_typed(FieldType::UBits);
}

negative_control!(
    payload_precision_generation_refuses_a_non_f32_drift_reference,
    "E_0 typed f32, as payload §1 stores it, agrees with both structs, so generation must not be refused",
    expected = "generation was not refused",
    check_e0_typed(FieldType::F32)
);

// `closure_step` is a u16; a ledger whose range for it exceeds u16 cannot be stored there and is refused.

fn check_closure_step_hi(hi: f64) {
    let ledger = edited("closure_step", |e| {
        e.range = Some(Range {
            lo: Bound::Closed(0.0),
            hi: Bound::Closed(hi),
        })
    });
    check_refused(
        &ledger,
        gen::EMITTERS,
        &["`SimStateFTLE.closure_step`", "`SimStateBase.closure_step`"],
    );
}

#[test]
fn closure_fields_generation_refuses_a_closure_step_wider_than_u16() {
    check_closure_step_hi(f64::from(u16::MAX) + 1.0);
}

negative_control!(
    closure_fields_generation_refuses_a_closure_step_wider_than_u16,
    "a closure_step range ending at u16::MAX fits the u16 member, so generation must not be refused",
    expected = "generation was not refused",
    check_closure_step_hi(f64::from(u16::MAX))
);

// Through `cargo xtask codegen`'s path (`gen::run` with `EMITTERS`): a ledger missing a struct member's
// entry is refused, naming the member, and no generated file is written.

fn check_run_refuses_without(name: Option<&str>) {
    let mut ledger = layout();
    if let Some(name) = name {
        ledger.entries.retain(|e| e.name != Some(name));
    }
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("codegen_run_{}", name.unwrap_or("none")));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create the scratch root");
    let result = gen::run(&ledger, gen::EMITTERS, &root);
    let written = root.join(rust::PATH).exists();
    let message = match result {
        Ok(_) => panic!("codegen was not refused (wrote generated.rs: {written})"),
        Err(message) => message,
    };
    assert!(
        !written,
        "codegen was refused but still wrote {}",
        rust::PATH
    );
    assert!(
        message.contains("`SimStateFTLE.theta`") && message.contains("`SimStateBase.theta`"),
        "refused, but not naming theta in both variants: {message}"
    );
}

#[test]
fn payload_fields_codegen_refuses_a_member_with_no_entry_and_writes_nothing() {
    check_run_refuses_without(Some("theta"));
}

negative_control!(
    payload_fields_codegen_refuses_a_member_with_no_entry_and_writes_nothing,
    "the whole payload ledger ties every member, so codegen must write generated.rs and not be refused",
    expected = "codegen was not refused (wrote generated.rs: true)",
    check_run_refuses_without(None)
);

const WGSL: &str = "crates/render/frag/generated/payload_unpack.wgsl";
/// The generated read side, which follows the unpack layer in the fragment's WGSL and holds `sample_read`.
const READ_SIDE: &str = "crates/render/frag/generated/read_side.wgsl";
const RUST: &str = "crates/kernel/src/payload/generated.rs";

fn read(rel: &str) -> String {
    let p = Path::new(crate::manifest_dir()).join("../..").join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn wgsl() -> String {
    read(WGSL)
}

/// The fragment's generated WGSL: the unpack layer, then the read side.
fn fragment() -> String {
    format!("{}\n{}", read(WGSL), read(READ_SIDE))
}

fn parse(src: &str) -> Module {
    naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)))
}

fn ty_name(m: &Module, h: naga::Handle<naga::Type>) -> String {
    let sc = |s: Scalar| match (s.kind, s.width) {
        (ScalarKind::Float, 4) => "f32".to_string(),
        (ScalarKind::Uint, 4) => "u32".to_string(),
        (ScalarKind::Sint, 4) => "i32".to_string(),
        other => format!("{other:?}"),
    };
    match &m.types[h].inner {
        TypeInner::Scalar(s) => sc(*s),
        TypeInner::Vector { size, scalar } => format!("vec{}<{}>", *size as u8, sc(*scalar)),
        TypeInner::Array { base, size, .. } => match size {
            ArraySize::Constant(n) => format!("array<{}, {n}>", ty_name(m, *base)),
            _ => format!("array<{}>", ty_name(m, *base)),
        },
        TypeInner::Struct { .. } => m.types[h].name.clone().unwrap_or_default(),
        other => format!("{other:?}"),
    }
}

// The struct layouts, from payload §1 and dd_generation_root §3.6 as written there.

const V2X3: &str = "array<vec2<f32>, 3>";

/// Payload §1's `SimStateFTLE`, member by member: name, WGSL type, byte size.
const FTLE: [(&str, &str, u32); 24] = [
    ("r", V2X3, 24),
    ("p", V2X3, 24),
    ("r_sh", V2X3, 24),
    ("p_sh", V2X3, 24),
    ("S", "f32", 4),
    ("theta", "f32", 4),
    ("mean_y", "f32", 4),
    ("C_ty", "f32", 4),
    ("E_0", "f32", 4),
    ("Lz_0", "f32", 4),
    ("packed_a", "u32", 4),
    ("packed_b", "u32", 4),
    ("times", "u32", 4),
    ("total_substeps", "u32", 4),
    // the budget word and the regularised drift (payload §1).
    ("budget_bits", "u32", 4),
    ("dE_reg", "u32", 4),
    ("closure_min", "f32", 4),
    // closure_step: u16 and _reserved: u16 as one u32.
    ("closure_step_reserved", "u32", 4),
    // the collision floor's record (payload §1), then the escape rule's lagged n̂ register,
    // three f32s in place of the 4 B of declared padding that followed it (payload §1).
    ("coll_floor_bits", "u32", 4),
    ("_nhat_lag_0", "f32", 4),
    ("_nhat_lag_1", "f32", 4),
    ("_nhat_lag_2", "f32", 4),
    // the re-boot's exact `d_min` latch and its march bits (payload §1, "Payload purity").
    ("_dmin_d2", "u32", 4),
    ("_march_bits", "u32", 4),
];

/// `(name, offset, type)` for each member of `fields` laid end to end from 0.
fn packed(fields: &[(&'static str, &'static str, u32)]) -> Vec<(String, u32, String)> {
    let mut at = 0;
    fields
        .iter()
        .map(|&(n, t, s)| {
            let r = (n.to_string(), at, t.to_string());
            at += s;
            r
        })
        .collect()
}

/// `(name, offset, type)` of each member of WGSL struct `name`, its span and its alignment.
fn wgsl_struct(src: &str, name: &str) -> (Vec<(String, u32, String)>, u32, u32) {
    let m = parse(src);
    let mut lay = naga::proc::Layouter::default();
    lay.update(m.to_ctx()).expect("layouts");
    let (h, t) = m
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no WGSL struct `{name}`"));
    let TypeInner::Struct { members, span } = &t.inner else {
        panic!("`{name}` is not a struct")
    };
    let got = members
        .iter()
        .map(|mm| {
            (
                mm.name.clone().unwrap_or_default(),
                mm.offset,
                ty_name(&m, mm.ty),
            )
        })
        .collect();
    (got, *span, lay[h].alignment.round_up(1))
}

fn check_simstate(src: &str) {
    let base: Vec<_> = FTLE
        .iter()
        .copied()
        .filter(|(n, _, _)| *n != "r_sh" && *n != "p_sh")
        .collect();
    for (name, fields, size) in [
        ("SimStateFTLE", FTLE.to_vec(), 176),
        ("SimStateBase", base, 128),
    ] {
        let (got, span, align) = wgsl_struct(src, name);
        let want = packed(&fields);
        assert_eq!(got, want, "`{name}` is not payload §1's layout");
        assert_eq!(span, size, "`{name}` is {span} B, not payload §1's {size}");
        assert_eq!(align, 8, "`{name}` is aligned to {align}, not 8");
    }
    // `closure_step_reserved`'s offsets, stated as numbers: 148 (FTLE) and 100 (Base).
    let (f, ..) = wgsl_struct(src, "SimStateFTLE");
    let (b, ..) = wgsl_struct(src, "SimStateBase");
    let at = |v: &[(String, u32, String)]| {
        v.iter()
            .find(|x| x.0 == "closure_step_reserved")
            .map(|x| (x.1, x.2.clone()))
    };
    assert_eq!(
        at(&f),
        Some((148, "u32".to_string())),
        "FTLE closure_step_reserved"
    );
    assert_eq!(
        at(&b),
        Some((100, "u32".to_string())),
        "Base closure_step_reserved"
    );
}

#[test]
fn wgsl_simstate_layouts_are_payload_section_1() {
    check_simstate(&wgsl());
}

negative_control!(
    wgsl_simstate_layouts_are_payload_section_1,
    "closure_min declared u32, not f32, is not payload §1's layout",
    expected = "`SimStateFTLE` is not payload §1's layout",
    check_simstate(&wgsl().replacen("closure_min: f32,", "closure_min: u32,", 1))
);

#[test]
fn wgsl_simstate_base_drops_only_the_shadow() {
    check_simstate(&wgsl());
}

negative_control!(
    wgsl_simstate_base_drops_only_the_shadow,
    "a SimStateBase that keeps the shadow is 176 B, not 128",
    expected = "`SimStateBase` is not payload §1's layout",
    check_simstate(&wgsl().replacen(
        "struct SimStateBase {\n    r: array<vec2<f32>, 3>,\n    p: array<vec2<f32>, 3>,",
        "struct SimStateBase {\n    r: array<vec2<f32>, 3>,\n    p: array<vec2<f32>, 3>,\n    r_sh: array<vec2<f32>, 3>,\n    p_sh: array<vec2<f32>, 3>,",
        1
    ))
);

/// dd_generation_root §3.6: twelve f32 fields in order, then declared padding to 64 B.
const IC: [&str; 12] = [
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

fn check_icdescriptor(src: &str) {
    let (got, span, _) = wgsl_struct(src, "ICDescriptor");
    assert!(
        got.len() > 12,
        "`ICDescriptor` declares no padding: {got:?}"
    );
    for (i, n) in IC.iter().enumerate() {
        assert_eq!(
            got[i],
            (n.to_string(), 4 * i as u32, "f32".to_string()),
            "`ICDescriptor` member {i} is not §3.6's `{n}`"
        );
    }
    for pad in &got[12..] {
        assert!(
            pad.0.starts_with('_'),
            "`ICDescriptor.{}` is not declared padding",
            pad.0
        );
        assert!(pad.1 >= 48, "padding inside the fields");
    }
    assert_eq!(span, 64, "`ICDescriptor` is {span} B, not 64");
}

#[test]
fn wgsl_icdescriptor_is_generation_root_3_6() {
    check_icdescriptor(&wgsl());
}

negative_control!(
    wgsl_icdescriptor_is_generation_root_3_6,
    "V_0 and K_0 exchanged is not §3.6's order",
    expected = "`ICDescriptor` member 8 is not §3.6's `K_0`",
    check_icdescriptor(&wgsl().replacen(
        "    K_0: f32,\n    V_0: f32,",
        "    V_0: f32,\n    K_0: f32,",
        1
    ))
);

#[test]
fn wgsl_icdescriptor_is_64_bytes() {
    check_icdescriptor(&wgsl());
}

negative_control!(
    wgsl_icdescriptor_is_64_bytes,
    "padding of 12 B leaves the descriptor at 60 B",
    expected = "`ICDescriptor` is 60 B, not 64",
    check_icdescriptor(&wgsl().replacen("_pad: array<u32, 4>,", "_pad: array<u32, 3>,", 1))
);

// The buffers' bindings.

fn wgsl_u32_const(m: &Module, name: &str) -> u32 {
    let (_, c) = m
        .constants
        .iter()
        .find(|(_, c)| c.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no WGSL const `{name}`"));
    match m.global_expressions[c.init] {
        Expression::Literal(Literal::U32(v)) => v,
        ref e => panic!("`{name}` is not a u32 literal: {e:?}"),
    }
}

fn rust_u32_const(src: &str, name: &str) -> u32 {
    let head = format!("pub const {name}: u32 = ");
    let line = src
        .lines()
        .find(|l| l.starts_with(&head))
        .unwrap_or_else(|| panic!("no Rust `pub const {name}: u32`"));
    line[head.len()..]
        .trim_end_matches(';')
        .trim()
        .parse()
        .expect("a decimal u32")
}

fn check_bindings(src: &str, rust: &str) {
    let m = parse(src);
    // The binding numbers as the render contract states them, not as the ledger has them.
    for (buf, elem, prefix, group, binding) in [
        ("simstate_buffer", "array<SimStateFTLE>", "SIMSTATE", 1, 0),
        ("word_buffer", "array<vec4<u32>>", "WORD", 1, 1),
    ] {
        let (_, g) = m
            .global_variables
            .iter()
            .find(|(_, g)| g.name.as_deref() == Some(buf))
            .unwrap_or_else(|| panic!("no `{buf}`"));
        assert_eq!(ty_name(&m, g.ty), elem, "`{buf}`'s type");
        assert_eq!(
            g.space,
            AddressSpace::Storage {
                access: StorageAccess::LOAD
            },
            "`{buf}` is not read-only storage"
        );
        let b = g
            .binding
            .as_ref()
            .unwrap_or_else(|| panic!("`{buf}` unbound"));
        assert_eq!(
            (b.group, b.binding),
            (group, binding),
            "`{buf}` is not at its stated binding"
        );
        for (suffix, v) in [("GROUP", b.group), ("BINDING", b.binding)] {
            let name = format!("{prefix}_{suffix}");
            assert_eq!(
                wgsl_u32_const(&m, &name),
                v,
                "WGSL `{name}` differs from `{buf}`'s attribute"
            );
            assert_eq!(
                rust_u32_const(rust, &name),
                v,
                "Rust `{name}` differs from `{buf}`'s attribute"
            );
        }
    }
    for (_, g) in m.global_variables.iter() {
        if let Some(b) = &g.binding {
            assert_ne!(b.group, 0, "`{:?}` is bound in group 0", g.name);
        }
    }
}

#[test]
fn wgsl_bindings_are_r343s() {
    check_bindings(&wgsl(), &read(RUST));
}

negative_control!(
    wgsl_bindings_are_r343s,
    "the state buffer in group 0 is not its stated binding",
    expected = "`simstate_buffer` is not at its stated binding",
    check_bindings(
        &wgsl().replace("@group(1) @binding(0) var", "@group(0) @binding(0) var"),
        &read(RUST)
    )
);

#[test]
fn wgsl_binding_constants_match_the_rust() {
    check_bindings(&wgsl(), &read(RUST));
}

negative_control!(
    wgsl_binding_constants_match_the_rust,
    "a Rust WORD_BINDING of 2 differs from the attribute",
    expected = "Rust `WORD_BINDING` differs",
    check_bindings(
        &wgsl(),
        &read(RUST).replace(
            "pub const WORD_BINDING: u32 = 1;",
            "pub const WORD_BINDING: u32 = 2;"
        )
    )
);

#[test]
fn wgsl_buffers_are_read_only_storage() {
    check_bindings(&wgsl(), &read(RUST));
}

negative_control!(
    wgsl_buffers_are_read_only_storage,
    "a writable word buffer is not read-only",
    expected = "`word_buffer` is not read-only storage",
    check_bindings(
        &wgsl().replace(
            "var<storage, read> word_buffer",
            "var<storage, read_write> word_buffer"
        ),
        &read(RUST)
    )
);

#[test]
fn wgsl_nothing_in_group_0() {
    check_bindings(&wgsl(), &read(RUST));
}

negative_control!(
    wgsl_nothing_in_group_0,
    "an extra uniform in group 0 must fail",
    expected = "is bound in group 0",
    check_bindings(
        &format!(
            "{}\n@group(0) @binding(0) var<uniform> frame: vec4<f32>;\n",
            wgsl()
        ),
        &read(RUST)
    )
);

// Only sample_read uses the buffers, one stored member per load; no setter.

/// The global a pointer expression in `f` is rooted at, if any.
fn root_global(
    f: &naga::Function,
    mut e: naga::Handle<Expression>,
) -> Option<naga::Handle<naga::GlobalVariable>> {
    loop {
        match f.expressions[e] {
            Expression::GlobalVariable(g) => return Some(g),
            Expression::Access { base, .. } | Expression::AccessIndex { base, .. } => e = base,
            _ => return None,
        }
    }
}

fn stores_to_global(f: &naga::Function, b: &Block) -> bool {
    b.iter().any(|s| match s {
        Statement::Store { pointer, .. } => root_global(f, *pointer).is_some(),
        Statement::Atomic { pointer, .. } => root_global(f, *pointer).is_some(),
        Statement::Block(b) => stores_to_global(f, b),
        Statement::If { accept, reject, .. } => {
            stores_to_global(f, accept) || stores_to_global(f, reject)
        }
        Statement::Loop {
            body, continuing, ..
        } => stores_to_global(f, body) || stores_to_global(f, continuing),
        Statement::Switch { cases, .. } => cases.iter().any(|c| stores_to_global(f, &c.body)),
        _ => false,
    })
}

/// The steps from the global a pointer expression in `f` is rooted at down to it: `None` for a runtime index (its
/// expression alongside), `Some(k)` for a member or component.
fn access_path(
    f: &naga::Function,
    mut e: naga::Handle<Expression>,
) -> Vec<(Option<u32>, Option<naga::Handle<Expression>>)> {
    let mut steps = Vec::new();
    loop {
        match f.expressions[e] {
            Expression::Access { base, index } => {
                steps.push((None, Some(index)));
                e = base;
            }
            Expression::AccessIndex { base, index } => {
                steps.push((Some(index), None));
                e = base;
            }
            _ => break,
        }
    }
    steps.reverse();
    steps
}

/// The one reader of both buffers.
const READER: &str = "sample_read";

fn check_read_only_access(src: &str) {
    let m = parse(src);
    let fns = m
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(m.entry_points.iter().map(|e| &e.function));
    for f in fns {
        let name = f.name.clone().unwrap_or_default();
        for (_, e) in f.expressions.iter() {
            if let Expression::GlobalVariable(g) = *e {
                let gname = m.global_variables[g].name.as_deref().unwrap_or("");
                if gname == "simstate_buffer" || gname == "word_buffer" {
                    assert_eq!(
                        name, READER,
                        "`{name}` uses `{gname}`, which only `{READER}` may read"
                    );
                }
            }
            if let Expression::Math {
                fun: MathFunction::InsertBits,
                ..
            } = e
            {
                panic!("`{name}` calls insertBits: the unpack layer emits no setter");
            }
        }
        assert!(
            !stores_to_global(f, &f.body),
            "`{name}` stores to a global: the layer only reads"
        );
        assert!(
            !name.starts_with("set_") && !name.contains("_set_"),
            "`{name}` is a setter: the layer only reads"
        );
    }
    // `sample_read(i, …)` indexes both buffers by its first argument, a u32, the same i for both, and loads one stored
    // member at a time, never a whole `SimStateFTLE`.
    let (_, f) = m
        .functions
        .iter()
        .find(|(_, f)| f.name.as_deref() == Some(READER))
        .unwrap_or_else(|| panic!("no `{READER}`"));
    assert!(!f.arguments.is_empty(), "`{READER}` takes no index");
    assert_eq!(
        ty_name(&m, f.arguments[0].ty),
        "u32",
        "`{READER}`'s index is not a u32"
    );
    let mut read = Vec::new();
    for (_, e) in f.expressions.iter() {
        let Expression::Load { pointer } = *e else {
            continue;
        };
        let Some(g) = root_global(f, pointer) else {
            continue;
        };
        let gname = m.global_variables[g].name.clone().unwrap_or_default();
        if gname != "simstate_buffer" && gname != "word_buffer" {
            continue;
        }
        let path = access_path(f, pointer);
        let by_arg = matches!(path.first(), Some((None, Some(index)))
            if matches!(f.expressions[*index], Expression::FunctionArgument(0)));
        assert!(
            by_arg,
            "`{READER}` does not index `{gname}` by its argument"
        );
        if gname == "simstate_buffer" {
            assert!(
                matches!(path.get(1), Some((Some(_), _))),
                "`{READER}` loads a whole stored struct from `simstate_buffer`, not one member"
            );
        }
        read.push(gname);
    }
    for buffer in ["simstate_buffer", "word_buffer"] {
        assert!(
            read.iter().any(|g| g == buffer),
            "`{READER}` does not read `{buffer}`"
        );
    }
}

#[test]
fn wgsl_buffers_read_only_through_sample_functions() {
    check_read_only_access(&fragment());
}

negative_control!(
    wgsl_buffers_read_only_through_sample_functions,
    "an accessor indexing word_buffer itself must fail",
    expected = "`fgw_at` uses `word_buffer`, which only `sample_read` may read",
    check_read_only_access(&format!(
        "{}\nfn fgw_at(i: u32) -> u32 {{ return fgw_length_raw(word_buffer[i]); }}\n",
        fragment()
    ))
);

#[test]
fn wgsl_no_setter() {
    check_read_only_access(&fragment());
}

negative_control!(
    wgsl_no_setter,
    "an insertBits setter must fail",
    expected = "calls insertBits",
    check_read_only_access(&format!(
        "{}\nfn sd_put_last_symbol(pa: u32, s: u32) -> u32 {{ return insertBits(pa, s, 8u, 2u); }}\n",
        fragment()
    ))
);

#[test]
fn wgsl_sample_functions_index_by_their_argument() {
    check_read_only_access(&fragment());
}

negative_control!(
    wgsl_sample_functions_index_by_their_argument,
    "sample_read reading the word at a constant index, not its argument, must fail",
    expected = "`sample_read` does not index `word_buffer` by its argument",
    {
        let src = fragment();
        assert!(
            src.contains("word_buffer[i]"),
            "the control's pattern is gone"
        );
        check_read_only_access(&src.replace("word_buffer[i]", "word_buffer[0u + 0u * i]"))
    }
);

// Unset by bits, never isinf / isnan / a float comparison standing in for them.

fn strip_line_comments(src: &str) -> String {
    src.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_float(m: &Module, info: &naga::valid::FunctionInfo, e: naga::Handle<Expression>) -> bool {
    matches!(
        info[e].ty.inner_with(&m.types),
        TypeInner::Scalar(Scalar {
            kind: ScalarKind::Float,
            ..
        }) | TypeInner::Vector {
            scalar: Scalar {
                kind: ScalarKind::Float,
                ..
            },
            ..
        }
    )
}

/// A float constant of magnitude ≥ f16's largest finite (65504) or non-finite: the stand-in for an infinity test.
fn big_float(f: &naga::Function, e: naga::Handle<Expression>) -> bool {
    match f.expressions[e] {
        Expression::Literal(Literal::F32(v)) => !v.is_finite() || v.abs() >= 65504.0,
        Expression::Literal(Literal::AbstractFloat(v)) => !v.is_finite() || v.abs() >= 65504.0,
        _ => false,
    }
}

fn check_no_float_unset_tests(src: &str) {
    let code = strip_line_comments(src).to_lowercase();
    for word in ["isinf", "isnan"] {
        assert!(!code.contains(word), "the generated WGSL calls {word}");
    }
    let m = parse(src);
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&m)
    .expect("the generated WGSL validates");
    for (h, f) in m.functions.iter() {
        let fi = &info[h];
        let name = f.name.clone().unwrap_or_default();
        for (_, e) in f.expressions.iter() {
            match *e {
                Expression::Relational { fun, .. } => assert!(
                    !matches!(
                        fun,
                        naga::RelationalFunction::IsNan | naga::RelationalFunction::IsInf
                    ),
                    "`{name}` tests {fun:?}"
                ),
                Expression::Binary { op, left, right } => {
                    let cmp = matches!(
                        op,
                        BinaryOperator::Equal
                            | BinaryOperator::NotEqual
                            | BinaryOperator::Less
                            | BinaryOperator::LessEqual
                            | BinaryOperator::Greater
                            | BinaryOperator::GreaterEqual
                    );
                    if !cmp {
                        continue;
                    }
                    assert!(left != right, "`{name}` compares a value with itself");
                    if is_float(&m, fi, left) || is_float(&m, fi, right) {
                        assert!(
                            !big_float(f, left) && !big_float(f, right),
                            "`{name}` compares a float with an infinity stand-in"
                        );
                        // a float compared with itself through two loads of the same argument
                        let same_arg = matches!(
                            (&f.expressions[left], &f.expressions[right]),
                            (Expression::FunctionArgument(a), Expression::FunctionArgument(b)) if a == b
                        );
                        assert!(!same_arg, "`{name}` compares a value with itself");
                    }
                }
                _ => {}
            }
        }
    }
    // PA_D_MIN_UNSET is f16 +inf: sign 0, exponent all ones (5 bits), mantissa 0 (IEEE 754 binary16).
    let inf16 = 0x1f << 10;
    assert_eq!(
        wgsl_u32_const(&m, "PA_D_MIN_UNSET"),
        inf16,
        "PA_D_MIN_UNSET is not f16 +inf's bits"
    );
    assert!(
        m.functions
            .iter()
            .any(|(_, f)| f.name.as_deref() == Some("pa_d_min_is_unset")),
        "no `pa_d_min_is_unset`"
    );
}

#[test]
fn wgsl_unset_is_tested_by_bits() {
    check_no_float_unset_tests(&wgsl());
}

negative_control!(
    wgsl_unset_is_tested_by_bits,
    "a self-comparison NaN test must fail",
    expected = "compares a value with itself",
    check_no_float_unset_tests(&format!(
        "{}\nfn pa_d_min_is_nan(w: u32) -> bool {{ let d = pa_d_min(w); return d != d; }}\n",
        wgsl()
    ))
);

#[test]
fn wgsl_no_float_stand_in_for_isinf() {
    check_no_float_unset_tests(&wgsl());
}

negative_control!(
    wgsl_no_float_stand_in_for_isinf,
    "an unset test by d_min > 65504.0 must fail",
    expected = "compares a float with an infinity stand-in",
    check_no_float_unset_tests(&wgsl().replace(
        "fn pa_d_min_is_unset(w: u32) -> bool { return extractBits(w, 16u, 16u) == PA_D_MIN_UNSET; }",
        "fn pa_d_min_is_unset(w: u32) -> bool { return pa_d_min(w) > 65504.0; }"
    ))
);

#[test]
fn wgsl_pa_d_min_unset_is_f16_inf() {
    check_no_float_unset_tests(&wgsl());
}

negative_control!(
    wgsl_pa_d_min_unset_is_f16_inf,
    "PA_D_MIN_UNSET as f16 -inf's bits must fail",
    expected = "PA_D_MIN_UNSET is not f16 +inf's bits",
    check_no_float_unset_tests(&wgsl().replace(
        "PA_D_MIN_UNSET: u32 = 0x7c00u",
        "PA_D_MIN_UNSET: u32 = 0xfc00u"
    ))
);

const NAMES: [&str; 6] = ["m0", "_m1", "m2", "_m3", "m4", "_m5"];
const KINDS: [Storage; 3] = [Storage::F32, Storage::U16, Storage::U32];

fn wgsl_type(s: Storage) -> Option<&'static str> {
    match s {
        Storage::F32 => Some("f32"),
        Storage::U32 => Some("u32"),
        _ => None,
    }
}

/// Every sequence of `KINDS` of each length 0..=6.
fn all_structs() -> Vec<Struct> {
    let mut out = Vec::new();
    for len in 0..=NAMES.len() {
        let total = KINDS.len().pow(len as u32);
        for code in 0..total {
            let mut c = code;
            let members = (0..len)
                .map(|i| {
                    let storage = KINDS[c % KINDS.len()];
                    c /= KINDS.len();
                    Member {
                        name: NAMES[i],
                        storage,
                    }
                })
                .collect();
            out.push(Struct {
                name: "T",
                align: 4,
                buffer: None,
                indexed: false,
                members,
            });
        }
    }
    out
}

/// `got` stores `s`'s members field by field, as the module doc states.
fn check_field_by_field(s: &Struct, got: &[WgslMember]) {
    let ledger: Vec<&str> = s.members.iter().map(|m| m.name).collect();
    let stored: Vec<&str> = got.iter().flat_map(|w| w.stores.iter().copied()).collect();
    assert_eq!(
        stored, ledger,
        "the WGSL members do not store the ledger members once each, in order, for {s:?}"
    );
    let storage_of = |n: &str| s.members.iter().find(|m| m.name == n).unwrap().storage;
    let mut i = 0;
    for w in got {
        match w.stores.as_slice() {
            [a, b] => {
                assert!(
                    storage_of(a) == Storage::U16 && storage_of(b) == Storage::U16,
                    "a WGSL member stores two ledger members that are not both u16, for {s:?}"
                );
                assert_eq!(
                    (w.name.as_str(), w.ty.as_str()),
                    (format!("{a}_{}", b.trim_start_matches('_')).as_str(), "u32"),
                    "a u16 pair is not one u32 named <first>_<second>, for {s:?}"
                );
            }
            [a] => {
                assert_eq!(w.name, *a, "a lone member is renamed, for {s:?}");
                let st = storage_of(a);
                if let Some(t) = wgsl_type(st) {
                    assert_eq!(w.ty, t, "a lone member has the wrong WGSL type, for {s:?}");
                } else {
                    // A lone u16: it must have no u16 beside it that it could have been paired with, i.e. the
                    // pairing is greedy left to right, as two u16 members in a row are one u32
                    let next = s.members.get(i + 1).map(|m| m.storage);
                    assert!(
                        next != Some(Storage::U16),
                        "a u16 followed by a u16 is left unpaired, for {s:?}"
                    );
                    assert_ne!(w.ty, "u32", "a lone u16 is passed off as a u32, for {s:?}");
                }
            }
            other => panic!(
                "a WGSL member stores {} ledger members, for {s:?}",
                other.len()
            ),
        }
        i += w.stores.len();
    }
}

#[test]
fn wgsl_layouts_members_store_the_ledger_field_by_field() {
    for s in all_structs() {
        check_field_by_field(&s, &wgsl::members(&s));
    }
}

/// The emitter's output with its last member dropped: a layout that loses a field.
#[cfg(feature = "controls")]
fn dropping_last(s: &Struct) -> Vec<WgslMember> {
    let mut m = wgsl::members(s);
    m.pop();
    m
}

negative_control!(
    wgsl_layouts_members_store_the_ledger_field_by_field,
    "a layout that drops its last member does not store the ledger field by field",
    expected = "once each, in order",
    for s in all_structs() {
        check_field_by_field(&s, &dropping_last(&s));
    }
);

/// Every struct with two u16s in a row has them paired, greedily from the left
#[test]
fn wgsl_layouts_adjacent_u16s_are_paired() {
    for s in all_structs().into_iter().filter(|s| {
        s.members
            .windows(2)
            .any(|w| w.iter().all(|m| m.storage == Storage::U16))
    }) {
        check_field_by_field(&s, &wgsl::members(&s));
    }
}

/// The emitter's output with every u16 pair split back into two lone members.
#[cfg(feature = "controls")]
fn unpaired(s: &Struct) -> Vec<WgslMember> {
    wgsl::members(s)
        .into_iter()
        .flat_map(|w| {
            if w.stores.len() == 2 {
                w.stores
                    .iter()
                    .map(|n| WgslMember {
                        name: (*n).to_owned(),
                        ty: "u16_has_no_wgsl_type".to_owned(),
                        stores: vec![*n],
                    })
                    .collect()
            } else {
                vec![w]
            }
        })
        .collect()
}

negative_control!(
    wgsl_layouts_adjacent_u16s_are_paired,
    "two adjacent u16s left as two members are not paired",
    expected = "a u16 followed by a u16 is left unpaired",
    for s in all_structs() {
        check_field_by_field(&s, &unpaired(&s));
    }
);

/// The payload ledger's own structs (`SimStateFTLE`, `SimStateBase`, `ICDescriptor`, ...) hold the same property.
fn check_payload(emit: fn(&Struct) -> Vec<WgslMember>) {
    let structs = ledger::payload::structs();
    assert!(
        structs.iter().any(|s| s.name == "SimStateFTLE"),
        "the payload ledger has no SimStateFTLE"
    );
    for s in &structs {
        let got = emit(s);
        let stored: Vec<&str> = got.iter().flat_map(|w| w.stores.iter().copied()).collect();
        let ledger: Vec<&str> = s.members.iter().map(|m| m.name).collect();
        assert_eq!(
            stored, ledger,
            "{}: WGSL members lose or reorder a field",
            s.name
        );
    }
    let ftle = structs.iter().find(|s| s.name == "SimStateFTLE").unwrap();
    let pair: Vec<_> = emit(ftle)
        .into_iter()
        .filter(|w| w.stores.len() == 2)
        .map(|w| (w.name, w.ty, w.stores))
        .collect();
    assert_eq!(
        pair,
        vec![(
            "closure_step_reserved".to_owned(),
            "u32".to_owned(),
            vec!["closure_step", "_reserved"]
        )],
        "SimStateFTLE's one u16 pair is not closure_step_reserved: u32"
    );
}

#[test]
fn wgsl_layouts_payload_structs_store_the_ledger_field_by_field() {
    check_payload(wgsl::members);
}

negative_control!(
    wgsl_layouts_payload_structs_store_the_ledger_field_by_field,
    "a layout that drops each payload struct's last member loses a field",
    expected = "WGSL members lose or reorder a field",
    check_payload(dropping_last)
);

// ---------------------------------------------------------------------------------------------------------------
// §3.7's QuadReduction member list as ledger data: `spread_event` is stored as f16; no `ensemble_outcome_agreement`,
// nor any stored agreement value, exists.

/// Generation-root §3.7's tables, member and type, in order. The `escape_time_min` / `_max` row (`f16 × 2`) is two
/// f16 members. `n_unresolved` is the temporal-accumulators table's u16 row.
const SECTION_3_7: [(&str, &str); 24] = [
    ("level", "u8"),
    ("class_histogram[N]", "u32 × N"),
    ("dominant_outcome", "packed"),
    ("outcome_impurity", "f16"),
    ("terminated_fraction", "f16"),
    ("spread_shape", "f16"),
    ("spread_event", "f16"),
    ("error_ratio", "f16"),
    ("roundtrip_error", "f16"),
    ("spread_winner", "2 bits"),
    ("alpha_area", "f16"),
    ("alpha_energy", "f16"),
    ("worst_energy_drift", "f16"),
    ("running_mean_divergence", "f32"),
    ("first_divergence_t", "f32"),
    ("n_unresolved", "u16"),
    ("suspect_fraction", "f16"),
    ("saturated_fraction", "f16"),
    ("valid_sample_count", "u16"),
    ("coherence", "f32"),
    ("escape_time_min", "f16"),
    ("escape_time_max", "f16"),
    ("retrograde_fraction", "f16"),
    ("mean_orbit_count_spread", "f16"),
];

/// `spread_event` appears once, typed f16; no member is `ensemble_outcome_agreement` or any other stored agreement;
/// §3.7's non-members (`id`, the per-footprint latch `running_max_divergence`, the conditional `spread_t_end`) are
/// absent; and every typed member is §3.7's, with its type, in its order.
fn check_members(members: &[payload::ReductionMember]) {
    let spread: Vec<Option<&str>> = members
        .iter()
        .filter(|m| m.name == "spread_event")
        .map(|m| m.ty)
        .collect();
    assert_eq!(
        spread,
        [Some("f16")],
        "`spread_event` is one member, stored as f16"
    );
    for m in members {
        assert!(
            !m.name.contains("agreement"),
            "`{}` stores an agreement value; it is derived from spread_event on the fly",
            m.name
        );
        assert!(
            !["id", "running_max_divergence", "spread_t_end"].contains(&m.name),
            "`{}` is not a §3.7 member",
            m.name
        );
    }
    let listed: Vec<(&str, &str)> = members
        .iter()
        .map(|m| (m.name, m.ty.unwrap_or("<none>")))
        .collect();
    assert_eq!(
        listed, SECTION_3_7,
        "the member list differs from §3.7's tables"
    );
}

negative_control!(
    quad_reduction_spread_event_agreement_member,
    "a member list with the retired ensemble_outcome_agreement beside spread_event must fail",
    expected = "`ensemble_outcome_agreement` stores an agreement value",
    check_members(
        &payload::QUAD_REDUCTION
            .iter()
            .copied()
            .chain([payload::ReductionMember {
                name: "ensemble_outcome_agreement",
                ty: Some("f16"),
                section: "Ensemble spread",
            }])
            .collect::<Vec<_>>()
    )
);

negative_control!(
    spread_event_duplicated,
    "a member list with spread_event twice, once f32, must fail the f16 check",
    expected = "`spread_event` is one member, stored as f16",
    check_members(
        &payload::QUAD_REDUCTION
            .iter()
            .copied()
            .chain([payload::ReductionMember {
                name: "spread_event",
                ty: Some("f32"),
                section: "Ensemble spread",
            }])
            .collect::<Vec<_>>()
    )
);

negative_control!(
    spread_event_n_unresolved_untyped,
    "a member list with n_unresolved untyped must fail the §3.7 comparison",
    expected = "the member list differs from §3.7's tables",
    check_members(
        &payload::QUAD_REDUCTION
            .iter()
            .copied()
            .map(|m| if m.name == "n_unresolved" {
                payload::ReductionMember { ty: None, ..m }
            } else {
                m
            })
            .collect::<Vec<_>>()
    )
);

negative_control!(
    spread_event_missing_member,
    "a member list missing coherence must fail the §3.7 comparison",
    expected = "the member list differs from §3.7's tables",
    check_members(
        &payload::QUAD_REDUCTION
            .iter()
            .copied()
            .filter(|m| m.name != "coherence")
            .collect::<Vec<_>>()
    )
);

/// The member list is not emitted by the payload ledger and has no §3.8 entries there; the `QuadReduction` struct
/// has its own ledger. So neither `spread_event` nor `ensemble_outcome_agreement` is a payload ledger entry, no
/// payload struct is `QuadReduction`, and the Rust generated from the payload ledger declares no `QuadReduction`.
fn check_not_emitted(ledger: &Ledger) {
    for name in ["spread_event", "ensemble_outcome_agreement"] {
        assert!(
            !ledger.entries.iter().any(|e| e.name == Some(name)),
            "`{name}` is a §3.8 ledger entry at M0"
        );
    }
    assert!(
        !payload::structs().iter().any(|s| s.name == "QuadReduction"),
        "the ledger emits a QuadReduction struct at M0"
    );
    let files = gen::generate(ledger, &[rust::emit]).expect("the payload ledger generates");
    for f in files {
        assert!(
            !f.contents.contains("QuadReduction") && !f.contents.contains("agreement"),
            "{} declares QuadReduction or an agreement value at M0",
            f.path.display()
        );
    }
}

#[test]
fn spread_event_member_list_is_not_emitted() {
    check_not_emitted(&layout());
}

negative_control!(
    spread_event_member_list_is_not_emitted,
    "a ledger with spread_event as a §3.8 entry must fail the not-emitted check",
    expected = "`spread_event` is a §3.8 ledger entry at M0",
    check_not_emitted(&{
        let mut l = layout();
        let mut e = l
            .entries
            .iter()
            .find(|e| e.name == Some("outcome_impurity") || e.name == Some("d_min"))
            .expect("a ledger entry to copy")
            .clone();
        e.name = Some("spread_event");
        l.entries.push(e);
        l
    })
);

// ---------------------------------------------------------------------------------------------------------------
// Payload §3's `.w` bit map in the ledger: the word's `.w` holds the payload's high 25 bits at 0–24 and `length` at
// 25–31, tiling all 32 bits with nothing reserved; `length` is 0…76 valid with 127 its sentinel, outside the range.

/// `(name, offset, width)` of every entry in the `.w` word, sorted by offset.
fn w_fields(ledger: &Ledger) -> Vec<(&'static str, u32, u32)> {
    let word = ledger
        .words
        .iter()
        .find(|w| {
            ledger.entries.iter().any(|e| {
                e.name == Some("length")
                    && matches!(e.location, Some(Location::Packed { word, .. }) if word == w.name)
            })
        })
        .expect("a ledger word holds `length`");
    assert_eq!(word.bits, 32, "the `.w` word is a u32");
    assert!(
        word.reserved.is_empty(),
        "`.w` reserves nothing (payload §3)"
    );
    let mut fields: Vec<(&'static str, u32, u32)> = ledger
        .entries
        .iter()
        .filter_map(|e| match (e.name, &e.location) {
            (
                Some(n),
                Some(Location::Packed {
                    word: w,
                    offset,
                    width,
                }),
            ) if *w == word.name => Some((n, *offset, *width)),
            _ => None,
        })
        .collect();
    fields.sort_by_key(|f| f.1);
    fields
}

fn check_w_bit_map(ledger: &Ledger) {
    let fields = w_fields(ledger);
    let spans: Vec<(u32, u32)> = fields.iter().map(|&(_, o, w)| (o, w)).collect();
    assert_eq!(
        spans,
        [(0, 25), (25, 7)],
        "`.w` is the payload's 25 bits at 0–24 then `length`'s 7 at 25–31 (payload §3): {fields:?}"
    );
    assert_eq!(fields[1].0, "length", "bits 25–31 are `length`");
    let entries = gen::validate(ledger).expect("the ledger validates");
    let length = entries
        .iter()
        .find(|e| e.name == "length")
        .expect("`length` validates");
    assert_eq!(
        (length.range.lo, length.range.hi, length.sentinel),
        (Bound::Closed(0.0), Bound::Closed(76.0), Some(127.0)),
        "`length` is 0…76 with 127 the truncation sentinel (payload §3)"
    );
}

#[test]
fn word_w_bit_map_is_payload_section_3() {
    check_w_bit_map(&layout());
}

negative_control!(
    word_w_bit_map_is_payload_section_3,
    "a ledger whose `length` range runs to 127 (sentinel inside the range) must fail",
    expected = "`length` is 0…76 with 127 the truncation sentinel",
    check_w_bit_map(&{
        let mut l = layout();
        for e in l.entries.iter_mut() {
            if e.name == Some("length") {
                e.range = Some(ledger::schema::Range::int(0, 127));
            }
        }
        l
    })
);

negative_control!(
    word_w_bit_map_length_moved,
    "a ledger with `length` at bits 24–30 must fail the bit-map check",
    expected = "`.w` is the payload's 25 bits at 0–24",
    check_w_bit_map(&{
        let mut l = layout();
        for e in l.entries.iter_mut() {
            if e.name == Some("length") {
                if let Some(Location::Packed { offset, .. }) = &mut e.location {
                    *offset = 24;
                }
            }
        }
        l
    })
);

// ---------------------------------------------------------------------------------------------------------------
// The ledger's continuation table is payload §3's frozen arrays, `continuation_index` with 3 in its inverse cells.

type Arrays = ([u32; 4], [[u32; 4]; 3], [[u32; 4]; 3], [[u32; 4]; 4]);

fn check_ledger_tables(t: Arrays) {
    let (inv, cont, pred, index) = t;
    assert_eq!(inv, [1, 0, 3, 2], "inverse (payload §3)");
    assert_eq!(
        cont,
        [[0, 1, 2, 3], [2, 3, 0, 1], [3, 2, 1, 0]],
        "cont_symbol (payload §3)"
    );
    assert_eq!(pred, cont, "predecessor_symbol == cont_symbol (payload §3)");
    assert_eq!(
        index,
        [[0, 3, 1, 2], [3, 0, 2, 1], [1, 2, 0, 3], [2, 1, 3, 0]],
        "continuation_index (payload §3)"
    );
}

fn ledger_arrays() -> Arrays {
    (
        payload::inverse(),
        payload::cont_symbol(),
        payload::predecessor_symbol(),
        payload::continuation_index(),
    )
}

#[test]
fn ledger_continuation_table_is_payload_section_3() {
    check_ledger_tables(ledger_arrays());
}

negative_control!(
    ledger_continuation_table_is_payload_section_3,
    "a continuation_index with 2 in cell [0][1] (an inverse cell) must fail",
    expected = "continuation_index (payload §3)",
    check_ledger_tables({
        let mut t = ledger_arrays();
        t.3[0][1] = 2;
        t
    })
);
