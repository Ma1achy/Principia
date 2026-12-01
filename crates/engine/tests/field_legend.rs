//! A node's out-port reaches the legend the same way whoever wrote it: the field source reads as the field it picks,
//! from the field's description, and a custom's declared `@symbol`, `@unit` and `@class` lines are what its key shows.
//! Each check takes the function it checks, so its control runs it on a wrong one and shows it fails.

use std::collections::BTreeMap;

use engine::contract::legend::{out_key, LegendKey, SwatchStyle};
use engine::contract::stain::describe::{from_source, Description, OutPort};
use engine::contract::stain::graph::NodeKind;
use validation::negative_control;

const CUSTOM: &str = "// @version 3\n// @name Stretch\n// @symbol λ\n// @unit 1/time\n\
fn source(ctx: Ctx) -> Field { return Field(ctx.sample.ftle, 0.0, 0.0, 0.0); }\n";

const CLASSES: &str = "// @version 3\n// @name Hand\n// @class 0 \"left-handed\"\n// @class 1 \"right-handed\"\n\
fn source(ctx: Ctx) -> Field { return Field(select(0.0, 1.0, ctx.sample.retrograde), 0.0, 0.0, 0.0); }\n";

fn described(text: &str) -> Description {
    from_source(NodeKind::Source, Some(text), &BTreeMap::new()).unwrap_or_else(|e| panic!("{e}"))
}

/// The field source at the field `field`.
fn field_source(field: &str) -> Description {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../render/shaders/wgsl/frag/source/field.wgsl"
    ))
    .expect("the field source");
    let at = engine::contract::stain::assembled::source_fields()
        .unwrap()
        .iter()
        .position(|f| f == field)
        .expect("a source field");
    let params = BTreeMap::from([("field".to_owned(), vec![at as f64])]);
    from_source(NodeKind::Source, Some(&text), &params).unwrap_or_else(|e| panic!("{e}"))
}

type Key = dyn Fn(&str, &OutPort) -> Option<LegendKey>;

/// Checks `key` shows a custom's declared symbol and unit, its declared classes by name, and a field's unit, range and
/// "not set" value, each from its out-port.
fn check_keys(key: &Key) {
    let custom = described(CUSTOM);
    match key("colour · Stretch", &custom.out) {
        Some(LegendKey::Number { title, unit, .. }) => {
            assert_eq!(
                title, "colour · Stretch (λ)",
                "the declared symbol is not in the key"
            );
            assert_eq!(
                unit.as_deref(),
                Some("1/time"),
                "the declared unit is not in the key"
            );
        }
        k => panic!("the custom's key is {k:?}"),
    }
    match key("colour · Hand", &described(CLASSES).out) {
        Some(LegendKey::Categorical { entries, .. }) => {
            let names: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
            assert_eq!(
                names,
                ["left-handed", "right-handed"],
                "the declared classes are not named"
            );
        }
        k => panic!("the classes' key is {k:?}"),
    }
    let d_min = field_source("d_min");
    assert_eq!(d_min.name, "Field · Closest approach");
    assert_eq!(d_min.maps, "reads ctx.sample.d_min → field");
    match key("colour · Closest approach", &d_min.out) {
        Some(LegendKey::Number {
            title,
            range,
            unit,
            not_set,
        }) => {
            assert_eq!(title, "colour · Closest approach (d_min)");
            assert_eq!(
                unit.as_deref(),
                Some("nbu"),
                "the field's unit is not in the key"
            );
            assert_eq!(range, "(0, ∞)");
            assert_eq!(
                not_set.as_deref(),
                Some("∞ not set"),
                "the sentinel is not read as not set"
            );
        }
        k => panic!("d_min's key is {k:?}"),
    }
    match key(
        "colour · Hit the substep cap?",
        &field_source("saturated").out,
    ) {
        Some(LegendKey::Categorical { entries, .. }) => {
            let names: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
            assert_eq!(names, ["no", "yes"], "a flag is not yes and no");
        }
        k => panic!("the flag's key is {k:?}"),
    }
    match key("colour · Closest pair", &field_source("dmin_pair").out) {
        Some(LegendKey::Categorical { entries, .. }) => {
            let names: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
            assert_eq!(names, ["2–3", "1–3", "1–2", "not set"]);
            assert_eq!(entries[3].swatch, SwatchStyle::NotYet);
        }
        k => panic!("the pair's key is {k:?}"),
    }
}

#[test]
fn field_legend_out_port_reaches_the_key() {
    check_keys(&out_key);
}

negative_control!(
    field_legend_out_port_reaches_the_key,
    "a key that drops the declared unit fails",
    expected = "the declared unit is not in the key",
    check_keys(&|t, out| {
        let out = OutPort {
            unit: None,
            ..out.clone()
        };
        out_key(t, &out)
    })
);
