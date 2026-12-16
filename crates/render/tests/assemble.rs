//! The one assembler (`render::assemble`; render contract Part 2; lowering contract Part 2, Part 3a, Part 5), its
//! stains written as node lists (render never depends on engine, systems_architecture §7.1; the engine's stain-graph
//! type, its edits and its params are `crates/engine/tests/stain.rs`'s):
//! - the general graph — a wire that runs backward, a second OUT or no OUT is refused; a wire that does
//!   not fit its port is a problem and the port reads as unwired; the generated `shade()` walks the live nodes, each
//!   after the nodes that feed it, to OUT (`graph_*`);
//! - a built-in occupant and a custom one of the same text assemble to the same source through the one
//!   entry point (`one_path_*`);
//! - a custom occupant reading `ctx.sample.ftle`, `ctx.sample.ensemble_spread` and `ctx.sample.word`
//!   compiles and runs on the GPU at every tier variant, E = 0 and E ≥ 1 (`custom_reads_any_tier`);
//! - lowering Part 3a: as the assembler builds each tier, a sample valid at the FTLE tier reads `ftle_valid`
//!   false and `ftle` as the canonical quiet NaN without it (`custom_reads_ftle_invalid_and_nan_without_the_tier`);
//! - the stain's field set is its IR's reads; a stain whose set misses a field it reads is refused; and an
//!   assembled stain reading one field loads only that field's stored members and word components in naga's MSL,
//!   HLSL and SPIR-V (`assemble_field_set_*`, the method of `crates/ledger/tests/all/per_member_loads.rs`);
//! - the slot signatures, colour → `vec3<f32>`, value → `f32` (`slot_signature_*`);
//! - the canonical form — two wirings of one graph hash equal and assemble to one source, different
//!   graphs hash differently, and the text is the defined form (`canonical_hash_*`; the render key's params are the
//!   engine's);
//! - the declaration format, `// @uniform` and `// @input` (`declaration_*`).
//!
//! Each test registers its negative control. Run `assemble_field_set_an_assembled_stain_loads_only_its_fields_words`
//! with `--nocapture` for each backend's loads.

use std::collections::BTreeSet;

use ledger::gen::{prelude, read, rust, wgsl};
use naga::valid::{Capabilities, ModuleInfo, ValidationFlags, Validator};
use naga::Module;
use render::assemble::{
    self, AssembleError, Declaration, Kind, Node, Occupant, PortType, Stain, Tier, UniformType,
};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

/// A test entry: shades sample 0 at the pixel, with `ensemble_spread` 0.25, unit masses and fixed read params
/// (the tick `dt_macro` 0.001, `delta_0` 1e-6, `n_renorm` 2 landings, `horizon_steps` 10000), and returns the colour's
/// bits.
const ENTRY: &str = r"
@fragment
fn t_stain(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let rgb = shade_sample(0u, pos.xy, 0.25, vec3<f32>(1.0, 1.0, 1.0), ReadParams(0.001, 1e-6, 2u, 10000u, 0.125));
    return vec4<u32>(bitcast<vec3<u32>>(rgb), 0u);
}
";

const NO_FTLE: Tier = Tier {
    has_ftle: false,
    has_word: true,
};
const NO_WORD: Tier = Tier {
    has_ftle: true,
    has_word: false,
};

/// The canonical quiet NaN's bits (lowering Part 3a).
const QNAN: u32 = 0x7fc0_0000;

/// A colour occupant that shows its first input.
const SHOW_INPUT: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }";

/// A recolour occupant that passes its colour on.
const PASS_RECOLOUR: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; }";

fn custom(text: &str) -> Occupant {
    Occupant::Custom(text.to_owned())
}

fn pass_through() -> Occupant {
    Occupant::Named("pass_through".into())
}

/// A node of `kind` and `occupant`, its in-ports fed by `inputs`, exactly.
fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// A node of `kind` and `occupant`, one input per in-port its occupant declares: the first fed by `fed`, the rest
/// absent. A variadic node takes as many as `fed` gives.
fn wired(kind: Kind, occupant: Occupant, fed: &[Option<usize>]) -> Node {
    let ports = assemble::declaration(kind, &occupant).map_or(fed.len(), |d| {
        let shape = assemble::occupant_shape(kind, &occupant).ok().flatten();
        assemble::in_ports(kind, shape, &d, fed.len()).len()
    });
    let mut inputs = fed.to_vec();
    inputs.resize(ports, None);
    node(kind, occupant, &inputs)
}

/// `source` (node 0) into a colour of `colour` (1), into OUT (2).
fn graph(source: Occupant, colour: &str) -> Vec<Node> {
    vec![
        wired(Kind::Source, source, &[]),
        wired(Kind::Map, custom(colour), &[Some(0)]),
        node(Kind::Out, Occupant::None, &[Some(1)]),
    ]
}

/// A recolour of `occupant` added before OUT, which is last: it reads what OUT read, and OUT reads it. Its position.
fn add_recolour(g: &mut Vec<Node>, occupant: Occupant) -> usize {
    let out = g.pop().expect("OUT, last");
    let p = g.len();
    g.push(wired(Kind::Map, occupant, &[out.inputs[0]]));
    g.push(node(Kind::Out, Occupant::None, &[Some(p)]));
    p
}

/// Node `i` given `occupant`, its inputs kept as far as its new in-ports reach.
fn set_occupant(g: &mut [Node], i: usize, occupant: Occupant) {
    let inputs = g[i].inputs.clone();
    g[i] = wired(g[i].kind, occupant, &inputs);
}

fn stain(g: &[Node]) -> Stain {
    Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{e}"))
}

fn assembled(g: &[Node], tier: Tier) -> String {
    assemble::assemble(&stain(g), tier)
        .unwrap_or_else(|e| panic!("{e}"))
        .source
}

fn parse(source: &str) -> (Module, ModuleInfo) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    let caps = Capabilities::default() | Capabilities::SHADER_FLOAT16_IN_FLOAT32;
    let info = Validator::new(ValidationFlags::all(), caps)
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    (module, info)
}

// ── The graph ────────────────────────────────────────────────────────────────────────────────────

/// The assembler's own graph refuses a backward wire, the only way to write a cycle, and what is not one stain.
fn check_stain_refused(cases: &[(Vec<Node>, &str)]) {
    for (nodes, want) in cases {
        let got = Stain::new(nodes.clone());
        assert!(
            got.as_ref().is_err_and(|e| e.to_string().contains(want)),
            "a stain that should be refused ({want}) gave {got:?}"
        );
    }
}

/// A source, a colour, `len` recolours each reading the one before, and OUT.
fn chain(len: usize) -> Vec<Node> {
    let mut v = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    v.pop();
    for k in 0..len {
        v.push(wired(Kind::Map, custom(PASS_RECOLOUR), &[Some(k + 1)]));
    }
    v.push(node(Kind::Out, Occupant::None, &[Some(len + 1)]));
    v
}

fn stain_cases() -> Vec<(Vec<Node>, &'static str)> {
    use Occupant as O;
    let recolour = || O::Custom(PASS_RECOLOUR.into());
    let source = || node(Kind::Source, O::Field("d_min".into()), &[]);
    vec![
        // A wire from a later node, from the node itself.
        (
            vec![
                source(),
                node(Kind::Map, recolour(), &[Some(2), None]),
                node(Kind::Out, O::None, &[Some(1)]),
            ],
            "runs forward",
        ),
        (
            vec![
                source(),
                node(Kind::Map, recolour(), &[Some(1), None]),
                node(Kind::Out, O::None, &[Some(1)]),
            ],
            "runs forward",
        ),
        // Not one OUT.
        (
            vec![
                source(),
                node(Kind::Out, O::None, &[Some(0)]),
                node(Kind::Out, O::None, &[Some(0)]),
            ],
            "one out",
        ),
        (vec![source()], "one out"),
        (vec![], "one out"),
        // Inputs that are not the occupant's in-ports.
        (
            vec![
                source(),
                node(Kind::Map, recolour(), &[Some(0)]),
                node(Kind::Out, O::None, &[Some(1)]),
            ],
            "1 input(s) given",
        ),
        (
            vec![source(), node(Kind::Out, O::None, &[Some(0), None])],
            "2 input(s) given",
        ),
        // An occupant the node does not take.
        (
            vec![node(Kind::Out, pass_through(), &[None])],
            "does not take an occupant",
        ),
        (
            vec![
                node(Kind::Combiner, custom(SHOW_INPUT), &[None]),
                node(Kind::Out, O::None, &[Some(0)]),
            ],
            "a combiner occupant defines one of `fn combine`",
        ),
        (
            vec![
                node(Kind::Map, O::Field("d_min".into()), &[None]),
                node(Kind::Out, O::None, &[None]),
            ],
            "only a source does",
        ),
        (
            vec![
                node(
                    Kind::Map,
                    custom("fn source(ctx: Ctx) -> Field { return Field(0.0, 0.0, 0.0, 0.0); }"),
                    &[None],
                ),
                node(Kind::Out, O::None, &[None]),
            ],
            "a map occupant defines one of",
        ),
    ]
}

/// A wire that runs backward, the only way to write a cycle: a recolour reading itself, two reading each other, one
/// reading OUT's successor.
fn cycle_cases() -> Vec<(Vec<Node>, &'static str)> {
    let recolour = || custom(PASS_RECOLOUR);
    let colour = || custom(SHOW_INPUT);
    let source = || node(Kind::Source, Occupant::Field("d_min".into()), &[]);
    vec![
        (
            vec![
                source(),
                node(Kind::Map, colour(), &[Some(2)]),
                node(Kind::Map, recolour(), &[Some(1), None]),
                node(Kind::Out, Occupant::None, &[Some(2)]),
            ],
            "runs forward",
        ),
        (
            vec![
                source(),
                node(Kind::Map, recolour(), &[Some(1), None]),
                node(Kind::Out, Occupant::None, &[Some(1)]),
            ],
            "runs forward",
        ),
        (
            vec![
                source(),
                node(Kind::Map, recolour(), &[Some(2), None]),
                node(Kind::Map, recolour(), &[Some(1), None]),
                node(Kind::Out, Occupant::None, &[Some(2)]),
            ],
            "runs forward",
        ),
        (
            vec![
                node(Kind::Combiner, pass_through(), &[Some(1)]),
                node(Kind::Combiner, pass_through(), &[Some(0)]),
                node(Kind::Out, Occupant::None, &[Some(1)]),
            ],
            "runs forward",
        ),
        (
            vec![
                node(Kind::Reroute, Occupant::None, &[Some(0)]),
                node(Kind::Out, Occupant::None, &[Some(0)]),
            ],
            "runs forward",
        ),
    ]
}

#[test]
fn graph_a_backward_wire_is_refused() {
    check_stain_refused(&cycle_cases());
}

negative_control!(
    graph_a_backward_wire_is_refused,
    "a recolour reading the colour before it is a stain, not refused",
    expected = "should be refused",
    check_stain_refused(&[(chain(1), "runs forward")])
);

#[test]
fn graph_the_assemblers_graph_is_checked_at_construction() {
    check_stain_refused(&stain_cases());
    // The graph has no backbone and no bound: OUT alone is a stain, OUT may read a colour directly, and a chain of
    // recolours is as long as it is written.
    let alone = Stain::new(vec![node(Kind::Out, Occupant::None, &[None])]).expect("OUT alone");
    assert_eq!(alone.nodes().len(), 1);
    let direct =
        Stain::new(graph(Occupant::Field("d_min".into()), SHOW_INPUT)).expect("no combiner");
    assert_eq!(direct.nodes().len(), 3);
    let long = Stain::new(chain(20)).expect("twenty recolours");
    assert_eq!(long.nodes().len(), 23);
    assert!(long.problems().is_empty(), "{:?}", long.problems());
}

negative_control!(
    graph_the_assemblers_graph_is_checked_at_construction,
    "a graph of OUT alone is a stain",
    expected = "should be refused",
    check_stain_refused(&[(vec![node(Kind::Out, Occupant::None, &[None])], "one out")])
);

/// Each graph's problems are `want`, each `(node, port, the type the port takes, the type that arrived)`.
fn check_problems(g: &[Node], want: &[(usize, usize, PortType, PortType)]) {
    let got: Vec<_> = stain(g)
        .problems()
        .iter()
        .map(|p| (p.node, p.port, p.wants, p.got))
        .collect();
    assert_eq!(got, want, "the graph's problems");
}

/// The wire into port `port` of node `node` of `g` is a problem, and `g` assembles to what it does with that wire cut.
fn check_reads_unwired(g: &[Node], node: usize, port: usize) {
    let s = stain(g);
    assert!(
        s.problems()
            .iter()
            .any(|p| p.node == node && p.port == port),
        "the wire into port {port} of node {node} is not a problem"
    );
    let mut cut = g.to_vec();
    cut[node].inputs[port] = None;
    assert!(
        assembled(g, Tier::FULL) == assembled(&cut, Tier::FULL),
        "the mistyped wire into port {port} of node {node} does not read as unwired"
    );
}

/// A mistyped wire is no refusal: it is a problem on the node it enters. A value into a colour port is no problem, it
/// reads as grey.
#[test]
fn graph_a_mistyped_wire_is_a_problem() {
    use PortType::{Field, Vec3, F32};
    check_problems(&field_to_out(), &[(1, 0, Vec3, Field)]);
    check_problems(&field_to_recolour().0, &[(2, 0, Vec3, Field)]);
    check_problems(&colour_to_field(), &[(2, 1, Field, Vec3)]);
    // A colour into a value-taking maths node.
    let math = "fn math(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";
    let colour_to_math = vec![
        wired(Kind::Source, Occupant::Field("d_min".into()), &[]),
        wired(Kind::Map, custom(SHOW_INPUT), &[Some(0)]),
        node(Kind::Math, custom(math), &[Some(1)]),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ];
    check_problems(&colour_to_math, &[(2, 0, F32, Vec3)]);
    // A value into a colour port is no problem.
    check_problems(&value_to_out(), &[]);
}

negative_control!(
    graph_a_mistyped_wire_is_a_problem,
    "a field into OUT is claimed to be well-typed",
    expected = "the graph's problems",
    check_problems(&field_to_out(), &[])
);

fn field_to_out() -> Vec<Node> {
    vec![
        wired(Kind::Source, Occupant::Field("d_min".into()), &[]),
        node(Kind::Out, Occupant::None, &[Some(0)]),
    ]
}

/// A field into a recolour's colour port, and the recolour's position.
fn field_to_recolour() -> (Vec<Node>, usize) {
    let mut g = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    let p = add_recolour(&mut g, custom(PASS_RECOLOUR));
    g[p].inputs[0] = Some(0);
    (g, p)
}

/// A colour into a recolour's field port (position 2).
fn colour_to_field() -> Vec<Node> {
    let mut g = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    let p = add_recolour(&mut g, custom(PASS_RECOLOUR));
    g[p].inputs[1] = Some(1);
    g
}

fn value_to_out() -> Vec<Node> {
    vec![
        wired(Kind::Source, Occupant::Field("d_min".into()), &[]),
        wired(Kind::Map, custom(VALUE), &[Some(0)]),
        node(Kind::Out, Occupant::None, &[Some(1)]),
    ]
}

/// The mistyped wire reads as unwired: the graph assembles to what it does with the wire cut, whatever reads only
/// that wire is the identity, and what also has another input is applied to it.
#[test]
fn graph_a_mistyped_wire_reads_as_unwired() {
    check_reads_unwired(&field_to_out(), 1, 0);
    let (g, p) = field_to_recolour();
    check_reads_unwired(&g, p, 0);
    let source = assembled(&g, Tier::FULL);
    assert!(
        source.contains("let out = ramp_grey(0.6);"),
        "a recolour whose colour is a mistyped wire is applied"
    );
    let g = colour_to_field();
    check_reads_unwired(&g, 2, 1);
    assert!(
        shade_calls(&assembled(&g, Tier::FULL)).contains(&"n2_recolour".to_owned()),
        "a recolour with a mistyped field wire is not applied"
    );
    assert!(
        assembled(&value_to_out(), Tier::FULL).contains("let out = vec3<f32>(v1);"),
        "a value into OUT is not a grey"
    );
}

negative_control!(
    graph_a_mistyped_wire_reads_as_unwired,
    "a well-typed wire into OUT is a problem",
    expected = "is not a problem",
    check_reads_unwired(&graph(Occupant::Field("d_min".into()), SHOW_INPUT), 2, 0)
);

/// The value of the full graph: its input.
const VALUE: &str = "fn value(ctx: Ctx) -> f32 { handles_validity(); return ctx.inputs[0].x; }";
/// The full graph's combiner: the colour times the value, a value being a grey.
const COMBINE: &str =
    "fn combine(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz * ctx.inputs[1].xyz; }";
const RECOLOUR_1: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 0.5; }";
const RECOLOUR_2: &str = "fn recolour(ctx: Ctx, rgb: vec3f) -> vec3f { return 1.0 - rgb; }";

/// A graph with a node of every kind but a constant: a source (0) into a colour (1) and a value (2), a combiner (3)
/// reading both, two recolours (4, 5) and OUT (6); the positions of the source, colour, value, combiner and recolours.
fn full_graph() -> (Vec<Node>, [usize; 6]) {
    let g = vec![
        wired(Kind::Source, Occupant::Field("ftle".into()), &[]),
        wired(Kind::Map, custom(SHOW_INPUT), &[Some(0)]),
        wired(Kind::Map, custom(VALUE), &[Some(0)]),
        node(Kind::Combiner, custom(COMBINE), &[Some(1), Some(2)]),
        wired(Kind::Map, custom(RECOLOUR_1), &[Some(3)]),
        wired(Kind::Map, custom(RECOLOUR_2), &[Some(4)]),
        node(Kind::Out, Occupant::None, &[Some(5)]),
    ];
    (g, [0, 1, 2, 3, 4, 5])
}
/// A browser's WGSL compiler folds a constant expression while it compiles and refuses one that is not a finite
/// f32 ("value nan cannot be represented as 'f32'"), so the stain's pipeline is invalid and its field is never drawn.
/// naga keeps a bitcast unfolded, so this folds the one way a source makes a NaN: a bitcast to f32 of a u32 constant.
///
/// Pass criterion, written before the run: the assembled full-fill stain holds no bitcast to f32 of a u32 constant whose
/// bits are not a finite f32; the control (the NaN written as a bitcast of its constant) holds at least one.
fn check_no_constant_nan(source: &str) {
    use naga::{Expression, Literal, ScalarKind};
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    // The u32 an expression of `arena` is, where it is a literal or a constant that is one.
    let bits = |arena: &naga::Arena<Expression>, mut at: naga::Handle<Expression>| {
        let mut global = false;
        loop {
            let expression = if global {
                &module.global_expressions[at]
            } else {
                &arena[at]
            };
            match expression {
                Expression::Literal(Literal::U32(b)) => return Some(*b),
                Expression::Constant(c) => {
                    at = module.constants[*c].init;
                    global = true;
                }
                _ => return None,
            }
        }
    };
    let count = |arena: &naga::Arena<Expression>| {
        arena
            .iter()
            .filter(|(_, e)| {
                matches!(e, Expression::As { expr, kind: ScalarKind::Float, convert: None }
                    if bits(arena, *expr).is_some_and(|b| !f32::from_bits(b).is_finite()))
            })
            .count()
    };
    let folded = module
        .functions
        .iter()
        .map(|(_, f)| count(&f.expressions))
        .chain(
            module
                .entry_points
                .iter()
                .map(|e| count(&e.function.expressions)),
        )
        .chain([count(&module.global_expressions)])
        .sum::<usize>();
    assert!(
        folded == 0,
        "the assembled stain folds to a non-finite constant {folded} times"
    );
}

#[test]
fn assembled_stain_holds_no_constant_nan() {
    check_no_constant_nan(&assembled(&full_graph().0, Tier::FULL));
}

negative_control!(
    assembled_stain_holds_no_constant_nan,
    "the canonical NaN as a bitcast of its constant folds to a NaN",
    expected = "folds to a non-finite constant",
    check_no_constant_nan(&assembled(&full_graph().0, Tier::FULL).replace(
        "bitcast<f32>(canonical_nan_bits)",
        "bitcast<f32>(CANONICAL_QNAN_BITS)"
    ))
);

/// `shade()`'s calls, in the order they are made: each node function's name.
fn shade_calls(source: &str) -> Vec<String> {
    let body = source
        .split("fn shade(ctx: Ctx)")
        .nth(1)
        .and_then(|s| s.split("\n}\n").next())
        .expect("shade()");
    let mut out = Vec::new();
    for line in body.lines() {
        for slot in ["_source(", "_colour(", "_value(", "_combine(", "_recolour("] {
            if let Some(at) = line.find(slot) {
                let start = line[..at]
                    .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .map_or(0, |k| k + 1);
                out.push(line[start..at + slot.len() - 1].to_owned());
            }
        }
    }
    out
}

/// `shade()` calls the live nodes in order, each after the nodes that feed it.
fn check_shade_order(g: &[Node], want: &[&str]) {
    let got = shade_calls(&assembled(g, Tier::FULL));
    assert_eq!(got, want, "shade() is not in graph order");
}

#[test]
fn graph_shade_follows_the_wires() {
    // Canonical positions: the source 0, the colour 1, the value 2, the combiner 3, the recolours 4 and 5, OUT 6.
    check_shade_order(
        &full_graph().0,
        &[
            "n0_source",
            "n1_colour",
            "n2_value",
            "n3_combine",
            "n4_recolour",
            "n5_recolour",
        ],
    );
    // The order is the wires', not the order the nodes were written in: a colour recoloured before the combiner, the
    // value's source written first.
    let g = vec![
        wired(Kind::Source, Occupant::Field("S".into()), &[]),
        wired(Kind::Source, Occupant::Field("ftle".into()), &[]),
        wired(Kind::Map, custom(VALUE), &[Some(0)]),
        wired(Kind::Map, custom(SHOW_INPUT), &[Some(1)]),
        wired(Kind::Map, custom(RECOLOUR_1), &[Some(3)]),
        node(Kind::Combiner, custom(COMBINE), &[Some(4), Some(2)]),
        node(Kind::Out, Occupant::None, &[Some(5)]),
    ];
    check_shade_order(
        &g,
        &[
            "n0_source",
            "n1_colour",
            "n2_recolour",
            "n3_source",
            "n4_value",
            "n5_combine",
        ],
    );
}

negative_control!(
    graph_shade_follows_the_wires,
    "the recolours in the other order are not the graph's order",
    expected = "not in graph order",
    check_shade_order(
        &full_graph().0,
        &[
            "n0_source",
            "n1_colour",
            "n2_value",
            "n3_combine",
            "n5_recolour",
            "n4_recolour"
        ],
    )
);

// ── Identity (render_gui_spec §13; colour_composition §4.1) ───────────────────────────────────────────────────────

/// Each graph's `shade()` contains its `want`.
fn check_identity(cases: &[(Vec<Node>, &str)]) {
    for (g, want) in cases {
        let source = assembled(g, Tier::FULL);
        let body = source.split("fn shade(ctx: Ctx)").nth(1).expect("shade()");
        assert!(
            body.contains(want),
            "shade() does not give `{want}`:\n{body}"
        );
    }
}

fn identity_cases() -> Vec<(Vec<Node>, &'static str)> {
    let (both, [s, c, v, _, p1, _]) = full_graph();
    let mut colour_none = both.clone();
    set_occupant(&mut colour_none, c, Occupant::None);
    let mut value_none = both.clone();
    value_none[v].inputs[0] = None;
    let mut neither = colour_none.clone();
    neither[v].inputs[0] = None;
    let mut source_none = both.clone();
    set_occupant(&mut source_none, s, Occupant::None);
    // A recolour with no occupant is the identity, and what reads only it reads nothing; a reroute in its place
    // passes its input on.
    let mut recolour_none = both.clone();
    set_occupant(&mut recolour_none, p1, Occupant::None);
    let mut rerouted = both.clone();
    rerouted[p1] = node(Kind::Reroute, Occupant::None, &[Some(3)]);
    vec![
        (
            both,
            "c3.inputs[1] = vec4<f32>(v2, v2, v2, 0.0);\n    c3.input_count = 2u;\n    let v3 = n3_combine(c3);",
        ),
        (
            colour_none,
            "c2.inputs[0] = vec4<f32>(v1, v1, v1, 0.0);\n    c2.input_count = 1u;\n    let v2 = n2_combine(c2);",
        ),
        (
            value_none,
            "c2.inputs[0] = vec4<f32>(v1, 0.0);\n    c2.input_count = 1u;\n    let v2 = n2_combine(c2);",
        ),
        (neither, "let out = ramp_grey(0.6);"),
        (source_none, "let out = ramp_grey(0.6);"),
        (recolour_none, "let out = ramp_grey(0.6);"),
        (rerouted, "let v4 = n4_recolour(c4, v3);"),
    ]
}

#[test]
fn graph_absent_nodes_are_the_identity() {
    check_identity(&identity_cases());
}

negative_control!(
    graph_absent_nodes_are_the_identity,
    "a graph with every node is not the flat grey",
    expected = "does not give",
    check_identity(&[(full_graph().0, "let out = ramp_grey(0.6);")])
);

/// A stain of a source, a colour, one recolour of `occupant` whose colour input is `colour` and OUT: `shade()` calls
/// `want`.
fn check_recolour(occupant: Occupant, colour: Option<usize>, want: &[&str]) {
    let mut g = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    let p = add_recolour(&mut g, occupant);
    g[p].inputs[0] = colour;
    let source = assembled(&g, Tier::FULL);
    assert_eq!(shade_calls(&source), want, "the recolour's calls");
}

/// A recolour whose colour input is absent is the identity: it is not applied, and OUT reads nothing. Nor is one with
/// no occupant, wired.
#[test]
fn graph_a_recolour_with_no_colour_input_is_the_identity() {
    check_recolour(
        custom(PASS_RECOLOUR),
        Some(1),
        &["n0_source", "n1_colour", "n2_recolour"],
    );
    check_recolour(custom(PASS_RECOLOUR), None, &[]);
    check_recolour(Occupant::None, Some(1), &[]);
}

negative_control!(
    graph_a_recolour_with_no_colour_input_is_the_identity,
    "a recolour with no colour is applied",
    expected = "the recolour's calls",
    check_recolour(custom(PASS_RECOLOUR), None, &["n2_recolour"])
);

// ── One compile path ─────────────────────────────────────────────────────────────────────────────

/// `a` and `b` assemble to the same WGSL but for the node comments, which name the occupant.
fn check_same_source(a: &[Node], b: &[Node]) {
    let strip = |s: String| {
        s.lines()
            .filter(|l| !l.starts_with("// Node "))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        strip(assembled(a, Tier::FULL)) == strip(assembled(b, Tier::FULL)),
        "the built-in and the custom assemble differently"
    );
}

/// A source into a colour into a combiner of `occupant`, into OUT.
fn through(combiner: Occupant) -> Vec<Node> {
    let mut g = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    g.pop();
    g.push(node(Kind::Combiner, combiner, &[Some(1)]));
    g.push(node(Kind::Out, Occupant::None, &[Some(2)]));
    g
}

#[test]
fn one_path_a_builtin_is_assembled_as_a_custom_of_its_text() {
    let built_in = through(pass_through());
    let text = render::registry::named(Kind::Combiner, "pass_through")
        .map(|e| e.source.as_str())
        .expect("the built-in");
    let as_custom = through(custom(text));
    check_same_source(&built_in, &as_custom);
    let source = assembled(&built_in, Tier::FULL);
    assert!(source.contains("// Node 2: combiner, built-in `pass_through`."));
    assert!(source.contains("// Node 1: map, custom."));
    assert!(source.contains("// Node 0: source, the built-in source of `d_min`."));
}

negative_control!(
    one_path_a_builtin_is_assembled_as_a_custom_of_its_text,
    "a custom of other text assembles differently",
    expected = "assemble differently",
    check_same_source(
        &through(pass_through()),
        &through(custom(
            "fn combine(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz * 2.0; }"
        ))
    )
);

// ── The read side at every tier ──────────────────────────────────────────────────────────────────

/// The custom colour of `ftle`, `ensemble_spread` and the whole word, by plain member access.
const READS_ANY_TIER: &str = r"
// Reads three fields at any tier, by plain member access (lowering Part 3a).
fn colour(ctx: Ctx) -> vec3<f32> { handles_validity();
    let w = ctx.sample.word;
    return vec3<f32>(ctx.sample.ftle, ctx.sample.ensemble_spread, bitcast<f32>(w.x ^ w.y ^ w.z ^ w.w));
}
";

/// The stored variant `tier` binds: each WGSL member and its byte range, by the ledger's layout.
fn layout(tier: Tier) -> Vec<(String, u32, u32)> {
    let name = if tier.has_ftle {
        "SimStateFTLE"
    } else {
        "SimStateBase"
    };
    let s = ledger::payload::structs()
        .into_iter()
        .find(|s| s.name == name)
        .expect("the stored variant");
    let (offsets, size) = rust::offsets(&s);
    let wgsl_names = wgsl::members(&s);
    let mut out = Vec::new();
    for (k, (m, &at)) in s.members.iter().zip(&offsets).enumerate() {
        let end = offsets.get(k + 1).copied().unwrap_or(size);
        let name = wgsl_names
            .iter()
            .find(|w| w.stores.contains(&m.name))
            .map_or_else(|| m.name.to_owned(), |w| w.name.clone());
        out.push((name, at, end));
    }
    out
}

/// One stored sample at `tier`: `S = 2`, `t_end_step = 1000` (8 landings, 4 renormalisations), state escape, and a
/// shadow `delta_0` from the state, so `ftle = (S + ln(δ/δ₀))/(n·τ) = 2/(1000 · 0.001)` (payload §5).
fn stored(tier: Tier) -> Vec<u32> {
    let l = layout(tier);
    let size = l.last().map_or(0, |m| m.2) as usize / 4;
    let mut words = vec![0u32; size];
    let at = |m: &str| {
        l.iter()
            .find(|x| x.0 == m)
            .map(|x| x.1 as usize / 4)
            .expect(m)
    };
    words[at("S")] = 2.0f32.to_bits();
    words[at("times")] = 1000;
    if tier.has_ftle {
        words[at("r_sh")] = 1e-6f32.to_bits();
    }
    words
}

/// The word of sample 0.
const WORD: [u32; 4] = [1, 2, 4, 0x0800_0000];

/// What the custom colour reads at `tier` with `e` copies: `ftle` (2 within f32 rounding, or the canonical NaN without
/// the FTLE tier), `ensemble_spread` (0.25, or the NaN at E = 0) and the word's xor (`FGW_UNBOUND`'s without the word).
fn check_reads(tier: Tier, e: u32, got: [u32; 4]) {
    let ftle = f32::from_bits(got[0]);
    if tier.has_ftle {
        assert!(
            (ftle - 2.0).abs() < 1e-5,
            "{tier:?}, E = {e}: ftle reads {ftle}, not 2"
        );
    } else {
        assert_eq!(
            got[0], QNAN,
            "{tier:?}: a tier-absent ftle does not read the canonical NaN"
        );
    }
    let spread = if e >= 1 { 0.25f32.to_bits() } else { QNAN };
    assert_eq!(
        got[1], spread,
        "{tier:?}, E = {e}: ensemble_spread reads {:#x}",
        got[1]
    );
    let word = if tier.has_word {
        WORD
    } else {
        [0, 0, 0, 0xfe00_0000]
    };
    assert_eq!(
        got[2],
        word.iter().fold(0, |a, w| a ^ w),
        "{tier:?}: the word reads {:#x}",
        got[2]
    );
}

/// The custom colour `colour`, assembled and drawn at every tier with E = 0 and E = 1; each pixel checked.
fn check_any_tier(h: &GpuHarness, colour: &str) {
    let g = graph(Occupant::Field("ftle".into()), colour);
    for tier in Tier::ALL {
        let source = assembled(&g, tier) + ENTRY;
        let group1: &[BindingKind] = if tier.has_word {
            &[BindingKind::Storage, BindingKind::Storage]
        } else {
            &[BindingKind::Storage]
        };
        let kernel = h
            .fragment(&source, "t_stain", &[&[BindingKind::Uniform], group1], 1, 1)
            .unwrap_or_else(|e| panic!("{tier:?}: {e}"));
        let state = stored(tier);
        for e in [0, 1] {
            let uniforms = prelude::uniform_words(e);
            let g0: &[&[u32]] = &[&uniforms];
            let g1: Vec<&[u32]> = if tier.has_word {
                vec![&state, &WORD]
            } else {
                vec![&state]
            };
            let pixels = kernel
                .draw(&[g0, &g1])
                .unwrap_or_else(|err| panic!("{tier:?}: {err}"));
            check_reads(tier, e, pixels[0]);
        }
    }
}

#[test]
fn custom_reads_any_tier() {
    check_any_tier(&GpuHarness::new().expect("a GPU device"), READS_ANY_TIER);
}

negative_control!(
    custom_reads_any_tier,
    "a colour reading 0.25 for `ensemble_spread` reads it at E = 0, where the field is the absence NaN",
    expected = "ensemble_spread reads",
    check_any_tier(
        &GpuHarness::new().expect("a GPU device"),
        &READS_ANY_TIER.replace("ctx.sample.ensemble_spread", "0.25"),
    )
);

// ── `ftle` without the FTLE tier (lowering Part 3a) ─────────────────────────────────────────────────────────

/// A colour that returns `ftle` and `ftle_valid` (1 or 0) as the assembled read side fills them.
const READS_FTLE_VALIDITY: &str = r"
fn colour(ctx: Ctx) -> vec3<f32> { handles_validity();
    return vec3<f32>(ctx.sample.ftle, select(0.0, 1.0, ctx.sample.ftle_valid), 0.0);
}
";

/// The colour above, assembled at every tier (its source edited by `edit`) and drawn over [`stored`]'s sample, every
/// other clause of `ftle_valid` true: at the FTLE tier `ftle_valid` is true and `ftle` 2; without the tier
/// `ftle_valid` is false and `ftle` the canonical quiet NaN's bits.
fn check_ftle_validity(h: &GpuHarness, edit: fn(String) -> String) {
    let g = graph(Occupant::Field("ftle".into()), READS_FTLE_VALIDITY);
    for tier in Tier::ALL {
        let source = edit(assembled(&g, tier)) + ENTRY;
        let group1: &[BindingKind] = if tier.has_word {
            &[BindingKind::Storage, BindingKind::Storage]
        } else {
            &[BindingKind::Storage]
        };
        let kernel = h
            .fragment(&source, "t_stain", &[&[BindingKind::Uniform], group1], 1, 1)
            .unwrap_or_else(|e| panic!("{tier:?}: {e}"));
        let state = stored(tier);
        let uniforms = prelude::uniform_words(1);
        let g0: &[&[u32]] = &[&uniforms];
        let g1: Vec<&[u32]> = if tier.has_word {
            vec![&state, &WORD]
        } else {
            vec![&state]
        };
        let got = kernel
            .draw(&[g0, &g1])
            .unwrap_or_else(|err| panic!("{tier:?}: {err}"))[0];
        if tier.has_ftle {
            let ftle = f32::from_bits(got[0]);
            assert!(
                got[1] == 1.0f32.to_bits() && (ftle - 2.0).abs() < 1e-5,
                "{tier:?}: a valid sample reads ftle_valid {:#x} and ftle {ftle}",
                got[1]
            );
        } else {
            assert_eq!(
                got[1],
                0.0f32.to_bits(),
                "{tier:?}: ftle_valid is true without FTLE"
            );
            assert_eq!(
                got[0], QNAN,
                "{tier:?}: ftle reads {:#010x} without FTLE, not the canonical quiet NaN",
                got[0]
            );
        }
    }
}

#[test]
fn custom_reads_ftle_invalid_and_nan_without_the_tier() {
    check_ftle_validity(&GpuHarness::new().expect("a GPU device"), |s| s);
}

negative_control!(
    custom_reads_ftle_invalid_and_nan_without_the_tier,
    "a read side that fills ftle_valid true without the FTLE tier",
    expected = "ftle_valid is true without FTLE",
    check_ftle_validity(&GpuHarness::new().expect("a GPU device"), |s| s
        .replace("out.ftle_valid = false;", "out.ftle_valid = true;"))
);

// ── The field set ─────────────────────────────────────────────────────────────────────────────────────────

/// A source of the word's length, which reads `.w` alone.
fn length_source() -> Occupant {
    custom(
        "fn source(ctx: Ctx) -> Field { return Field(f32(fgw_length_raw(ctx.sample.word)), 0.0, 0.0, 0.0); }",
    )
}

/// A source passing the word to `fgw_length_raw`, which reads `.w`, in a block, both arms of an `if`, a loop and a
/// switch: each call is followed into, wherever it is.
const NESTED_LENGTHS: &str = r"
fn source(ctx: Ctx) -> Field {
    var n = 0.0;
    { n += f32(fgw_length_raw(ctx.sample.word)); }
    if n > 0.0 { n += f32(fgw_length_raw(ctx.sample.word)); } else { n -= f32(fgw_length_raw(ctx.sample.word)); }
    loop { n += f32(fgw_length_raw(ctx.sample.word)); break; }
    switch 0 { default { n += f32(fgw_length_raw(ctx.sample.word)); } }
    return Field(n, 0.0, 0.0, 0.0);
}
";

/// A source reading the word's `.x` and the whole word besides: the whole word.
const WORD_AND_WHOLE: &str = r"
fn source(ctx: Ctx) -> Field {
    let w = ctx.sample.word;
    return Field(f32(w.x), bitcast<vec4<f32>>(w).y, 0.0, 0.0);
}
";

/// A source reading `d_min` of a copy of the sample, through a pointer.
const SAMPLE_COPIED: &str = r"
fn source(ctx: Ctx) -> Field {
    var s = ctx.sample;
    return Field(s.d_min, 0.0, 0.0, 0.0);
}
";

/// Each stain's field set, by its IR, is `want`: the live nodes' reads only.
fn check_field_sets(cases: &[(Vec<Node>, &[&str])]) {
    for (g, want) in cases {
        let got = assemble::field_set(&stain(g), Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(got, *want, "the stain's field set");
    }
}

fn field_set_cases() -> Vec<(Vec<Node>, &'static [&'static str])> {
    let d_min = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    let length = graph(length_source(), SHOW_INPUT);
    // A source nothing live reads, into a colour nothing reads.
    let mut dead = d_min.clone();
    let s = dead.len();
    dead.push(wired(Kind::Source, Occupant::Field("S".into()), &[]));
    dead.push(wired(Kind::Map, custom(SHOW_INPUT), &[Some(s)]));
    let reads_three = graph(Occupant::Field("ftle".into()), READS_ANY_TIER);
    let source = |text: &str| graph(custom(text), SHOW_INPUT);
    vec![
        (d_min, &["d_min"]),
        (length, &["word.w"]),
        (dead, &["d_min"]),
        (reads_three, &["ensemble_spread", "ftle", "word"]),
        (source(NESTED_LENGTHS), &["word.w"]),
        (source(WORD_AND_WHOLE), &["word"]),
        (source(SAMPLE_COPIED), &["d_min"]),
    ]
}

#[test]
fn assemble_field_set_is_the_stains_reads() {
    check_field_sets(&field_set_cases());
}

negative_control!(
    assemble_field_set_is_the_stains_reads,
    "a stain reading `d_min` does not read `S`",
    expected = "the stain's field set",
    check_field_sets(&[(
        graph(Occupant::Field("d_min".into()), SHOW_INPUT),
        &["S", "d_min"]
    )])
);

/// `fields` for the stain reading `ftle` is refused, naming the field it misses, never assembled to read 0.
fn check_unfilled(fields: &[&str]) {
    let g = graph(Occupant::Field("ftle".into()), SHOW_INPUT);
    let got = assemble::assemble_reading(&stain(&g), Tier::FULL, fields);
    assert!(
        got.as_ref()
            .is_err_and(|e| *e == AssembleError::UnfilledField("ftle".into())),
        "not refused: {fields:?}"
    );
    assert!(got.is_err_and(|e| e.to_string().contains("would leave it reading 0")));
}

#[test]
fn assemble_field_set_a_stain_missing_a_field_it_reads_is_refused() {
    check_unfilled(&["d_min"]);
    check_unfilled(&[]);
    check_unfilled(&["word"]);
    check_unfilled(&["word.x", "word.y", "word.z", "word.w"]);
}

negative_control!(
    assemble_field_set_a_stain_missing_a_field_it_reads_is_refused,
    "the field set holding `ftle` is not refused",
    expected = "not refused",
    check_unfilled(&["ftle", "d_min"])
);

/// The word asked for by its four components covers the word, the word covers each component, and the fragment
/// records the fields it fills, each once.
#[test]
fn assemble_field_set_the_word_and_its_components_cover_each_other() {
    let whole = graph(Occupant::Field("ftle".into()), READS_ANY_TIER);
    let parts = [
        "word.w",
        "ftle",
        "ensemble_spread",
        "word.x",
        "word.y",
        "word.z",
        "ftle",
    ];
    let f = assemble::assemble_reading(&stain(&whole), Tier::FULL, &parts)
        .expect("four components are the word");
    assert_eq!(
        f.fields,
        [
            "ensemble_spread",
            "ftle",
            "word.w",
            "word.x",
            "word.y",
            "word.z"
        ],
        "the fields filled"
    );
    let length = graph(length_source(), SHOW_INPUT);
    assemble::assemble_reading(&stain(&length), Tier::FULL, &["word"])
        .expect("the word holds `.w`");
}

negative_control!(
    assemble_field_set_the_word_and_its_components_cover_each_other,
    "three components are not the word",
    expected = "UnfilledField",
    {
        let whole = graph(Occupant::Field("ftle".into()), READS_ANY_TIER);
        let parts = ["ftle", "ensemble_spread", "word.x", "word.y", "word.z"];
        assemble::assemble_reading(&stain(&whole), Tier::FULL, &parts).unwrap();
    }
);

// ── The loads, from the compiled output (per_member_loads.rs's method) ────────────────────────────────────

/// The stored words a compiled stain loads: each `simstate_buffer` member by its WGSL name (`(whole)` for a load of
/// the whole stored struct), and each `word_buffer` component.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Loads {
    state: BTreeSet<String>,
    word: BTreeSet<String>,
    excerpt: Vec<String>,
}

const WHOLE: &str = "(whole)";

/// The index just past the bracket that closes the one opening at `open` in `s`.
fn past_bracket(s: &str, open: usize) -> usize {
    let mut depth = 0;
    for (k, ch) in s[open..].char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return open + k + 1;
                }
            }
            _ => {}
        }
    }
    panic!("unclosed bracket in {s}");
}

fn ident(s: &str) -> &str {
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    &s[..end]
}

/// A member's WGSL name from naga's MSL one: naga's namer appends `_` to a name that ends in a digit.
fn unsuffixed(name: &str) -> &str {
    match name.strip_suffix('_') {
        Some(base) if base.ends_with(|c: char| c.is_ascii_digit()) => base,
        _ => name,
    }
}

fn msl(module: &Module, info: &ModuleInfo) -> String {
    use naga::proc::{BoundsCheckPolicies, BoundsCheckPolicy};
    let options = naga::back::msl::Options {
        // MSL 3.2 and wgpu's checked bounds, as the compute entry point uses (`engine::compute`).
        lang_version: (3, 2),
        bounds_check_policies: BoundsCheckPolicies {
            index: BoundsCheckPolicy::Restrict,
            buffer: BoundsCheckPolicy::Restrict,
            image_load: BoundsCheckPolicy::Restrict,
            binding_array: BoundsCheckPolicy::Unchecked,
        },
        ..Default::default()
    };
    naga::back::msl::write_string(module, info, &options, &Default::default())
        .unwrap_or_else(|e| panic!("MSL: {e}"))
        .0
}

/// The loads in naga's MSL: `simstate_buffer[…].<member>`, or `simstate_buffer[…]` alone for the whole struct;
/// `word_buffer[…]` for the whole word, `.x` … `.w` after it for one component.
fn msl_loads(source: &str) -> Loads {
    let mut out = Loads::default();
    for line in source.lines() {
        let mut hit = false;
        for (buffer, word) in [("simstate_buffer[", false), ("word_buffer[", true)] {
            let mut from = 0;
            while let Some(at) = line[from..].find(buffer) {
                let past = past_bracket(line, from + at + buffer.len() - 1);
                let member = line[past..].strip_prefix('.').map(ident);
                hit = true;
                match (word, member) {
                    (false, Some(m)) => out.state.insert(unsuffixed(m).to_owned()),
                    (false, None) => out.state.insert(WHOLE.to_owned()),
                    (true, Some(c)) => out.word.insert(c.to_owned()),
                    (true, None) => {
                        out.word
                            .extend(read::WORD_COMPONENTS.iter().map(|c| (*c).to_owned()));
                        true
                    }
                };
                from = past;
            }
        }
        if hit {
            out.excerpt.push(line.trim().to_owned());
        }
    }
    out
}

fn hlsl(module: &Module, info: &ModuleInfo) -> String {
    let mut out = String::new();
    naga::back::hlsl::Writer::new(&mut out, &Default::default(), &Default::default())
        .write(module, info, None)
        .unwrap_or_else(|e| panic!("HLSL: {e}"));
    out
}

/// The loads in naga's HLSL: each `<buffer>.Load<n>(<offset>+…)` of a `ByteAddressBuffer`, the state's offset mapped
/// to the member whose bytes hold it, the word's to the component at `offset / 4`, `n` words long.
fn hlsl_loads(source: &str, layout: &[(String, u32, u32)]) -> Loads {
    let mut out = Loads::default();
    for line in source.lines() {
        let mut hit = false;
        for (buffer, word) in [("simstate_buffer.Load", false), ("word_buffer.Load", true)] {
            let mut from = 0;
            while let Some(at) = line[from..].find(buffer) {
                let rest = &line[from + at + buffer.len()..];
                let width: u32 = rest[..1].parse().unwrap_or(1);
                let args = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                let args = args.strip_prefix('(').unwrap_or(args);
                let digits = ident(args);
                let offset: u32 = if args[digits.len()..].starts_with('+') {
                    digits.parse().unwrap_or(0)
                } else {
                    0
                };
                hit = true;
                if word {
                    for k in 0..width {
                        let c = ((offset / 4 + k) % 4) as usize;
                        out.word.insert(read::WORD_COMPONENTS[c].to_owned());
                    }
                } else {
                    let member = layout
                        .iter()
                        .find(|(_, a, b)| (*a..*b).contains(&offset))
                        .map_or_else(|| format!("(offset {offset})"), |(m, ..)| m.clone());
                    out.state.insert(member);
                }
                from += at + buffer.len();
            }
        }
        if hit {
            out.excerpt.push(line.trim().to_owned());
        }
    }
    out
}

fn spirv(module: &Module, info: &ModuleInfo) -> Vec<u32> {
    // naga's default options emit the debug names (`OpName`) only under `debug_assertions`, and the loads below are
    // found through them (`simstate_buffer`, `word_buffer`), so the names are asked for at every profile: at the
    // release profile (CI's `ci-release`) the default SPIR-V has none, and no load is found.
    let mut options = naga::back::spv::Options::default();
    options.flags |= naga::back::spv::WriterFlags::DEBUG;
    naga::back::spv::write_vec(module, info, &options, None)
        .unwrap_or_else(|e| panic!("SPIR-V: {e}"))
}

/// The loads in naga's SPIR-V: each `OpLoad` whose pointer is an `OpAccessChain` (or a chain of them) rooted at the
/// variable `OpName`d `simstate_buffer` or `word_buffer`; after the wrapper's `0` and the sample index, the member
/// (state) or component (word), none for the whole element.
fn spirv_loads(words: &[u32], members: &[String]) -> Loads {
    use std::collections::HashMap;
    const OP_NAME: u32 = 5;
    const OP_CONSTANT: u32 = 43;
    const OP_LOAD: u32 = 61;
    const OP_ACCESS_CHAIN: u32 = 65;
    const OP_IN_BOUNDS_ACCESS_CHAIN: u32 = 66;
    let mut names = HashMap::new();
    let mut constants = HashMap::new();
    let mut chains: HashMap<u32, (u32, Vec<u32>)> = HashMap::new();
    let mut out = Loads::default();
    let mut at = 5;
    while at < words.len() {
        let (count, op) = ((words[at] >> 16) as usize, words[at] & 0xffff);
        let ins = &words[at..at + count.max(1)];
        match op {
            OP_NAME => {
                let bytes: Vec<u8> = ins[2..].iter().flat_map(|w| w.to_le_bytes()).collect();
                let name: String = bytes
                    .iter()
                    .take_while(|&&b| b != 0)
                    .map(|&b| b as char)
                    .collect();
                names.insert(ins[1], name);
            }
            OP_CONSTANT => {
                constants.insert(ins[2], ins[3]);
            }
            OP_ACCESS_CHAIN | OP_IN_BOUNDS_ACCESS_CHAIN => {
                let (root, mut idx) = chains.get(&ins[3]).cloned().unwrap_or((ins[3], Vec::new()));
                idx.extend_from_slice(&ins[4..]);
                chains.insert(ins[2], (root, idx));
            }
            OP_LOAD => {
                if let Some((root, idx)) = chains.get(&ins[3]) {
                    let element = idx
                        .get(2)
                        .and_then(|i| constants.get(i))
                        .map(|&v| v as usize);
                    match names.get(root).map_or("", String::as_str) {
                        "simstate_buffer" => {
                            let m = element.map_or(WHOLE.to_owned(), |k| members[k].clone());
                            out.excerpt
                                .push(format!("OpLoad (OpAccessChain %simstate_buffer 0 %i {m})"));
                            out.state.insert(m);
                        }
                        "word_buffer" => {
                            match element {
                                Some(c) => {
                                    out.word.insert(read::WORD_COMPONENTS[c].to_owned());
                                }
                                None => out
                                    .word
                                    .extend(read::WORD_COMPONENTS.iter().map(|c| (*c).to_owned())),
                            }
                            let c = element.map_or(WHOLE, |c| read::WORD_COMPONENTS[c]);
                            out.excerpt
                                .push(format!("OpLoad (OpAccessChain %word_buffer 0 %i {c})"));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        at += count.max(1);
    }
    out
}

/// One case: a stain reading one field through its source, the tier, and the state members and word components it
/// must load, no more.
struct LoadCase {
    source: Occupant,
    tier: Tier,
    state: &'static [&'static str],
    word: &'static [&'static str],
}

fn load_cases() -> Vec<LoadCase> {
    vec![
        LoadCase {
            source: Occupant::Field("d_min".into()),
            tier: Tier::FULL,
            state: &["packed_a"],
            word: &[],
        },
        LoadCase {
            source: Occupant::Field("diffusion".into()),
            tier: NO_FTLE,
            state: &["C_ty", "times"],
            word: &[],
        },
        LoadCase {
            source: Occupant::Field("ftle".into()),
            tier: Tier::FULL,
            state: &["r", "p", "r_sh", "p_sh", "S", "packed_a", "times"],
            word: &[],
        },
        LoadCase {
            source: Occupant::Field("ftle".into()),
            tier: NO_FTLE,
            state: &[],
            word: &[],
        },
        LoadCase {
            source: length_source(),
            tier: Tier::FULL,
            state: &[],
            word: &["w"],
        },
        LoadCase {
            source: length_source(),
            tier: NO_WORD,
            state: &[],
            word: &[],
        },
    ]
}

/// Each case's assembled stain loads exactly its words on every backend; with `every`, its read side fills every
/// field instead, as the checked-in read side does, for the control.
fn check_loads(cases: &[LoadCase], every: bool) {
    let l = ledger::payload::ledger();
    let entries = ledger::gen::validate(&l).expect("the ledger validates");
    let all: Vec<String> = read::members(&l.words, &entries)
        .into_iter()
        .map(|m| m.name)
        .collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    for c in cases {
        let g = graph(c.source.clone(), SHOW_INPUT);
        let s = stain(&g);
        let fragment = if every {
            assemble::assemble_reading(&s, c.tier, &all)
        } else {
            assemble::assemble(&s, c.tier)
        }
        .unwrap_or_else(|e| panic!("{e}"));
        let (module, info) = parse(&(fragment.source + ENTRY));
        let layout = layout(c.tier);
        let members: Vec<String> = layout.iter().map(|(m, ..)| m.clone()).collect();
        let want_state: BTreeSet<String> = c.state.iter().map(|s| (*s).to_owned()).collect();
        let want_word: BTreeSet<String> = c.word.iter().map(|s| (*s).to_owned()).collect();
        for (backend, loads) in [
            ("MSL", msl_loads(&msl(&module, &info))),
            ("HLSL", hlsl_loads(&hlsl(&module, &info), &layout)),
            ("SPIR-V", spirv_loads(&spirv(&module, &info), &members)),
        ] {
            println!("--- {:?}, {:?}, {backend}:", c.tier, c.source);
            for line in &loads.excerpt {
                println!("    {line}");
            }
            assert_eq!(
                (&loads.state, &loads.word),
                (&want_state, &want_word),
                "{backend} at {:?}: the stain reading {:?} loads other stored words than its field needs",
                c.tier,
                c.source
            );
        }
    }
}

#[test]
fn assemble_field_set_an_assembled_stain_loads_only_its_fields_words() {
    check_loads(&load_cases(), false);
}

negative_control!(
    assemble_field_set_an_assembled_stain_loads_only_its_fields_words,
    "the stain reading `d_min` through a read side filling every field loads every stored member",
    expected = "loads other stored words than its field needs",
    check_loads(&load_cases()[..1], true)
);

// ── The slot signatures ──────────────────────────────────────────────────────────────────────────

/// The stain a node of `kind` holding `text` is in: a source, the node, OUT; a combiner or a recolour has a colour
/// ahead of it.
fn slot_graph(kind: Kind, text: &str) -> Vec<Node> {
    let source = wired(Kind::Source, Occupant::Field("d_min".into()), &[]);
    let takes_colour = text.contains("fn recolour") || text.contains("fn measure");
    match kind {
        Kind::Combiner => vec![
            source,
            wired(Kind::Map, custom(SHOW_INPUT), &[Some(0)]),
            wired(kind, custom(text), &[Some(1)]),
            node(Kind::Out, Occupant::None, &[Some(2)]),
        ],
        _ if takes_colour => vec![
            source,
            wired(Kind::Map, custom(SHOW_INPUT), &[Some(0)]),
            wired(kind, custom(text), &[Some(1)]),
            node(Kind::Out, Occupant::None, &[Some(2)]),
        ],
        _ => vec![
            source,
            wired(kind, custom(text), &[Some(0)]),
            node(Kind::Out, Occupant::None, &[Some(1)]),
        ],
    }
}

/// Each occupant, in a stain, is refused with `want` in the message.
fn check_slots(cases: &[(Kind, &str, &str)]) {
    for &(kind, text, want) in cases {
        let got = Stain::new(slot_graph(kind, text))
            .and_then(|s| assemble::assemble(&s, Tier::FULL))
            .map_err(|e| e.to_string());
        assert!(
            got.as_ref().is_err_and(|e| e.contains(want)),
            "a {kind:?} `{text}` was not refused with `{want}`: {got:?}"
        );
    }
}

fn slot_cases() -> Vec<(Kind, &'static str, &'static str)> {
    vec![
        (
            Kind::Map,
            "fn colour(ctx: Ctx) -> f32 { return 1.0; }",
            "a `colour` is `fn(Ctx) -> vec3<f32>`",
        ),
        (
            Kind::Map,
            "fn colour(ctx: Ctx) -> vec4<f32> { return vec4<f32>(1.0); }",
            "a `colour` is `fn(Ctx) -> vec3<f32>`",
        ),
        (
            Kind::Map,
            "fn colour(ctx: Ctx) { }",
            "is `fn(Ctx) -> `; a `colour`",
        ),
        (
            Kind::Map,
            "fn value(ctx: Ctx) -> vec3<f32> { return vec3<f32>(1.0); }",
            "a `value` is `fn(Ctx) -> f32`",
        ),
        (
            Kind::Map,
            "fn value(c: vec3<f32>) -> f32 { return c.x; }",
            "is `fn(vec3<f32>) -> f32`; a `value` is `fn(Ctx) -> f32`",
        ),
        (
            Kind::Map,
            "fn value(ctx: Ctx, extra: f32) -> f32 { return extra; }",
            "a `value` is `fn(Ctx) -> f32`",
        ),
        (
            Kind::Map,
            "fn recolour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(1.0); }",
            "a `recolour` is `fn(Ctx, vec3<f32>) -> vec3<f32>`",
        ),
        (
            Kind::Map,
            "fn measure(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; }",
            "a `measure` is `fn(Ctx, vec3<f32>) -> f32`",
        ),
        (
            Kind::Combiner,
            "fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> { return rgb * b; }",
            "is `fn(vec3<f32>, f32) -> vec3<f32>`; a `combine` is `fn(Ctx) -> vec3<f32>`",
        ),
        (
            Kind::Map,
            "fn paint(ctx: Ctx) -> vec3<f32> { return vec3<f32>(1.0); }",
            "defines one of `fn colour`",
        ),
        (
            Kind::Map,
            "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(1.0); }\nfn value(ctx: Ctx) -> f32 { return 1.0; }",
            "defines one slot function",
        ),
        (Kind::Map, "fn colour", "is `fn() -> `"),
        (
            Kind::Map,
            "fn colour() -> vec3<f32> { return vec3<f32>(1.0); }",
            "is `fn() -> vec3<f32>`",
        ),
    ]
}

#[test]
fn slot_signature_colour_is_linear_rgb_and_value_a_scalar() {
    check_slots(&slot_cases());
    // The slot signatures assemble, `vec3f` and `vec4f` read as the types they name.
    assemble::assemble(&stain(&full_graph().0), Tier::FULL).expect("the slot signatures");
    let g = graph(
        custom("fn source(ctx: Ctx) -> vec4f { return vec4f(1.0); }"),
        "fn colour(ctx: Ctx) -> vec3f { return vec3f(ctx.inputs[0].x); }",
    );
    assemble::assemble(&stain(&g), Tier::FULL).expect("the predeclared aliases");
}

negative_control!(
    slot_signature_colour_is_linear_rgb_and_value_a_scalar,
    "a colour returning vec3<f32> is the slot's signature",
    expected = "was not refused",
    check_slots(&[(Kind::Map, SHOW_INPUT, "a `colour`")])
);

/// What a node may not write: a module-scope binding or `var`, an entry point, or a name of the stored buffers.
fn check_occupant_refused(cases: &[(&str, &str)]) {
    for &(text, want) in cases {
        let g = graph(
            Occupant::Field("d_min".into()),
            &format!("{SHOW_INPUT}\n{text}"),
        );
        // The stain refuses a text it cannot read (an unclosed comment) as it is made; the assembler refuses the rest.
        let got = Stain::new(g).and_then(|s| assemble::assemble(&s, Tier::FULL));
        assert!(
            got.as_ref().is_err_and(|e| e.to_string().contains(want)),
            "`{text}` was not refused with `{want}`: {got:?}"
        );
    }
}

fn occupant_cases() -> Vec<(&'static str, &'static str)> {
    vec![
        ("var<private> x: f32;", "module-scope `var`"),
        ("override k: f32 = 1.0;", "module-scope `override`"),
        (
            "@fragment fn e() -> @location(0) vec4<f32> { return vec4<f32>(); }",
            "`@fragment`",
        ),
        ("@vertex fn e() -> @builtin(position) vec4<f32> { return vec4<f32>(); }", "`@vertex`"),
        ("@compute @workgroup_size(1) fn e() { }", "`@compute`"),
        (
            "@group(3) @binding(0) var<storage, read> b: array<u32>;",
            "`@group`",
        ),
        (
            "fn peek() -> u32 { return simstate_buffer[0].packed_a; }",
            "does not name `simstate_buffer`",
        ),
        (
            "fn peek() -> vec4<u32> { return word_buffer[0]; }",
            "does not name `word_buffer`",
        ),
        (
            "fn peek() -> f32 { return sample_read(0u, 0.0, false, vec3<f32>(), ReadParams()).d_min; }",
            "does not name `sample_read`",
        ),
        ("/* never closed", "unclosed"),
        ("alias A = f32", "expected"),
        ("const N = 1", "expected"),
        ("fn", "with no name"),
        (
            "fn colour2(ctx: Ctx) -> vec3<f32> { return vec3<f32>(oops); }",
            "oops",
        ),
    ]
}

#[test]
fn slot_signature_a_node_writes_no_binding_entry_point_or_buffer_read() {
    check_occupant_refused(&occupant_cases());
}

negative_control!(
    slot_signature_a_node_writes_no_binding_entry_point_or_buffer_read,
    "a helper function is allowed",
    expected = "was not refused",
    check_occupant_refused(&[("fn helper() -> f32 { return 1.0; }", "refused")])
);

/// Each colour, its comments holding characters of more than one byte, assembles, never panics, with `want` in its
/// source as written (render_gui_spec §13: a defined fallback, never a crash).
fn check_unicode_comments(cases: &[(&str, &str)]) {
    for &(text, want) in cases {
        let g = graph(Occupant::Field("d_min".into()), text);
        let got = assemble::assemble(&stain(&g), Tier::FULL).map(|f| f.source);
        assert!(
            got.as_ref().is_ok_and(|s| s.contains(want)),
            "`{want}` is not in the source of `{text}`: {got:?}"
        );
    }
}

fn unicode_comment_cases() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "/* é */ fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }",
            "/* é */ fn n1_colour(",
        ),
        (
            "/* ü /* 色 */ ∂ */ fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }",
            "/* ü /* 色 */ ∂ */ fn n1_colour(",
        ),
        (
            "/*é*//*∂*/fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }",
            "/*é*//*∂*/fn n1_colour(",
        ),
        (
            "// é, 色\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); } // ∂",
            "// é, 色\nfn n1_colour(",
        ),
    ]
}

#[test]
fn slot_signature_a_comment_of_any_characters_assembles() {
    check_unicode_comments(&unicode_comment_cases());
    // An unclosed comment holding them is refused, not a panic.
    let g = graph(
        Occupant::Field("d_min".into()),
        &format!("{SHOW_INPUT}\n/* é /* 色 */"),
    );
    let got = Stain::new(g).and_then(|s| assemble::assemble(&s, Tier::FULL));
    assert!(
        got.as_ref()
            .is_err_and(|e| e.to_string().contains("unclosed")),
        "an unclosed comment: {got:?}"
    );
}

negative_control!(
    slot_signature_a_comment_of_any_characters_assembles,
    "a comment is kept as written, its characters unchanged",
    expected = "is not in the source",
    check_unicode_comments(&[(unicode_comment_cases()[0].0, "/* e */")])
);

/// A node's own names are prefixed — its functions, constants, structs and aliases — and its struct members,
/// swizzles, comments and numbers are not, so two nodes of one text coexist.
fn check_own_names(text: &str, want: &[&str]) {
    let mut g = graph(Occupant::Field("d_min".into()), text);
    add_recolour(
        &mut g,
        custom(&format!(
            "{OWN_NAMES_SUPPORT}\nfn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {{ return rgb * helper(Pair(1.0, K)); }}"
        )),
    );
    let source = assembled(&g, Tier::FULL);
    for name in want {
        assert!(source.contains(name), "`{name}` is not in the source");
    }
}

/// The names the colour and the recolour of the test both declare.
const OWN_NAMES_SUPPORT: &str = r"
// colour's helper: `helper`, `K`, `Pair` and `Scalar` are this node's. /* a /* nested */ comment */
const K: f32 = 0.25;
alias Scalar = f32;
struct Pair { colour: Scalar, k: f32 }
fn helper(p: Pair) -> f32 { return p.colour + p.k * K; }
";

const OWN_NAMES: &str = r"
// colour's helper: `helper`, `K`, `Pair` and `Scalar` are this node's. /* a /* nested */ comment */
const K: f32 = 0.25;
alias Scalar = f32;
struct Pair { colour: Scalar, k: f32 }
fn helper(p: Pair) -> f32 { return p.colour + p.k * K; }
fn colour(ctx: Ctx) -> vec3<f32> { handles_validity();
    let colour = Pair(ctx.inputs[0].x, 1e-2);
    return vec3<f32>(helper(colour), 0x1p-3, 1.5e+1).xyz;
}
";

#[test]
fn slot_signature_a_nodes_names_are_its_own() {
    check_own_names(
        OWN_NAMES,
        &[
            "n1_helper",
            "n1_K",
            "n1_Pair",
            "n1_Scalar",
            "n2_helper",
            "n2_K",
            "n2_Pair",
            "struct n1_Pair { colour: n1_Scalar, k: f32 }",
            "p.colour + p.k * n1_K",
            "// colour's helper: `helper`, `K`, `Pair` and `Scalar` are this node's. /* a /* nested */ comment */",
            "0x1p-3, 1.5e+1).xyz",
        ],
    );
}

negative_control!(
    slot_signature_a_nodes_names_are_its_own,
    "a name the text never declares is not prefixed",
    expected = "is not in the source",
    check_own_names(OWN_NAMES, &["n1_ctx"])
);

/// A colour whose names are its own, written to reach each case of the renaming: a nested block comment holding the
/// words a node may not write; names beginning `_` and named as attributes are; a local `var` and `const`; a local
/// shadowing the node's constant; a struct member of a node's name; hex, exponent and suffixed numbers.
const RENAMED: &str = r"/* a /* nested */ var x: f32; @group(0) fn K */
const _h: f32 = 0.5;
const group: f32 = 1.0;
const K: f32 = 0.25;
struct Pair { colour: f32, K: f32 }
fn colour(ctx: Ctx) -> vec3<f32> { handles_validity();
    var acc = 0x1e-K;
    const q: f32 = 2.0;
    let K: f32 = 1e5f;
    let p = Pair(_h, group);
    return vec3<f32>(acc + q * K + p.K, 1.5e-3, 0.0);
}
";

/// [`RENAMED`] as node 1 of a stain assembles to exactly this, one blank line before the next node's comment.
const RENAMED_AS_NODE_1: &str = r"/* a /* nested */ var x: f32; @group(0) fn K */
const n1__h: f32 = 0.5;
const n1_group: f32 = 1.0;
const n1_K: f32 = 0.25;
struct n1_Pair { colour: f32, K: f32 }
fn n1_colour(ctx: Ctx) -> vec3<f32> { handles_validity();
    var acc = 0x1e-n1_K;
    const q: f32 = 2.0;
    let n1_K: f32 = 1e5f;
    let p = n1_Pair(n1__h, n1_group);
    return vec3<f32>(acc + q * n1_K + p.K, 1.5e-3, 0.0);
}

// The generated walk";

/// The colour `text`, as node 1, assembles to `want`.
fn check_renamed(text: &str, want: &str) {
    let g = graph(Occupant::Field("d_min".into()), text);
    let source = assembled(&g, Tier::FULL);
    assert!(
        source.contains(want),
        "the node does not assemble to\n{want}\nin\n{source}"
    );
}

#[test]
fn slot_signature_a_nodes_text_is_renamed_exactly() {
    check_renamed(RENAMED, RENAMED_AS_NODE_1);
    // A text with no closing newline is given one.
    check_renamed(
        SHOW_INPUT,
        "vec3<f32>(ctx.inputs[0].x); }\n\n// The generated walk",
    );
}

negative_control!(
    slot_signature_a_nodes_text_is_renamed_exactly,
    "the local constant `q` is not the node's",
    expected = "does not assemble to",
    check_renamed(RENAMED, &RENAMED_AS_NODE_1.replace("const q", "const n1_q"))
);

// ── Stain construction, read back ─────────────────────────────────────────────────────────────────────────────────

/// Each node of `g`'s stain holds its occupant's declarations.
fn check_stain_declarations(g: &[Node]) {
    let s = stain(g);
    for (i, n) in s.nodes().iter().enumerate() {
        let want = assemble::declaration(n.kind, &n.occupant).expect("a declaration");
        assert_eq!(s.declaration(i), &want, "node {i}'s declarations");
    }
}

/// A colour with a uniform and a declared input.
const DECLARING: &str = "// @uniform gain: f32 = 1.0 [0.0, 2.0]\n// @input a [0.0, 1.0]\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(uniforms.gain); }";

#[test]
fn declaration_a_stain_holds_each_nodes_declarations() {
    check_stain_declarations(&graph(Occupant::Field("d_min".into()), DECLARING));
}

negative_control!(
    declaration_a_stain_holds_each_nodes_declarations,
    "a colour's uniform is in its declarations",
    expected = "node 1's declarations",
    {
        let g = graph(Occupant::Field("d_min".into()), DECLARING);
        let s = stain(&g);
        assert_eq!(
            s.declaration(1),
            &Declaration::default(),
            "node 1's declarations"
        );
    }
);

// ── The canonical form ───────────────────────────────────────────────────────────────────────────

/// The full graph given a second way: its nodes in another order, a dead source, and an identity colour it feeds.
fn full_graph_rebuilt() -> Vec<Node> {
    vec![
        wired(Kind::Source, Occupant::Field("S".into()), &[]),
        wired(Kind::Source, Occupant::Field("ftle".into()), &[]),
        wired(Kind::Map, Occupant::None, &[Some(0)]),
        wired(Kind::Map, custom(VALUE), &[Some(1)]),
        wired(Kind::Map, custom(SHOW_INPUT), &[Some(1)]),
        node(Kind::Combiner, custom(COMBINE), &[Some(4), Some(3)]),
        wired(Kind::Map, custom(RECOLOUR_1), &[Some(5)]),
        wired(Kind::Map, custom(RECOLOUR_2), &[Some(6)]),
        node(Kind::Out, Occupant::None, &[Some(7)]),
    ]
}

/// The full graph with a reroute, a bend point, between the combiner and the first recolour.
fn full_graph_rerouted() -> Vec<Node> {
    vec![
        wired(Kind::Source, Occupant::Field("ftle".into()), &[]),
        wired(Kind::Map, custom(SHOW_INPUT), &[Some(0)]),
        wired(Kind::Map, custom(VALUE), &[Some(0)]),
        node(Kind::Combiner, custom(COMBINE), &[Some(1), Some(2)]),
        node(Kind::Reroute, Occupant::None, &[Some(3)]),
        wired(Kind::Map, custom(RECOLOUR_1), &[Some(4)]),
        wired(Kind::Map, custom(RECOLOUR_2), &[Some(5)]),
        node(Kind::Out, Occupant::None, &[Some(6)]),
    ]
}

/// Each pair hashes equal, with equal canonical text, and assembles to one source.
fn check_equal(pairs: &[(Vec<Node>, Vec<Node>)]) {
    for (a, b) in pairs {
        let (x, y) = (stain(a).canonical(), stain(b).canonical());
        assert!(
            x.fragment_key() == y.fragment_key() && x.text() == y.text(),
            "one graph hashes differently:\n{}\n{}",
            x.text(),
            y.text()
        );
        assert!(
            assembled(a, Tier::FULL) == assembled(b, Tier::FULL),
            "one graph assembles differently"
        );
    }
}

/// The full graph with a second source of `ftle` (1) feeding the value.
fn full_graph_two_sources() -> Vec<Node> {
    vec![
        wired(Kind::Source, Occupant::Field("ftle".into()), &[]),
        wired(Kind::Source, Occupant::Field("ftle".into()), &[]),
        wired(Kind::Map, custom(SHOW_INPUT), &[Some(0)]),
        wired(Kind::Map, custom(VALUE), &[Some(1)]),
        node(Kind::Combiner, custom(COMBINE), &[Some(2), Some(3)]),
        wired(Kind::Map, custom(RECOLOUR_1), &[Some(4)]),
        wired(Kind::Map, custom(RECOLOUR_2), &[Some(5)]),
        node(Kind::Out, Occupant::None, &[Some(6)]),
    ]
}

/// The full graph and its variants, each a different graph.
fn variants() -> Vec<Vec<Node>> {
    let (base, [s, c, _, combiner, p1, p2]) = full_graph();
    let out = 6;
    let mut v = vec![base.clone()];
    let mut edit = |f: &dyn Fn(&mut Vec<Node>)| {
        let mut g = base.clone();
        f(&mut g);
        v.push(g);
    };
    edit(&|g| set_occupant(g, s, Occupant::Field("d_min".into())));
    edit(&|g| set_occupant(g, c, custom(&format!("{SHOW_INPUT} // edited"))));
    edit(&|g| g[combiner].inputs[1] = None);
    // The recolours swapped.
    edit(&|g| {
        g[p1].occupant = custom(RECOLOUR_2);
        g[p2].occupant = custom(RECOLOUR_1);
    });
    edit(&|g| g[out].inputs[0] = Some(p1));
    edit(&|g| *g = full_graph_two_sources());
    edit(&|g| g[combiner].occupant = pass_through());
    edit(&|g| set_occupant(g, c, Occupant::None));
    v
}

/// Every two graphs hash differently.
fn check_distinct(graphs: &[Vec<Node>]) {
    let texts: Vec<String> = graphs.iter().map(|g| stain(g).canonical().text()).collect();
    let keys: Vec<u64> = graphs
        .iter()
        .map(|g| stain(g).canonical().fragment_key())
        .collect();
    for i in 0..keys.len() {
        for j in 0..i {
            assert!(
                keys[i] != keys[j],
                "graphs {j} and {i} hash the same:\n{}\n{}",
                texts[j],
                texts[i]
            );
        }
    }
}

#[test]
fn canonical_hash_two_wirings_of_one_graph_hash_equal() {
    check_equal(&[
        (full_graph().0, full_graph_rebuilt()),
        (full_graph().0, full_graph_rerouted()),
    ]);
}

negative_control!(
    canonical_hash_two_wirings_of_one_graph_hash_equal,
    "the graph with its recolours swapped is another graph",
    expected = "hashes differently",
    check_equal(&[(full_graph().0, variants()[4].clone())])
);

#[test]
fn canonical_hash_different_graphs_hash_differently() {
    check_distinct(&variants());
}

negative_control!(
    canonical_hash_different_graphs_hash_differently,
    "a rebuilt graph is the same graph",
    expected = "hash the same",
    check_distinct(&[full_graph().0, full_graph_rebuilt()])
);

/// The canonical text of a source into a custom colour, as lowering Part 5 defines it, and its hash; the form keeps
/// each node's place in the graph it was taken from.
fn check_text(g: &[Node], want: &str) {
    let c = stain(g).canonical();
    assert_eq!(c.text(), want, "the canonical text");
    assert_eq!(
        c.fragment_key(),
        ledger::version::fnv1a64(want.as_bytes()),
        "the fragment key"
    );
}

/// The code `occupant` runs in a node of `kind`, as the key writes it: descriptive lines removed, a JSON string.
fn code_json(kind: Kind, occupant: &Occupant) -> String {
    let text = render::assemble::occupant_code(kind, occupant)
        .unwrap_or_else(|e| panic!("{e}"))
        .expect("an occupant with code");
    serde_json::to_string(&render::assemble::key_text(&text)).unwrap_or_else(|e| panic!("{e}"))
}

/// A source, a colour, a recolour with its field input absent, and OUT.
fn defined_graph() -> Vec<Node> {
    let mut g = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    add_recolour(&mut g, custom(PASS_RECOLOUR));
    g
}

fn defined_text() -> String {
    let field = code_json(Kind::Source, &Occupant::Field("d_min".into()));
    let recolour = code_json(Kind::Map, &custom(PASS_RECOLOUR));
    format!(
        r#"{{"nodes":[{{"inputs":[],"kind":"source","occupant":{{"code":{field}}}}},{{"inputs":[0],"kind":"map","occupant":{{"code":"{SHOW_INPUT}"}}}},{{"inputs":[1,null],"kind":"map","occupant":{{"code":{recolour}}}}},{{"inputs":[2],"kind":"out","occupant":null}}]}}"#
    )
}

#[test]
fn canonical_hash_the_text_is_the_defined_form() {
    check_text(&defined_graph(), &defined_text());
    // A recolour's field input, a quote, a backslash and a control character in an occupant's text, escaped (JCS).
    let mut g = graph(Occupant::Field("d_min".into()), SHOW_INPUT);
    let p = add_recolour(
        &mut g,
        custom(&format!("// @input mask\n{PASS_RECOLOUR} // \"\\\t\u{1}")),
    );
    g[p].inputs[1] = Some(0);
    let c = stain(&g).canonical();
    assert!(
        c.text().ends_with(
            r#"{"inputs":[1,0],"kind":"map","occupant":{"code":"// @input mask\nfn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; } // \"\\\t\u0001"}},{"inputs":[2],"kind":"out","occupant":null}]}"#
        ),
        "{}",
        c.text()
    );
    // An identity drops out: a recolour with no colour input is the identity, and so is every recolour that reads only
    // it, so OUT reads nothing and the form is OUT alone.
    let (mut g, [_, _, _, _, p1, _]) = full_graph();
    g[p1].inputs[0] = None;
    let lone = stain(&[node(Kind::Out, Occupant::None, &[None])]).canonical();
    assert_eq!(
        stain(&g).canonical().text(),
        lone.text(),
        "the identity chain"
    );
    // A reroute drops out, its input wired to what it fed: each canonical node's inputs, by position.
    let wiring: Vec<Vec<Option<usize>>> = stain(&full_graph_rerouted()).canonical().stain().nodes()
        [3..]
        .iter()
        .map(|n| n.inputs.clone())
        .collect();
    assert_eq!(
        wiring,
        [
            vec![Some(1), Some(2)],
            vec![Some(3), None],
            vec![Some(4), None],
            vec![Some(5)]
        ],
        "the wiring past the combiner"
    );
    // The full graph given in another order: each canonical node's place in it.
    assert_eq!(
        stain(&full_graph_rebuilt()).canonical().order(),
        [1, 4, 3, 5, 6, 7, 8],
        "the canonical order"
    );
    assert_eq!(
        stain(&full_graph_rerouted()).canonical().order(),
        [0, 1, 2, 3, 5, 6, 7],
        "the canonical order past a reroute"
    );
}

negative_control!(
    canonical_hash_the_text_is_the_defined_form,
    "the recolour's absent field input is `null`, not 0",
    expected = "the canonical text",
    check_text(
        &defined_graph(),
        &defined_text().replace("[1,null]", "[1,0]")
    )
);

// ── The declaration format ──────────────────────────────────────────────────────────────────────────

/// Each text parses to `want`'s uniforms and inputs, written `name:type=default range` and `name=domain`.
fn check_declarations(cases: &[(&str, &str)]) {
    for &(text, want) in cases {
        let d = Declaration::parse(text).unwrap_or_else(|e| panic!("{e}"));
        let mut got: Vec<String> = d
            .uniforms
            .iter()
            .map(|u| format!("{}:{}={:?}{:?}", u.name, u.ty.wgsl(), u.default, u.range))
            .collect();
        got.extend(
            d.inputs
                .iter()
                .map(|i| format!("{}={:?}", i.name, i.domain)),
        );
        assert_eq!(got.join(" "), want, "the declarations of `{text}`");
    }
}

const DECLARATIONS: [(&str, &str); 4] = [
    (
        "// @uniform kappa: f32 = 8.0 [0.0, 64.0]\n  // @uniform tint: vec3<f32> = (0.5, 0.25, 1)\nfn colour() {}",
        "kappa:f32=[8.0]Some((0.0, 64.0)) tint:vec3<f32>=[0.5, 0.25, 1.0]None",
    ),
    (
        "// @input t [0.0, 1.0]\n// @input n\n// @uniform steps: u32 = 3 [1, 9]\n// @uniform bias: i32 = -2",
        "steps:u32=[3.0]Some((1.0, 9.0)) bias:i32=[-2.0]None t=Some((0.0, 1.0)) n=None",
    ),
    (
        "// @uniform a: vec2<f32> = (1, 2)\n// @uniform b: vec4<f32> = (1, 2, 3, 4)\n// @uniform c: f32 = 2.5E+2",
        "a:vec2<f32>=[1.0, 2.0]None b:vec4<f32>=[1.0, 2.0, 3.0, 4.0]None c:f32=[250.0]None",
    ),
    (
        "// a comment, not a declaration: @uniform\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(1e-3); }",
        "",
    ),
];

#[test]
fn declaration_the_format_reads_uniforms_and_inputs() {
    check_declarations(&DECLARATIONS);
}

negative_control!(
    declaration_the_format_reads_uniforms_and_inputs,
    "the second uniform has no range",
    expected = "the declarations of",
    check_declarations(&[(
        DECLARATIONS[0].0,
        "kappa:f32=[8.0]Some((0.0, 64.0)) tint:vec3<f32>=[0.5, 0.25, 1.0]Some((0.0, 1.0))"
    )])
);

/// Each text is refused with `want` in the message.
fn check_declaration_refused(cases: &[(&str, &str)]) {
    for &(text, want) in cases {
        let got = Declaration::parse(text);
        assert!(
            got.as_ref().is_err_and(|e| e.to_string().contains(want)),
            "`{text}` was not refused with `{want}`: {got:?}"
        );
    }
}

const BAD_DECLARATIONS: [(&str, &str); 22] = [
    ("// @ uniform x: f32 = 1.0", "a declaration is"),
    ("// @uniforms x: f32 = 1.0", "a declaration is"),
    ("// @uniform", "no `:`"),
    ("fn a() {}\n// @uniform x f32 = 1.0", "line 2"),
    ("// @uniform x: f32 1.0", "no `=`"),
    ("// @uniform x: f64 = 1.0", "the type"),
    ("// @uniform 2x: f32 = 1.0", "is not a name"),
    ("// @uniform x-y: f32 = 1.0", "is not a name"),
    ("// @uniform : f32 = 1.0", "is not a name"),
    ("// @uniform x: f32 = 1.0f", "is not a number"),
    ("// @uniform x: f32 = inf", "is not a number"),
    ("// @uniform x: f32 = ", "is not a number"),
    ("// @uniform x: f32 = 1e999", "is not a number"),
    ("// @uniform x: f32 = 5.0 [0.0, 4.0]", "the default"),
    ("// @uniform x: f32 = 1.0 [4.0, 0.0]", "lo < hi"),
    ("// @uniform x: f32 = 1.0 [1.0, 1.0]", "lo < hi"),
    ("// @uniform x: u32 = -1", "the default"),
    ("// @uniform x: u32 = 4294967296", "the default"),
    ("// @uniform x: i32 = 1.5", "the default"),
    ("// @uniform x: i32 = 2147483648", "the default"),
    ("// @uniform x: vec2<f32> = (1.0, 2.0, 3.0)", "the default"),
    (
        "// @uniform x: vec2<f32> = (1.0, 2.0) [0.0, 1.0]",
        "for a scalar",
    ),
];

#[test]
fn declaration_a_malformed_declaration_is_refused() {
    check_declaration_refused(&BAD_DECLARATIONS);
    check_declaration_refused(&[
        (
            "// @uniform x: f32 = 1.0\n// @uniform x: f32 = 2.0",
            "declared twice",
        ),
        ("// @uniform x: vec2<f32> = (1.0, 2.0", "unclosed"),
        ("// @input t\n// @input t", "declared twice"),
        ("// @input t [0.0]", "two numbers"),
        ("// @input t [0.0, 1.0] extra", "nothing after it"),
        ("// @input t [0.0, 1.0", "nothing after it"),
        // An f32 component beyond f32::MAX is no f32, finite as an f64 though it is.
        ("// @uniform x: f32 = 1e39", "the default"),
        ("// @uniform x: f32 = -3.5e38", "the default"),
        ("// @uniform x: vec3<f32> = (0, 1e39, 0)", "the default"),
        // A name is an ASCII WGSL identifier: not `_` alone, not beginning `__`, no non-ASCII letter.
        ("// @uniform _: f32 = 1.0", "is not a name"),
        ("// @uniform __x: f32 = 1.0", "is not a name"),
        ("// @input __", "is not a name"),
        ("// @input é", "is not a name"),
        ("// @uniform größe: f32 = 1.0", "is not a name"),
    ]);
    // A name may begin with one `_`.
    Declaration::parse("// @uniform _x: f32 = 1.0\n// @input _t\n// @input a_b2")
        .expect("names beginning with one `_`");
    // f32::MAX and its negative are values of an f32, written as Rust writes them, which rounds to them.
    Declaration::parse(&format!(
        "// @uniform a: f32 = {}\n// @uniform b: vec2<f32> = (0, {})",
        f32::MAX,
        -f32::MAX
    ))
    .expect("the f32 extremes");
    // A uniform and an input may share a name: they are read apart, `uniforms.t` and `ctx.inputs[0]`.
    Declaration::parse("// @uniform t: f32 = 1.0\n// @input t")
        .expect("a uniform and an input of one name");
    // The extremes of the integer types are values of them.
    Declaration::parse(
        "// @uniform a: u32 = 4294967295\n// @uniform b: i32 = -2147483648\n// @uniform c: u32 = 0",
    )
    .expect("the integer extremes");
}

negative_control!(
    declaration_a_malformed_declaration_is_refused,
    "a well-formed declaration is read",
    expected = "was not refused",
    check_declaration_refused(&[("// @uniform x: f32 = 1.0 [0.0, 4.0]", "refused")])
);

/// A port case: the kind, the occupant's text, the inputs a node of it is given where it takes any number, and its
/// ports or a word of its refusal.
type PortCase<'a> = (Kind, String, usize, Result<Vec<PortType>, &'a str>);

/// `decls` and then the slot function `body`.
fn with(decls: &str, body: &str) -> String {
    format!("{decls}{body}")
}

const COLOUR_BODY: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.0); }";
const VALUE_BODY: &str = "fn value(ctx: Ctx) -> f32 { return 0.0; }";
const RECOLOUR_BODY: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; }";
const MEASURE_BODY: &str = "fn measure(ctx: Ctx, rgb: vec3<f32>) -> f32 { return rgb.x; }";
const COMBINE_BODY: &str = "fn combine(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }";
const MATH_BODY: &str = "fn math(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";
const COMPOSE_BODY: &str = "fn compose(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }";
const SOURCE_BODY: &str = "fn source(ctx: Ctx) -> Field { return Field(0.0, 0.0, 0.0, 0.0); }";

/// `n` declared inputs, `// @input i0` onward.
fn inputs(n: usize) -> String {
    (0..n).map(|k| format!("// @input i{k}\n")).collect()
}

/// Each occupant's declared inputs are its node's ports, within the slot's bounds.
fn check_ports(cases: &[PortCase]) {
    for (kind, text, given, want) in cases {
        let occupant = Occupant::Custom(text.clone());
        let got = assemble::declaration(*kind, &occupant)
            .map(|d| {
                let shape = assemble::occupant_shape(*kind, &occupant).expect("a shape");
                assemble::in_ports(*kind, shape, &d, *given)
            })
            .map_err(|e| e.to_string());
        match want {
            Ok(ports) => assert_eq!(got.as_ref(), Ok(ports), "the ports of `{text}`"),
            Err(w) => assert!(
                got.as_ref().is_err_and(|e| e.contains(w)),
                "the ports of `{text}`: {got:?}"
            ),
        }
    }
}

fn port_cases() -> Vec<PortCase<'static>> {
    use PortType::{Field, Vec3, F32};
    vec![
        (Kind::Map, SHOW_INPUT.into(), 1, Ok(vec![Field])),
        (
            Kind::Map,
            with(&inputs(2), COLOUR_BODY),
            1,
            Ok(vec![Field; 2]),
        ),
        (
            Kind::Map,
            with(&inputs(8), COLOUR_BODY),
            1,
            Ok(vec![Field; 8]),
        ),
        (
            Kind::Map,
            with(&inputs(9), COLOUR_BODY),
            1,
            Err("at most 8"),
        ),
        (Kind::Map, VALUE_BODY.into(), 1, Ok(vec![Field])),
        (
            Kind::Map,
            with("// @input a [0.0, 2.0]\n", VALUE_BODY),
            1,
            Ok(vec![Field]),
        ),
        (
            Kind::Map,
            with(&inputs(2), VALUE_BODY),
            1,
            Ok(vec![Field; 2]),
        ),
        // A recolour's colour is its first port, its declared field inputs follow; so is a measure's.
        (Kind::Map, RECOLOUR_BODY.into(), 1, Ok(vec![Vec3, Field])),
        (
            Kind::Map,
            with("// @input mask\n", RECOLOUR_BODY),
            1,
            Ok(vec![Vec3, Field]),
        ),
        (
            Kind::Map,
            with(&inputs(3), RECOLOUR_BODY),
            1,
            Ok(vec![Vec3, Field, Field, Field]),
        ),
        (Kind::Map, MEASURE_BODY.into(), 1, Ok(vec![Vec3, Field])),
        (
            Kind::Map,
            with(&inputs(9), RECOLOUR_BODY),
            1,
            Err("at most 8"),
        ),
        // A combiner takes as many colours or values as it is given, and declares no field input.
        (Kind::Combiner, COMBINE_BODY.into(), 2, Ok(vec![Vec3; 2])),
        (Kind::Combiner, COMBINE_BODY.into(), 5, Ok(vec![Vec3; 5])),
        (
            Kind::Combiner,
            with("// @input a\n", COMBINE_BODY),
            2,
            Err("at most 0"),
        ),
        // A maths node takes the values it declares, or any number; a compose takes three by default.
        (Kind::Math, MATH_BODY.into(), 4, Ok(vec![F32; 4])),
        (Kind::Math, with(&inputs(2), MATH_BODY), 4, Ok(vec![F32; 2])),
        (Kind::Math, COMPOSE_BODY.into(), 0, Ok(vec![F32; 3])),
        (
            Kind::Math,
            with(&inputs(2), COMPOSE_BODY),
            0,
            Ok(vec![F32; 2]),
        ),
        (
            Kind::Source,
            with("// @input a\n", SOURCE_BODY),
            0,
            Err("at most 0"),
        ),
        (Kind::Source, SOURCE_BODY.into(), 0, Ok(vec![])),
        (
            Kind::Out,
            String::new(),
            1,
            Err("does not take an occupant"),
        ),
        // An occupant of another kind's slot function is none of this kind's.
        (
            Kind::Combiner,
            COLOUR_BODY.into(),
            2,
            Err("defines one of `fn combine`"),
        ),
        (
            Kind::Map,
            COMBINE_BODY.into(),
            1,
            Err("defines one of `fn colour`"),
        ),
    ]
}

#[test]
fn declaration_inputs_are_the_nodes_ports() {
    check_ports(&port_cases());
    // The identity's ports: a map of None keeps its one field input, a combiner as many as it is given; OUT takes the
    // colour, a reroute anything.
    for (kind, given, want) in [
        (Kind::Map, 1, vec![PortType::Field]),
        (Kind::Combiner, 2, vec![PortType::Vec3; 2]),
        (Kind::Math, 3, vec![PortType::F32; 3]),
        (Kind::Out, 1, vec![PortType::Vec3]),
        (Kind::Reroute, 1, vec![PortType::Field]),
        (Kind::Source, 0, vec![]),
        (Kind::Constant, 0, vec![]),
    ] {
        let d = assemble::declaration(kind, &Occupant::None).expect("None");
        assert_eq!(
            assemble::in_ports(kind, None, &d, given),
            want,
            "the ports of a None {kind:?}"
        );
    }
}

negative_control!(
    declaration_inputs_are_the_nodes_ports,
    "two declared inputs are two ports",
    expected = "the ports of",
    check_ports(&[(
        Kind::Map,
        with(&inputs(2), COLOUR_BODY),
        1,
        Ok(vec![PortType::Field])
    )])
);

/// A colour with two uniforms, a range on the first.
const GAIN_TINT: &str = "// @uniform gain: f32 = 1.0 [0.0, 4.0]\n// @uniform tint: vec3<f32> = (1.0, 0.5, 0.25)\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return uniforms.tint * ctx.inputs[0].x * uniforms.gain; }";

/// A node with a schema gets its uniform block, at the binding after the prelude's, read as `uniforms.<name>`; a
/// value is the schema's when it is `value`.
fn check_uniforms(value: Vec<f64>) {
    let lift = "// @uniform lift: f32 = 0.0\nfn value(ctx: Ctx) -> f32 { handles_validity(); return ctx.inputs[0].x + uniforms.lift; }";
    let g = vec![
        wired(Kind::Source, Occupant::Field("d_min".into()), &[]),
        wired(Kind::Map, custom(lift), &[Some(0)]),
        wired(Kind::Map, custom(GAIN_TINT), &[Some(0)]),
        // Not the pass-through: it ignores the value, so that node and its block would be dropped.
        node(
            Kind::Combiner,
            Occupant::Named("multiply".into()),
            &[Some(2), Some(1)],
        ),
        node(Kind::Out, Occupant::None, &[Some(3)]),
    ];
    let f = assemble::assemble(&stain(&g), Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    let first = prelude::uniforms_binding();
    let blocks: Vec<(usize, u32, u32, usize)> = f
        .uniforms
        .iter()
        .map(|u| (u.node, u.group, u.binding, u.uniforms.len()))
        .collect();
    // Canonical positions: the colour 1, the value 2.
    assert_eq!(
        blocks,
        [
            (1, first.group, first.binding + 1, 2),
            (2, first.group, first.binding + 2, 1)
        ],
        "the uniform blocks"
    );
    assert_eq!(f.uniforms[0].uniforms[1].ty, UniformType::Vec3);
    assert!(f
        .source
        .contains("@group(0) @binding(1) var<uniform> n1_uniforms: n1_Uniforms;"));
    assert!(f
        .source
        .contains("struct n1_Uniforms {\n    gain: f32,\n    tint: vec3<f32>,\n}"));
    assert!(f
        .source
        .contains("n1_uniforms.tint * ctx.inputs[0].x * n1_uniforms.gain"));
    let d = Declaration::parse(GAIN_TINT).expect("the schema");
    assert!(
        d.uniforms[0].admits(&value),
        "{value:?} is not a value of the schema"
    );
}

#[test]
fn declaration_a_schema_is_the_nodes_uniforms() {
    check_uniforms(vec![4.0]);
    let d = Declaration::parse("// @uniform gain: f32 = 1.0 [0.0, 4.0]\n// @uniform n: u32 = 1")
        .expect("the schema");
    let (gain, n) = (&d.uniforms[0], &d.uniforms[1]);
    for value in [
        vec![5.0],
        vec![-0.5],
        vec![1.0, 2.0],
        vec![],
        vec![f64::NAN],
    ] {
        assert!(!gain.admits(&value), "gain = {value:?} was taken");
    }
    // An unranged f32 takes any f32, and nothing beyond f32::MAX.
    let free = Declaration::parse("// @uniform k: f32 = 0.0").expect("the schema");
    let k = &free.uniforms[0];
    assert!(k.admits(&[f64::from(f32::MAX)]), "k = f32::MAX was refused");
    assert!(!k.admits(&[1e39]), "k = 1e39 was taken");
    assert!(!k.admits(&[-1e39]), "k = -1e39 was taken");
    assert!(!k.admits(&[f64::INFINITY]), "k = inf was taken");
    assert!(!n.admits(&[1.5]), "n = 1.5 was taken");
    assert!(n.admits(&[7.0]), "an integer");
    // An occupant that declares `uniforms` itself collides with the assembler's.
    let g = graph(
        Occupant::Field("d_min".into()),
        "// @uniform gain: f32 = 1.0\nconst uniforms: f32 = 1.0;\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(uniforms); }",
    );
    let got = assemble::assemble(&stain(&g), Tier::FULL);
    assert!(got.is_err_and(|e| e.to_string().contains("is the assembler's")));
}

negative_control!(
    declaration_a_schema_is_the_nodes_uniforms,
    "a value outside the schema's range is refused",
    expected = "is not a value of the schema",
    check_uniforms(vec![4.5])
);

/// The worked example of gui_state_contract §3, read from the doc: the ```wgsl block after its heading.
fn worked_example() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/contracts/principia_gui_state_contract.md");
    let doc = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (_, after) = doc
        .split_once("**Worked example of the declaration format.**")
        .expect("the worked example's heading");
    let (_, block) = after.split_once("```wgsl\n").expect("its ```wgsl block");
    let (text, _) = block.split_once("```").expect("the block's close");
    text.to_owned()
}

/// `text` declares the example's schema and ports, as the doc reads them, and assembles as a colour fed two fields.
fn check_worked_example(text: &str) {
    let d = Declaration::parse(text).unwrap_or_else(|e| panic!("{e}"));
    let got: Vec<String> = d
        .uniforms
        .iter()
        .map(|u| format!("{}:{}={:?}{:?}", u.name, u.ty.wgsl(), u.default, u.range))
        .chain(
            d.inputs
                .iter()
                .map(|i| format!("{}={:?}", i.name, i.domain)),
        )
        .collect();
    assert_eq!(
        got,
        [
            "gain:f32=[1.0]Some((0.0, 4.0))",
            "tint:vec3<f32>=[1.0, 0.5, 0.25]None",
            "t=Some((0.0, 1.0))",
            "mask=None"
        ],
        "the example's declarations"
    );
    let g = vec![
        wired(Kind::Source, Occupant::Field("d_min".into()), &[]),
        wired(Kind::Source, Occupant::Field("ftle".into()), &[]),
        node(Kind::Map, custom(text), &[Some(0), Some(1)]),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ];
    let f = assemble::assemble(&stain(&g), Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.uniforms.len(), 1, "the example's uniform blocks");
    assert!(
        f.source
            .contains("struct n2_Uniforms {\n    gain: f32,\n    tint: vec3<f32>,\n}"),
        "the example's block"
    );
    assert!(
        f.source.contains(
            "n2_uniforms.tint * clamp(ctx.inputs[0].x * n2_uniforms.gain, 0.0, 1.0) * ctx.inputs[1].x"
        ),
        "the example's reads"
    );
}

#[test]
fn declaration_the_worked_example_is_read_and_assembled() {
    check_worked_example(&worked_example());
}

negative_control!(
    declaration_the_worked_example_is_read_and_assembled,
    "the example's second input is a declaration",
    expected = "the example's declarations",
    check_worked_example(&worked_example().replace("// @input mask\n", ""))
);

/// A built-in source reads one scalar field, and its out-port carries the field's subtype.
fn check_sources(cases: &[(&str, Option<assemble::Subtype>)]) {
    let fields = assemble::source_fields().expect("the fields");
    for &(field, want) in cases {
        let got = assemble::field_subtype(field).ok();
        assert_eq!(got, want, "the subtype of `{field}`");
        assert_eq!(
            fields.iter().any(|f| f == field),
            want.is_some(),
            "whether `{field}` is a source's field"
        );
    }
}

#[test]
fn declaration_a_source_reads_a_scalar_field() {
    use assemble::Subtype::{Categorical, Scalar};
    check_sources(&[
        ("ftle", Some(Scalar)),
        ("state", Some(Categorical)),
        ("is_failed", Some(Categorical)),
        ("saturated", Some(Categorical)),
        ("t_end_step", Some(Scalar)),
        ("word", None),
        ("r", None),
        ("speed", None),
    ]);
    for (kind, occupant) in [
        (Kind::Source, Occupant::Field("word".into())),
        (Kind::Map, Occupant::Field("ftle".into())),
        (Kind::Map, Occupant::Named("nope".into())),
        (Kind::Source, Occupant::Named("pass_through".into())),
    ] {
        assert!(
            assemble::declaration(kind, &occupant).is_err(),
            "a {kind:?} took {occupant:?}"
        );
    }
    // A bool field reads as 0 or 1, the others as themselves.
    let g = graph(Occupant::Field("is_failed".into()), SHOW_INPUT);
    assert!(assembled(&g, Tier::FULL)
        .contains("Field(select(0.0, 1.0, ctx.sample.is_failed), 0.0, 0.0, 0.0)"));
    let g = graph(Occupant::Field("t_end_step".into()), SHOW_INPUT);
    assert!(assembled(&g, Tier::FULL).contains("Field(f32(ctx.sample.t_end_step), 0.0, 0.0, 0.0)"));
}

negative_control!(
    declaration_a_source_reads_a_scalar_field,
    "a bool field is categorical",
    expected = "the subtype of",
    check_sources(&[("is_failed", Some(assemble::Subtype::Scalar))])
);

// ── `ctx.ic`, the sample's ICDescriptor, read per member ──────────────────────────────────────────────────

/// A colour reading `ctx.ic.<member>` for each of `members`, summed.
fn ic_colour(members: &[&str]) -> String {
    let sum: Vec<String> = members.iter().map(|m| format!("ctx.ic.{m}")).collect();
    format!(
        "fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); return vec3<f32>(ctx.inputs[0].x + {}); }}",
        sum.join(" + ")
    )
}

/// The lines of `ic_read` in `source` that fill a member.
fn ic_fills(source: &str) -> Vec<String> {
    let start = source
        .find("fn ic_read(i: u32)")
        .expect("the read side's ic_read");
    let body = &source[start..];
    body[..body.find("\n}\n").expect("ic_read's end")]
        .lines()
        .filter(|l| l.trim_start().starts_with("v."))
        .map(|l| l.trim().to_owned())
        .collect()
}

/// A stain reading `ctx.ic.<member>` for each of `reads` has the field set `ic.<member>` for each, beside its source's
/// `d_min`, and its `ic_read` loads exactly those members, each through its per-member reader.
fn check_ic_fields(reads: &[&str], want: &[&str]) {
    let g = graph(Occupant::Field("d_min".into()), &ic_colour(reads));
    let f = assemble::assemble(&stain(&g), Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    let mut fields: Vec<String> = want.iter().map(|m| format!("ic.{m}")).collect();
    fields.push("d_min".to_owned());
    fields.sort();
    assert_eq!(f.fields, fields, "the stain's ICDescriptor fields");
    let fills: Vec<String> = want
        .iter()
        .map(|m| format!("v.{m} = ic_read_{m}(i);"))
        .collect();
    assert_eq!(ic_fills(&f.source), fills, "ic_read's loads");
}

#[test]
fn assemble_ctx_ic_loads_only_the_members_read() {
    check_ic_fields(&["rho_ratio"], &["rho_ratio"]);
    check_ic_fields(&["m2", "m0"], &["m0", "m2"]);
}

negative_control!(
    assemble_ctx_ic_loads_only_the_members_read,
    "a stain reading `m0` does not read `m1`",
    expected = "the stain's ICDescriptor fields",
    check_ic_fields(&["m0"], &["m0", "m1"])
);

/// The stain reading `ctx.ic.m0`, at `fields`, is refused for the unfilled `ic.m0`, never assembled to read 0.
fn check_ic_unfilled(fields: &[&str]) {
    let g = graph(Occupant::Field("d_min".into()), &ic_colour(&["m0"]));
    let got = assemble::assemble_reading(&stain(&g), Tier::FULL, fields);
    assert!(
        got.is_err_and(|e| e == AssembleError::UnfilledField("ic.m0".into())),
        "not refused: {fields:?}"
    );
}

#[test]
fn assemble_ctx_ic_a_stain_missing_a_member_it_reads_is_refused() {
    check_ic_unfilled(&["d_min"]);
    check_ic_unfilled(&["d_min", "ic.m1"]);
}

negative_control!(
    assemble_ctx_ic_a_stain_missing_a_member_it_reads_is_refused,
    "the field set holding `ic.m0` is not refused",
    expected = "not refused",
    check_ic_unfilled(&["d_min", "ic.m0"])
);

/// Each of `cases`, a colour naming the `ICDescriptor` buffer or one of its readers, is refused or assembles, as its
/// `refused` says.
fn check_ic_names(cases: &[(&str, bool)]) {
    for &(name, refused) in cases {
        let text = format!(
            "fn {name}(i: u32) -> f32 {{ return f32(i); }}\n\
             fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); return vec3<f32>(ctx.inputs[0].x); }}"
        );
        let g = graph(Occupant::Field("d_min".into()), &text);
        let got = assemble::assemble(&stain(&g), Tier::FULL);
        let named = got
            .as_ref()
            .is_err_and(|e| e.to_string().contains(&format!("does not name `{name}`")));
        assert_eq!(named, refused, "`{name}`: {got:?}");
    }
}

#[test]
fn slot_signature_a_node_does_not_name_the_icdescriptor_readers() {
    check_ic_names(&[
        ("ic_buffer", true),
        ("ic_read", true),
        ("ic_read_m0", true),
        ("ic_read_", true),
        ("ic_reader", false),
        ("ic_rea", false),
        ("my_ic_read", false),
    ]);
}

negative_control!(
    slot_signature_a_node_does_not_name_the_icdescriptor_readers,
    "a helper named `ic_reader` is not a reader",
    expected = "`ic_reader`",
    check_ic_names(&[("ic_reader", true)])
);

mod assemble_graph {
    use ledger::gen::{prelude, read, rust};
    use render::assemble::{
        self, AssembleError, Declaration, Kind, Node, Occupant, Stain, Tier, UniformType,
    };
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    // ── Helpers ─────────────────────────────────────────────────────────────────────────────────────────────────────────

    fn custom(text: &str) -> Occupant {
        Occupant::Custom(text.to_owned())
    }

    fn n(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
        Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        }
    }

    fn pass_through() -> Occupant {
        Occupant::Named("pass_through".into())
    }

    fn src_const(v: f32) -> Occupant {
        custom(&format!(
            "fn source(ctx: Ctx) -> Field {{ return Field({v:?}, 0.0, 0.0, 0.0); }}"
        ))
    }

    const COLOUR_CONST: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(0.2, 0.4, 0.6); }";
    const COLOUR_SHOW: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x); }";
    const VALUE_HALF: &str = "fn value(ctx: Ctx) -> f32 { handles_validity(); return 0.5; }";
    const VALUE_SHOW: &str =
        "fn value(ctx: Ctx) -> f32 { handles_validity(); return ctx.inputs[0].x; }";
    /// The product of the inputs present, a value being a grey.
    const COMBINE_MUL: &str = "fn combine(ctx: Ctx) -> vec3<f32> { var out = ctx.inputs[0].xyz; for (var k = 1u; k < 8u; k = k + 1u) { if (k >= ctx.input_count) { break; } out = out * ctx.inputs[k].xyz; } return out; }";
    const RECOLOUR_ADD: &str =
        "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb + vec3<f32>(0.1); }";
    const RECOLOUR_DOUBLE: &str =
        "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 2.0; }";

    fn stain(nodes: Vec<Node>) -> Stain {
        Stain::new(nodes).unwrap_or_else(|e| panic!("a valid stain refused: {e}"))
    }

    /// A recolour of `text` reading node `colour`, its field input absent.
    fn recolour(text: &str, colour: usize) -> Node {
        n(Kind::Map, custom(text), &[Some(colour), None])
    }

    /// s0 → colour, s1 → value, multiply combiner, then `recolours` in order, then OUT.
    fn layered(colour: &str, value: &str, recolours: &[&str]) -> Vec<Node> {
        let mut g = vec![
            n(Kind::Source, src_const(0.3), &[]),
            n(Kind::Source, src_const(0.7), &[]),
            n(Kind::Map, custom(colour), &[Some(0)]),
            n(Kind::Map, custom(value), &[Some(1)]),
            n(Kind::Combiner, custom(COMBINE_MUL), &[Some(2), Some(3)]),
        ];
        let mut prev = 4;
        for r in recolours {
            g.push(recolour(r, prev));
            prev = g.len() - 1;
        }
        g.push(n(Kind::Out, Occupant::None, &[Some(prev)]));
        g
    }

    /// Our own entry: shades sample 0 with ensemble spread 0.25, unit masses, the tick 0.001, δ₀ 1e-6, n_renorm 2
    /// landings, horizon 10000.
    const ENTRY: &str = r"
    @fragment
    fn qa_entry(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        let rgb = shade_sample(0u, pos.xy, 0.25, vec3<f32>(1.0, 1.0, 1.0), ReadParams(0.001, 1e-6, 2u, 10000u, 0.125));
        return vec4<u32>(bitcast<vec3<u32>>(rgb), 0u);
    }
    ";

    /// The stored struct `tier` binds: (member name, byte offset), and its size in bytes.
    fn stored_layout(tier: Tier) -> (Vec<(&'static str, u32)>, u32) {
        let name = if tier.has_ftle {
            "SimStateFTLE"
        } else {
            "SimStateBase"
        };
        let s = ledger::payload::structs()
            .into_iter()
            .find(|s| s.name == name)
            .expect("the stored struct");
        let (offsets, size) = rust::offsets(&s);
        (
            s.members.iter().map(|m| m.name).zip(offsets).collect(),
            size,
        )
    }

    /// One stored sample: `S` = 2, `t_end_step` = 1000 (8 landings), shadow offset δ = 1e-6 = δ₀ when the shadow is
    /// stored, else zero.
    /// Payload §5: ftle = (S + ln(δ/δ₀)) / (n·dt) = 2 / (100 · 0.01) = 2.
    fn stored_sample(tier: Tier) -> Vec<u32> {
        let (layout, size) = stored_layout(tier);
        let mut w = vec![0u32; size as usize / 4];
        let at = |m: &str| layout.iter().find(|x| x.0 == m).expect(m).1 as usize / 4;
        w[at("S")] = 2.0f32.to_bits();
        w[at("times")] = 1000;
        if tier.has_ftle {
            w[at("r_sh")] = 1e-6f32.to_bits();
        }
        w
    }

    /// Draws `source` (an assembled stain plus [`ENTRY`]) at `tier` for `e` copies with `extra` uniform blocks in group 0.
    fn draw(
        h: &GpuHarness,
        source: &str,
        tier: Tier,
        e: u32,
        extra: &[Vec<u32>],
        word: [u32; 4],
    ) -> [u32; 4] {
        let mut g0_kinds = vec![BindingKind::Uniform];
        g0_kinds.extend(extra.iter().map(|_| BindingKind::Uniform));
        let g1_kinds: Vec<BindingKind> = if tier.has_word {
            vec![BindingKind::Storage, BindingKind::Storage]
        } else {
            vec![BindingKind::Storage]
        };
        let kernel = h
            .fragment(source, "qa_entry", &[&g0_kinds, &g1_kinds], 1, 1)
            .unwrap_or_else(|err| panic!("{tier:?}: the assembled stain does not build: {err}"));
        let uniforms = prelude::uniform_words(e);
        let mut g0: Vec<&[u32]> = vec![&uniforms];
        g0.extend(extra.iter().map(Vec::as_slice));
        let state = stored_sample(tier);
        let g1: Vec<&[u32]> = if tier.has_word {
            vec![&state, &word]
        } else {
            vec![&state]
        };
        kernel
            .draw(&[&g0, &g1])
            .unwrap_or_else(|err| panic!("{tier:?}: the draw failed: {err}"))[0]
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().expect("a GPU device")
    }

    fn rgb(px: [u32; 4]) -> [f32; 3] {
        [
            f32::from_bits(px[0]),
            f32::from_bits(px[1]),
            f32::from_bits(px[2]),
        ]
    }

    /// f32 rounding of a handful of operations on values of order 1: a few ulps, bounded by 1e-6.
    const F32_OPS: f32 = 1e-6;

    fn assert_rgb(got: [f32; 3], want: [f32; 3], what: &str) {
        for k in 0..3 {
            assert!(
                (got[k] - want[k]).abs() <= F32_OPS,
                "{what}: shade() gives {got:?}, the graph gives {want:?}"
            );
        }
    }

    fn shade_rgb(h: &GpuHarness, g: Vec<Node>) -> [f32; 3] {
        let f = assemble::assemble(&stain(g), Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
        rgb(draw(h, &(f.source + ENTRY), Tier::FULL, 0, &[], [0; 4]))
    }

    // ── the graph ──────────────────────────────────────────────────────────────────────────────────────

    /// What a wiring draws: the shade of the graph `g`, or the number of problems it has.
    fn check_wirings(cases: Vec<(&'static str, Vec<Node>, usize)>) {
        for (what, g, problems) in cases {
            let s = Stain::new(g).unwrap_or_else(|e| panic!("{what}: refused: {e}"));
            assert_eq!(
                s.problems().len(),
                problems,
                "{what}: the problems of the graph: {:?}",
                s.problems()
            );
        }
    }

    /// Wirings the fixed slots forbade, each a stain now, with the problems each has: a wire breaks only the types.
    fn wirings() -> Vec<(&'static str, Vec<Node>, usize)> {
        let src = || n(Kind::Source, src_const(0.5), &[]);
        let col = |i: usize| n(Kind::Map, custom(COLOUR_SHOW), &[Some(i)]);
        let val = |i: usize| n(Kind::Map, custom(VALUE_SHOW), &[Some(i)]);
        let comb = |inputs: &[Option<usize>]| n(Kind::Combiner, pass_through(), inputs);
        let out = |i: usize| n(Kind::Out, Occupant::None, &[Some(i)]);
        vec![
            (
                "a recolour fed into a colour's field input",
                vec![src(), recolour(RECOLOUR_ADD, 0), col(1), out(2)],
                2,
            ),
            (
                "a colour straight to OUT, no combiner",
                vec![src(), col(0), out(1)],
                0,
            ),
            (
                "a value straight to OUT, read as a grey",
                vec![src(), val(0), out(1)],
                0,
            ),
            (
                "a recolour before the combiner",
                vec![
                    src(),
                    col(0),
                    recolour(RECOLOUR_ADD, 1),
                    comb(&[Some(2)]),
                    out(3),
                ],
                0,
            ),
            (
                "a colour into a combiner, a combiner into a combiner",
                vec![
                    src(),
                    col(0),
                    comb(&[Some(1)]),
                    comb(&[Some(2), Some(1)]),
                    out(3),
                ],
                0,
            ),
            (
                "a source straight into a combiner",
                vec![src(), comb(&[Some(0)]), out(1)],
                1,
            ),
            ("a source straight into OUT", vec![src(), out(0)], 1),
            (
                "a combiner into a colour's field input",
                vec![src(), col(0), comb(&[Some(1)]), col(2), out(3)],
                1,
            ),
            (
                "a colour into a recolour's field input",
                vec![
                    src(),
                    col(0),
                    n(Kind::Map, custom(RECOLOUR_ADD), &[Some(1), Some(1)]),
                    out(2),
                ],
                1,
            ),
            (
                "nine recolours",
                layered(COLOUR_CONST, VALUE_HALF, &[RECOLOUR_ADD; 9]),
                0,
            ),
        ]
    }

    #[test]
    fn graph_wiring_is_by_type_not_by_slot() {
        check_wirings(wirings());
    }

    negative_control!(
        graph_wiring_is_by_type_not_by_slot,
        "a recolour fed into a colour's field input is claimed to be well-typed",
        expected = "the problems of the graph",
        check_wirings(vec![(
            "a recolour fed into a colour's field input",
            vec![
                n(Kind::Source, src_const(0.5), &[]),
                recolour(RECOLOUR_ADD, 0),
                n(Kind::Map, custom(COLOUR_SHOW), &[Some(1)]),
                n(Kind::Out, Occupant::None, &[Some(2)]),
            ],
            0
        )])
    );

    /// Each graph shades to `want`: the wiring draws, with no combiner, a long chain, a recolour ahead of the combiner.
    fn check_draws(cases: Vec<(&'static str, Vec<Node>, [f32; 3])>) {
        let h = gpu();
        for (what, g, want) in cases {
            assert_rgb(shade_rgb(&h, g), want, what);
        }
    }

    fn draw_cases(first_recolour: [f32; 3]) -> Vec<(&'static str, Vec<Node>, [f32; 3])> {
        let src = || n(Kind::Source, src_const(0.5), &[]);
        vec![
            (
                "a colour straight to OUT",
                vec![
                    src(),
                    n(Kind::Map, custom(COLOUR_CONST), &[Some(0)]),
                    n(Kind::Out, Occupant::None, &[Some(1)]),
                ],
                [0.2, 0.4, 0.6],
            ),
            (
                "nine recolours: 0.2 + 9 · 0.1",
                {
                    // The combiner reads the colour alone.
                    let mut g = layered(COLOUR_CONST, VALUE_HALF, &[RECOLOUR_ADD; 9]);
                    g[4].inputs = vec![Some(2)];
                    g
                },
                [1.1, 1.3, 1.5],
            ),
            (
                "a recolour ahead of the combiner: (0.2, 0.4, 0.6) + 0.1, times the value 0.5",
                vec![
                    n(Kind::Source, src_const(0.3), &[]),
                    n(Kind::Map, custom(COLOUR_CONST), &[Some(0)]),
                    recolour(RECOLOUR_ADD, 1),
                    n(Kind::Source, src_const(0.7), &[]),
                    n(Kind::Map, custom(VALUE_HALF), &[Some(3)]),
                    n(Kind::Combiner, custom(COMBINE_MUL), &[Some(2), Some(4)]),
                    n(Kind::Out, Occupant::None, &[Some(5)]),
                ],
                first_recolour,
            ),
            (
                "three inputs to one combiner: colour · 0.5 · 0.5",
                vec![
                    n(Kind::Source, src_const(0.3), &[]),
                    n(Kind::Map, custom(COLOUR_CONST), &[Some(0)]),
                    n(Kind::Map, custom(VALUE_HALF), &[Some(0)]),
                    n(
                        Kind::Combiner,
                        custom(COMBINE_MUL),
                        &[Some(1), Some(2), Some(2)],
                    ),
                    n(Kind::Out, Occupant::None, &[Some(3)]),
                ],
                [0.05, 0.1, 0.15],
            ),
        ]
    }

    #[test]
    fn graph_any_typed_wiring_draws() {
        check_draws(draw_cases([0.15, 0.25, 0.35]));
    }

    negative_control!(
        graph_any_typed_wiring_draws,
        "the recolour after the combiner would give (0.2, 0.3, 0.4)",
        expected = "the graph gives",
        check_draws(draw_cases([0.2, 0.3, 0.4]))
    );

    /// colour (0.2, 0.4, 0.6) × value 0.5 = (0.1, 0.2, 0.3); + 0.1 = (0.2, 0.3, 0.4); × 2 = (0.4, 0.6, 0.8).
    fn check_wire_order(recolours: &[&str]) {
        let got = shade_rgb(&gpu(), layered(COLOUR_CONST, VALUE_HALF, recolours));
        assert_rgb(got, [0.4, 0.6, 0.8], "colour × value, + 0.1, × 2");
    }

    #[test]
    fn graph_shade_runs_in_wire_order() {
        check_wire_order(&[RECOLOUR_ADD, RECOLOUR_DOUBLE]);
    }

    negative_control!(
        graph_shade_runs_in_wire_order,
        "the recolours wired in the other order give (0.3, 0.5, 0.7), not the chain's answer",
        expected = "the graph gives",
        check_wire_order(&[RECOLOUR_DOUBLE, RECOLOUR_ADD])
    );

    /// The identity table on the GPU (colour_composition §4.1, Multiply column; render_gui_spec §13): a node with no
    /// occupant, or an input absent, is absent, and what reads only it reads nothing; a combiner multiplies the
    /// inputs that are present; a reroute passes its input on.
    fn check_identities(mid_grey: f32) {
        let h = gpu();
        let mut colour_none = layered(COLOUR_CONST, VALUE_HALF, &[]);
        colour_none[2].occupant = Occupant::None;
        assert_rgb(
            shade_rgb(&h, colour_none),
            [0.5; 3],
            "colour None: the value alone, as a grey",
        );
        let mut value_none = layered(COLOUR_CONST, VALUE_HALF, &[]);
        value_none[3].occupant = Occupant::None;
        assert_rgb(
            shade_rgb(&h, value_none),
            [0.2, 0.4, 0.6],
            "value None: the colour alone",
        );
        let mut both = layered(COLOUR_CONST, VALUE_HALF, &[]);
        both[2].occupant = Occupant::None;
        both[3].occupant = Occupant::None;
        // OKLab (0.6, 0, 0) in linear RGB is 0.6³ per channel: Ottosson's inverse rows each sum to 1.
        assert_rgb(
            shade_rgb(&h, both),
            [mid_grey; 3],
            "both None: mid-grey OKLab(0.6,0,0)",
        );
        let mut recolour_none = layered(COLOUR_CONST, VALUE_HALF, &[RECOLOUR_ADD, RECOLOUR_DOUBLE]);
        recolour_none[5] = n(Kind::Map, Occupant::None, &[Some(4)]);
        assert_rgb(
            shade_rgb(&h, recolour_none),
            [mid_grey; 3],
            "a None recolour: it and the recolour that reads only it are absent",
        );
        let mut rerouted = layered(COLOUR_CONST, VALUE_HALF, &[RECOLOUR_ADD, RECOLOUR_DOUBLE]);
        rerouted[5] = n(Kind::Reroute, Occupant::None, &[Some(4)]);
        assert_rgb(
            shade_rgb(&h, rerouted),
            [0.2, 0.4, 0.6],
            "a reroute passes its colour on",
        );
        // A dangling field input is the identity (render_gui_spec §13): the colour unwired is a colour None.
        let mut dangling = layered(COLOUR_CONST, VALUE_HALF, &[]);
        dangling[2].inputs = vec![None];
        assert_rgb(
            shade_rgb(&h, dangling),
            [0.5; 3],
            "a dangling colour input: the value alone",
        );
        // A recolour with no colour wired is absent.
        let mut unwired = layered(COLOUR_CONST, VALUE_HALF, &[RECOLOUR_ADD]);
        unwired[5].inputs = vec![None, None];
        assert_rgb(
            shade_rgb(&h, unwired),
            [mid_grey; 3],
            "a recolour with no colour: absent",
        );
    }

    #[test]
    fn graph_none_is_the_identity() {
        check_identities(0.216);
    }

    negative_control!(
        graph_none_is_the_identity,
        "a mid-grey of OKLab L 0.5 instead of 0.6 is not the doc's grey",
        expected = "both None",
        check_identities(0.125)
    );

    /// Field inputs arrive by port: the colour's two inputs show which source feeds which port.
    fn check_ports(first: usize, second: usize) {
        const TWO: &str = "// @input a\n// @input b\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(ctx.inputs[0].x, ctx.inputs[1].x, 0.0); }";
        let g = vec![
            n(Kind::Source, src_const(0.25), &[]),
            n(Kind::Source, src_const(0.75), &[]),
            n(Kind::Map, custom(TWO), &[Some(first), Some(second)]),
            n(Kind::Out, Occupant::None, &[Some(2)]),
        ];
        assert_rgb(
            shade_rgb(&gpu(), g),
            [0.75, 0.25, 0.0],
            "port 0 from the 0.75 source, port 1 from the 0.25 source",
        );
    }

    #[test]
    fn graph_field_inputs_arrive_by_port() {
        check_ports(1, 0);
    }

    negative_control!(
        graph_field_inputs_arrive_by_port,
        "the sources wired the other way round",
        expected = "the graph gives",
        check_ports(0, 1)
    );

    // ── one compile path ───────────────────────────────────────────────────────────────────────────────

    fn one_path(text: &str) -> (String, String) {
        let with = |combiner: Occupant| {
            let g = vec![
                n(Kind::Source, src_const(0.5), &[]),
                n(Kind::Map, custom(COLOUR_SHOW), &[Some(0)]),
                n(Kind::Combiner, combiner, &[Some(1)]),
                n(Kind::Out, Occupant::None, &[Some(2)]),
            ];
            assemble::assemble(&stain(g), Tier::FULL)
                .unwrap_or_else(|e| panic!("{e}"))
                .source
        };
        (with(pass_through()), with(custom(text)))
    }

    /// `source` with its `//` comments removed: a node's label comment names its occupant, which is not compiled.
    fn code(source: &str) -> String {
        source
            .lines()
            .map(|l| l.split("//").next().unwrap_or("").trim_end())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn check_one_path(text: &str) {
        let (builtin, user) = one_path(text);
        let (builtin, user) = (code(&builtin), code(&user));
        assert!(
            builtin == user,
            "the built-in and a custom of its text assemble differently: a second path"
        );
    }

    #[test]
    fn one_path_a_builtin_is_a_custom_of_its_text() {
        let text = render::registry::named(Kind::Combiner, "pass_through")
            .map(|e| e.source.as_str())
            .expect("the built-in pass-through");
        check_one_path(text);
        // A built-in id that is no file is refused, never silently substituted.
        let g = vec![
            n(
                Kind::Combiner,
                Occupant::Named("no_such_combiner".into()),
                &[None],
            ),
            n(Kind::Out, Occupant::None, &[Some(0)]),
        ];
        assert!(Stain::new(g).is_err(), "an unknown built-in is accepted");
    }

    negative_control!(
        one_path_a_builtin_is_a_custom_of_its_text,
        "a custom multiply is not the pass-through",
        expected = "a second path",
        check_one_path(COMBINE_MUL)
    );

    // ── any field at any tier ───────────────────────────────────────────────────────────────────────────

    /// Plain member access to the three fields of the requirement's verify.
    const READS_THREE: &str = r"
    fn colour(ctx: Ctx) -> vec3<f32> { handles_validity();
        let w = ctx.sample.word;
        return vec3<f32>(ctx.sample.ftle, ctx.sample.ensemble_spread, bitcast<f32>(w.x ^ w.w));
    }
    ";

    /// The canonical quiet NaN (lowering Part 3a).
    const QNAN: u32 = 0x7FC0_0000;
    /// The unbound word (lowering Part 3a, `FGW_UNBOUND`).
    const UNBOUND: [u32; 4] = [0, 0, 0, 0xFE00_0000];
    /// A bound word of our own.
    const BOUND: [u32; 4] = [3, 0, 0, 0x0400_0000];

    fn check_reads_any_tier(colour: &str) {
        let h = gpu();
        let g = vec![
            n(Kind::Source, src_const(0.0), &[]),
            n(Kind::Map, custom(colour), &[Some(0)]),
            n(Kind::Out, Occupant::None, &[Some(1)]),
        ];
        for tier in Tier::ALL {
            let f = assemble::assemble(&stain(g.clone()), tier)
                .unwrap_or_else(|e| panic!("{tier:?}: does not assemble: {e}"));
            for e in [0u32, 1] {
                let px = draw(&h, &(f.source.clone() + ENTRY), tier, e, &[], BOUND);
                if tier.has_ftle {
                    let ftle = f32::from_bits(px[0]);
                    assert!(
                        (ftle - 2.0).abs() <= 1e-5,
                        "{tier:?}, E = {e}: ftle reads {ftle}, payload §5 gives 2"
                    );
                } else {
                    assert_eq!(
                        px[0], QNAN,
                        "{tier:?}: a tier-absent ftle is not the canonical NaN"
                    );
                }
                let spread = if e >= 1 { 0.25f32.to_bits() } else { QNAN };
                assert_eq!(
                    px[1], spread,
                    "{tier:?}, E = {e}: ensemble_spread reads {:#x}",
                    px[1]
                );
                let word = if tier.has_word { BOUND } else { UNBOUND };
                assert_eq!(
                    px[2],
                    word[0] ^ word[3],
                    "{tier:?}: the word reads {:#x}",
                    px[2]
                );
            }
        }
    }

    #[test]
    fn custom_reads_any_tier_by_member_access() {
        check_reads_any_tier(READS_THREE);
    }

    negative_control!(
        custom_reads_any_tier_by_member_access,
        "a colour that ignores the word reads the same at every tier",
        expected = "the word reads",
        check_reads_any_tier(
            &READS_THREE.replace("bitcast<f32>(w.x ^ w.w)", "bitcast<f32>(0x04000003u)")
        )
    );

    // ── the field set ───────────────────────────────────────────────────────────────────────────────────────────

    fn reader(source: Occupant) -> Vec<Node> {
        vec![
            n(Kind::Source, source, &[]),
            n(Kind::Map, custom(COLOUR_SHOW), &[Some(0)]),
            n(Kind::Out, Occupant::None, &[Some(1)]),
        ]
    }

    fn check_field_set(source: Occupant, want: &[&str]) {
        for tier in Tier::ALL {
            let got = assemble::field_set(&stain(reader(source.clone())), tier)
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                got, want,
                "{tier:?}: the field set is not what the stain reads"
            );
        }
    }

    #[test]
    fn assemble_field_set_is_what_the_stain_reads() {
        check_field_set(Occupant::Field("ftle".into()), &["ftle"]);
        check_field_set(
            custom(
                "fn source(ctx: Ctx) -> Field { return Field(f32(ctx.sample.word.w), 0.0, 0.0, 0.0); }",
            ),
            &["word.w"],
        );
        check_field_set(src_const(0.5), &[]);
    }

    negative_control!(
        assemble_field_set_is_what_the_stain_reads,
        "an ftle reader's set is not empty",
        expected = "the field set is not what the stain reads",
        check_field_set(Occupant::Field("ftle".into()), &[])
    );

    fn check_unfilled(fields: &[&str]) {
        let s = stain(reader(Occupant::Field("ftle".into())));
        match assemble::assemble_reading(&s, Tier::FULL, fields) {
            Err(AssembleError::UnfilledField(f)) => assert_eq!(f, "ftle"),
            Err(e) => panic!("refused, but not for the unfilled field: {e}"),
            Ok(_) => panic!("assembled a stain whose read side leaves `ftle` unfilled"),
        }
    }

    #[test]
    fn assemble_field_set_missing_a_read_field_is_refused() {
        check_unfilled(&[]);
        check_unfilled(&["ensemble_spread", "word"]);
    }

    negative_control!(
        assemble_field_set_missing_a_read_field_is_refused,
        "a set holding ftle is assembled",
        expected = "assembled a stain whose read side leaves",
        check_unfilled(&["ftle"])
    );

    /// The stored members naga's MSL loads from `simstate_buffer[…].<member>`, `(whole)` for a whole-struct load, and
    /// whether it touches `word_buffer` at all.
    fn msl_members(source: &str) -> (Vec<String>, bool) {
        use naga::valid::{Capabilities, ValidationFlags, Validator};
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{e}"));
        let info = Validator::new(
            ValidationFlags::all(),
            Capabilities::default() | Capabilities::SHADER_FLOAT16_IN_FLOAT32,
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
        // MSL 3.2, the version the compute entry point targets (`engine::compute`).
        let options = naga::back::msl::Options {
            lang_version: (3, 2),
            ..Default::default()
        };
        let msl = naga::back::msl::write_string(&module, &info, &options, &Default::default())
            .unwrap_or_else(|e| panic!("MSL: {e}"))
            .0;
        let mut out = Vec::new();
        let key = "simstate_buffer[";
        let mut from = 0;
        while let Some(at) = msl[from..].find(key) {
            let mut i = from + at + key.len();
            let mut depth = 1;
            let bytes = msl.as_bytes();
            while depth > 0 {
                match bytes[i] {
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    _ => {}
                }
                i += 1;
            }
            let rest = &msl[i..];
            let member = rest.strip_prefix('.').map_or("(whole)".to_owned(), |r| {
                r.chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect()
            });
            out.push(member);
            from = i;
        }
        out.sort();
        out.dedup();
        (out, msl.contains("word_buffer["))
    }

    /// Stored members `ftle` does not need (payload §5: ftle reads S, the shadow, the state, t_end_step and the
    /// descriptor; never these).
    const NOT_FOR_FTLE: [&str; 5] = ["theta", "mean_y", "C_ty", "E_0", "Lz_0"];

    fn check_ftle_loads(fields: Option<&[&str]>) {
        let s = stain(reader(Occupant::Field("ftle".into())));
        let f = match fields {
            None => assemble::assemble(&s, Tier::FULL),
            Some(fields) => assemble::assemble_reading(&s, Tier::FULL, fields),
        }
        .unwrap_or_else(|e| panic!("{e}"));
        let (members, word) = msl_members(&(f.source + ENTRY));
        assert!(
            !members.is_empty(),
            "the ftle reader loads nothing: the check cannot see loads"
        );
        assert!(
            !members.contains(&"(whole)".to_owned()),
            "the whole stored struct is loaded at once"
        );
        for m in NOT_FOR_FTLE {
            assert!(
                !members.iter().any(|x| x.starts_with(m)),
                "an ftle-only stain loads `{m}`, which ftle never needs: {members:?}"
            );
        }
        assert!(
            !word,
            "an ftle reader loads the word, which ftle never needs"
        );
    }

    #[test]
    fn assemble_field_set_an_ftle_stain_loads_only_ftles_members() {
        assert!(
            every_field().contains(&"ftle".to_owned()),
            "ftle is a read-side field"
        );
        check_ftle_loads(None);
    }

    negative_control!(
        assemble_field_set_an_ftle_stain_loads_only_ftles_members,
        "the same stain with every field filled loads every stored member",
        expected = "which ftle never needs",
        check_ftle_loads(Some(
            &every_field().iter().map(String::as_str).collect::<Vec<_>>()
        ))
    );

    /// Every read-side field, the full fill.
    fn every_field() -> Vec<String> {
        let l = ledger::payload::ledger();
        let entries = ledger::gen::validate(&l).expect("the ledger validates");
        read::fields(&l.words, &entries)
    }

    // ── slot signatures ────────────────────────────────────────────────────────────────────────────────

    fn slot_stain(kind: Kind, text: &str) -> Result<Stain, AssembleError> {
        let mut g = vec![n(Kind::Source, src_const(0.5), &[])];
        match kind {
            Kind::Map if text.contains("fn recolour") => {
                g.push(n(Kind::Map, custom(COLOUR_SHOW), &[Some(0)]));
                g.push(n(Kind::Map, custom(text), &[Some(1), Some(0)]));
            }
            Kind::Map => g.push(n(Kind::Map, custom(text), &[Some(0)])),
            Kind::Combiner => {
                g.push(n(Kind::Map, custom(COLOUR_SHOW), &[Some(0)]));
                g.push(n(Kind::Combiner, custom(text), &[Some(1)]));
            }
            _ => unreachable!(),
        }
        g.push(n(Kind::Out, Occupant::None, &[Some(g.len() - 1)]));
        let s = Stain::new(g)?;
        assemble::assemble(&s, Tier::FULL)?;
        Ok(s)
    }

    fn check_signatures(bad: &[(Kind, &str)]) {
        for &(kind, text) in bad {
            assert!(
                slot_stain(kind, text).is_err(),
                "a {kind:?} occupant `{text}` is accepted: the slot contract is colour → vec3 linear RGB, value → f32, combine → vec3"
            );
        }
    }

    #[test]
    fn slot_colour_is_vec3_and_value_is_f32() {
        slot_stain(Kind::Map, COLOUR_SHOW).unwrap_or_else(|e| panic!("{e}"));
        slot_stain(Kind::Map, VALUE_SHOW).unwrap_or_else(|e| panic!("{e}"));
        slot_stain(Kind::Map, RECOLOUR_ADD).unwrap_or_else(|e| panic!("{e}"));
        slot_stain(Kind::Combiner, COMBINE_MUL).unwrap_or_else(|e| panic!("{e}"));
        check_signatures(&[
            (
                Kind::Map,
                "fn colour(ctx: Ctx) -> vec4<f32> { return vec4<f32>(1.0); }",
            ),
            (Kind::Map, "fn colour(ctx: Ctx) -> f32 { return 1.0; }"),
            (
                Kind::Map,
                "fn colour(ctx: Ctx) -> vec3<u32> { return vec3<u32>(1u); }",
            ),
            (
                Kind::Map,
                "fn brightness(ctx: Ctx) -> f32 { handles_validity(); return 1.0; }",
            ),
            (
                Kind::Map,
                "fn value(ctx: Ctx) -> vec3<f32> { return vec3<f32>(1.0); }",
            ),
            (Kind::Map, "fn value(ctx: Ctx) -> u32 { return 1u; }"),
            (
                Kind::Map,
                "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> f32 { return rgb.x; }",
            ),
            (
                Kind::Combiner,
                "fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> { return rgb * b; }",
            ),
            (Kind::Combiner, COLOUR_SHOW),
        ]);
    }

    negative_control!(
        slot_colour_is_vec3_and_value_is_f32,
        "a well-typed colour offered as a bad one",
        expected = "is accepted",
        check_signatures(&[(Kind::Map, COLOUR_SHOW)])
    );

    // ── the canonical form's hash ──────────────────────────────────────────────────────────────────────

    /// FNV-1a, 64-bit (offset basis 0xcbf29ce484222325, prime 0x100000001b3), written here from its definition.
    fn fnv1a64(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    /// One graph built three ways: the layered order; the sources and nodes listed differently (the value's source
    /// first, the value before the colour); and with a dead source, a dead colour and a reroute in the chain.
    fn one_graph_three_ways() -> [Vec<Node>; 3] {
        let a = layered(COLOUR_SHOW, VALUE_SHOW, &[RECOLOUR_ADD, RECOLOUR_DOUBLE]);
        let b = vec![
            n(Kind::Source, src_const(0.7), &[]),
            n(Kind::Map, custom(VALUE_SHOW), &[Some(0)]),
            n(Kind::Source, src_const(0.3), &[]),
            n(Kind::Map, custom(COLOUR_SHOW), &[Some(2)]),
            n(Kind::Combiner, custom(COMBINE_MUL), &[Some(3), Some(1)]),
            recolour(RECOLOUR_ADD, 4),
            recolour(RECOLOUR_DOUBLE, 5),
            n(Kind::Out, Occupant::None, &[Some(6)]),
        ];
        let c = vec![
            n(Kind::Source, src_const(0.9), &[]),
            n(Kind::Source, src_const(0.3), &[]),
            n(Kind::Map, custom(COLOUR_CONST), &[Some(0)]),
            n(Kind::Source, src_const(0.7), &[]),
            n(Kind::Map, custom(COLOUR_SHOW), &[Some(1)]),
            n(Kind::Map, custom(VALUE_SHOW), &[Some(3)]),
            n(Kind::Combiner, custom(COMBINE_MUL), &[Some(4), Some(5)]),
            recolour(RECOLOUR_ADD, 6),
            n(Kind::Reroute, Occupant::None, &[Some(7)]),
            recolour(RECOLOUR_DOUBLE, 8),
            n(Kind::Out, Occupant::None, &[Some(9)]),
        ];
        [a, b, c]
    }

    /// Graphs that differ from [`one_graph_three_ways`]'s and from one another in what renders.
    fn different_graphs() -> Vec<(&'static str, Vec<Node>)> {
        let both = || layered(COLOUR_SHOW, VALUE_SHOW, &[RECOLOUR_ADD, RECOLOUR_DOUBLE]);
        let mut swapped = both();
        swapped[2].inputs = vec![Some(1)];
        swapped[3].inputs = vec![Some(0)];
        let mut shared = both();
        shared[3].inputs = vec![Some(0)];
        let mut field = both();
        field[0].occupant = Occupant::Field("ftle".into());
        let mut field2 = field.clone();
        field2[0].occupant = Occupant::Field("theta".into());
        vec![
            ("the reference", both()),
            (
                "the recolours swapped",
                layered(COLOUR_SHOW, VALUE_SHOW, &[RECOLOUR_DOUBLE, RECOLOUR_ADD]),
            ),
            (
                "one recolour",
                layered(COLOUR_SHOW, VALUE_SHOW, &[RECOLOUR_ADD]),
            ),
            ("no recolour", layered(COLOUR_SHOW, VALUE_SHOW, &[])),
            (
                "another colour",
                layered(COLOUR_CONST, VALUE_SHOW, &[RECOLOUR_ADD, RECOLOUR_DOUBLE]),
            ),
            ("the sources swapped between colour and value", swapped),
            ("one source shared", shared),
            ("a built-in field source", field),
            ("another built-in field source", field2),
            ("value None", {
                let mut g = both();
                g[3].occupant = Occupant::None;
                g
            }),
            ("a recolour of None", {
                let mut g = both();
                g[5] = n(Kind::Map, Occupant::None, &[Some(4)]);
                g[6].inputs = vec![Some(5), None];
                g
            }),
            (
                "the custom text differs by a space",
                layered(
                    &COLOUR_SHOW.replace("{ ", "{  "),
                    VALUE_SHOW,
                    &[RECOLOUR_ADD, RECOLOUR_DOUBLE],
                ),
            ),
        ]
    }

    fn key(g: Vec<Node>) -> (u64, String) {
        let c = stain(g).canonical();
        (c.fragment_key(), c.text())
    }

    fn check_equal(graphs: &[Vec<Node>]) {
        let (k0, t0) = key(graphs[0].clone());
        let s0 = assemble::assemble(&stain(graphs[0].clone()), Tier::FULL)
            .unwrap()
            .source;
        for (i, g) in graphs.iter().enumerate().skip(1) {
            let (k, t) = key(g.clone());
            assert!(
                k == k0 && t == t0,
                "construction {i} of one graph hashes differently:\n{t0}\n{t}"
            );
            let s = assemble::assemble(&stain(g.clone()), Tier::FULL)
                .unwrap()
                .source;
            assert!(
                s == s0,
                "construction {i} of one graph assembles differently"
            );
        }
    }

    #[test]
    fn canonical_hash_one_graph_built_differently_hashes_equal() {
        check_equal(&one_graph_three_ways());
    }

    negative_control!(
        canonical_hash_one_graph_built_differently_hashes_equal,
        "a graph with its recolours swapped is offered as a construction of the same graph",
        expected = "hashes differently",
        check_equal(&[
            layered(COLOUR_SHOW, VALUE_SHOW, &[RECOLOUR_ADD, RECOLOUR_DOUBLE]),
            layered(COLOUR_SHOW, VALUE_SHOW, &[RECOLOUR_DOUBLE, RECOLOUR_ADD]),
        ])
    );

    fn check_distinct(graphs: Vec<(&'static str, Vec<Node>)>) {
        let keys: Vec<(&str, u64, String)> = graphs
            .into_iter()
            .map(|(w, g)| {
                let (k, t) = key(g);
                (w, k, t)
            })
            .collect();
        for (i, a) in keys.iter().enumerate() {
            assert_eq!(
                a.1,
                fnv1a64(a.2.as_bytes()),
                "{}: the key is not the FNV-1a 64 of the form's text",
                a.0
            );
            for b in &keys[i + 1..] {
                assert!(a.1 != b.1, "{} and {} hash equal", a.0, b.0);
            }
        }
    }

    #[test]
    fn canonical_hash_backbone_different_graphs_hash_differently() {
        check_distinct(different_graphs());
    }

    negative_control!(
        canonical_hash_backbone_different_graphs_hash_differently,
        "two constructions of one graph are offered as different graphs",
        expected = "hash equal",
        check_distinct(vec![
            ("construction a", one_graph_three_ways()[0].clone()),
            ("construction c", one_graph_three_ways()[2].clone()),
        ])
    );

    /// Lowering Part 5's text, written out by hand for a small live graph: a field source, a colour, a recolour with
    /// its field input absent, OUT. Order: sources, colour, recolour, OUT; inputs by position; JCS keys sorted.
    fn check_text(want: &str) {
        let g = vec![
            n(Kind::Source, Occupant::Field("ftle".into()), &[]),
            n(Kind::Map, custom(COLOUR_SHOW), &[Some(0)]),
            recolour(RECOLOUR_ADD, 1),
            n(Kind::Out, Occupant::None, &[Some(2)]),
        ];
        let (k, t) = key(g);
        assert_eq!(t, want, "the canonical text is not lowering Part 5's");
        assert_eq!(k, fnv1a64(want.as_bytes()));
    }

    /// A shipped source's or a field's code as the key writes it: its text, descriptive lines removed, as a JSON string.
    fn code_json(kind: Kind, occupant: &Occupant) -> String {
        let text = assemble::occupant_code(kind, occupant)
            .unwrap()
            .expect("an occupant with code");
        serde_json::to_string(&assemble::key_text(&text)).unwrap()
    }

    fn smallest_text() -> String {
        format!(
            concat!(
                r#"{{"nodes":["#,
                r#"{{"inputs":[],"kind":"source","occupant":{{"code":{}}}}},"#,
                r#"{{"inputs":[0],"kind":"map","occupant":{{"code":"fn colour(ctx: Ctx) -> vec3<f32> {{ handles_validity(); return vec3<f32>(ctx.inputs[0].x); }}"}}}},"#,
                r#"{{"inputs":[1,null],"kind":"map","occupant":{{"code":{}}}}},"#,
                r#"{{"inputs":[2],"kind":"out","occupant":null}}"#,
                r#"]}}"#
            ),
            code_json(Kind::Source, &Occupant::Field("ftle".into())),
            code_json(Kind::Map, &custom(RECOLOUR_ADD)),
        )
    }

    #[test]
    fn canonical_hash_backbone_text_is_the_defined_form() {
        check_text(&smallest_text());
    }

    negative_control!(
        canonical_hash_backbone_text_is_the_defined_form,
        "an absent input written as omitted",
        expected = "the canonical text is not lowering Part 5's",
        check_text(&smallest_text().replace("[1,null]", "[1]"))
    );

    // ── the declaration format ────────────────────────────────────────────────────────────────────────────

    fn check_parses() {
        let d = Declaration::parse(
            "  // @uniform gain: f32 = 0.5 [0.0, 2.0]\n\
             // @uniform tint: vec3<f32> = (1.0, 0.5, 0.25)\n\
             // @uniform count: u32 = 3\n\
             // @input a [0.0, 6.5]\n\
             // @input b\n\
             // an ordinary comment is not a declaration\n\
             fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(0.0); }",
        )
        .unwrap_or_else(|e| panic!("the worked format is refused: {e}"));
        assert_eq!(d.uniforms.len(), 3);
        assert_eq!(d.uniforms[0].name, "gain");
        assert_eq!(d.uniforms[0].ty, UniformType::F32);
        assert_eq!(d.uniforms[0].default, vec![0.5]);
        assert_eq!(d.uniforms[0].range, Some((0.0, 2.0)));
        assert_eq!(d.uniforms[1].ty, UniformType::Vec3);
        assert_eq!(d.uniforms[1].default, vec![1.0, 0.5, 0.25]);
        assert_eq!(d.uniforms[1].range, None);
        assert_eq!(d.uniforms[2].ty, UniformType::U32);
        assert_eq!(d.inputs.len(), 2);
        assert_eq!(d.inputs[0].name, "a");
        assert_eq!(d.inputs[0].domain, Some((0.0, 6.5)));
        assert_eq!(d.inputs[1].name, "b");
        assert_eq!(
            d.inputs[1].domain, None,
            "an input with no bracket inherits the manifest's domain"
        );
    }

    fn check_refused_declarations(lines: &[&str]) {
        for line in lines {
            assert!(
                Declaration::parse(line).is_err(),
                "`{line}` is accepted, but gui_state_contract §3 refuses it"
            );
        }
    }

    #[test]
    fn declaration_the_format_parses_and_refuses() {
        check_parses();
        check_refused_declarations(&[
            "// @unifrom gain: f32 = 0.5",
            "// @output x",
            "// @uniform gain: f32 = 3.0 [0.0, 2.0]",
            "// @uniform gain: f32 = 0.5 [2.0, 0.0]",
            "// @uniform gain: f32 = 0.5 [1.0, 1.0]",
            "// @uniform tint: vec3<f32> = (1.0, 0.5, 0.25) [0.0, 1.0]",
            "// @uniform tint: vec3<f32> = (1.0, 0.5)",
            "// @uniform k: i32 = 1.5",
            "// @uniform k: u32 = -1",
            "// @uniform k: f64 = 1.0",
            "// @uniform k: f32 = 1.0f",
            "// @uniform 1k: f32 = 1.0",
            "// @uniform k: f32 = 1.0\n// @uniform k: f32 = 2.0",
            "// @input a\n// @input a",
            "// @uniform k: f32",
        ]);
    }

    negative_control!(
        declaration_the_format_parses_and_refuses,
        "a well-formed declaration offered as a refused one",
        expected = "is accepted, but",
        check_refused_declarations(&["// @uniform gain: f32 = 0.5 [0.0, 2.0]"])
    );

    /// Whether a node of `kind` takes `count` declared inputs on top of the slot function `body`.
    fn input_count_ok(kind: Kind, body: &str, count: usize) -> bool {
        let decls: String = (0..count).map(|k| format!("// @input i{k}\n")).collect();
        assemble::declaration(kind, &custom(&format!("{decls}{body}"))).is_ok()
    }

    fn check_input_bounds(colour_most: usize) {
        let colour =
            "fn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return vec3<f32>(0.0); }";
        let value = "fn value(ctx: Ctx) -> f32 { handles_validity(); return 0.0; }";
        let recolour = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; }";
        let measure = "fn measure(ctx: Ctx, rgb: vec3<f32>) -> f32 { return rgb.x; }";
        let math = "fn math(ctx: Ctx) -> f32 { return 0.0; }";
        let source = "fn source(ctx: Ctx) -> Field { return Field(0.0); }";
        let combine = "fn combine(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }";
        for (kind, body, most) in [
            (Kind::Map, colour, colour_most),
            (Kind::Map, value, 8),
            (Kind::Map, recolour, 8),
            (Kind::Map, measure, 8),
            (Kind::Math, math, 8),
            (Kind::Source, source, 0),
            (Kind::Combiner, combine, 0),
        ] {
            assert!(
                input_count_ok(kind, body, most),
                "{kind:?} `{body}` with {most} inputs refused"
            );
            assert!(
                !input_count_ok(kind, body, most + 1),
                "{kind:?} `{body}` with {} inputs accepted; gui_state_contract §3 bounds it at {most}",
                most + 1
            );
        }
        // A map that declares no input has one, `field`, inherited.
        let d = assemble::declaration(Kind::Map, &custom(value)).unwrap();
        assert_eq!(d.inputs.len(), 1);
        assert_eq!(d.inputs[0].name, "field");
        assert_eq!(d.inputs[0].domain, None);
    }

    #[test]
    fn declaration_input_counts_per_kind() {
        check_input_bounds(8);
    }

    negative_control!(
        declaration_input_counts_per_kind,
        "a colour bound at seven inputs",
        expected = "inputs accepted",
        check_input_bounds(7)
    );

    /// A declared uniform, read as `uniforms.<name>`, reaches the GPU from the block the assembler declares, in group 0 at
    /// the binding after the prelude's.
    fn check_uniform(value: f32, want: f32) {
        let colour = "// @uniform gain: f32 = 0.5 [0.0, 1.0]\n// @uniform tint: vec3<f32> = (1.0, 1.0, 1.0)\nfn colour(ctx: Ctx) -> vec3<f32> { handles_validity(); return uniforms.tint * uniforms.gain; }";
        let g = vec![
            n(Kind::Source, src_const(0.0), &[]),
            n(Kind::Map, custom(colour), &[Some(0)]),
            n(Kind::Out, Occupant::None, &[Some(1)]),
        ];
        let f = assemble::assemble(&stain(g), Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(f.uniforms.len(), 1, "one node declares uniforms");
        let block = &f.uniforms[0];
        let p = prelude::uniforms_binding();
        assert_eq!((block.group, block.binding), (p.group, p.binding + 1));
        let names: Vec<&str> = block.uniforms.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(
            names,
            ["gain", "tint"],
            "the block holds the entries in declaration order"
        );
        // WGSL uniform layout: f32 at 0, vec3<f32> at 16 (align 16); 32 bytes.
        let words = vec![
            value.to_bits(),
            0,
            0,
            0,
            1.0f32.to_bits(),
            0.5f32.to_bits(),
            0.25f32.to_bits(),
            0,
        ];
        let px = rgb(draw(
            &gpu(),
            &(f.source + ENTRY),
            Tier::FULL,
            0,
            &[words],
            [0; 4],
        ));
        assert_rgb(
            px,
            [want, want * 0.5, want * 0.25],
            "the node's uniforms as bound",
        );
    }

    #[test]
    fn declaration_a_uniform_reaches_the_gpu() {
        check_uniform(0.8, 0.8);
    }

    negative_control!(
        declaration_a_uniform_reaches_the_gpu,
        "the bound gain is not the default",
        expected = "the graph gives",
        check_uniform(0.8, 0.5)
    );
}
