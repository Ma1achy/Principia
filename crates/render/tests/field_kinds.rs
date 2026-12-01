//! The palette and the legend's named swatches are chosen from a field description's kind, never from a list of field
//! names; and the out-port declarations a node gains (`@symbol`, `@unit`, `@class`) are not code, so no key moves. Each
//! check takes the function it checks, so its control runs it on a wrong one and shows it fails.

use ledger::display::fields::{self, Class, Kind, Swatch};
use render::assemble;
use render::colour::palette::{self, Palette};
use validation::negative_control;

/// Classes of a categorical field no list in the code names, swatched by the index palette.
const WIND: [Class; 2] = [
    Class {
        code: 0,
        name: "left-handed",
        swatch: Swatch::Index(0),
    },
    Class {
        code: 1,
        name: "right-handed",
        swatch: Swatch::Index(1),
    },
];

/// Classes of another unnamed field, swatched by the outcome palette.
const BY_OUTCOME: [Class; 2] = [
    Class {
        code: 0,
        name: "first",
        swatch: Swatch::Outcome,
    },
    Class {
        code: 1,
        name: "second",
        swatch: Swatch::Outcome,
    },
];

type Resolver = dyn Fn(&str, &Kind) -> Option<Palette>;

/// Checks `resolve`, given a field's name and kind, picks the palette by the kind: the outcome palette for a field
/// whose classes it swatches, whatever its name, and the generated palette of its class count otherwise.
fn check_palette(resolve: &Resolver) {
    let wind = Kind::Categorical {
        classes: &WIND,
        not_set: None,
    };
    let outcome = Kind::Categorical {
        classes: &BY_OUTCOME,
        not_set: None,
    };
    assert_eq!(
        resolve("ctx.sample.wind", &wind),
        Some(Palette::Generated { classes: 2 }),
        "an unnamed index-swatched field is not on the generated palette"
    );
    assert_eq!(
        resolve("ctx.sample.other", &outcome),
        Some(Palette::Outcome),
        "an unnamed outcome-swatched field is not on the outcome palette"
    );
    // The real fields, by their descriptions.
    for (f, want) in [
        ("state", Palette::Outcome),
        ("detail", Palette::Outcome),
        ("dmin_pair", Palette::Generated { classes: 3 }),
        ("last_symbol", Palette::Generated { classes: 4 }),
    ] {
        let k = &fields::field(f).expect(f).kind;
        assert_eq!(resolve(f, k), Some(want), "`{f}`");
        assert_eq!(palette::resolve(f), Ok(want), "`{f}` resolved by name");
    }
    assert_eq!(resolve("ftle", &fields::field("ftle").unwrap().kind), None);
}

#[test]
fn field_kinds_palette_from_kind() {
    check_palette(&|_, k| palette::of_kind(k));
}

negative_control!(
    field_kinds_palette_from_kind,
    "a resolver that picks the outcome palette by a list of names fails",
    expected = "an unnamed outcome-swatched field is not on the outcome palette",
    check_palette(&|name, k| match k {
        Kind::Categorical { .. } if ["state", "detail"].contains(&name) => Some(Palette::Outcome),
        Kind::Categorical { classes, .. } => Some(Palette::Generated {
            classes: classes.len() as u32,
        }),
        _ => None,
    })
);

type Named = dyn Fn(&Kind) -> Option<Vec<(String, [u8; 3])>>;

/// Checks `named` gives a categorical field's legend its classes' names, with distinct colours, for a field no list
/// names; and the outcome palette's class names for `state`.
fn check_named(named: &Named) {
    let wind = Kind::Categorical {
        classes: &WIND,
        not_set: None,
    };
    let got = named(&wind).expect("swatches");
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["left-handed", "right-handed"],
        "the classes' names are not shown"
    );
    assert_ne!(got[0].1, got[1].1, "two classes share a colour");
    let state = named(&fields::field("state").unwrap().kind).expect("state's swatches");
    assert_eq!(
        state.len(),
        9,
        "state's key is not the nine outcome classes"
    );
    assert!(state.iter().any(|(n, _)| n == "escape body 1"));
    assert!(named(&fields::field("E_0").unwrap().kind).is_none());
}

#[test]
fn field_kinds_categorical_names_from_kind() {
    check_named(&palette::named_swatches);
}

negative_control!(
    field_kinds_categorical_names_from_kind,
    "swatches named by code, as a palette with no class data names them, fail",
    expected = "the classes' names are not shown",
    check_named(&|k| {
        palette::named_swatches(k).map(|v| {
            v.into_iter()
                .enumerate()
                .map(|(i, (n, c))| {
                    if n.contains("handed") {
                        (format!("class {i}"), c)
                    } else {
                        (n, c)
                    }
                })
                .collect()
        })
    })
);

const CODE: &str =
    "fn source(ctx: Ctx) -> Field { return Field(ctx.sample.ftle, 0.0, 0.0, 0.0); }\n";

/// Checks `key` keeps a source's key when it gains out-port declarations, and moves it for a one-character code edit.
fn check_keys(key: &dyn Fn(&str) -> String) {
    let plain = format!("// @version 3\n{CODE}");
    let declared = format!(
        "// @version 3\n// @symbol λ\n// @unit 1/time\n// @class 0 \"calm\"\n// @class 1 \"wild\"\n{CODE}"
    );
    assert_eq!(key(&plain), key(&declared), "a declaration moved the key");
    let edited = plain.replace("0.0, 0.0, 0.0", "0.0, 0.0, 1.0");
    assert_ne!(key(&plain), key(&edited), "a code edit kept the key");
    // The declarations parse and say what they say.
    let d = assemble::Declaration::parse(&declared).expect("parses");
    assert_eq!(d.described.symbol.as_deref(), Some("λ"));
    assert_eq!(d.described.unit.as_deref(), Some("1/time"));
    assert_eq!(
        d.described.classes,
        vec![(0, "calm".to_owned()), (1, "wild".to_owned())]
    );
    // Before version 3 they are refused.
    assert!(assemble::Declaration::parse(&format!("// @version 2\n// @unit m\n{CODE}")).is_err());
}

#[test]
fn field_kinds_out_port_declarations_are_not_code() {
    check_keys(&|s| assemble::declare::key_text(s).into_owned());
}

negative_control!(
    field_kinds_out_port_declarations_are_not_code,
    "a key that hashes the declaration lines fails",
    expected = "a declaration moved the key",
    check_keys(&|s| s.to_owned())
);
