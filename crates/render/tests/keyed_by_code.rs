//! A node's fragment key hashes the code it runs, whoever wrote it. Every shipped source, shown in its slot, has the key
//! of the same graph with its file's text pasted in as a custom; every field's source has the key of its generated
//! text pasted in. So a shipped source and its pasted copy compile once (the cache compiles once per key:
//! `pipeline_runtime`'s `fragment_cache_shipped_and_pasted_compile_once`). The control writes the shipped source's
//! name into the key, as a key by id would.

use render::assemble::{self, Kind, Node, Occupant, PortType, Shape, Stain};
use render::registry::{self, ZERO};
use validation::negative_control;

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// What feeds a node's in-ports, by the type each takes.
struct Feeds {
    field: Option<usize>,
    colour: Option<usize>,
    value: Option<usize>,
}

/// A node of `kind` and `occupant`, each in-port fed by `feeds`; a variadic node is given two inputs.
fn fed(kind: Kind, occupant: Occupant, feeds: &Feeds) -> Node {
    // A text that does not declare (a hostile row's) is given the one field input a map takes: the stain refuses it.
    let ports = match (
        assemble::declaration(kind, &occupant),
        assemble::occupant_shape(kind, &occupant),
    ) {
        (Ok(d), Ok(shape)) => assemble::in_ports(kind, shape, &d, 2),
        _ => vec![PortType::Field],
    };
    let inputs: Vec<Option<usize>> = ports
        .iter()
        .map(|p| match p {
            PortType::Field => feeds.field,
            PortType::Vec3 => feeds.colour,
            PortType::F32 => feeds.value,
        })
        .collect();
    node(kind, occupant, &inputs)
}

const SHOW: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }";

fn zero() -> Node {
    node(Kind::Source, Occupant::Named(ZERO.to_owned()), &[])
}

/// The graph that shows `occupant`, of the shape `shape`: the zero source, or the shipped number where the node reads
/// values, into the node, with a colour ahead of it where it reads one, into OUT.
fn showing(shape: Shape, occupant: Occupant) -> Vec<Node> {
    let on_zero = Feeds {
        field: Some(0),
        colour: None,
        value: None,
    };
    let show = || fed(Kind::Map, Occupant::Custom(SHOW.into()), &on_zero);
    let number = || node(Kind::Constant, Occupant::Named("number".into()), &[]);
    let after_show = Feeds {
        field: Some(0),
        colour: Some(1),
        value: None,
    };
    let on_number = Feeds {
        field: None,
        colour: None,
        value: Some(0),
    };
    let nodes = match shape {
        Shape::Source => vec![
            node(Kind::Source, occupant, &[]),
            fed(Kind::Map, Occupant::Custom(SHOW.into()), &on_zero),
        ],
        Shape::Colour | Shape::Value => vec![zero(), fed(shape.kind(), occupant, &on_zero)],
        Shape::Recolour | Shape::Measure | Shape::Combine => {
            vec![zero(), show(), fed(shape.kind(), occupant, &after_show)]
        }
        Shape::Number | Shape::Swatch => vec![node(Kind::Constant, occupant, &[])],
        Shape::Math | Shape::Compose => vec![number(), fed(shape.kind(), occupant, &on_number)],
    };
    let last = nodes.len() - 1;
    let mut g = nodes;
    g.push(node(Kind::Out, Occupant::None, &[Some(last)]));
    g
}

fn key(g: Vec<Node>) -> u64 {
    Stain::new(g)
        .unwrap_or_else(|e| panic!("{e}"))
        .canonical()
        .fragment_key()
}

/// Each shipped source and each field's source, by its name, in a node of its slot, with the text it runs.
fn shipped() -> Vec<(String, Shape, Occupant, String)> {
    let mut out = Vec::new();
    for e in registry::registry().unwrap_or_else(|e| panic!("{e}")) {
        let occupant = Occupant::Named(e.name().to_owned());
        out.push((e.id.clone(), e.slot, occupant, e.source.clone()));
    }
    for f in assemble::source_fields().unwrap_or_else(|e| panic!("{e}")) {
        let occupant = Occupant::Field(f.clone());
        let text = assemble::occupant_source(Kind::Source, &occupant)
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("a field's source");
        out.push((format!("ctx.{f}"), Shape::Source, occupant, text));
    }
    out
}

/// Every shipped source and its pasted copy, as `paste` writes it, are one key.
fn check_one_key(paste: fn(String) -> String) {
    let all = shipped();
    assert!(all.len() > 87, "{} shipped sources and fields", all.len());
    for (name, shape, occupant, text) in &all {
        let shipped = key(showing(*shape, occupant.clone()));
        let pasted = key(showing(*shape, Occupant::Custom(paste(text.clone()))));
        assert!(
            shipped == pasted,
            "{name}: the shipped source and its pasted copy have two keys ({shipped:016x}, {pasted:016x})"
        );
    }
}

#[test]
fn a_shipped_source_and_its_pasted_copy_are_one_key() {
    check_one_key(|text| text);
}

negative_control!(
    a_shipped_source_and_its_pasted_copy_are_one_key,
    "a pasted copy whose key differs from the shipped source's, as one that wrote the shipped id into it would",
    expected = "have two keys",
    check_one_key(|text| text + "\nconst SHIPPED_AS: u32 = 1u;\n")
);

/// One code is one key: the pasted copy of `pass_through` given as the combiner of a graph keys as the shipped one does,
/// and other code does not.
fn check_other_code_other_key(edit: &dyn Fn(&str) -> String) {
    let shipped = registry::named(Kind::Combiner, "pass_through").unwrap_or_else(|e| panic!("{e}"));
    let edited = edit(&shipped.source);
    let a = key(showing(
        Shape::Combine,
        Occupant::Named("pass_through".into()),
    ));
    let b = key(showing(Shape::Combine, Occupant::Custom(edited)));
    assert!(a != b, "other code keys as the shipped source");
}

#[test]
fn other_code_is_another_key() {
    check_other_code_other_key(&|s| {
        s.replace("return ctx.inputs[0].xyz", "return 0.5 * ctx.inputs[0].xyz")
    });
}

negative_control!(
    other_code_is_another_key,
    "the same code with only a label edited",
    expected = "other code keys as the shipped source",
    check_other_code_other_key(&|s| s.replace("@name ", "@name Other "))
);
