//! The field descriptions (`ledger::display::fields`): every readable field has exactly one description and a kind
//! built from the ledger, labels are unique, well formed and show no internal id, the kind is the ledger's own data,
//! and nothing in the table reaches the schema version. Each test has a registered negative control.

use ledger::display::fields::{
    self, fields, kind_of, label_problems, problems, readable, Class, Description, Kind, Own,
    Swatch, DESCRIPTIONS, GROUPS,
};
use ledger::display::shows_an_internal_id;
use ledger::schema::{Entry, RangeState, Scale};
use ledger::version::{schema_version, Hashed};
use validation::negative_control;

fn entries() -> Vec<Entry> {
    ledger::gen::validate(&ledger::layout()).expect("the ledger builds")
}

/// Checks that `descriptions` describe the readable fields with no problem.
fn check_complete(descriptions: &'static [Description], readable: &[String]) {
    let wrong = problems(descriptions, readable, &entries());
    assert!(wrong.is_empty(), "the descriptions are wrong: {wrong:#?}");
}

#[test]
fn field_descriptions_one_per_readable_field() {
    let readable = readable();
    // Every member of the read side and of the initial conditions is readable, so is described.
    for p in [
        "ctx.sample.state",
        "ctx.sample.E_0",
        "ctx.sample.ftle_valid",
        "ctx.sample.n",
        "ctx.ic.m0",
        "ctx.ic.r_min_pair_0",
    ] {
        assert!(readable.iter().any(|r| r == p), "`{p}` is not readable");
    }
    check_complete(DESCRIPTIONS, &readable);
    assert_eq!(fields().expect("the table builds").len(), readable.len());
}

negative_control!(
    field_descriptions_one_per_readable_field,
    "a readable field the table does not describe fails",
    expected = "`ctx.sample.new_field` has 0 descriptions",
    {
        let mut r = readable();
        r.push("ctx.sample.new_field".to_owned());
        check_complete(DESCRIPTIONS, &r)
    }
);

/// The table with one more description, of a field that does not exist.
#[cfg(feature = "controls")]
fn with_stray() -> &'static [Description] {
    let mut v = DESCRIPTIONS.to_vec();
    let mut stray = DESCRIPTIONS[0];
    stray.path = "ctx.sample.no_such_field";
    stray.label = "No such field";
    v.push(stray);
    Box::leak(v.into_boxed_slice())
}

#[test]
fn field_descriptions_name_only_readable_fields() {
    check_complete(DESCRIPTIONS, &readable());
}

negative_control!(
    field_descriptions_name_only_readable_fields,
    "a description of a field that does not exist fails",
    expected = "`ctx.sample.no_such_field` is described but is no readable field",
    check_complete(with_stray(), &readable())
);

/// Checks every label passes the naming rules and the internal-id check, and no two are one.
fn check_labels(labels: &[(&str, bool)]) {
    for (i, (l, flag)) in labels.iter().enumerate() {
        let wrong = label_problems(l, *flag);
        assert!(wrong.is_empty(), "{wrong:?}");
        assert!(!shows_an_internal_id(l), "`{l}` shows an internal id");
        assert!(
            !labels[..i].iter().any(|(o, _)| o == l),
            "the label `{l}` is given twice"
        );
    }
}

fn labels() -> Vec<(&'static str, bool)> {
    fields()
        .expect("the table builds")
        .iter()
        .map(|f| (f.description.label, matches!(f.kind, Kind::Flag { .. })))
        .collect()
}

#[test]
fn field_descriptions_labels_are_well_formed() {
    check_labels(&labels());
}

negative_control!(
    field_descriptions_labels_are_well_formed,
    "a label with an underscore fails",
    expected = "`Chazy latch I_max` holds an underscore",
    {
        let mut l = labels();
        l.push(("Chazy latch I_max", false));
        check_labels(&l)
    }
);

#[test]
fn field_descriptions_labels_unique() {
    check_labels(&labels());
}

negative_control!(
    field_descriptions_labels_unique,
    "a label given twice fails",
    expected = "the label `Status now` is given twice",
    {
        let mut l = labels();
        l.push(("Status now", false));
        check_labels(&l)
    }
);

#[test]
fn field_descriptions_label_shows_no_internal_id() {
    check_labels(&labels());
    // The class names a person reads hold no 0-based id either.
    for f in fields().unwrap() {
        if let Kind::Categorical { classes, .. } = f.kind {
            for c in classes {
                assert!(!shows_an_internal_id(c.name), "`{}`", c.name);
            }
        }
    }
}

negative_control!(
    field_descriptions_label_shows_no_internal_id,
    "a label naming a 0-based body fails",
    expected = "`Mass of body 0` shows an internal id",
    {
        let mut l = labels();
        l.push(("Mass of body 0", false));
        check_labels(&l)
    }
);

/// Checks the kind of each field the ledger has an entry for is that entry's data, not a copy.
fn check_kind_from_ledger(
    kind: impl Fn(&'static Description, Option<&Entry>) -> Result<Kind, String>,
) {
    let entries = entries();
    for d in DESCRIPTIONS {
        let Some(e) = entries.iter().find(|e| e.name == fields::id_of(d.path)) else {
            continue;
        };
        match (kind(d, Some(e)).expect("a kind"), e.scale) {
            (Kind::Categorical { classes, not_set }, Scale::Categorical(n)) => {
                assert_eq!(classes.len(), n as usize, "`{}`", d.path);
                assert_eq!(not_set, e.sentinel.map(|s| s as u32), "`{}`", d.path);
            }
            (Kind::Flag { .. }, Scale::Flag) => {}
            (Kind::Vector { .. } | Kind::Point { .. }, _) => {}
            (
                Kind::Number {
                    scale,
                    range,
                    sentinel,
                    ..
                },
                s,
            ) => {
                assert_eq!(scale, s, "`{}`'s scale", d.path);
                assert_eq!(range, e.range_state(), "`{}`'s range", d.path);
                assert_eq!(
                    sentinel.map(f64::to_bits),
                    e.sentinel.map(f64::to_bits),
                    "`{}`'s sentinel",
                    d.path
                );
            }
            (k, s) => panic!("`{}` is {k:?} but its scale is {s:?}", d.path),
        }
    }
}

#[test]
fn field_descriptions_kind_from_ledger() {
    check_kind_from_ledger(kind_of);
    // The known kinds of a few fields.
    let kind = |p: &str| fields::field(p).expect(p).kind.clone();
    assert!(
        matches!(kind("state"), Kind::Categorical { classes, .. } if classes[0].name == "escape")
    );
    assert_eq!(
        kind("ctx.sample.n"),
        Kind::Point {
            space: "shape sphere"
        }
    );
    assert_eq!(kind("r"), Kind::Vector { k: 6 });
    assert!(matches!(kind("ftle_valid"), Kind::Flag { .. }));
    assert!(matches!(kind("departed"), Kind::Flag { .. }));
    assert!(matches!(
        kind("d_min"),
        Kind::Number { unit: Some("nbu"), sentinel: Some(s), .. } if s == f64::INFINITY
    ));
    assert!(matches!(
        kind("dmin_pair"),
        Kind::Categorical { not_set: Some(3), classes } if classes[2].name == "1–2"
    ));
    assert!(matches!(
        kind("t_end_fraction"),
        Kind::Number {
            range: RangeState::Declared { .. },
            ..
        }
    ));
}

negative_control!(
    field_descriptions_kind_from_ledger,
    "a kind that keeps its own scale for a field the ledger describes fails",
    expected = "`ctx.sample.E_0`'s scale",
    check_kind_from_ledger(|d, e| {
        let k = kind_of(d, e)?;
        Ok(match k {
            Kind::Number {
                range,
                unit,
                sentinel,
                ..
            } if d.path == "ctx.sample.E_0" => Kind::Number {
                scale: Scale::Lin,
                range,
                unit,
                sentinel,
            },
            k => k,
        })
    })
);

type KindOf = dyn Fn(&'static Description, Option<&Entry>) -> Result<Kind, String>;

/// Checks `kind` refuses a description that carries a kind of its own for a field the ledger describes, one with no
/// basis at all, and a categorical one whose class count is not the ledger's.
fn check_refusals(kind: &KindOf) {
    let e = entries();
    let state = e.iter().find(|e| e.name == "state");
    let mut copy = *fields::field("state").unwrap().description;
    copy.own = Some(Own::Flag);
    let copy: &'static Description = Box::leak(Box::new(copy));
    assert!(
        kind(copy, state).is_err_and(|w| w.contains("a second copy")),
        "a second copy of the ledger's kind is accepted"
    );
    let mut none = *fields::field("ftle_valid").unwrap().description;
    none.own = None;
    let none: &'static Description = Box::leak(Box::new(none));
    assert!(kind(none, None).is_err_and(|w| w.contains("no kind of its own")));
    let mut short = *fields::field("state").unwrap().description;
    short.classes = &[Class {
        code: 0,
        name: "escape",
        swatch: Swatch::Outcome,
    }];
    let short: &'static Description = Box::leak(Box::new(short));
    assert!(kind(short, state).is_err_and(|w| w.contains("6 classes")));
}

#[test]
fn field_descriptions_no_second_copy() {
    check_refusals(&kind_of);
}

negative_control!(
    field_descriptions_no_second_copy,
    "a kind that takes a description's own basis over the ledger's entry fails",
    expected = "a second copy of the ledger's kind is accepted",
    check_refusals(&|d, e| match d.own {
        Some(_) => kind_of(d, None),
        None => kind_of(d, e),
    })
);

/// The schema version of `entries`, with the rest of the ledger as it is.
fn version(entries: &[Entry]) -> u64 {
    let l = ledger::layout();
    let structs = ledger::payload::structs();
    schema_version(&Hashed::payload(&l.words, entries, &structs)).expect("the version")
}

/// The version the checked-in generated Rust carries.
fn checked_in() -> u64 {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../kernel/src/payload/generated.rs"
    );
    let text = std::fs::read_to_string(path).expect("the generated payload");
    let hex = text
        .split("PAYLOAD_SCHEMA_VERSION: u64 = 0x")
        .nth(1)
        .and_then(|t| t.split(';').next())
        .expect("the version line");
    u64::from_str_radix(&hex.replace('_', ""), 16).expect("hex")
}

#[test]
fn field_descriptions_out_of_the_schema_version() {
    // The table is read by nothing the version hashes: the version is the one checked in before the table was.
    let e = entries();
    assert_eq!(
        version(&e),
        checked_in(),
        "the schema version is not the ledger's"
    );
}

negative_control!(
    field_descriptions_out_of_the_schema_version,
    "a label written into a hashed entry moves the version",
    expected = "the schema version is not the ledger's",
    {
        let mut e = entries();
        let state = e.iter_mut().find(|e| e.name == "state").unwrap();
        state.name = "Status now";
        assert_eq!(
            version(&e),
            checked_in(),
            "the schema version is not the ledger's"
        );
    }
);

/// Checks every group holds a field, and `passes` finds a field by its label, symbol, id and search words, and not by
/// another's.
fn check_groups(passes: &dyn Fn(&fields::Field, &str) -> bool) {
    for g in GROUPS {
        assert!(DESCRIPTIONS.iter().any(|d| d.group == g), "`{g}` is empty");
    }
    let f = fields::field("ftle").unwrap();
    for s in ["FTLE", "λ", "lambda", "ftle", "lyapunov"] {
        assert!(passes(f, s), "`{s}` does not find the FTLE");
    }
    assert!(!passes(f, "energy"), "`energy` finds the FTLE");
}

#[test]
fn field_descriptions_groups_in_order() {
    check_groups(&|f, s| f.passes(s));
}

negative_control!(
    field_descriptions_groups_in_order,
    "a search that reads the label alone fails",
    expected = "does not find the FTLE",
    check_groups(&|f, s| f
        .description
        .label
        .to_lowercase()
        .contains(&s.to_lowercase()))
);

/// Checks that each of `absent` is described by no readable field, is in a group, and points at a readable field.
fn check_absent(absent: &[fields::Absent]) {
    for a in absent {
        assert!(
            DESCRIPTIONS.iter().all(|d| d.label != a.label),
            "`{}` is a field the payload has",
            a.label
        );
        assert!(GROUPS.contains(&a.group), "`{}`'s group", a.label);
        assert!(
            fields::field(a.instead).is_some(),
            "`{}` points at `{}`, no field",
            a.label,
            a.instead
        );
        assert_eq!(label_problems(a.label, false), Vec::<String>::new());
        assert!(fields::absent(&a.label.to_uppercase()).any(|b| b == a));
    }
}

#[test]
fn absent_fields_are_absent() {
    assert_eq!(fields::ABSENT.len(), 4);
    check_absent(&fields::ABSENT);
}

negative_control!(
    absent_fields_are_absent,
    "a readable field listed as absent",
    expected = "is a field the payload has",
    check_absent(&[fields::Absent {
        label: DESCRIPTIONS[0].label,
        ..fields::ABSENT[0]
    }])
);
