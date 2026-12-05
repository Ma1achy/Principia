//! The metadata gate (REQ-GEN-002; dd_generation_root §3.8, §5 test 6): an entry missing any required §3.8 key
//! makes generation fail, naming the field and the key; the optional keys are not required.

use std::cell::Cell;

use crate::support;

use ledger::gen::{self, Generated};
use ledger::payload;
use ledger::schema::{
    Bound, Consumer, Declaration, Entry, EntryBuilder, FieldType, Ledger, Location, Provenance,
    Range, Scale, Span, Word, REQUIRED_KEYS,
};
use support::{check_generates, check_refused_naming, entry, fixture};
use validation::negative_control;

/// The fixture with the §3.8 `keys` deleted from `field`'s entry.
fn deleting(field: &str, keys: &[&str]) -> Ledger {
    let mut ledger = fixture();
    let e = entry(&mut ledger, field);
    for key in keys {
        match *key {
            "sentinel" => e.sentinel = None,
            "tier_gate" => e.tier_gate = None,
            required => *e = e.clone().without(required),
        }
    }
    ledger
}

/// Generation from the fixture with `key` deleted from `field`'s entry is refused, naming the field and the key; an
/// entry without its name is named "entry #i (unnamed)" (R-242).
fn check_deleting_refuses(field: &str, key: &str) {
    let ledger = deleting(field, &[key]);
    let name = match key {
        "name" => {
            let i = fixture().entries.iter().position(|e| e.name == Some(field));
            format!("entry #{} (unnamed)", i.expect("the fixture has the entry"))
        }
        _ => field.to_owned(),
    };
    check_refused_naming(&ledger, &[&name, &format!("missing `{key}`")]);
}

#[test]
fn metadata_gate_deleting_scale_names_the_field() {
    check_deleting_refuses("fx_flag", "scale");
}

#[test]
fn metadata_gate_deleting_any_required_key_names_the_field() {
    for field in ["fx_enum", "fx_u16", "fx_scalar", "fx_vector", "fx_derived"] {
        for key in REQUIRED_KEYS {
            check_deleting_refuses(field, key);
        }
    }
}

/// The fixture generates with `keys` deleted from `field`'s entry.
fn check_generates_without(field: &str, keys: &[&str]) {
    check_generates(&deleting(field, keys));
}

#[test]
fn metadata_gate_sentinel_and_tier_gate_are_optional() {
    check_generates_without("fx_scalar", &["sentinel", "tier_gate"]);
}

negative_control!(
    metadata_gate_deleting_scale_names_the_field,
    "deleting an optional key leaves the entry complete, so the gate check must fail on it",
    expected = "generation was not refused",
    check_deleting_refuses("fx_flag", "sentinel")
);

negative_control!(
    metadata_gate_deleting_any_required_key_names_the_field,
    "deleting nothing leaves generation allowed, so the gate check must fail on it",
    expected = "generation was not refused",
    check_deleting_refuses("fx_derived", "no such key")
);

negative_control!(
    metadata_gate_sentinel_and_tier_gate_are_optional,
    "an entry without its scale is refused, so the generates check must fail on it",
    expected = "generation refused",
    check_generates_without("fx_scalar", &["sentinel", "scale"])
);

/// Generation from the fixture with `fx_vector`'s type set to `vector(component, k)` is refused, naming it (§3.8:
/// "`k ≥ 2` components, each of the scalar `type`").
fn check_vector_refused(component: FieldType, k: u32) {
    let mut ledger = fixture();
    entry(&mut ledger, "fx_vector").ty = Some(FieldType::Vector {
        component: Box::new(component),
        k,
    });
    check_refused_naming(&ledger, &["fx_vector"]);
}

#[test]
fn metadata_gate_vector_needs_two_or_more_scalar_components() {
    let f32x3 = FieldType::Vector {
        component: Box::new(FieldType::F32),
        k: 3,
    };
    check_vector_refused(f32x3, 2);
    check_vector_refused(FieldType::F32, 1);
    check_vector_refused(FieldType::F32, 0);
}

negative_control!(
    metadata_gate_vector_needs_two_or_more_scalar_components,
    "vector(f16-pair, 2) is a valid vector, so the refusal check must fail on it",
    expected = "generation was not refused",
    check_vector_refused(FieldType::F16Pair, 2)
);

/// The §3.8 keys an entry must carry; `sentinel` and `tier_gate` are optional.
const REQUIRED: [&str; 7] = [
    "name",
    "location",
    "type",
    "scale",
    "range",
    "provenance",
    "consumers",
];

fn closed(lo: f64, hi: f64) -> Range {
    Range {
        lo: Bound::Closed(lo),
        hi: Bound::Closed(hi),
    }
}

/// A complete entry, every key set by hand.
fn complete(
    name: &'static str,
    location: Location,
    ty: FieldType,
    scale: Scale,
    range: Range,
    provenance: Provenance,
    consumers: &[Consumer],
) -> EntryBuilder {
    EntryBuilder {
        name: Some(name),
        location: Some(location),
        ty: Some(ty),
        scale: Some(scale),
        range: Some(range),
        sentinel: None,
        tier_gate: None,
        overflow: None,
        floor: None,
        provenance: Some(provenance),
        consumers: Some(consumers.to_vec()),
        declaration: None,
        index_base: None,
    }
}

/// The complete ledger: a 32-bit word with a 3-bit enum, a flag and reserved bits; a u16 word; a scalar with a sentinel and
/// a tier gate; a vector `n`; and two derived fields (dd_generation_root §3.1, §3.4, §3.8).
fn complete_ledger() -> Ledger {
    let all = [Consumer::Render, Consumer::Export, Consumer::Debug];
    Ledger {
        words: vec![
            Word {
                name: "qa_descriptor",
                bits: 16,
                reserved: vec![Span {
                    offset: 4,
                    width: 12,
                }],
            },
            Word {
                name: "qa_times",
                bits: 16,
                reserved: vec![],
            },
        ],
        entries: vec![
            complete(
                "qa_state",
                Location::Packed {
                    word: "qa_descriptor",
                    offset: 0,
                    width: 3,
                },
                FieldType::UBits,
                Scale::Categorical(6),
                closed(0.0, 5.0),
                Provenance::Kernel,
                &all,
            ),
            complete(
                "qa_saturated",
                Location::Packed {
                    word: "qa_descriptor",
                    offset: 3,
                    width: 1,
                },
                FieldType::UBits,
                Scale::Flag,
                closed(0.0, 1.0),
                Provenance::Kernel,
                &all,
            ),
            complete(
                "qa_t_end_step",
                Location::Packed {
                    word: "qa_times",
                    offset: 0,
                    width: 16,
                },
                FieldType::UBits,
                Scale::Lin,
                closed(0.0, 65535.0),
                Provenance::Kernel,
                &all,
            ),
            EntryBuilder {
                sentinel: Some(-1.0),
                tier_gate: Some("qa_ftle_valid"),
                ..complete(
                    "qa_diffusion",
                    Location::Scalar(0),
                    FieldType::F32,
                    Scale::Lin,
                    Range {
                        lo: Bound::Closed(0.0),
                        hi: Bound::Unbounded,
                    },
                    Provenance::Kernel,
                    &all,
                )
            },
            complete(
                "qa_shape_vector",
                Location::Scalar(1),
                FieldType::Vector {
                    component: Box::new(FieldType::F32),
                    k: 3,
                },
                Scale::Lin,
                closed(-1.0, 1.0),
                Provenance::Decode,
                &all,
            ),
            complete(
                "qa_t_end_fraction",
                Location::Derived {
                    from: vec!["qa_t_end_step"],
                },
                FieldType::F32,
                Scale::Lin,
                closed(0.0, 1.0),
                Provenance::Cpu,
                &[Consumer::Render, Consumer::Debug],
            ),
            complete(
                "qa_retrograde",
                Location::Derived {
                    from: vec!["qa_diffusion"],
                },
                FieldType::UBits,
                Scale::Flag,
                closed(0.0, 1.0),
                Provenance::Cpu,
                &[Consumer::Render],
            ),
        ],
    }
}

/// Sets the §3.8 key `key` of `e` back to unset, field by field (independent of the builder's own helpers).
fn unset(e: &mut EntryBuilder, key: &str) {
    match key {
        "name" => e.name = None,
        "location" => e.location = None,
        "type" => e.ty = None,
        "scale" => e.scale = None,
        "range" => e.range = None,
        "provenance" => e.provenance = None,
        "consumers" => e.consumers = None,
        other => panic!("qa: no required key `{other}`"),
    }
}

/// Generation from `ledger` with no emitter is refused; its message.
fn refused(ledger: &Ledger) -> String {
    match gen::generate(ledger, &[]) {
        Ok(_) => panic!("qa: generation was not refused"),
        Err(e) => e.to_string(),
    }
}

/// Generation from `ledger` succeeds; the entries validated.
fn generates(ledger: &Ledger) -> Vec<Entry> {
    match gen::validate(ledger) {
        Ok(entries) => entries,
        Err(e) => panic!("qa: generation refused: {e}"),
    }
}

// Each required key, on each kind of entry.

/// For each entry and each key in `keys`, unsetting that key refuses generation, naming the field (or, without its
/// name, "entry #… (unnamed)") and the missing key.
fn check_each_missing_key_refused(keys: &[&str]) {
    let base = complete_ledger();
    for (i, e) in base.entries.iter().enumerate() {
        let field = e.name.unwrap();
        for key in keys {
            let mut ledger = base.clone();
            unset(&mut ledger.entries[i], key);
            let message = refused(&ledger);
            if *key == "name" {
                assert!(
                    message.contains("(unnamed)") && message.contains("entry #"),
                    "qa: an entry without its name is not reported as \"entry #i (unnamed)\": {message}"
                );
            } else {
                assert!(
                    message.contains(field),
                    "qa: refusal for `{key}` missing does not name the field `{field}`: {message}"
                );
            }
            assert!(
                message.contains(key),
                "qa: refusal does not name the missing key `{key}` of `{field}`: {message}"
            );
        }
    }
}

#[test]
fn every_required_key_missing_refuses_naming_field() {
    check_each_missing_key_refused(&REQUIRED);
}

negative_control!(
    every_required_key_missing_refuses_naming_field,
    "unsetting no key leaves every entry complete, so generation is not refused",
    expected = "generation was not refused",
    {
        let base = complete_ledger();
        refused(&base);
    }
);

/// The complete ledger generates, and the optional keys may be absent.
fn check_complete_generates(without_optional: bool) {
    let mut ledger = complete_ledger();
    if without_optional {
        for e in &mut ledger.entries {
            e.sentinel = None;
            e.tier_gate = None;
        }
    }
    let entries = generates(&ledger);
    assert_eq!(entries.len(), ledger.entries.len(), "qa: entries lost");
}

#[test]
fn complete_ledger_generates_optional_keys_absent() {
    check_complete_generates(false);
    check_complete_generates(true);
}

negative_control!(
    complete_ledger_generates_optional_keys_absent,
    "a ledger with one entry's scale deleted is incomplete, so it does not generate",
    expected = "generation refused",
    {
        let mut ledger = complete_ledger();
        ledger.entries[3].scale = None;
        generates(&ledger);
    }
);

/// Every incomplete entry is named, not only the first.
fn check_every_incomplete_entry_named(ledger: &Ledger, fields: &[&str]) {
    let message = refused(ledger);
    for f in fields {
        assert!(
            message.contains(f),
            "qa: refusal does not name the incomplete field `{f}`: {message}"
        );
    }
}

#[test]
fn every_incomplete_entry_is_named() {
    let mut ledger = complete_ledger();
    ledger.entries[0].scale = None;
    ledger.entries[4].provenance = None;
    ledger.entries[6].consumers = None;
    check_every_incomplete_entry_named(&ledger, &["qa_state", "qa_shape_vector", "qa_retrograde"]);
}

negative_control!(
    every_incomplete_entry_is_named,
    "a complete entry is not incomplete, so asking for it to be named must fail",
    expected = "does not name the incomplete field `qa_saturated`",
    {
        let mut ledger = complete_ledger();
        ledger.entries[0].scale = None;
        check_every_incomplete_entry_named(&ledger, &["qa_state", "qa_saturated"]);
    }
);

// The driver validates before it emits.

thread_local! {
    /// The counting emitter's tally, per test thread (tests run in parallel).
    static EMITTED: Cell<usize> = const { Cell::new(0) };
}

/// An emitter that counts its calls and the entries it was given.
fn counting_emitter(_: &[Word], entries: &[Entry]) -> Vec<Generated> {
    EMITTED.with(|c| c.set(c.get() + 1 + entries.len() * 1000));
    vec![Generated {
        path: "qa/out.txt".into(),
        contents: format!("{}", entries.len()),
    }]
}

/// Generation from `ledger` with the counting emitter: refused ⇒ the emitter never ran; allowed ⇒ it ran once over
/// every entry.
fn check_emits_only_when_complete(ledger: &Ledger) {
    EMITTED.with(|c| c.set(0));
    let result = gen::generate(ledger, &[counting_emitter as gen::Emitter]);
    let calls = EMITTED.with(Cell::get);
    match result {
        Err(e) => assert_eq!(
            calls, 0,
            "qa: the emitter ran although generation was refused ({e})"
        ),
        Ok(files) => {
            assert_eq!(
                calls,
                1 + ledger.entries.len() * 1000,
                "qa: the emitter did not run once over every entry"
            );
            assert_eq!(files.len(), 1, "qa: the emitter's file was not returned");
        }
    }
}

#[test]
fn refused_generation_runs_no_emitter() {
    let mut ledger = complete_ledger();
    ledger.entries[2].range = None;
    check_emits_only_when_complete(&ledger);
    check_emits_only_when_complete(&complete_ledger());
}

negative_control!(
    refused_generation_runs_no_emitter,
    "an emitter run after refusal is exactly what the check guards; emulate it",
    expected = "the emitter ran although generation was refused",
    {
        EMITTED.with(|c| c.set(0));
        let mut ledger = complete_ledger();
        ledger.entries[2].range = None;
        counting_emitter(&[], &[]);
        let result = gen::generate(&ledger, &[]);
        let calls = EMITTED.with(Cell::get);
        if let Err(e) = result {
            assert_eq!(
                calls, 0,
                "qa: the emitter ran although generation was refused ({e})"
            );
        }
    }
);

// The entry carries each §3.8 kind as written.

/// A one-entry ledger for each §3.8 kind; each validated entry equals, key by key, what was written.
fn check_each_kind_carried(mangle: fn(&mut Entry)) {
    let locations = [
        Location::Packed {
            word: "qa_w",
            offset: 2,
            width: 5,
        },
        Location::Scalar(7),
        Location::Derived {
            from: vec!["qa_base"],
        },
    ];
    let types = [
        FieldType::UBits,
        FieldType::F32,
        FieldType::F16Pair,
        FieldType::Fixed16,
        FieldType::Vector {
            component: Box::new(FieldType::F16Pair),
            k: 2,
        },
    ];
    let scales = [
        Scale::Lin,
        Scale::Log,
        Scale::Cyclic,
        Scale::Diverging,
        Scale::Categorical(9),
        Scale::Flag,
    ];
    let provenances = [
        Provenance::Kernel,
        Provenance::Decode,
        Provenance::Reduction,
        Provenance::Cpu,
    ];
    let consumers = [
        Consumer::Render,
        Consumer::Export,
        Consumer::Debug,
        Consumer::Scheduler,
    ];
    let base = complete(
        "qa_base",
        Location::Scalar(0),
        FieldType::F32,
        Scale::Lin,
        closed(0.0, 1.0),
        Provenance::Kernel,
        &consumers,
    );
    let n = locations.len() * types.len() * scales.len() * provenances.len();
    for i in 0..n {
        let location = locations[i % 3].clone();
        let ty = types[(i / 3) % 5].clone();
        let scale = scales[(i / 15) % 6];
        let provenance = provenances[(i / 90) % 4];
        let who = &consumers[..1 + i % 4];
        let written = EntryBuilder {
            sentinel: Some(-(i as f64)),
            tier_gate: Some("qa_gate"),
            ..complete(
                "qa_kind",
                location.clone(),
                ty.clone(),
                scale,
                Range {
                    lo: Bound::Open(-2.0),
                    hi: Bound::Closed(i as f64),
                },
                provenance,
                who,
            )
        };
        let ledger = Ledger {
            words: vec![Word {
                name: "qa_w",
                bits: 8,
                reserved: vec![],
            }],
            entries: vec![base.clone(), written],
        };
        let mut got = generates(&ledger).remove(1);
        mangle(&mut got);
        let want = Entry {
            name: "qa_kind",
            location,
            ty,
            scale,
            range: Range {
                lo: Bound::Open(-2.0),
                hi: Bound::Closed(i as f64),
            },
            sentinel: Some(-(i as f64)),
            tier_gate: Some("qa_gate"),
            overflow: None,
            floor: None,
            provenance,
            consumers: who.to_vec(),
            declaration: None,
            index_base: None,
        };
        assert_eq!(got, want, "qa: the entry does not carry what was written");
    }
}

#[test]
fn entry_carries_every_38_kind() {
    check_each_kind_carried(|_| {});
}

negative_control!(
    entry_carries_every_38_kind,
    "an entry whose scale changed does not carry what was written",
    expected = "the entry does not carry what was written",
    check_each_kind_carried(|e| e.scale = Scale::Categorical(10))
);

// Range ends, and the unnamed-entry report.

/// Every combination of closed, open and unbounded ends is a complete range: the entry generates with it.
fn check_range_ends_accepted(ends: &[Bound]) {
    for lo in ends {
        for hi in ends {
            let mut ledger = complete_ledger();
            ledger.entries[3].range = Some(Range { lo: *lo, hi: *hi });
            // The range under test is declared, so (−∞, ∞) is not a gap.
            ledger.entries[3].declaration = Some(Declaration::Cited(
                "qa fixture: the range under test (dd_generation_root §3.8 `declared(lo, hi, citation)`)",
            ));
            let got = generates(&ledger);
            assert_eq!(
                got[3].range,
                Range { lo: *lo, hi: *hi },
                "qa: the range written is not the range carried"
            );
        }
    }
}

#[test]
fn range_ends_closed_open_unbounded() {
    check_range_ends_accepted(&[Bound::Closed(0.0), Bound::Open(0.0), Bound::Unbounded]);
    // `Range::int` is the closed integer range.
    assert_eq!(
        Range::int(-3, 65535),
        closed(-3.0, 65535.0),
        "qa: Range::int is not closed at both ends"
    );
}

negative_control!(
    range_ends_closed_open_unbounded,
    "an entry whose range is deleted does not generate",
    expected = "generation refused",
    {
        let mut ledger = complete_ledger();
        ledger.entries[3].range = None;
        generates(&ledger);
    }
);

/// The `entry #…` numbers of every "entry #… (unnamed)" in `message`, in order.
fn unnamed_indices(message: &str) -> Vec<String> {
    message
        .split("entry #")
        .skip(1)
        .filter_map(|rest| {
            let (num, tail) = rest.split_once(' ')?;
            tail.starts_with("(unnamed)").then(|| num.to_owned())
        })
        .collect()
}

/// Two entries without names, at different positions, are each reported as "entry #i (unnamed)", with different
/// `i`, in ledger order.
fn check_unnamed_reported(ledger: &Ledger) {
    let message = refused(ledger);
    let found = unnamed_indices(&message);
    assert_eq!(
        found.len(),
        2,
        "qa: not two \"entry #i (unnamed)\" reports: {message}"
    );
    let a: usize = found[0].parse().expect("qa: i is a number");
    let b: usize = found[1].parse().expect("qa: i is a number");
    assert!(
        a < b,
        "qa: the unnamed entries are not told apart by position: {message}"
    );
}

#[test]
fn unnamed_entry_reported_as_entry_index() {
    let mut ledger = complete_ledger();
    ledger.entries[1].name = None;
    ledger.entries[5].name = None;
    ledger.entries[5].scale = None;
    check_unnamed_reported(&ledger);
}

negative_control!(
    unnamed_entry_reported_as_entry_index,
    "with one unnamed entry there are not two reports",
    expected = "not two \"entry #i (unnamed)\" reports",
    {
        let mut ledger = complete_ledger();
        ledger.entries[1].name = None;
        ledger.entries[5].scale = None;
        check_unnamed_reported(&ledger);
    }
);

// §3.8's derived-field definition: `from` names stored entries of the ledger.

/// A derived field `qa_t_end_fraction` whose `from` is `from` is not a complete entry: generation is refused,
/// naming it.
fn check_bad_derived_refused(from: Vec<&'static str>) {
    let mut ledger = complete_ledger();
    ledger.entries[5].location = Some(Location::Derived { from: from.clone() });
    let message = refused(&ledger);
    assert!(
        message.contains("qa_t_end_fraction"),
        "qa: refusal of derived(from: {from:?}) does not name the field: {message}"
    );
}

#[test]
fn derived_from_must_name_stored_entries() {
    // Names no entry of the ledger.
    check_bad_derived_refused(vec!["qa_no_such_field"]);
    // Names another derived field ("never another derived field").
    check_bad_derived_refused(vec!["qa_retrograde"]);
    // Names nothing: a derived field is computed from stored fields.
    check_bad_derived_refused(vec![]);
}

negative_control!(
    derived_from_must_name_stored_entries,
    "a derived field from a stored packed entry is complete, so it is not refused",
    expected = "generation was not refused",
    check_bad_derived_refused(vec!["qa_t_end_step"])
);

const ALL: [Consumer; 3] = [Consumer::Render, Consumer::Export, Consumer::Debug];

fn range(lo: Bound, hi: Bound) -> Range {
    Range { lo, hi }
}

fn unbounded() -> Range {
    range(Bound::Unbounded, Bound::Unbounded)
}

/// The citation of these fixtures' own (−∞, ∞), which declares it, so it is no gap.
const QA_DECLARED: &str =
    "qa fixture: the range under test (dd_generation_root §3.8 `declared(lo, hi, citation)`)";

/// The citation of §3.8's worked entries' (−∞, ∞) and their stored inputs': the payload ledger's own where it
/// declares the field (−∞, ∞), else §3.8's table, which names it.
fn worked_citation(name: &str) -> &'static str {
    payload::SIGNED
        .iter()
        .find(|(field, _)| *field == name)
        .map(|&(_, citation)| citation)
        .unwrap_or(
            "dd_generation_root §3.8's worked entries: the field the table names, its range here a stand-in for §3's",
        )
}

/// A complete entry: `name` at `location`, of type `ty`, `scale` over `range`, provenance `kernel`, consumers
/// `[render, export, debug]` (§3.8's worked entries).
fn built_entry(
    name: &'static str,
    location: Location,
    ty: FieldType,
    scale: Scale,
    range: Range,
) -> EntryBuilder {
    EntryBuilder {
        name: Some(name),
        location: Some(location),
        ty: Some(ty),
        scale: Some(scale),
        range: Some(range),
        sentinel: None,
        tier_gate: None,
        overflow: None,
        floor: None,
        provenance: Some(Provenance::Kernel),
        consumers: Some(ALL.to_vec()),
        declaration: None,
        index_base: None,
    }
}

fn derived(from: &[&'static str]) -> Location {
    Location::Derived {
        from: from.to_vec(),
    }
}

fn vector(component: FieldType, k: u32) -> FieldType {
    FieldType::Vector {
        component: Box::new(component),
        k,
    }
}

fn refused_message(ledger: &Ledger) -> String {
    match gen::generate(ledger, &[]) {
        Ok(_) => panic!("qa: generation was not refused"),
        Err(e) => e.to_string(),
    }
}

fn assert_refused_naming(ledger: &Ledger, fields: &[&str]) {
    let message = refused_message(ledger);
    for field in fields {
        assert!(
            message.contains(&format!("`{field}`")),
            "qa: refusal does not name `{field}`: {message}"
        );
    }
}

fn assert_generates(ledger: &Ledger) {
    if let Err(e) = gen::generate(ledger, &[]) {
        panic!("qa: generation refused: {e}");
    }
}

// `vector(type, k)`: k ≥ 2 scalar components.

const SCALARS: [FieldType; 4] = [
    FieldType::UBits,
    FieldType::F32,
    FieldType::F16Pair,
    FieldType::Fixed16,
];

/// A one-entry ledger: `qa_vec` of type `ty` at scalar index 0, `lin` over [−1, 1] per component.
fn vector_ledger(ty: FieldType) -> Ledger {
    Ledger {
        words: vec![],
        entries: vec![built_entry(
            "qa_vec",
            Location::Scalar(0),
            ty,
            Scale::Lin,
            range(Bound::Closed(-1.0), Bound::Closed(1.0)),
        )],
    }
}

fn check_vector_type_accepted(ty: FieldType) {
    assert_generates(&vector_ledger(ty));
}

fn check_vector_type_refused(ty: FieldType) {
    assert_refused_naming(&vector_ledger(ty), &["qa_vec"]);
}

#[test]
fn vector_of_each_scalar_type_accepted() {
    for component in SCALARS {
        for k in [2, 3, 6] {
            check_vector_type_accepted(vector(component.clone(), k));
        }
    }
}

negative_control!(
    vector_of_each_scalar_type_accepted,
    "a vector of one component is not a vector (k ≥ 2), so the accepted check must fail on it",
    expected = "generation refused",
    check_vector_type_accepted(vector(FieldType::F32, 1))
);

#[test]
fn vector_needs_k_at_least_2_scalar_components() {
    for component in SCALARS {
        // k below 2, whatever the scalar.
        check_vector_type_refused(vector(component.clone(), 0));
        check_vector_type_refused(vector(component.clone(), 1));
        // A vector component ("never a vector"), at a valid outer and inner k.
        check_vector_type_refused(vector(vector(component.clone(), 2), 2));
        check_vector_type_refused(vector(vector(component, 3), 6));
    }
}

negative_control!(
    vector_needs_k_at_least_2_scalar_components,
    "vector(fixed16, 2) is a valid vector, so the refused check must fail on it",
    expected = "generation was not refused",
    check_vector_type_refused(vector(FieldType::Fixed16, 2))
);

// `derived(from: [...])`: `from` names stored ledger entries only.

/// A ledger with no packed word: `qa_steps` (scalar), `qa_pos` (a stored vector), and derived `qa_frac` from `from`,
/// with a second derived field `qa_late` listed after it.
fn derived_ledger(from: &[&'static str]) -> Ledger {
    Ledger {
        words: vec![],
        entries: vec![
            built_entry(
                "qa_steps",
                Location::Scalar(0),
                FieldType::UBits,
                Scale::Lin,
                range(Bound::Closed(0.0), Bound::Closed(65535.0)),
            ),
            built_entry(
                "qa_pos",
                Location::Scalar(1),
                vector(FieldType::F32, 6),
                Scale::Lin,
                unbounded(),
            ),
            built_entry(
                "qa_frac",
                derived(from),
                FieldType::F32,
                Scale::Lin,
                unbounded(),
            )
            .cited(QA_DECLARED),
            built_entry(
                "qa_late",
                derived(&["qa_steps"]),
                FieldType::F32,
                Scale::Lin,
                unbounded(),
            )
            .cited(QA_DECLARED),
        ],
    }
}

fn check_from_refused(from: &[&'static str]) {
    assert_refused_naming(&derived_ledger(from), &["qa_frac"]);
}

fn check_from_accepted(from: &[&'static str]) {
    assert_generates(&derived_ledger(from));
}

#[test]
fn from_names_stored_entries_only() {
    // A sim-key parameter is not an entry (§3.8: "left out of `from`").
    check_from_refused(&["T"]);
    check_from_refused(&["qa_steps", "dt"]);
    // The field itself is a derived field.
    check_from_refused(&["qa_frac"]);
    // A derived field listed after it in the ledger.
    check_from_refused(&["qa_late"]);
    // One bad name among good ones.
    check_from_refused(&["qa_steps", "qa_pos", "qa_late"]);
}

negative_control!(
    from_names_stored_entries_only,
    "a `from` naming a stored scalar and a stored vector is valid, so the refused check must fail on it",
    expected = "generation was not refused",
    check_from_refused(&["qa_steps", "qa_pos"])
);

#[test]
fn from_may_name_a_stored_vector() {
    // §3.8's worked entries derive from the stored vectors `r` and `p`, at a scalar index.
    check_from_accepted(&["qa_pos"]);
    check_from_accepted(&["qa_pos", "qa_steps"]);
}

negative_control!(
    from_may_name_a_stored_vector,
    "a `from` naming a derived field is refused, so the accepted check must fail on it",
    expected = "generation refused",
    check_from_accepted(&["qa_pos", "qa_late"])
);

// §3.8's worked entries: §3.4's derived fields and `n`.

/// The stored inputs §3.8's table names, each a complete scalar-index entry (their real entries are §3's), less those
/// in `omit`; then the six worked entries as the table gives them.
fn worked_ledger(omit: &[&str]) -> Ledger {
    let stored: [(&'static str, FieldType); 11] = [
        ("t_end_step", FieldType::UBits),
        ("S", FieldType::F32),
        ("shadow", vector(FieldType::F32, 6)),
        ("r", vector(FieldType::F32, 6)),
        ("p", vector(FieldType::F32, 6)),
        ("C_ty", FieldType::F32),
        ("E_0", FieldType::F32),
        ("Lz_0", FieldType::F32),
        ("m0", FieldType::F32),
        ("m1", FieldType::F32),
        ("m2", FieldType::F32),
    ];
    let mut entries: Vec<EntryBuilder> = Vec::new();
    let mut slot = 0;
    for (name, ty) in stored {
        let width = match &ty {
            FieldType::Vector { k, .. } => *k,
            _ => 1,
        };
        if !omit.contains(&name) {
            entries.push(
                built_entry(name, Location::Scalar(slot), ty, Scale::Lin, unbounded())
                    .cited(worked_citation(name)),
            );
        }
        slot += width;
    }
    let f32 = || FieldType::F32;
    entries.push(built_entry(
        "t_end",
        derived(&["t_end_step"]),
        f32(),
        Scale::Lin,
        // [0, T]; T is a sim-key parameter, so the stored bound here is a stand-in for it.
        range(Bound::Closed(0.0), Bound::Closed(1.0)),
    ));
    let mut ftle = built_entry(
        "ftle",
        derived(&["S", "shadow", "r", "p", "t_end_step"]),
        f32(),
        Scale::Lin,
        unbounded(),
    )
    .cited(worked_citation("ftle"));
    ftle.tier_gate = Some("ftle_valid");
    entries.push(ftle);
    entries.push(
        built_entry(
            "energy_drift",
            derived(&["r", "p", "m0", "m1", "m2", "E_0"]),
            f32(),
            Scale::Diverging,
            unbounded(),
        )
        .cited(worked_citation("energy_drift")),
    );
    entries.push(
        built_entry(
            "Lz_drift",
            derived(&["r", "p", "Lz_0"]),
            f32(),
            Scale::Diverging,
            unbounded(),
        )
        .cited(worked_citation("Lz_drift")),
    );
    let mut diffusion = built_entry(
        "diffusion",
        derived(&["C_ty", "t_end_step"]),
        f32(),
        Scale::Lin,
        unbounded(),
    )
    .cited(worked_citation("diffusion"));
    diffusion.sentinel = Some(-1.0);
    entries.push(diffusion);
    entries.push(built_entry(
        "n",
        derived(&["r", "m0", "m1", "m2"]),
        vector(FieldType::F32, 3),
        Scale::Lin,
        range(Bound::Closed(-1.0), Bound::Closed(1.0)),
    ));
    Ledger {
        words: vec![],
        entries,
    }
}

fn check_worked_entries_generate(omit: &[&str]) {
    let ledger = worked_ledger(omit);
    let entries = match gen::validate(&ledger) {
        Ok(entries) => entries,
        Err(e) => panic!("qa: generation refused: {e}"),
    };
    let n = entries
        .iter()
        .find(|e| e.name == "n")
        .expect("qa: `n` missing");
    assert_eq!(n.ty, vector(FieldType::F32, 3), "qa: `n` is vector(f32, 3)");
    assert_eq!(
        n.location,
        derived(&["r", "m0", "m1", "m2"]),
        "qa: `n` location"
    );
}

#[test]
fn worked_entries_generate() {
    check_worked_entries_generate(&[]);
}

negative_control!(
    worked_entries_generate,
    "without the stored mass `m2`, `n` and `energy_drift` name a non-entry, so generation must be refused",
    expected = "generation refused",
    check_worked_entries_generate(&["m2"])
);

#[test]
fn worked_entries_refused_without_an_input_naming_each_reader() {
    // `r` feeds `ftle`, `energy_drift`, `Lz_drift` and `n`; each is named.
    assert_refused_naming(
        &worked_ledger(&["r"]),
        &["ftle", "energy_drift", "Lz_drift", "n"],
    );
    // `t_end_step` feeds `t_end`, `ftle` and `diffusion`.
    assert_refused_naming(
        &worked_ledger(&["t_end_step"]),
        &["t_end", "ftle", "diffusion"],
    );
}

negative_control!(
    worked_entries_refused_without_an_input_naming_each_reader,
    "with every stored input present the worked entries generate, so the refused check must fail on it",
    expected = "generation was not refused",
    assert_refused_naming(&worked_ledger(&[]), &["n"])
);
