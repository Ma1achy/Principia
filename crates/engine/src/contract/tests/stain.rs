//! The stain graph model (render_gui_spec Part II §3 to §7, §15; gui_state_contract §5; colour_composition §9.4; R-64,
//! R-52, R-546): its node kinds' ports, its fixed singletons, its wire rules and its serialisation with `RenderState`,
//! and the custom-stop ramp. Each test registers its negative control (R-176).
//!
//! - `stain_node_kinds` (REQ-GUI-021): each kind's in-ports and out-ports are §3.1's row.
//! - `stain_out_singleton` (REQ-GUI-022): adding, deleting or duplicating `OUT` is refused, and the graph always holds
//!   one; every other kind is added, duplicated and deleted freely.
//! - `stain_wires_acyclic` (REQ-GUI-023, a property): over random wire sequences the graph stays acyclic, every
//!   accepted wire is in the graph, and a wire that would close a cycle is refused.
//! - `stain_wire_types` (REQ-GUI-025): a wire that does not fit its port is accepted and is a problem on the node it
//!   enters, read as unwired; matching drops attach clean; a value into a colour port is grey; a categorical field
//!   drops onto a gradient map.
//! - `stain_port_arity` (REQ-GUI-026): a second wire on an in-port replaces the first; an out-port feeds five.
//! - `stain_renderstate_roundtrip` (REQ-GUI-016): a graph round-trips through `RenderState`; picking an occupant is one
//!   `SetField`, one undo entry.
//! - `stain_custom_stop_ramp` (REQ-COL-140): a ramp round-trips through `RenderState` and evaluates as §9.4 defines it,
//!   interpolated in OKLab, clamped, or wrapped where cyclic.
//! - `stain_ramp_wrap_is_finite` (REQ-COL-140, a property): a cyclic ramp's wrap holds at stops on or a hair from the
//!   ends, and every finite `t` on a valid cyclic ramp gives a finite colour within its stops' colours.
//! - `stain_custom_stop_ramp_ab_bound` (REQ-COL-140): a stop's OKLab `a` and `b` at `±1` are accepted and give a
//!   finite colour at every `t`; one ulp past, or the opposite-sign `f64::MAX` extremes, are refused.
//! - `stain_custom_stop_ramp_endpoints_exact` (REQ-COL-140): the interpolation is exact at its ends, where the cyclic
//!   wrap's `u` rounds to 1.
//!
//! The graphs, fields, ramps and `t` values are test inputs, not register constants (REQ-SYS-082).

use std::collections::BTreeSet;

use proptest::prelude::*;
use render::assemble::{self, Subtype as FieldSubtype};

use crate::contract::interface::EngineInterface;
use crate::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
use crate::contract::set_field::{Edit, RenderField, SetField};
use crate::contract::sim_config::{
    Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality, SimConfig,
    Slice, SliceFrame, Window, Z_Q3,
};
use crate::contract::stain::edit::{apply, Action, Refusal, StainEdit};
use crate::contract::stain::graph::{NodeId, NodeKind, Occupant, StainGraph};
use crate::contract::stain::ports::{Direction, Port, PortType, Ports, Quotient, Subtype};
use crate::contract::stain::ramp::{oklab_to_linear, Ramp, Stop};
use crate::contract::store::{stain_graph, StateStore};

/// The id [`StainGraph::new`] gives `OUT`.
const OUT: NodeId = NodeId(0);

/// A colour occupant declaring three field inputs.
const COLOUR3: &str = "// @input a
// @input b
// @input c
fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x, ctx.inputs[1].x, ctx.inputs[2].x); }
";

/// A recolour occupant declaring two field inputs after its colour.
const POST2: &str = "// @input m
// @input n
fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * ctx.inputs[0].x * ctx.inputs[1].x; }
";

/// A colour occupant showing its one field input as grey: not the identity, so it is live in the canonical form.
const SHOW: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }";

/// The shipped combiner that multiplies its inputs: a combiner with no occupant is the identity and gives nothing.
fn multiply() -> Occupant {
    Occupant::Named("multiply".to_owned())
}

/// A recolour occupant declaring no input: its one field input is the default, and it is live (it halves its colour).
const HALVE: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 0.5; }";

/// A value occupant declaring one uniform, `gain`, in `[0, 4]`.
const GAIN: &str = "// @uniform gain: f32 = 1.0 [0.0, 4.0]
fn value(ctx: Ctx) -> f32 { return ctx.inputs[0].x * uniforms.gain; }
";

fn custom(text: &str) -> Occupant {
    Occupant::Custom(text.to_owned())
}

/// A source of the field `f`.
fn field(f: &str) -> Occupant {
    Occupant::Field(f.to_owned())
}

/// The first field a built-in source reads whose subtype is `want`.
fn field_of(want: FieldSubtype) -> String {
    assemble::source_fields()
        .expect("the ledger's fields")
        .into_iter()
        .find(|f| assemble::field_subtype(f) == Ok(want))
        .unwrap_or_else(|| panic!("no source field is {want:?}"))
}

/// `edit` applied to `g`, accepted: the graph its `SetField` writes.
fn accepted(g: &StainGraph, edit: StainEdit) -> StainGraph {
    let set = apply(g, &edit).unwrap_or_else(|r| panic!("{edit:?} was refused: {r}"));
    match set.edit {
        Edit::Render(RenderField::StainGraph(next)) => next,
        other => panic!("{edit:?} wrote {other:?}, not the stain graph"),
    }
}

/// `g` with a node of `kind` holding `occupant` added, and the new node's id.
fn add(g: &StainGraph, kind: NodeKind, occupant: Occupant) -> (StainGraph, NodeId) {
    let next = accepted(g, StainEdit::Add { kind, occupant });
    let id = next.nodes().map(|n| n.id).max().expect("a node");
    (next, id)
}

fn wire(g: &StainGraph, from: NodeId, to: NodeId, port: u32) -> StainGraph {
    accepted(g, StainEdit::Wire { from, to, port })
}

// ----- stain_node_kinds (REQ-GUI-021) -----

/// A port in `direction` of type `ty`.
fn port(direction: Direction, ty: PortType, subtype: Option<Subtype>) -> Port {
    Port {
        direction,
        ty,
        subtype,
    }
}

/// A row of §3.1: the in-port types and the out-port types.
type Row = (Vec<PortType>, Vec<PortType>);

/// Checks node `id`'s ports against `row`: each in-port an in, each out-port an out, the types in order.
fn check_row(g: &StainGraph, id: NodeId, row: &Row) {
    let Ports { inputs, outputs } = g.ports_of(id).expect("the node's ports");
    assert!(
        inputs.iter().all(|p| p.direction == Direction::In),
        "node {}: an in-port is not an in",
        id.0
    );
    assert!(
        outputs.iter().all(|p| p.direction == Direction::Out),
        "node {}: an out-port is not an out",
        id.0
    );
    let got: Row = (
        inputs.iter().map(|p| p.ty).collect(),
        outputs.iter().map(|p| p.ty).collect(),
    );
    assert_eq!(&got, row, "node {}'s ports are not §3.1's row", id.0);
}

/// One node of each kind, a map of each shape (two with declared inputs), an identity map, and §3.1's row for each.
fn kinds() -> (StainGraph, Vec<(NodeId, Row)>) {
    use PortType::{Field, Vec3, F32};
    let g = StainGraph::new();
    let (g, source) = add(&g, NodeKind::Source, field("ftle"));
    let (g, colour) = add(&g, NodeKind::Map, custom(SHOW));
    let (g, colour3) = add(&g, NodeKind::Map, custom(COLOUR3));
    let (g, value) = add(&g, NodeKind::Map, custom(GAIN));
    let (g, combiner) = add(&g, NodeKind::Combiner, Occupant::None);
    let (g, recolour) = add(&g, NodeKind::Map, custom(HALVE));
    let (g, recolour2) = add(&g, NodeKind::Map, custom(POST2));
    let (g, identity) = add(&g, NodeKind::Map, Occupant::None);
    let rows = vec![
        (source, (vec![], vec![Field])),
        (colour, (vec![Field], vec![Vec3])),
        (colour3, (vec![Field, Field, Field], vec![Vec3])),
        (value, (vec![Field], vec![F32])),
        (combiner, (vec![Vec3, Vec3], vec![Vec3])),
        (recolour, (vec![Vec3, Field], vec![Vec3])),
        (recolour2, (vec![Vec3, Field, Field], vec![Vec3])),
        (identity, (vec![Field], vec![])),
        (OUT, (vec![Vec3], vec![])),
    ];
    (g, rows)
}

#[test]
fn stain_node_kinds() {
    let (g, rows) = kinds();
    for (id, row) in &rows {
        check_row(&g, *id, row);
    }
    // A source's out-port carries its field's subtype (§5): a scalar field, then a categorical one.
    let scalar = field_of(FieldSubtype::Scalar);
    let categorical = field_of(FieldSubtype::Categorical);
    for (f, want) in [
        (scalar, Subtype::Scalar),
        (categorical, Subtype::Categorical),
    ] {
        let (g, s) = add(&StainGraph::new(), NodeKind::Source, field(&f));
        let out = g.ports_of(s).expect("ports").outputs;
        assert_eq!(
            out,
            vec![port(Direction::Out, PortType::Field, Some(want))],
            "the source of `{f}`"
        );
    }
    // A custom source states no subtype; no other kind's out-port carries one.
    let (g, s) = add(
        &StainGraph::new(),
        NodeKind::Source,
        custom("fn source(ctx: Ctx) -> Field { return Field(0.5, 0.0, 0.0, 0.0); }"),
    );
    assert_eq!(g.ports_of(s).expect("ports").outputs[0].subtype, None);
    let (h, combiner) = add(&g, NodeKind::Combiner, Occupant::None);
    assert_eq!(
        h.ports_of(combiner).expect("ports").outputs[0].subtype,
        None
    );
    assert!(g.ports_of(NodeId(99)).is_err(), "a missing node has ports");
}

validation::negative_control!(
    stain_node_kinds,
    "the value map checked against the colour map's row (a vec3 out) must fail",
    expected = "ports are not §3.1's row",
    {
        let (g, rows) = kinds();
        let value = rows[3].0;
        check_row(&g, value, &rows[1].1)
    }
);

// ----- stain_out_singleton (REQ-GUI-022) -----

/// Checks that `edit` is refused as a fixed singleton's `action`.
fn check_singleton(g: &StainGraph, edit: StainEdit, action: Action) {
    match apply(g, &edit) {
        Err(Refusal::FixedSingleton { action: a, .. }) if a == action => {}
        other => panic!("{edit:?} was not refused as a fixed singleton: {other:?}"),
    }
}

/// The number of nodes of `kind` in `g`.
fn count(g: &StainGraph, kind: NodeKind) -> usize {
    g.nodes().filter(|n| n.kind == kind).count()
}

#[test]
fn stain_out_singleton() {
    let g = StainGraph::new();
    assert_eq!(g.nodes().map(|n| n.id).collect::<Vec<_>>(), [OUT]);
    check_singleton(
        &g,
        StainEdit::Add {
            kind: NodeKind::Out,
            occupant: Occupant::None,
        },
        Action::Add,
    );
    check_singleton(&g, StainEdit::Delete { node: OUT }, Action::Delete);
    check_singleton(&g, StainEdit::Duplicate { node: OUT }, Action::Duplicate);
    // The graph's own methods refuse it too.
    let mut h = g.clone();
    assert!(h.add(NodeKind::Out, Occupant::None).is_err());
    assert!(h.remove(OUT).is_err());
    assert!(h.duplicate(OUT).is_err());
    assert_eq!(h, g, "a refused edit changed the graph");
    // Every other kind, the combiner included, is added, duplicated and deleted, and through it all one OUT stays.
    let (g, c) = add(&g, NodeKind::Map, custom(SHOW));
    let (g, p) = add(&g, NodeKind::Map, custom(HALVE));
    let (g, m) = add(&g, NodeKind::Combiner, Occupant::None);
    let g = accepted(&g, StainEdit::Duplicate { node: c });
    let copy = g.nodes().map(|n| n.id).max().expect("a node");
    assert_eq!(g.node(copy).expect("the copy").kind, NodeKind::Map);
    let g = accepted(&g, StainEdit::Duplicate { node: m });
    assert_eq!(
        count(&g, NodeKind::Combiner),
        2,
        "the combiner is a singleton"
    );
    let g = accepted(&g, StainEdit::Delete { node: p });
    assert!(g.node(p).is_none(), "the recolour was not deleted");
    let g = accepted(&g, StainEdit::Delete { node: m });
    assert_eq!(count(&g, NodeKind::Combiner), 1);
    assert_eq!(
        count(&g, NodeKind::Out),
        1,
        "the graph holds other than one OUT"
    );
    // A missing node is refused, by name.
    assert_eq!(
        apply(&g, &StainEdit::Delete { node: NodeId(99) }),
        Err(Refusal::NoNode(NodeId(99)))
    );
    assert_eq!(
        apply(&g, &StainEdit::Duplicate { node: NodeId(99) }),
        Err(Refusal::NoNode(NodeId(99)))
    );
    // A serialised graph with a second OUT, or with none, is refused when read.
    let mut v = serde_json::to_value(&g).expect("serialised");
    let second = serde_json::json!({"id": 50, "kind": "out", "occupant": "none"});
    v["nodes"].as_array_mut().expect("nodes").push(second);
    assert!(
        serde_json::from_value::<StainGraph>(v).is_err(),
        "a graph with two OUTs was read"
    );
    let mut v = serde_json::to_value(&g).expect("serialised");
    v["nodes"]
        .as_array_mut()
        .expect("nodes")
        .retain(|n| n["kind"] != "out");
    assert!(
        serde_json::from_value::<StainGraph>(v).is_err(),
        "a graph with no OUT was read"
    );
}

validation::negative_control!(
    stain_out_singleton,
    "deleting a free recolour checked as a refused singleton must fail",
    expected = "was not refused as a fixed singleton",
    {
        let (g, p) = add(&StainGraph::new(), NodeKind::Map, custom(HALVE));
        check_singleton(&g, StainEdit::Delete { node: p }, Action::Delete)
    }
);

// ----- stain_wires_acyclic (REQ-GUI-023) -----

/// Whether `wires` (from, to) hold a cycle: the test's own depth-first search.
fn cyclic(wires: &[(NodeId, NodeId)]) -> bool {
    let nodes: BTreeSet<NodeId> = wires.iter().flat_map(|&(a, b)| [a, b]).collect();
    // 0 unseen, 1 on the walk, 2 done.
    fn walk(n: NodeId, wires: &[(NodeId, NodeId)], state: &mut Vec<(NodeId, u8)>) -> bool {
        let at = |state: &Vec<(NodeId, u8)>| state.iter().find(|(m, _)| *m == n).map(|s| s.1);
        match at(state) {
            Some(1) => return true,
            Some(_) => return false,
            None => state.push((n, 1)),
        }
        for &(a, b) in wires {
            if a == n && walk(b, wires, state) {
                return true;
            }
        }
        state
            .iter_mut()
            .find(|(m, _)| *m == n)
            .expect("on the walk")
            .1 = 2;
        false
    }
    let mut state = Vec::new();
    nodes.iter().any(|&n| walk(n, wires, &mut state))
}

fn pairs(g: &StainGraph) -> Vec<(NodeId, NodeId)> {
    g.wires().iter().map(|w| (w.from, w.to)).collect()
}

/// The interior the property wires: a combiner, two sources, two colour maps, two value maps and four recolours,
/// unwired, beside `OUT`; the ids in that order, `OUT` second.
fn interior() -> (StainGraph, Vec<NodeId>) {
    let mut g = StainGraph::new();
    let mut ids = vec![NodeId(u32::MAX), OUT];
    for (kind, occupant) in [
        (NodeKind::Source, field("ftle")),
        (NodeKind::Source, field("ftle")),
        (NodeKind::Map, custom(SHOW)),
        (NodeKind::Map, custom(COLOUR3)),
        (NodeKind::Map, custom(GAIN)),
        (NodeKind::Map, custom(GAIN)),
        (NodeKind::Map, custom(HALVE)),
        (NodeKind::Map, custom(HALVE)),
        (NodeKind::Map, custom(POST2)),
        (NodeKind::Map, custom(HALVE)),
        (NodeKind::Combiner, Occupant::None),
    ] {
        let (next, id) = add(&g, kind, occupant);
        g = next;
        ids.push(id);
    }
    // The combiner was added last; it takes the first place, where the fixed one stood.
    ids[0] = ids.pop().expect("the combiner");
    (g, ids)
}

/// One step of the property: `outcome` is what wiring `from` → `to`.`port` into `before` gave, the graph after it or
/// the refusal. Accepted, the wire closed no cycle, the graph after it is acyclic and holds the wire; refused where it
/// would close a cycle (to a port that exists), the refusal says so, and a refusal for another reason is no cycle's.
fn check_step(
    before: &StainGraph,
    (from, to, port): (NodeId, NodeId, u32),
    outcome: Result<&StainGraph, &Refusal>,
) {
    let mut with = pairs(before);
    with.push((from, to));
    let closes = cyclic(&with);
    match outcome {
        Ok(after) => {
            assert!(
                !closes,
                "a cycle-closing wire {from:?} → {to:?} was accepted"
            );
            assert!(
                has_port(before, to, port),
                "a wire into a port its node does not have was accepted"
            );
            assert!(!cyclic(&pairs(after)), "the graph holds a cycle");
            assert!(
                after
                    .wires()
                    .iter()
                    .any(|w| (w.from, w.to, w.port) == (from, to, port)),
                "an accepted wire is not in the graph"
            );
        }
        Err(r) => {
            if closes && has_port(before, to, port) {
                assert!(
                    matches!(r, Refusal::Cycle { .. }),
                    "a cycle-closing wire was refused as {r:?}"
                );
            }
            if !closes {
                assert!(
                    !matches!(r, Refusal::Cycle { .. }),
                    "a wire that closes no cycle was refused as one"
                );
            }
        }
    }
}

/// Whether node `to` has in-port `port`.
fn has_port(g: &StainGraph, to: NodeId, port: u32) -> bool {
    g.in_ports(to)
        .expect("to's ports")
        .get(port as usize)
        .is_some()
}

/// The property over a sequence of wire drops, each a node index, a node index and a port.
fn check_wires(drops: &[(usize, usize, u32)]) {
    let (mut g, ids) = interior();
    for &(a, b, port) in drops {
        let step = (ids[a], ids[b], port);
        let edit = StainEdit::Wire {
            from: step.0,
            to: step.1,
            port,
        };
        match apply(&g, &edit) {
            Ok(set) => {
                let Edit::Render(RenderField::StainGraph(next)) = set.edit else {
                    panic!("an accepted wire wrote another field");
                };
                check_step(&g, step, Ok(&next));
                g = next;
            }
            Err(r) => check_step(&g, step, Err(&r)),
        }
    }
}

#[test]
fn stain_wires_acyclic() {
    // A cycle-closing wire is refused: two posts wired one way, then back, and a post onto itself.
    let (g, ids) = interior();
    let (p1, p2) = (ids[8], ids[9]);
    let g = wire(&g, p1, p2, 0);
    for (from, to) in [(p2, p1), (p1, p1)] {
        assert_eq!(
            apply(&g, &StainEdit::Wire { from, to, port: 0 }),
            Err(Refusal::Cycle { from, to }),
            "the wire {from:?} → {to:?}"
        );
    }
    // Through a third post: p1 → p2 → p3, and p3 → p1 closes it.
    let p3 = ids[10];
    let g = wire(&g, p2, p3, 0);
    assert_eq!(
        apply(
            &g,
            &StainEdit::Wire {
                from: p3,
                to: p1,
                port: 0
            }
        ),
        Err(Refusal::Cycle { from: p3, to: p1 })
    );
    assert!(g.feeds(p1, p3) && !g.feeds(p3, p1) && !g.feeds(p1, p1));
    let n = interior().1.len();
    validation::prop::run(
        &prop::collection::vec((0..n, 0..n, 0u32..4), 1..40),
        |drops| {
            check_wires(&drops);
            Ok(())
        },
    );
}

validation::negative_control!(
    stain_wires_acyclic,
    "a cycle-closing wire reported as accepted must fail the property's step",
    expected = "a cycle-closing wire",
    {
        let (g, ids) = interior();
        let (p1, p2) = (ids[8], ids[9]);
        let g = wire(&g, p1, p2, 0);
        check_step(&g, (p2, p1, 0), Ok(&g))
    }
);

// ----- stain_wire_types (REQ-GUI-025) -----

/// A maths occupant: values in, a value out.
const MATH: &str = "fn math(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";

/// The wires that do not fit their ports in `g`.
fn problems(g: &StainGraph) -> usize {
    g.problems().expect("the graph's problems").len()
}

/// Checks that wiring `from` → `to`.`port` is accepted whatever the types, is a problem on the node it enters, and is
/// read as unwired: the canonical form is that of the graph with the port empty.
fn check_mismatch(g: &StainGraph, from: NodeId, to: NodeId, port: u32) {
    let after = wire(g, from, to, port);
    assert!(
        after
            .wires()
            .iter()
            .any(|w| (w.from, w.to, w.port) == (from, to, port)),
        "the drop {from:?} → {to:?}.{port} is not in the graph"
    );
    assert_eq!(
        problems(&after),
        problems(g) + 1,
        "the drop {from:?} → {to:?}.{port} was not a problem on the node it enters"
    );
    let empty = if g.wires().iter().any(|w| (w.to, w.port) == (to, port)) {
        accepted(g, StainEdit::Unwire { to, port })
    } else {
        g.clone()
    };
    assert_eq!(
        after.canonical().expect("form").text(),
        empty.canonical().expect("form").text(),
        "the drop {from:?} → {to:?}.{port} was read as a wire"
    );
}

/// A source, a colour map and a value map beside `OUT`.
fn three() -> (StainGraph, NodeId, NodeId, NodeId) {
    let (g, s) = add(&StainGraph::new(), NodeKind::Source, field("ftle"));
    let (g, c) = add(&g, NodeKind::Map, custom(SHOW));
    let (g, b) = add(&g, NodeKind::Map, custom(GAIN));
    (g, s, c, b)
}

/// A three-stop ramp, cyclic or not.
fn ramp(cyclic: bool) -> Ramp {
    Ramp::new(
        vec![
            Stop {
                position: 0.0,
                oklab: [0.3, 0.1, -0.1],
            },
            Stop {
                position: 0.25,
                oklab: [0.6, -0.12, 0.05],
            },
            Stop {
                position: 0.75,
                oklab: [0.9, 0.02, 0.15],
            },
        ],
        cyclic,
    )
    .expect("a ramp")
}

#[test]
fn stain_wire_types() {
    let (g, s, c, b) = three();
    let (g, m) = add(&g, NodeKind::Math, custom(MATH));
    let (g, k) = add(&g, NodeKind::Combiner, multiply());
    // Matching drops attach clean: field → field, vec3 → vec3, f32 → f32, and a value into a colour port as grey.
    let mut g = g;
    for (from, to, port) in [
        (s, c, 0),
        (s, b, 0),
        (b, m, 0),
        (c, k, 0),
        (m, k, 1),
        (k, OUT, 0),
    ] {
        g = wire(&g, from, to, port);
        assert_eq!(
            problems(&g),
            0,
            "the drop {from:?} → {to:?}.{port} is a problem"
        );
    }
    assert_eq!(g.wires().len(), 6);
    let grey = wire(&g, b, k, 0);
    assert_eq!(
        problems(&grey),
        0,
        "a value into a colour port is a problem"
    );
    assert_ne!(
        grey.canonical().expect("form").text(),
        accepted(&g, StainEdit::Unwire { to: k, port: 0 })
            .canonical()
            .expect("form")
            .text(),
        "a value into a colour port was read as unwired"
    );
    // Mismatched drops: vec3 → f32 (the colour onto the maths node's second port), field → vec3 (the source onto
    // the combiner and onto OUT), vec3 → field (the colour map onto the value map's field port).
    check_mismatch(&g, c, m, 1);
    check_mismatch(&g, s, k, 0);
    check_mismatch(&g, s, OUT, 0);
    check_mismatch(&g, c, b, 0);
    // A mismatch is one problem on the node it enters, and mending it mends the problem.
    let bad = wire(&g, s, OUT, 0);
    assert_eq!(problems(&bad), 1);
    assert_eq!(problems(&wire(&bad, k, OUT, 0)), 0);
    // `OUT` has no out-port: it feeds nothing, and a wire out of it is read as unwired, no problem. Where its
    // target feeds it, the wire would close a cycle.
    let (h, free) = add(&g, NodeKind::Map, custom(SHOW));
    let from_out = wire(&h, OUT, free, 0);
    assert_eq!(problems(&from_out), 0);
    assert_eq!(
        from_out.canonical().expect("form").text(),
        h.canonical().expect("form").text(),
        "a wire out of OUT was read as a wire"
    );
    assert_eq!(
        apply(
            &g,
            &StainEdit::Wire {
                from: OUT,
                to: c,
                port: 0
            }
        ),
        Err(Refusal::Cycle { from: OUT, to: c })
    );
    // A port past a node's in-ports is refused by name.
    assert_eq!(
        apply(
            &g,
            &StainEdit::Wire {
                from: s,
                to: c,
                port: 1
            }
        ),
        Err(Refusal::NoPort {
            node: c,
            port: 1,
            ports: 1
        })
    );
    // A colour straight into OUT, the combiner skipped, is as good a graph.
    let direct = wire(&g, c, OUT, 0);
    assert_eq!(problems(&direct), 0);
    // The subtype is no gate: a categorical source dropped onto a colour map in gradient mode (wired from a scalar
    // source, with its ramp) attaches, and the in-port then carries the categorical subtype, keeping the ramp.
    let g = accepted(
        &g,
        StainEdit::Ramp {
            node: c,
            ramp: Some(ramp(false)),
        },
    );
    let (g, cat) = add(
        &g,
        NodeKind::Source,
        field(&field_of(FieldSubtype::Categorical)),
    );
    let inport = |g: &StainGraph| g.ports_of(c).expect("ports").inputs[0];
    assert_eq!(inport(&g).subtype, Some(Subtype::Scalar));
    let g = wire(&g, cat, c, 0);
    assert_eq!(inport(&g).subtype, Some(Subtype::Categorical));
    assert_eq!(g.node(c).expect("c").ramp, Some(ramp(false)));
    // Every subtype, point⟨q⟩ included, drops onto every field in-port; never a vec3 onto a field, nor in to out.
    let subtypes = [
        None,
        Some(Subtype::Scalar),
        Some(Subtype::Vector),
        Some(Subtype::Categorical),
        Some(Subtype::Point(Quotient::Sphere)),
        Some(Subtype::Point(Quotient::Simplex)),
    ];
    for a in subtypes {
        for b in subtypes {
            let out = port(Direction::Out, PortType::Field, a);
            let inp = port(Direction::In, PortType::Field, b);
            assert!(out.accepts(&inp), "{a:?} → {b:?}");
            assert!(!inp.accepts(&out) && !out.accepts(&out) && !inp.accepts(&inp));
        }
    }
    let vec3 = port(Direction::Out, PortType::Vec3, None);
    assert!(!vec3.accepts(&port(Direction::In, PortType::F32, None)));
    assert!(vec3.accepts(&port(Direction::In, PortType::Vec3, None)));
}

validation::negative_control!(
    stain_wire_types,
    "a matching drop (field → field) checked as a mismatch must fail",
    expected = "was not a problem on the node it enters",
    {
        let (g, s, c, _) = three();
        check_mismatch(&g, s, c, 0)
    }
);

// ----- stain_port_arity (REQ-GUI-026) -----

/// Checks that `g` has `want` wires into `to`.`port`, the first from `from`.
fn check_arity(g: &StainGraph, (to, port, from): (NodeId, u32, NodeId), want: usize) {
    let into: Vec<NodeId> = g
        .wires()
        .iter()
        .filter(|w| (w.to, w.port) == (to, port))
        .map(|w| w.from)
        .collect();
    assert_eq!(into.len(), want, "the in-port holds {} wire(s)", into.len());
    assert_eq!(
        into.first(),
        Some(&from),
        "the in-port's wire is not the last dropped"
    );
}

#[test]
fn stain_port_arity() {
    let (g, s1, c, _) = three();
    let (g, s2) = add(&g, NodeKind::Source, field("ftle"));
    let g = wire(&g, s1, c, 0);
    check_arity(&g, (c, 0, s1), 1);
    // The second drop replaces the first: last write wins.
    let g = wire(&g, s2, c, 0);
    check_arity(&g, (c, 0, s2), 1);
    assert!(
        !g.wires().iter().any(|w| w.from == s1),
        "the first wire stayed"
    );
    // Dropping the same wire again changes nothing, so it is no edit.
    assert_eq!(
        apply(
            &g,
            &StainEdit::Wire {
                from: s2,
                to: c,
                port: 0
            }
        ),
        Err(Refusal::NoChange)
    );
    // Unwiring it empties the port; unwiring an empty port is no edit.
    let h = accepted(&g, StainEdit::Unwire { to: c, port: 0 });
    assert!(!h.wires().iter().any(|w| w.to == c));
    assert_eq!(
        apply(&h, &StainEdit::Unwire { to: c, port: 0 }),
        Err(Refusal::NoChange)
    );
    assert_eq!(
        apply(
            &h,
            &StainEdit::Unwire {
                to: NodeId(99),
                port: 0
            }
        ),
        Err(Refusal::NoNode(NodeId(99)))
    );
    // One out-port feeds five in-ports: a colour map's three, two value maps'.
    let (g, c3) = add(&g, NodeKind::Map, custom(COLOUR3));
    let (g, b1) = add(&g, NodeKind::Map, custom(GAIN));
    let (g, b2) = add(&g, NodeKind::Map, custom(GAIN));
    let mut g = g;
    for (to, port) in [(c3, 0), (c3, 1), (c3, 2), (b1, 0), (b2, 0)] {
        g = wire(&g, s1, to, port);
    }
    let fan = g.wires().iter().filter(|w| w.from == s1).count();
    assert_eq!(fan, 5, "the out-port holds {fan} wire(s)");
}

validation::negative_control!(
    stain_port_arity,
    "an in-port checked for two wires after a second drop must fail",
    expected = "the in-port holds 1 wire(s)",
    {
        let (g, s1, c, _) = three();
        let (g, s2) = add(&g, NodeKind::Source, field("ftle"));
        let g = wire(&wire(&g, s1, c, 0), s2, c, 0);
        check_arity(&g, (c, 0, s2), 2)
    }
);

// ----- stain_renderstate_roundtrip (REQ-GUI-016) -----

fn sim() -> SimConfig {
    SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            id: Default::default(),
            mapping: Default::default(),
            lz_star: None,
        },
        plane: Plane {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        slice: Slice {
            frame: SliceFrame::along(Z_Q3),
        },
        lock: Lock {
            locked: false,
            z_locked: [0.0; 8],
        },
        links: Links::defaults(),
        integrator: Integrator::default(),
        kernel_variant: KernelVariant::Physics,
        fast_math: Default::default(),
        horizon: Horizon::at(100.0),
        collision: Collision::default(),
        escape: Default::default(),
        quality: Quality::default(),
    }
}

fn render(graph: StainGraph) -> RenderState {
    RenderState {
        stain_graph: graph,
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    }
}

/// A wired graph with every kind, a param set and a ramp: the source feeds a colour map, holding the ramp, and a
/// value map into the combiner, two recolours, OUT.
fn wired() -> StainGraph {
    let (g, s, c, b) = three();
    let (g, k) = add(&g, NodeKind::Combiner, multiply());
    let (g, p1) = add(&g, NodeKind::Map, custom(HALVE));
    let (g, p2) = add(&g, NodeKind::Map, custom(POST2));
    let g = accepted(
        &g,
        StainEdit::Param {
            node: b,
            name: "gain".into(),
            value: vec![2.5],
        },
    );
    let g = accepted(
        &g,
        StainEdit::Ramp {
            node: c,
            ramp: Some(ramp(true)),
        },
    );
    let mut g = g;
    for (from, to, port) in [
        (s, c, 0),
        (s, b, 0),
        (c, k, 0),
        (b, k, 1),
        (k, p1, 0),
        (p1, p2, 0),
        (s, p2, 1),
        (p2, OUT, 0),
    ] {
        g = wire(&g, from, to, port);
    }
    g
}

/// `state` written in the one canonical serialisation and read back.
fn round_trip(state: &RenderState) -> RenderState {
    let text = crate::contract::canonical::to_string(state).expect("JCS");
    serde_json::from_str(&text).expect("read back")
}

/// Checks that `back` is `state`, graph and all.
fn check_round_trip(state: &RenderState, back: &RenderState) {
    assert_eq!(back, state, "the RenderState did not round-trip");
}

#[test]
fn stain_renderstate_roundtrip() {
    let state = render(wired());
    let back = round_trip(&state);
    check_round_trip(&state, &back);
    // The ids, the wires and the params came back, not only an equal-looking graph.
    let (g, h) = (&state.stain_graph, &back.stain_graph);
    assert_eq!(h.wires(), g.wires());
    assert_eq!(
        h.nodes()
            .map(|n| (n.id, n.params.clone()))
            .collect::<Vec<_>>(),
        g.nodes()
            .map(|n| (n.id, n.params.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        h.canonical().expect("form").render_key(),
        g.canonical().expect("form").render_key()
    );
    // Picking a node's occupant is one SetField, undoable: one history entry, and undo restores the graph.
    let b = g
        .nodes()
        .find(|n| matches!(&n.occupant, Occupant::Custom(t) if t == GAIN))
        .expect("the value map")
        .id;
    let set = apply(
        g,
        &StainEdit::Occupant {
            node: b,
            occupant: Occupant::None,
        },
    )
    .expect("picked");
    assert!(!set.no_history, "an occupant pick is outside the history");
    let Edit::Render(RenderField::StainGraph(next)) = &set.edit else {
        panic!("the pick wrote another field: {:?}", set.edit);
    };
    assert_eq!(next.node(b).expect("b").occupant, Occupant::None);
    let mut store = StateStore::new(sim(), state.clone());
    store.set_field(set.clone());
    let snap = store.snapshot();
    assert_eq!(
        snap.history.undo_depth, 1,
        "the pick is not one history entry"
    );
    assert_eq!(&snap.render.stain_graph, next);
    assert_eq!(snap.log.len(), 1, "the pick logged other than one SetField");
    store.undo();
    assert_eq!(
        &store.snapshot().render.stain_graph,
        g,
        "undo did not restore the graph"
    );
    // Every edit kind is one SetField of the whole graph, undoable.
    let edits = [
        StainEdit::Add {
            kind: NodeKind::Map,
            occupant: Occupant::None,
        },
        StainEdit::Duplicate { node: b },
        StainEdit::Unwire { to: b, port: 0 },
        StainEdit::Param {
            node: b,
            name: "gain".into(),
            value: vec![1.0],
        },
    ];
    for edit in edits {
        let set: SetField = apply(g, &edit).expect("accepted");
        assert!(
            matches!(set.edit, Edit::Render(RenderField::StainGraph(_))) && !set.no_history,
            "{edit:?}"
        );
    }
}

validation::negative_control!(
    stain_renderstate_roundtrip,
    "a RenderState read back with its params dropped must fail to round-trip",
    expected = "the RenderState did not round-trip",
    {
        let state = render(wired());
        let text = crate::contract::canonical::to_string(&state).expect("JCS");
        let dropped = text.replace(r#""params":{"gain":[2.5]}"#, r#""params":{}"#);
        assert_ne!(dropped, text, "the control dropped nothing");
        let back: RenderState = serde_json::from_str(&dropped).expect("read back");
        check_round_trip(&state, &back)
    }
);

// ----- a chain of recolours, ordered by its wires -----

/// A recolour that darkens by a quarter, distinct from [`HALVE`] and [`POST2`].
const DIM: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 0.75; }";

/// The nodes feeding `OUT` through port 0, back to the first that is no map, nearest that head first.
fn chain(g: &StainGraph) -> Vec<NodeId> {
    let fed = |to: NodeId| {
        g.wires()
            .iter()
            .find(|w| w.to == to && w.port == 0)
            .map(|w| w.from)
    };
    let mut ids = Vec::new();
    let mut at = fed(OUT);
    while let Some(id) = at.filter(|&id| g.node(id).is_some_and(|n| n.kind == NodeKind::Map)) {
        ids.push(id);
        at = fed(id);
    }
    ids.reverse();
    ids
}

/// Checks that `g`'s chain is `want`, nearest the head first.
fn check_chain(g: &StainGraph, want: &[NodeId]) {
    let got = chain(g);
    assert_eq!(got, want, "the live chain is {got:?}, not {want:?}");
}

#[test]
fn stain_rewiring_orders_a_recolour_chain() {
    let (g, s) = add(&StainGraph::new(), NodeKind::Source, field("ftle"));
    let (g, c) = add(&g, NodeKind::Map, custom(SHOW));
    let (g, k) = add(&g, NodeKind::Combiner, multiply());
    let (g, p1) = add(&g, NodeKind::Map, custom(HALVE));
    let (g, p2) = add(&g, NodeKind::Map, custom(POST2));
    let (g, p3) = add(&g, NodeKind::Map, custom(DIM));
    let mut g = g;
    for (from, to) in [(s, c), (c, k), (k, p1), (p1, p2), (p2, p3), (p3, OUT)] {
        g = wire(&g, from, to, 0);
    }
    check_chain(&g, &[p1, p2, p3]);
    // The draw order is the chain's: the canonical form lists the recolours in it (the colour map's apart).
    let drawn = |g: &StainGraph| -> Vec<Occupant> {
        g.canonical()
            .expect("form")
            .nodes
            .into_iter()
            .filter(|n| n.kind == NodeKind::Map && n.occupant != custom(SHOW))
            .map(|n| n.occupant)
            .collect()
    };
    assert_eq!(drawn(&g), [custom(HALVE), custom(POST2), custom(DIM)]);
    // Moving the last to the front is three wires; each is one edit.
    let mut moved = g.clone();
    for (from, to) in [(k, p3), (p3, p1), (p2, OUT)] {
        moved = wire(&moved, from, to, 0);
    }
    check_chain(&moved, &[p3, p1, p2]);
    assert_eq!(drawn(&moved), [custom(DIM), custom(HALVE), custom(POST2)]);
    // Wiring a recolour to where it already is, is no edit; a wire that would loop the chain back is refused.
    assert_eq!(
        apply(
            &g,
            &StainEdit::Wire {
                from: p1,
                to: p2,
                port: 0
            }
        ),
        Err(Refusal::NoChange)
    );
    assert_eq!(
        apply(
            &g,
            &StainEdit::Wire {
                from: p3,
                to: p1,
                port: 0
            }
        ),
        Err(Refusal::Cycle { from: p3, to: p1 })
    );
    // A chain whose first recolour nothing feeds keeps its place, and draws nothing of it.
    let headless = accepted(&g, StainEdit::Unwire { to: p1, port: 0 });
    check_chain(&headless, &[p1, p2, p3]);
    assert!(
        drawn(&headless).is_empty(),
        "a recolour with no colour to take was drawn"
    );
    // No chain: OUT unfed.
    assert!(chain(&StainGraph::new()).is_empty());
    // The chain has no length bound: twelve recolours are one chain.
    let mut long = g.clone();
    let mut last = p3;
    for _ in 0..9 {
        let (next, id) = add(&long, NodeKind::Map, custom(HALVE));
        long = wire(&wire(&next, last, id, 0), id, OUT, 0);
        last = id;
    }
    assert_eq!(chain(&long).len(), 12);
    assert_eq!(drawn(&long).len(), 12);
}

validation::negative_control!(
    stain_rewiring_orders_a_recolour_chain,
    "a chain checked against the order before the move must fail",
    expected = "the live chain is",
    {
        let (g, k) = add(&StainGraph::new(), NodeKind::Combiner, multiply());
        let (g, p1) = add(&g, NodeKind::Map, custom(HALVE));
        let (g, p2) = add(&g, NodeKind::Map, custom(DIM));
        let mut g = g;
        for (from, to) in [(k, p1), (p1, p2), (p2, OUT)] {
            g = wire(&g, from, to, 0);
        }
        for (from, to) in [(k, p2), (p2, p1), (p1, OUT)] {
            g = wire(&g, from, to, 0);
        }
        check_chain(&g, &[p1, p2])
    }
);

// ----- stain_custom_stop_ramp (REQ-COL-140) -----

/// `a + u (b − a)`, per component.
fn mix(a: [f64; 3], b: [f64; 3], u: f64) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] + u * (b[i] - a[i]))
}

/// A point between two stops: the stops' OKLab colours and how far from the first to the second, in `[0, 1]`.
type Segment = ([f64; 3], [f64; 3], f64);

/// Where the interpolation runs.
#[derive(Clone, Copy, Debug)]
enum Space {
    Oklab,
    LinearSrgb,
}

/// The colour, linear sRGB, between stops `a` and `b` at `u`, interpolated in `space`.
fn between(space: Space, a: [f64; 3], b: [f64; 3], u: f64) -> [f64; 3] {
    match space {
        Space::Oklab => oklab_to_linear(mix(a, b, u)),
        Space::LinearSrgb => mix(oklab_to_linear(a), oklab_to_linear(b), u),
    }
}

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= 1e-12)
}

/// Checks `r` at `t` against stops `a` and `b` at `u`, interpolated in `space`.
fn check_at(r: &Ramp, t: f64, (a, b, u): Segment, space: Space) {
    let got = r.linear_at(t).expect("a finite t");
    let want = between(space, a, b, u);
    assert!(
        close(got, want),
        "at t = {t} the ramp is {got:?}, not {want:?} interpolated in {space:?}"
    );
}

/// The ramp's evaluations §9.4 fixes, each `(t, (from, to, u))`, cyclic or not.
fn cases(cyclic: bool) -> Vec<(f64, Segment)> {
    let s = ramp(cyclic).stops().to_vec();
    let (c0, c1, c2) = (s[0].oklab, s[1].oklab, s[2].oklab);
    let mut cases = vec![
        // At the stops, their colours; between, linear in t: a quarter and a half of the way.
        (0.0, (c0, c1, 0.0)),
        (0.25, (c1, c2, 0.0)),
        (0.0625, (c0, c1, 0.25)),
        (0.5, (c1, c2, 0.5)),
    ];
    if cyclic {
        // Past the last stop (0.75) the ramp runs on to the first, reached at 0 + 1: 0.875 is half way, and t
        // wraps modulo 1.
        cases.extend([
            (0.75, (c2, c0, 0.0)),
            (0.875, (c2, c0, 0.5)),
            (1.875, (c2, c0, 0.5)),
            (-0.125, (c2, c0, 0.5)),
            (1.5, (c1, c2, 0.5)),
            (1.0, (c0, c1, 0.0)),
        ]);
    } else {
        // Clamped: at and past the last stop, the last colour; below 0 the first.
        cases.extend([
            (0.75, (c2, c2, 0.0)),
            (0.875, (c2, c2, 0.0)),
            (1.875, (c2, c2, 0.0)),
            (-0.125, (c0, c0, 0.0)),
            (1.0, (c2, c2, 0.0)),
        ]);
    }
    cases
}

#[test]
fn stain_custom_stop_ramp() {
    for cyclic in [false, true] {
        let r = ramp(cyclic);
        for (t, at) in cases(cyclic) {
            check_at(&r, t, at, Space::Oklab);
        }
        assert_eq!(r.oklab_at(f64::NAN), None);
        assert_eq!(r.linear_at(f64::INFINITY), None);
        assert_eq!(r.cyclic(), cyclic);
    }
    // The two spaces disagree mid-way between two stops, so the control, which checks the other space, can fail.
    let s = ramp(false).stops().to_vec();
    let (oklab, rgb) = (
        between(Space::Oklab, s[1].oklab, s[2].oklab, 0.5),
        between(Space::LinearSrgb, s[1].oklab, s[2].oklab, 0.5),
    );
    assert!(!close(oklab, rgb), "the spaces agree: {oklab:?}");
    // A t a hair below an integer wraps to the integer's colour, not past the end.
    let r = ramp(true);
    assert_eq!(r.oklab_at(-1e-20), r.oklab_at(0.0));
    // A cyclic ramp whose stops do not reach 0 wraps below the first stop too: stops at 0.25 and 0.75, t = 0 half way
    // from the last back to the first.
    let (a, b) = ([0.2, 0.0, 0.0], [0.8, 0.0, 0.0]);
    let two = |cyclic| {
        Ramp::new(
            vec![
                Stop {
                    position: 0.25,
                    oklab: a,
                },
                Stop {
                    position: 0.75,
                    oklab: b,
                },
            ],
            cyclic,
        )
        .expect("a ramp")
    };
    check_at(&two(true), 0.0, (b, a, 0.5), Space::Oklab);
    check_at(&two(true), 0.125, (b, a, 0.75), Space::Oklab);
    check_at(&two(false), 0.125, (a, a, 0.0), Space::Oklab);
    // Two stops at one position draw a hard edge; at it, the later stop's colour.
    let edge = Ramp::new(
        vec![
            Stop {
                position: 0.0,
                oklab: a,
            },
            Stop {
                position: 0.5,
                oklab: a,
            },
            Stop {
                position: 0.5,
                oklab: b,
            },
            Stop {
                position: 1.0,
                oklab: b,
            },
        ],
        false,
    )
    .expect("a hard edge");
    assert_eq!(edge.oklab_at(0.5 - 1e-9), Some(a));
    assert_eq!(edge.oklab_at(0.5), Some(b));
    // At a shared first position too; and a cyclic ramp from 0 to 1 takes a t a hair below an integer, which rounds to
    // the integer, to the integer's colour.
    let shared = |cyclic| {
        let stop = |position, oklab| Stop { position, oklab };
        Ramp::new(vec![stop(0.0, a), stop(0.0, b), stop(1.0, a)], cyclic).expect("a ramp")
    };
    assert_eq!(shared(false).oklab_at(0.0), Some(b));
    // Every stop at one position: there, the last stop's colour, cyclic or not.
    for cyclic in [false, true] {
        let one = Ramp::new(
            vec![
                Stop {
                    position: 0.5,
                    oklab: a,
                },
                Stop {
                    position: 0.5,
                    oklab: b,
                },
            ],
            cyclic,
        )
        .expect("a ramp");
        assert_eq!(one.oklab_at(0.5), Some(b), "cyclic: {cyclic}");
    }
    assert_eq!(shared(true).oklab_at(-1e-20), Some(b));
    assert_eq!(shared(true).oklab_at(1.0), Some(b));
    // The conversion to linear sRGB is OKLab's: its published primaries (Ottosson, "A perceptual color space for
    // image processing", 2020) go to the unit vectors, and white to white.
    for (lab, rgb) in [
        ([0.627_955, 0.224_863, 0.125_846], [1.0, 0.0, 0.0]),
        ([0.866_440, -0.233_888, 0.179_498], [0.0, 1.0, 0.0]),
        ([0.452_014, -0.032_457, -0.311_528], [0.0, 0.0, 1.0]),
        ([1.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    ] {
        let got = oklab_to_linear(lab);
        assert!(
            (0..3).all(|i| (got[i] - rgb[i]).abs() < 1e-4),
            "OKLab {lab:?} is linear sRGB {got:?}, not {rgb:?}"
        );
    }
    // The stops are checked: two or more, positions in [0, 1] and never decreasing, L in [0, 1], all finite.
    let stop = |position, l| Stop {
        position,
        oklab: [l, 0.0, 0.0],
    };
    for (stops, ok) in [
        (vec![stop(0.0, 0.0), stop(1.0, 1.0)], true),
        (vec![stop(0.5, 0.5)], false),
        (vec![stop(-1e-9, 0.5), stop(1.0, 0.5)], false),
        (vec![stop(0.0, 0.5), stop(1.0 + 1e-9, 0.5)], false),
        (vec![stop(0.6, 0.5), stop(0.5, 0.5)], false),
        (vec![stop(0.0, -1e-9), stop(1.0, 0.5)], false),
        (vec![stop(0.0, 0.5), stop(1.0, 1.0 + 1e-9)], false),
        (vec![stop(f64::NAN, 0.5), stop(1.0, 0.5)], false),
        (
            vec![
                stop(0.0, 0.5),
                Stop {
                    position: 1.0,
                    oklab: [0.5, f64::NAN, 0.0],
                },
            ],
            false,
        ),
        (
            vec![
                stop(0.0, 0.5),
                Stop {
                    position: 1.0,
                    oklab: [0.5, 0.0, f64::INFINITY],
                },
            ],
            false,
        ),
    ] {
        assert_eq!(Ramp::new(stops.clone(), false).is_ok(), ok, "{stops:?}");
    }
    let why = |stops: Vec<Stop>| Ramp::new(stops, false).expect_err("refused").to_string();
    assert!(why(vec![stop(0.5, 0.5)]).contains("two or more stops"));
    assert!(why(vec![stop(0.0, 0.5), stop(2.0, 0.5)]).contains("not in [0, 1]"));
    assert!(why(vec![stop(0.6, 0.5), stop(0.5, 0.5)]).contains("below the stop before it"));
    assert!(why(vec![stop(0.0, 2.0), stop(1.0, 0.5)]).contains("not an OKLab colour"));
    // A ramp round-trips through RenderState, on its colour node, and a ramp read back is checked.
    let state = render(wired());
    let back = round_trip(&state);
    let ramp_of = |s: &RenderState| {
        s.stain_graph
            .nodes()
            .find_map(|n| n.ramp.clone())
            .expect("the colour node's ramp")
    };
    assert_eq!(ramp_of(&back), ramp(true));
    let text = crate::contract::canonical::to_string(&state).expect("JCS");
    let bad = text.replace(r#""position":0.25"#, r#""position":1.5"#);
    assert_ne!(bad, text);
    assert!(
        serde_json::from_str::<RenderState>(&bad).is_err(),
        "a bad ramp was read"
    );
    // A node without a ramp serialises no `ramp`; only a map takes one.
    let plain = serde_json::to_value(StainGraph::new()).expect("serialised");
    assert!(plain["nodes"][0].get("ramp").is_none());
    let (g, s, _, b) = three();
    let (g, k) = add(&g, NodeKind::Combiner, Occupant::None);
    for node in [s, k, OUT] {
        assert!(
            matches!(
                apply(
                    &g,
                    &StainEdit::Ramp {
                        node,
                        ramp: Some(ramp(false))
                    }
                ),
                Err(Refusal::Graph(_))
            ),
            "a ramp on node {node:?}"
        );
    }
    // Any map takes one: the value map too.
    assert_eq!(
        accepted(
            &g,
            StainEdit::Ramp {
                node: b,
                ramp: Some(ramp(false))
            }
        )
        .node(b)
        .expect("b")
        .ramp,
        Some(ramp(false))
    );
    // The ramp is in the render key, not the fragment key, and in the log line.
    let g = wired();
    let c = g.nodes().find(|n| n.ramp.is_some()).expect("c").id;
    let flat = accepted(
        &g,
        StainEdit::Ramp {
            node: c,
            ramp: Some(ramp(false)),
        },
    );
    let (k, kf) = (
        g.canonical().expect("form"),
        flat.canonical().expect("form"),
    );
    assert_ne!(k.render_key(), kf.render_key());
    assert_eq!(k.fragment_key(), kf.fragment_key());
    assert!(stain_graph(&g).contains(
        " ramp[0=(0.3, 0.1, -0.1), 0.25=(0.6, -0.12, 0.05), 0.75=(0.9, 0.02, 0.15)] cyclic"
    ));
    assert!(stain_graph(&flat).contains(", 0.75=(0.9, 0.02, 0.15)]"));
    assert!(!stain_graph(&flat).contains("cyclic"));
    let none = accepted(
        &g,
        StainEdit::Ramp {
            node: c,
            ramp: None,
        },
    );
    assert!(!stain_graph(&none).contains("ramp"));
}

validation::negative_control!(
    stain_custom_stop_ramp,
    "the ramp checked against an interpolation in linear sRGB, the other space, must fail",
    expected = "interpolated in LinearSrgb",
    {
        let r = ramp(true);
        for (t, at) in cases(true) {
            check_at(&r, t, at, Space::LinearSrgb);
        }
    }
);

// ----- stain_ramp_wrap_is_finite (REQ-COL-140) -----

/// Checks that `got`, the ramp of `stops` at `t`, is a colour, each component finite and within the stops' own range.
fn check_within(stops: &[Stop], t: f64, got: Option<[f64; 3]>) {
    let got = got.expect("a finite t");
    for i in 0..3 {
        let (lo, hi) = stops
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), s| {
                (lo.min(s.oklab[i]), hi.max(s.oklab[i]))
            });
        assert!(
            got[i].is_finite() && got[i] >= lo - 1e-12 && got[i] <= hi + 1e-12,
            "at t = {t} the ramp {stops:?} is {got:?}, not a colour within its stops'"
        );
    }
}

/// A position in `[0, 1]`, drawn often at or a hair from the ends.
fn position() -> impl Strategy<Value = f64> {
    prop_oneof![
        0.0..=1.0f64,
        Just(0.0),
        Just(1.0),
        0.0..1e-15f64,
        (0.0..1e-15f64).prop_map(|e| 1.0 - e),
        Just(f64::MIN_POSITIVE),
        Just(5e-324),
    ]
}

#[test]
fn stain_ramp_wrap_is_finite() {
    let (a, b) = ([0.2, 0.1, -0.1], [0.8, -0.1, 0.1]);
    let pair = |p: f64, q: f64| {
        Ramp::new(
            vec![
                Stop {
                    position: p,
                    oklab: a,
                },
                Stop {
                    position: q,
                    oklab: b,
                },
            ],
            true,
        )
        .expect("a ramp")
    };
    // First stop a hair past 0, the last at 1: the wrap's span is the hair, and at 0, the wrap's start, the last
    // stop's colour, as at 1; at the first stop, its own.
    let r = pair(1e-17, 1.0);
    assert_eq!(r.oklab_at(0.0), Some(b));
    assert_eq!(r.oklab_at(1.0), Some(b));
    assert_eq!(r.oklab_at(-1e-20), Some(b));
    assert_eq!(r.oklab_at(1e-17), Some(a));
    // At 0 and 1: the two ends are one point, so there is no wrap; 0 takes the first stop's colour.
    let r = pair(0.0, 1.0);
    assert_eq!(r.oklab_at(0.0), Some(a));
    assert_eq!(r.oklab_at(1.0), Some(a));
    assert!(close(r.oklab_at(0.5).expect("a colour"), mix(a, b, 0.5)));
    // The last stop a hair below 1: at it, its colour; past 1, back to the first.
    let last = 1.0 - 1e-16;
    let r = pair(0.0, last);
    assert_eq!(r.oklab_at(last), Some(b));
    assert_eq!(r.oklab_at(0.0), Some(a));
    let r = pair(0.0, 1.0 - 2e-16);
    assert!(close(
        r.oklab_at(1.0 - 1e-16).expect("a colour"),
        mix(b, a, 0.5)
    ));
    // Every finite t on a valid cyclic ramp, its stops often at or a hair from the ends, is a colour within its stops'.
    let colour = (0.0..=1.0f64, -0.4..0.4f64, -0.4..0.4f64).prop_map(|(l, a, b)| [l, a, b]);
    let t = prop_oneof![
        -3.0..3.0f64,
        position(),
        position().prop_map(|p| p - 1.0),
        prop::num::f64::POSITIVE
            | prop::num::f64::NEGATIVE
            | prop::num::f64::NORMAL
            | prop::num::f64::SUBNORMAL
            | prop::num::f64::ZERO,
    ];
    validation::prop::run(
        &(prop::collection::vec((position(), colour), 2..6), t),
        |(mut stops, t)| {
            stops.sort_by(|p, q| p.0.total_cmp(&q.0));
            let stops: Vec<Stop> = stops
                .into_iter()
                .map(|(position, oklab)| Stop { position, oklab })
                .collect();
            let r = Ramp::new(stops.clone(), true).expect("a valid ramp");
            check_within(&stops, t, r.oklab_at(t));
            Ok(())
        },
    );
}

validation::negative_control!(
    stain_ramp_wrap_is_finite,
    "the wrap at 0 of stops at 1e-17 and 1 shifted by one, (0 + 1 - 1) / (1e-17 + 1 - 1), must fail the check",
    expected = "not a colour within its stops'",
    {
        let stops = [
            Stop {
                position: 1e-17,
                oklab: [0.2, 0.1, -0.1],
            },
            Stop {
                position: 1.0,
                oklab: [0.8, -0.1, 0.1],
            },
        ];
        let (first, last) = (stops[0], stops[1]);
        let u = (0.0 + 1.0 - last.position) / (first.position + 1.0 - last.position);
        check_within(&stops, 0.0, Some(mix(last.oklab, first.oklab, u)))
    }
);

// ----- stain_custom_stop_ramp_ab_bound (REQ-COL-140) -----

/// Two stops at 0 and 1, the second's OKLab `a` and `b` as given.
fn ab_stops(a: f64, b: f64) -> Vec<Stop> {
    vec![
        Stop {
            position: 0.0,
            oklab: [0.5, 0.0, 0.0],
        },
        Stop {
            position: 1.0,
            oklab: [0.5, a, b],
        },
    ]
}

/// Checks that a stop with OKLab `a` and `b` is refused, the reason naming the bound.
fn check_ab_refused(a: f64, b: f64) {
    let why = Ramp::new(ab_stops(a, b), false)
        .err()
        .unwrap_or_else(|| panic!("a stop with a = {a}, b = {b} was accepted"))
        .to_string();
    assert!(
        why.contains("a, b in [-1, 1]"),
        "the refusal of a = {a}, b = {b} reads {why:?}"
    );
}

#[test]
fn stain_custom_stop_ramp_ab_bound() {
    let past = 1.0f64.next_up();
    // At the bound, each sign of a and b, and opposite extremes on the two stops: accepted, and every t a finite
    // linear sRGB colour, at the stops too, which an unbounded a or b overflowed to NaN.
    for (a, b) in [(1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)] {
        for cyclic in [false, true] {
            let stops = vec![
                Stop {
                    position: 0.0,
                    oklab: [0.0, -a, -b],
                },
                Stop {
                    position: 0.5,
                    oklab: [1.0, a, b],
                },
            ];
            let r = Ramp::new(stops, cyclic).expect("a ramp at the bound");
            for k in 0..=64 {
                let t = f64::from(k) / 64.0;
                let rgb = r.linear_at(t).expect("a finite t");
                assert!(
                    rgb.iter().all(|c| c.is_finite()),
                    "at t = {t} the ramp at a = ±{a}, b = ±{b} is {rgb:?}"
                );
            }
        }
    }
    // One ulp past the bound, on a or on b, either sign: refused.
    for (a, b) in [(past, 0.0), (-past, 0.0), (0.0, past), (0.0, -past)] {
        check_ab_refused(a, b);
    }
    // The finding's extremes, opposite-sign f64::MAX: refused.
    check_ab_refused(-f64::MAX, f64::MAX);
}

validation::negative_control!(
    stain_custom_stop_ramp_ab_bound,
    "a stop at the bound, a = 1, is accepted, so the refusal check must fail on it",
    expected = "was accepted",
    check_ab_refused(1.0, 0.0)
);

// ----- stain_custom_stop_ramp_endpoints_exact (REQ-COL-140) -----

/// Checks that `got`, a ramp's colour at `t`, is `want` exactly.
fn check_exact(got: Option<[f64; 3]>, t: f64, want: [f64; 3]) {
    let got = got.expect("a finite t");
    assert!(
        got == want,
        "at t = {t} the ramp is {got:?}, not exactly {want:?}"
    );
}

#[test]
fn stain_custom_stop_ramp_endpoints_exact() {
    // Stops at 0.5 and 0.75, cyclic: a hair below 0.5 the wrap's offset rounds to its whole span, u = 1, and the
    // ramp is the first stop's colour exactly, which `last + 1·(first − last)` misses by an ulp (0.3 + (0.05 − 0.3)).
    let (first, last) = ([0.2, 0.05, 0.15], [0.9, 0.3, -0.1]);
    let r = Ramp::new(
        vec![
            Stop {
                position: 0.5,
                oklab: first,
            },
            Stop {
                position: 0.75,
                oklab: last,
            },
        ],
        true,
    )
    .expect("a ramp");
    let t = 0.5f64.next_down();
    check_exact(r.oklab_at(t), t, first);
    check_exact(r.oklab_at(0.75), 0.75, last);
}

validation::negative_control!(
    stain_custom_stop_ramp_endpoints_exact,
    "the difference form `last + u (first − last)` at u = 1 must fail the exactness check",
    expected = "not exactly",
    {
        let (first, last) = ([0.2, 0.05, 0.15], [0.9, 0.3, -0.1]);
        check_exact(Some(mix(last, first, 1.0)), 1.0, first)
    }
);

// ----- the refusals name their reasons -----

/// Checks that `r` reads `want`.
fn check_reason(r: &Refusal, want: &str) {
    assert_eq!(r.to_string(), want, "the refusal {r:?} reads otherwise");
}

/// Each refusal and what it reads.
fn reasons() -> Vec<(Refusal, &'static str)> {
    vec![
        (
            Refusal::FixedSingleton {
                kind: NodeKind::Out,
                action: Action::Delete,
            },
            "the OUT is a fixed singleton: it is never deleted",
        ),
        (
            Refusal::FixedSingleton {
                kind: NodeKind::Out,
                action: Action::Add,
            },
            "the OUT is a fixed singleton: it is never added",
        ),
        (
            Refusal::FixedSingleton {
                kind: NodeKind::Out,
                action: Action::Duplicate,
            },
            "the OUT is a fixed singleton: it is never duplicated",
        ),
        (Refusal::NoNode(NodeId(7)), "no node 7"),
        (
            Refusal::NoPort {
                node: NodeId(3),
                port: 2,
                ports: 1,
            },
            "node 3 has 1 in-port(s); no port 2",
        ),
        (
            Refusal::Cycle {
                from: NodeId(4),
                to: NodeId(5),
            },
            "node 5 already feeds node 4: the wire would close a cycle",
        ),
        (Refusal::NoChange, "the edit leaves the graph as it is"),
        (
            Refusal::Graph(crate::contract::stain::graph::GraphError("why".into())),
            "why",
        ),
    ]
}

#[test]
fn stain_refusals_name_their_reasons() {
    for (r, want) in reasons() {
        check_reason(&r, want);
    }
}

validation::negative_control!(
    stain_refusals_name_their_reasons,
    "a refusal checked against another's reason must fail",
    expected = "reads otherwise",
    check_reason(&reasons()[0].0, reasons()[1].1)
);

/// The stain graph's ports, edits and properties.
/// - render_gui_spec Part II §3, §3.1: each node kind's in-ports and out-port are §3.1's row, the
///   ports directional and typed `field` / `vec3` / `f32`, a source's out-port subtype following its field.
/// - §4, §7, §15: `OUT` is never added, deleted or duplicated; a graph with two, or none, is refused on reading too;
///   after any edit sequence there is exactly one.
/// - §4, §15; a property: over random edit sequences the graph stays acyclic, every wire that would close a cycle is
///   refused, and the free interior takes any number of nodes.
/// - §6: over every out-type × in-type pair a wire attaches whatever the types; one that does not fit is a problem on
///   the node it enters; a categorical field onto a colour map in gradient mode attaches.
/// - §6, §15: a second wire on an occupied in-port replaces the first; an out-port feeds five and more.
/// - gui_state_contract §5: node ids, wires and per-node params round-trip through `RenderState`;
///   picking an occupant is one `SetField`, one undo entry.
/// - colour_composition §9.4, "The custom-stop ramp": the ramp's stops, positions, OKLab interpolation,
///   clamped or cyclic ends, hard edge and invalid `t`; it round-trips through `RenderState`.
///
/// Each test has its negative control. The OKLab conversion here is transcribed from Ottosson (2020), "A
/// perceptual color space for image processing", independently of the crate's.
mod graph_edits {
    use crate::contract::interface::EngineInterface;
    use crate::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
    use crate::contract::set_field::{Edit, RenderField, SetField};
    use crate::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
        SimConfig, Slice, SliceFrame, Window, Z_Q3,
    };
    use crate::contract::stain::edit::{apply, Refusal, StainEdit};
    use crate::contract::stain::graph::{NodeId, NodeKind, Occupant, StainGraph};
    use crate::contract::stain::ports::{Direction, PortType, Subtype};
    use crate::contract::stain::ramp::{Ramp, Stop};
    use crate::contract::store::StateStore;
    use proptest::prelude::*;
    use render::assemble::{self, Subtype as FieldSubtype};
    use serde_json::{json, Value};
    use validation::negative_control;

    // ── Helpers ─────────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The graph a `SetField` writes, or `None` where it writes something else.
    fn written(set: &SetField) -> Option<StainGraph> {
        match &set.edit {
            Edit::Render(RenderField::StainGraph(g)) => Some(g.clone()),
            _ => None,
        }
    }

    /// `edit` on `g`: the graph after it, or the refusal.
    fn try_edit(g: &StainGraph, edit: StainEdit) -> Result<StainGraph, Refusal> {
        apply(g, &edit).map(|s| written(&s).expect("an accepted stain edit writes the stain graph"))
    }

    /// `edit` on `g`, which must be accepted.
    fn must(g: &StainGraph, edit: StainEdit) -> StainGraph {
        try_edit(g, edit.clone()).unwrap_or_else(|r| panic!("{edit:?} was refused: {r}"))
    }

    /// The id of the node the graph has that `before` had not.
    fn new_id(before: &StainGraph, after: &StainGraph) -> NodeId {
        let old: Vec<NodeId> = before.nodes().map(|n| n.id).collect();
        let fresh: Vec<NodeId> = after
            .nodes()
            .map(|n| n.id)
            .filter(|id| !old.contains(id))
            .collect();
        assert_eq!(fresh.len(), 1, "an add made {} new nodes", fresh.len());
        fresh[0]
    }

    fn add(g: &StainGraph, kind: NodeKind, occupant: Occupant) -> (StainGraph, NodeId) {
        let next = must(g, StainEdit::Add { kind, occupant });
        let id = new_id(g, &next);
        (next, id)
    }

    fn wire(g: &StainGraph, from: NodeId, to: NodeId, port: u32) -> StainGraph {
        must(g, StainEdit::Wire { from, to, port })
    }

    fn the(g: &StainGraph, kind: NodeKind) -> NodeId {
        let ids: Vec<NodeId> = g.nodes().filter(|n| n.kind == kind).map(|n| n.id).collect();
        assert_eq!(ids.len(), 1, "the graph holds {} {kind:?} nodes", ids.len());
        ids[0]
    }

    fn count(g: &StainGraph, kind: NodeKind) -> usize {
        g.nodes().filter(|n| n.kind == kind).count()
    }

    /// A source field of subtype `want`, from the scanned registry.
    fn field_of(want: FieldSubtype) -> String {
        assemble::source_fields()
            .expect("the registry's fields")
            .into_iter()
            .find(|f| assemble::field_subtype(f) == Ok(want))
            .unwrap_or_else(|| panic!("no source field is {want:?}"))
    }

    /// A recolour occupant with two field inputs after its colour.
    const POST2: &str = "// @input m
// @input n
fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * ctx.inputs[0].x * ctx.inputs[1].x; }
";

    /// A recolour occupant declaring no input, so one default `field`.
    const HALVE: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 0.5; }";

    /// A colour occupant showing its one field input as grey.
    const SHOW: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }";

    /// A maths occupant: values in, a value out.
    const MATH: &str = "fn math(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";

    /// A constant occupant: a number.
    const NUMBER: &str = "fn number(ctx: Ctx) -> f32 { return 0.5; }";

    /// A colour occupant with two field inputs.
    const COLOUR2: &str = "// @input a
// @input b
fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x, ctx.inputs[1].x, 0.0); }
";

    /// A value occupant declaring two field inputs.
    #[cfg(feature = "controls")]
    const BRIGHT2: &str = "// @input a
// @input b
fn value(ctx: Ctx) -> f32 { return ctx.inputs[0].x * ctx.inputs[1].x; }
";

    /// A value occupant with one uniform, `k`, in `[0, 2]`.
    const BRIGHT_K: &str = "// @uniform k: f32 = 1.0 [0.0, 2.0]
fn value(ctx: Ctx) -> f32 { return ctx.inputs[0].x * uniforms.k; }
";

    fn custom(text: &str) -> Occupant {
        Occupant::Custom(text.to_owned())
    }

    fn sim() -> SimConfig {
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
            slice: Slice {
                frame: SliceFrame::along(Z_Q3),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(100.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn state(graph: StainGraph) -> RenderState {
        RenderState {
            stain_graph: graph,
            overlays: Overlays::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            hover: Hover::default(),
            debug_view: false,
            time_axis: None,
        }
    }

    // ── node kinds and their ports ─────────────────────────────────────────────────────────────────────────

    /// Node `id`'s ports as (in types, out types), each checked for its direction.
    fn row(g: &StainGraph, id: NodeId) -> (Vec<PortType>, Vec<PortType>) {
        let p = g.ports_of(id).expect("ports");
        for i in &p.inputs {
            assert_eq!(
                i.direction,
                Direction::In,
                "node {} has an in-port marked out",
                id.0
            );
        }
        for o in &p.outputs {
            assert_eq!(
                o.direction,
                Direction::Out,
                "node {} has an out-port marked in",
                id.0
            );
        }
        (
            p.inputs.iter().map(|p| p.ty).collect(),
            p.outputs.iter().map(|p| p.ty).collect(),
        )
    }

    /// A node's expected row: its id, its name for the failure message, its in-port types and its out-port types.
    type Rows = Vec<(NodeId, &'static str, Vec<PortType>, Vec<PortType>)>;

    /// Checks each node's row against §3.1.
    fn check_kind_rows(g: &StainGraph, rows: &Rows) {
        for (id, name, want_in, want_out) in rows {
            let (ins, outs) = row(g, *id);
            assert_eq!(&outs, want_out, "{name}'s out-port is not §3.1's");
            assert_eq!(&ins, want_in, "{name}'s in-ports are not §3.1's row");
        }
    }

    /// One node of each kind, a map of each shape, an identity map, and §3.1's row for each.
    fn every_kind() -> (StainGraph, Rows) {
        use PortType::{Field, Vec3, F32};
        let g = StainGraph::new();
        let scalar = field_of(FieldSubtype::Scalar);
        let (g, s) = add(&g, NodeKind::Source, Occupant::Field(scalar));
        let (g, c) = add(&g, NodeKind::Map, custom(SHOW));
        let (g, c2) = add(&g, NodeKind::Map, custom(COLOUR2));
        let (g, b) = add(&g, NodeKind::Map, custom(BRIGHT_K));
        let (g, p) = add(&g, NodeKind::Map, custom(HALVE));
        let (g, p2) = add(&g, NodeKind::Map, custom(POST2));
        let (g, id) = add(&g, NodeKind::Map, Occupant::None);
        let (g, k) = add(&g, NodeKind::Combiner, Occupant::None);
        let (g, m) = add(&g, NodeKind::Math, custom(MATH));
        let (g, n) = add(&g, NodeKind::Constant, custom(NUMBER));
        let (g, r) = add(&g, NodeKind::Reroute, Occupant::None);
        let out = the(&g, NodeKind::Out);
        let rows = vec![
            (s, "source", vec![], vec![Field]),
            (c, "colour map", vec![Field], vec![Vec3]),
            (c2, "two-input colour map", vec![Field, Field], vec![Vec3]),
            (b, "value map", vec![Field], vec![F32]),
            (p, "recolour", vec![Vec3, Field], vec![Vec3]),
            (
                p2,
                "two-input recolour",
                vec![Vec3, Field, Field],
                vec![Vec3],
            ),
            (id, "identity map", vec![Field], vec![]),
            (k, "combiner", vec![Vec3, Vec3], vec![Vec3]),
            (m, "maths", vec![F32, F32], vec![F32]),
            (n, "constant", vec![], vec![F32]),
            (r, "reroute", vec![Field], vec![]),
            (out, "OUT", vec![Vec3], vec![]),
        ];
        (g, rows)
    }

    #[test]
    fn stain_node_kinds_rows() {
        let (g, rows) = every_kind();
        // Every one of the seven kinds is present.
        for k in [
            NodeKind::Source,
            NodeKind::Map,
            NodeKind::Combiner,
            NodeKind::Constant,
            NodeKind::Math,
            NodeKind::Reroute,
            NodeKind::Out,
        ] {
            assert!(count(&g, k) >= 1, "no {k:?} node");
        }
        check_kind_rows(&g, &rows);
    }

    negative_control!(
        stain_node_kinds_rows,
        "a value map's row read as the colour map's (a vec3 out) must fail",
        expected = "out-port is not §3.1's",
        {
            let (g, mut rows) = every_kind();
            // Claim the value map is a colour map: its row has an f32 out.
            let colour_out = rows[1].3.clone();
            rows[3].3 = colour_out;
            check_kind_rows(&g, &rows)
        }
    );

    /// A source's out-port subtype follows the field it reads (§3.1 notes; §3: scalar / vector / categorical / point⟨q⟩),
    /// and a colour node's in-port reports the subtype wired into it, which picks its inspector (§9).
    fn check_subtypes(scalar: &str, categorical: &str) {
        let g = StainGraph::new();
        let (g, s) = add(&g, NodeKind::Source, Occupant::Field(scalar.to_owned()));
        let (g, k) = add(
            &g,
            NodeKind::Source,
            Occupant::Field(categorical.to_owned()),
        );
        let (g, c) = add(&g, NodeKind::Map, Occupant::None);
        let out = |g: &StainGraph, id| g.ports_of(id).unwrap().outputs[0].subtype;
        assert_eq!(
            out(&g, s),
            Some(Subtype::Scalar),
            "a scalar field's source is not scalar"
        );
        assert_eq!(
            out(&g, k),
            Some(Subtype::Categorical),
            "a categorical field's source is not categorical"
        );
        let g = wire(&g, s, c, 0);
        assert_eq!(
            g.ports_of(c).unwrap().inputs[0].subtype,
            Some(Subtype::Scalar)
        );
        let g = wire(&g, k, c, 0);
        assert_eq!(
            g.ports_of(c).unwrap().inputs[0].subtype,
            Some(Subtype::Categorical),
            "the colour node's in-port did not take the categorical subtype"
        );
    }

    #[test]
    fn stain_source_subtype_follows_field() {
        check_subtypes(
            &field_of(FieldSubtype::Scalar),
            &field_of(FieldSubtype::Categorical),
        );
    }

    negative_control!(
        stain_source_subtype_follows_field,
        "a scalar field passed as the categorical one must fail",
        expected = "categorical field's source is not categorical",
        {
            let s = field_of(FieldSubtype::Scalar);
            check_subtypes(&s, &s)
        }
    );

    /// A value occupant declaring `n` field inputs.
    fn value_with(n: usize) -> String {
        let mut text = String::new();
        for i in 0..n {
            text += &format!("// @input i{i}\n");
        }
        text + "fn value(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }\n"
    }

    /// A map takes one to [`render::assemble::MAX_INPUTS`] field inputs; an occupant declaring more is refused, and
    /// the graph is unchanged.
    fn check_input_bound(text: &str) {
        let g = StainGraph::new();
        let r = try_edit(
            &g,
            StainEdit::Add {
                kind: NodeKind::Map,
                occupant: custom(text),
            },
        );
        assert!(
            r.is_err(),
            "a map with more than the most field inputs was accepted"
        );
    }

    #[test]
    fn stain_map_takes_a_bounded_number_of_fields() {
        let most = assemble::MAX_INPUTS;
        check_input_bound(&value_with(most + 1));
        // Up to the bound, a map takes the inputs it declares, and a value map's row follows.
        for n in [1, 2, most] {
            let g = must(
                &StainGraph::new(),
                StainEdit::Add {
                    kind: NodeKind::Map,
                    occupant: custom(&value_with(n)),
                },
            );
            assert_eq!(
                g.in_ports(NodeId(1)).unwrap(),
                vec![PortType::Field; n],
                "a value map declaring {n} inputs"
            );
        }
    }

    negative_control!(
        stain_map_takes_a_bounded_number_of_fields,
        "a map within the bound is accepted, so the bound check fails",
        expected = "more than the most field inputs was accepted",
        check_input_bound(BRIGHT2)
    );

    // ── fixed singletons ───────────────────────────────────────────────────────────────────────────────────

    /// Every add, delete and duplicate of `OUT` is refused, leaving exactly one; those of a combiner are not.
    fn check_singletons(g: &StainGraph) {
        let out = the(g, NodeKind::Out);
        let edits = [
            StainEdit::Add {
                kind: NodeKind::Out,
                occupant: Occupant::None,
            },
            StainEdit::Delete { node: out },
            StainEdit::Duplicate { node: out },
        ];
        for e in edits {
            if let Ok(next) = try_edit(g, e.clone()) {
                panic!("{e:?} was accepted: {} OUT(s)", count(&next, NodeKind::Out));
            }
        }
    }

    #[test]
    fn stain_singletons_refused() {
        check_singletons(&StainGraph::new());
        let (g, _rows) = every_kind();
        check_singletons(&g);
        // A free node is deleted and duplicated freely: the refusal is OUT's alone.
        let (g, c) = add(&g, NodeKind::Map, Occupant::None);
        let dup = must(&g, StainEdit::Duplicate { node: c });
        assert_eq!(count(&dup, NodeKind::Map), count(&g, NodeKind::Map) + 1);
        let del = must(&g, StainEdit::Delete { node: c });
        assert_eq!(count(&del, NodeKind::Map), count(&g, NodeKind::Map) - 1);
        // The combiner is no singleton: another is added, duplicated and deleted.
        let k = the(&g, NodeKind::Combiner);
        let (two, k2) = add(&g, NodeKind::Combiner, Occupant::Named("multiply".into()));
        assert_eq!(count(&two, NodeKind::Combiner), 2);
        assert_eq!(
            count(
                &must(&two, StainEdit::Duplicate { node: k2 }),
                NodeKind::Combiner
            ),
            3
        );
        assert_eq!(
            count(
                &must(&two, StainEdit::Delete { node: k }),
                NodeKind::Combiner
            ),
            1
        );
    }

    negative_control!(
        stain_singletons_refused,
        "a free map's duplicate is accepted, so treating it as a singleton fails",
        expected = "was accepted",
        {
            let g = StainGraph::new();
            let (g, c) = add(&g, NodeKind::Map, Occupant::None);
            if try_edit(&g, StainEdit::Duplicate { node: c }).is_ok() {
                panic!("Duplicate {{ node: {c:?} }} was accepted");
            }
        }
    );

    /// The graph as `RenderState` JSON, with its `stain_graph` replaced by `graph`.
    fn state_json_with(graph: Value) -> String {
        let mut v = serde_json::to_value(state(StainGraph::new())).expect("json");
        v["stain_graph"] = graph;
        v.to_string()
    }

    /// Reads a `RenderState` whose graph is `graph`; must be refused.
    fn check_read_refused(graph: Value, what: &str) {
        let text = state_json_with(graph);
        if serde_json::from_str::<RenderState>(&text).is_ok() {
            panic!("a RenderState whose graph {what} was read");
        }
    }

    /// The graph a new editor holds, as JSON: `OUT` alone.
    fn out_json() -> Value {
        serde_json::to_value(StainGraph::new()).expect("json")
    }

    #[test]
    fn stain_singletons_on_read() {
        // The plain graph reads: the checks below refuse on the singleton, not on the form.
        let ok: RenderState =
            serde_json::from_str(&state_json_with(out_json())).expect("the plain graph reads");
        assert_eq!(count(&ok.stain_graph, NodeKind::Out), 1);

        let mut two_outs = out_json();
        two_outs["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": 2, "kind": "out", "occupant": "none"}));
        check_read_refused(two_outs, "has two OUTs");

        check_read_refused(json!({"nodes": [], "wires": []}), "has no OUT");

        // A second combiner is no fault: the combiner is no singleton.
        let (g, _) = add(&StainGraph::new(), NodeKind::Combiner, Occupant::None);
        let (g, _) = add(&g, NodeKind::Combiner, Occupant::None);
        let two: RenderState =
            serde_json::from_str(&state_json_with(serde_json::to_value(&g).expect("json")))
                .expect("two combiners read");
        assert_eq!(count(&two.stain_graph, NodeKind::Combiner), 2);
    }

    negative_control!(
        stain_singletons_on_read,
        "the plain graph is read, so asserting it is refused fails",
        expected = "was read",
        check_read_refused(out_json(), "is the plain graph")
    );

    // ── acyclic, any number of free nodes, problems for the types (a property) ─────────────────────────────

    /// One random editor action, by indices into the graph's nodes at the time.
    #[derive(Clone, Debug)]
    enum Op {
        Add(u8),
        Wire(u8, u8, u8),
        Unwire(u8, u8),
        Delete(u8),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            2 => (0u8..5).prop_map(Op::Add),
            6 => (any::<u8>(), any::<u8>(), 0u8..3).prop_map(|(a, b, p)| Op::Wire(a, b, p)),
            1 => (any::<u8>(), 0u8..3).prop_map(|(a, p)| Op::Unwire(a, p)),
            1 => any::<u8>().prop_map(Op::Delete),
        ]
    }

    /// Whether `to` reaches `from` along the wires (each wire `a → b`), so that a wire `from → to` closes a cycle; also
    /// true for `from == to`.
    fn reaches(wires: &[(NodeId, NodeId)], to: NodeId, from: NodeId) -> bool {
        let mut stack = vec![to];
        let mut seen = vec![];
        while let Some(n) = stack.pop() {
            if n == from {
                return true;
            }
            if seen.contains(&n) {
                continue;
            }
            seen.push(n);
            for &(a, b) in wires {
                if a == n {
                    stack.push(b);
                }
            }
        }
        false
    }

    /// Whether the wires hold a cycle: some wire `a → b` with `b` reaching `a`.
    fn has_cycle(wires: &[(NodeId, NodeId)]) -> bool {
        wires.iter().any(|&(a, b)| reaches(wires, b, a))
    }

    fn pairs(g: &StainGraph) -> Vec<(NodeId, NodeId)> {
        g.wires().iter().map(|w| (w.from, w.to)).collect()
    }

    /// The checks of one graph: acyclic, one OUT, at most one wire per in-port, each wire into a port its node has, and
    /// as many problems as wires whose out-type the in-port does not take (§3.1's types, the port's own in type).
    fn check_graph(g: &StainGraph) -> Result<(), String> {
        let w = pairs(g);
        if has_cycle(&w) {
            return Err(format!("the graph holds a cycle: {w:?}"));
        }
        if count(g, NodeKind::Out) != 1 {
            return Err("the graph does not hold one OUT".into());
        }
        let mut seen = vec![];
        let mut misfits = 0;
        for wire in g.wires() {
            let ins = g.ports_of(wire.to).map_err(|e| e.to_string())?.inputs;
            let ty = ins.get(wire.port as usize).ok_or("a wire into no port")?.ty;
            let outs = g.ports_of(wire.from).map_err(|e| e.to_string())?.outputs;
            if outs.first().is_some_and(|o| !ty.takes(o.ty)) {
                misfits += 1;
            }
            if seen.contains(&(wire.to, wire.port)) {
                return Err(format!(
                    "in-port {:?}.{} holds two wires",
                    wire.to, wire.port
                ));
            }
            seen.push((wire.to, wire.port));
        }
        let problems = g.problems().map_err(|e| e.to_string())?.len();
        if problems != misfits {
            return Err(format!(
                "{problems} problem(s) for {misfits} wire(s) that do not fit their ports"
            ));
        }
        Ok(())
    }

    /// Runs `ops` from a graph of three recolours, checking each graph, and that every wire closing a cycle (by
    /// [`reaches`]) is refused and every refused edit leaves the graph as it was. Returns how many cycle-closing wires
    /// were tried.
    fn run_ops(ops: &[Op], cycle_ok: bool) -> Result<usize, String> {
        let kinds = [
            (
                NodeKind::Source,
                Occupant::Field(field_of(FieldSubtype::Scalar)),
            ),
            (NodeKind::Map, custom(SHOW)),
            (NodeKind::Map, custom(BRIGHT_K)),
            (NodeKind::Map, custom(HALVE)),
            (NodeKind::Map, custom(POST2)),
            (NodeKind::Combiner, Occupant::None),
            (NodeKind::Math, custom(MATH)),
        ];
        let mut g = StainGraph::new();
        // A combiner and three recolours on hand, ids 1 to 4 beside OUT, so recolour → recolour cycles are reachable
        // early.
        g = add(&g, NodeKind::Combiner, Occupant::None).0;
        for _ in 0..3 {
            g = add(&g, NodeKind::Map, custom(HALVE)).0;
        }
        let mut tried = 0;
        for o in ops {
            let ids: Vec<NodeId> = g.nodes().map(|n| n.id).collect();
            let pick = |i: u8| ids[i as usize % ids.len()];
            let edit = match o {
                Op::Add(k) => {
                    let (kind, occ) = kinds[*k as usize % kinds.len()].clone();
                    StainEdit::Add {
                        kind,
                        occupant: occ,
                    }
                }
                Op::Wire(a, b, p) => StainEdit::Wire {
                    from: pick(*a),
                    to: pick(*b),
                    port: u32::from(*p),
                },
                Op::Unwire(a, p) => StainEdit::Unwire {
                    to: pick(*a),
                    port: u32::from(*p),
                },
                Op::Delete(a) => StainEdit::Delete { node: pick(*a) },
            };
            let closes = match &edit {
                StainEdit::Wire { from, to, .. } => reaches(&pairs(&g), *to, *from),
                _ => false,
            };
            let port_exists = match &edit {
                StainEdit::Wire { to, port, .. } => {
                    g.ports_of(*to).unwrap().inputs.len() > *port as usize
                }
                _ => true,
            };
            if closes && port_exists {
                tried += 1;
            }
            match apply(&g, &edit) {
                Ok(set) => {
                    if closes && !cycle_ok {
                        return Err(format!("{edit:?} closes a cycle and was accepted"));
                    }
                    if set.no_history {
                        return Err(format!("{edit:?} is not undoable"));
                    }
                    g = written(&set).ok_or("an edit wrote no stain graph")?;
                    check_graph(&g)?;
                }
                // §4: a wire is refused only for a port its node lacks, a cycle, or because it is where it already
                // is; its types are no reason (a misfit is a problem on the node it enters).
                Err(r) => {
                    if let StainEdit::Wire { .. } = edit {
                        let allowed = matches!(
                            r,
                            Refusal::NoPort { .. } | Refusal::Cycle { .. } | Refusal::NoChange
                        );
                        if port_exists && !closes && !allowed {
                            return Err(format!("{edit:?} was refused for another reason: {r}"));
                        }
                    }
                }
            }
        }
        Ok(tried)
    }

    #[test]
    fn stain_wires_acyclic_property() {
        let strategy = prop::collection::vec(op(), 1..60);
        validation::prop::run(&strategy, |ops| {
            run_ops(&ops, false).map_err(TestCaseError::fail)?;
            Ok(())
        });
    }

    /// A deterministic sequence that does try cycle-closing wires between recolours, so the property's refusal arm is
    /// reached, not only possible: p1 → p2 → p3, then p3 → p1 and p2 → p2.
    fn post_cycle(cycle_ok: bool) -> Result<usize, String> {
        // Nodes: ids 0 (OUT), 1 (combiner), 2, 3, 4 (recolours), in id order.
        run_ops(
            &[
                Op::Wire(2, 3, 0),
                Op::Wire(3, 4, 0),
                Op::Wire(4, 2, 0),
                Op::Wire(3, 3, 0),
            ],
            cycle_ok,
        )
    }

    #[test]
    fn stain_cycle_closing_wire_refused() {
        let tried = post_cycle(false).expect("the sequence holds");
        assert_eq!(
            tried, 2,
            "the sequence did not try its two cycle-closing wires"
        );
        // The direct check too: p3 → p1 after p1 → p2 → p3 is refused as a cycle, and the graph unchanged.
        let g = StainGraph::new();
        let (g, p1) = add(&g, NodeKind::Map, custom(HALVE));
        let (g, p2) = add(&g, NodeKind::Map, custom(HALVE));
        let (g, p3) = add(&g, NodeKind::Map, custom(HALVE));
        let g = wire(&wire(&g, p1, p2, 0), p2, p3, 0);
        match apply(
            &g,
            &StainEdit::Wire {
                from: p3,
                to: p1,
                port: 0,
            },
        ) {
            Err(Refusal::Cycle { .. }) => {}
            other => panic!("a cycle-closing wire was not refused as a cycle: {other:?}"),
        }
        assert!(matches!(
            apply(
                &g,
                &StainEdit::Wire {
                    from: p2,
                    to: p2,
                    port: 0
                }
            ),
            Err(Refusal::Cycle { .. })
        ));
    }

    negative_control!(
    stain_wires_acyclic_property,
    "the property's own cycle detector must catch an accepted cycle: a cycle-closing wire counted as accepted fails",
    expected = "holds a cycle",
    {
        let p = |n| NodeId(n);
        let w = [(p(2), p(3)), (p(3), p(4)), (p(4), p(2))];
        assert!(!has_cycle(&w), "the graph holds a cycle: {w:?}");
    }
);

    negative_control!(
        stain_cycle_closing_wire_refused,
        "a sequence that tries no cycle-closing wire must fail the count",
        expected = "did not try its two cycle-closing wires",
        {
            let tried = run_ops(&[Op::Wire(2, 3, 0)], false).expect("holds");
            assert_eq!(
                tried, 2,
                "the sequence did not try its two cycle-closing wires"
            );
        }
    );

    /// §4: the free interior takes any number of source, map, combiner and maths nodes.
    fn check_many(n: usize) {
        let mut g = StainGraph::new();
        let kinds = [
            (
                NodeKind::Source,
                Occupant::Field(field_of(FieldSubtype::Scalar)),
            ),
            (NodeKind::Map, Occupant::None),
            (NodeKind::Combiner, Occupant::None),
            (NodeKind::Math, Occupant::None),
        ];
        for (kind, occ) in &kinds {
            for _ in 0..n {
                g = add(&g, *kind, occ.clone()).0;
            }
        }
        for (kind, _) in &kinds {
            assert_eq!(
                count(&g, *kind),
                n,
                "the graph does not hold {n} {kind:?} nodes"
            );
        }
        // One source fans out to every map, all accepted.
        let src = g.nodes().find(|x| x.kind == NodeKind::Source).unwrap().id;
        let targets: Vec<NodeId> = g
            .nodes()
            .filter(|x| x.kind == NodeKind::Map)
            .map(|x| x.id)
            .collect();
        for t in targets {
            g = wire(&g, src, t, 0);
        }
        check_graph(&g).expect("the graph holds");
    }

    #[test]
    fn stain_free_interior_any_number() {
        check_many(20);
    }

    negative_control!(
        stain_free_interior_any_number,
        "the count check fails when the graph holds fewer than claimed",
        expected = "does not hold",
        {
            let g = StainGraph::new();
            let g = add(&g, NodeKind::Map, Occupant::None).0;
            assert_eq!(
                count(&g, NodeKind::Map),
                2,
                "the graph does not hold 2 Map nodes"
            );
        }
    );

    // ── a wire that does not fit its port is a problem, not a refusal ──────────────────────────────────────

    /// A graph with a representative of each out-type and in-type: (graph, outs by type, ins by type).
    #[allow(clippy::type_complexity)]
    fn typed() -> (
        StainGraph,
        Vec<(PortType, NodeId)>,
        Vec<(PortType, NodeId, u32)>,
    ) {
        let g = StainGraph::new();
        let out = the(&g, NodeKind::Out);
        let (g, s) = add(
            &g,
            NodeKind::Source,
            Occupant::Field(field_of(FieldSubtype::Scalar)),
        );
        let (g, c) = add(&g, NodeKind::Map, custom(SHOW));
        let (g, b) = add(&g, NodeKind::Map, custom(BRIGHT_K));
        let (g, p) = add(&g, NodeKind::Map, custom(POST2));
        let (g, k) = add(&g, NodeKind::Combiner, Occupant::None);
        let (g, m) = add(&g, NodeKind::Math, custom(MATH));
        let outs = vec![
            (PortType::Field, s),
            (PortType::Vec3, c),
            (PortType::Vec3, k),
            (PortType::Vec3, p),
            (PortType::F32, b),
        ];
        let ins = vec![
            (PortType::Field, c, 0),
            (PortType::Field, b, 0),
            (PortType::Field, p, 1),
            (PortType::Vec3, k, 0),
            (PortType::Vec3, p, 0),
            (PortType::Vec3, out, 0),
            (PortType::F32, m, 0),
        ];
        (g, outs, ins)
    }

    /// Wires each pair of an out and an in whose types differ, the in-port not taking the out, alone into `g`; each is
    /// accepted and is exactly one problem. Returns the number tried.
    fn check_mismatches(
        g: &StainGraph,
        outs: &[(PortType, NodeId)],
        ins: &[(PortType, NodeId, u32)],
    ) -> usize {
        let mut n = 0;
        for &(ot, from) in outs {
            for &(it, to, port) in ins {
                if it.takes(ot) || from == to {
                    continue;
                }
                n += 1;
                let h = must(g, StainEdit::Wire { from, to, port });
                let found = h.problems().unwrap().len();
                assert_eq!(
                    found, 1,
                    "a {ot:?} → {it:?} wire ({from:?} → {to:?}.{port}) was not a problem"
                );
            }
        }
        n
    }

    /// Wires each pair whose in-port takes the out alone into `g`; none is a problem. Returns the number tried.
    fn check_fits(
        g: &StainGraph,
        outs: &[(PortType, NodeId)],
        ins: &[(PortType, NodeId, u32)],
    ) -> usize {
        let mut n = 0;
        for &(ot, from) in outs {
            for &(it, to, port) in ins {
                if !it.takes(ot) || from == to {
                    continue;
                }
                n += 1;
                let h = must(g, StainEdit::Wire { from, to, port });
                let found = h.problems().unwrap().len();
                assert_eq!(
                    found, 0,
                    "a {ot:?} → {it:?} wire ({from:?} → {to:?}.{port}) was a problem"
                );
            }
        }
        n
    }

    #[test]
    fn stain_wire_types_matrix() {
        let (g, outs, ins) = typed();
        let n = check_mismatches(&g, &outs, &ins);
        // 5 outs × 7 ins is 35, less the 5 self-wires (a node into itself): 30 pairs, 14 whose in-port takes the out
        // (field → field 3, vec3 → vec3 7, f32 → f32 1, and f32 → vec3, as grey, 3), so 16 do not.
        assert_eq!(n, 16, "{n} mismatched pairs tried, not the matrix's 16");
        let fits = check_fits(&g, &outs, &ins);
        assert_eq!(fits, 14, "{fits} fitting pairs tried, not the matrix's 14");
        // The two the verify detail names: vec3 → f32 and field → vec3.
        let (c, s, k, m) = (outs[1].1, outs[0].1, outs[2].1, ins[6].1);
        for (from, to, port) in [(c, m, 0), (s, k, 0)] {
            let h = must(&g, StainEdit::Wire { from, to, port });
            assert_eq!(h.problems().unwrap().len(), 1);
        }
    }

    negative_control!(
        stain_wire_types_matrix,
        "a matching pair fed to the mismatch check is no problem, so the check fails",
        expected = "was not a problem",
        {
            let (g, outs, ins) = typed();
            // Pretend the source's out-port is a vec3: the source → colour field wire is then a "mismatch".
            let lying = [(PortType::Vec3, outs[0].1)];
            let lying_in = [(PortType::Field, ins[0].1, ins[0].2)];
            check_mismatches(&g, &lying, &lying_in);
        }
    );

    /// §6: subtype is not a gate. A colour map in gradient mode (a scalar wired, its ramp set) takes a categorical field.
    fn check_categorical_onto_gradient(categorical: &str) {
        let g = StainGraph::new();
        let (g, s) = add(
            &g,
            NodeKind::Source,
            Occupant::Field(field_of(FieldSubtype::Scalar)),
        );
        let (g, k) = add(
            &g,
            NodeKind::Source,
            Occupant::Field(categorical.to_owned()),
        );
        let (g, c) = add(&g, NodeKind::Map, Occupant::None);
        let g = wire(&g, s, c, 0);
        let g = must(
            &g,
            StainEdit::Ramp {
                node: c,
                ramp: Some(two_stop(false)),
            },
        );
        let g = match try_edit(
            &g,
            StainEdit::Wire {
                from: k,
                to: c,
                port: 0,
            },
        ) {
            Ok(g) => g,
            Err(r) => panic!("a categorical field onto a gradient colour node was refused: {r}"),
        };
        assert_eq!(
            g.ports_of(c).unwrap().inputs[0].subtype,
            Some(Subtype::Categorical),
            "the colour node did not see the categorical subtype"
        );
    }

    #[test]
    fn stain_subtype_not_a_gate() {
        check_categorical_onto_gradient(&field_of(FieldSubtype::Categorical));
    }

    negative_control!(
        stain_subtype_not_a_gate,
        "a scalar field is not categorical, so the subtype check fails",
        expected = "did not see the categorical subtype",
        check_categorical_onto_gradient(&field_of(FieldSubtype::Scalar))
    );

    // ── in-port arity one, out-port unbounded ──────────────────────────────────────────────────────────────

    /// The wires into `to`.`port`.
    fn into(g: &StainGraph, to: NodeId, port: u32) -> Vec<NodeId> {
        g.wires()
            .iter()
            .filter(|w| w.to == to && w.port == port)
            .map(|w| w.from)
            .collect()
    }

    /// Drops `first` then `second` on `c`'s in-port 0; returns who holds it.
    fn last_write(swap: bool) -> Vec<NodeId> {
        let g = StainGraph::new();
        let scalar = field_of(FieldSubtype::Scalar);
        let (g, s1) = add(&g, NodeKind::Source, Occupant::Field(scalar.clone()));
        let (g, s2) = add(&g, NodeKind::Source, Occupant::Field(scalar));
        let (g, c) = add(&g, NodeKind::Map, Occupant::None);
        let (first, second) = if swap { (s2, s1) } else { (s1, s2) };
        let g = wire(&wire(&g, first, c, 0), second, c, 0);
        let held = into(&g, c, 0);
        assert_eq!(
            held,
            vec![s2],
            "the in-port holds {held:?}, not the last wire alone"
        );
        held
    }

    #[test]
    fn stain_in_port_last_write_wins() {
        last_write(false);
        // On the combiner's first in-port too: a second colour map replaces the first.
        let g = StainGraph::new();
        let (g, combiner) = add(&g, NodeKind::Combiner, Occupant::None);
        let (g, c1) = add(&g, NodeKind::Map, custom(SHOW));
        let (g, c2) = add(&g, NodeKind::Map, custom(SHOW));
        let g = wire(&wire(&g, c1, combiner, 0), c2, combiner, 0);
        assert_eq!(into(&g, combiner, 0), vec![c2]);
        // And OUT's: a recolour dropped on OUT replaces the combiner's wire.
        let out = the(&g, NodeKind::Out);
        let g = wire(&g, combiner, out, 0);
        let (g, p) = add(&g, NodeKind::Map, custom(HALVE));
        let g = wire(&g, p, out, 0);
        assert_eq!(into(&g, out, 0), vec![p]);
    }

    negative_control!(
        stain_in_port_last_write_wins,
        "the first wire dropped is not the one held",
        expected = "not the last wire alone",
        {
            last_write(true);
        }
    );

    /// One source's out-port feeding `n` colour maps.
    fn fan_out(n: usize) -> usize {
        let g = StainGraph::new();
        let (mut g, s) = add(
            &g,
            NodeKind::Source,
            Occupant::Field(field_of(FieldSubtype::Scalar)),
        );
        for _ in 0..n {
            let (h, c) = add(&g, NodeKind::Map, Occupant::None);
            g = wire(&h, s, c, 0);
        }
        g.wires().iter().filter(|w| w.from == s).count()
    }

    #[test]
    fn stain_out_port_fan_out() {
        assert_eq!(fan_out(5), 5, "an out-port does not hold five wires");
        assert_eq!(fan_out(40), 40, "an out-port does not hold forty wires");
    }

    negative_control!(
        stain_out_port_fan_out,
        "four wires are not five",
        expected = "does not hold five",
        assert_eq!(fan_out(4), 5, "an out-port does not hold five wires")
    );

    // ── RenderState round-trip; picking an occupant is one SetField ────────────────────────────────────────

    /// A wired graph with ids, wires, a param and a ramp.
    fn full() -> StainGraph {
        let g = StainGraph::new();
        let out = the(&g, NodeKind::Out);
        let (g, s) = add(
            &g,
            NodeKind::Source,
            Occupant::Field(field_of(FieldSubtype::Scalar)),
        );
        let (g, c) = add(&g, NodeKind::Map, custom(SHOW));
        let (g, b) = add(&g, NodeKind::Map, custom(BRIGHT_K));
        let (g, combiner) = add(&g, NodeKind::Combiner, Occupant::None);
        let (g, p) = add(&g, NodeKind::Map, custom(HALVE));
        let g = must(
            &g,
            StainEdit::Param {
                node: b,
                name: "k".into(),
                value: vec![1.25],
            },
        );
        let g = must(
            &g,
            StainEdit::Ramp {
                node: c,
                ramp: Some(two_stop(true)),
            },
        );
        let mut g = g;
        for (f, t, port) in [
            (s, c, 0),
            (s, b, 0),
            (c, combiner, 0),
            (b, combiner, 1),
            (combiner, p, 0),
            (p, out, 0),
        ] {
            g = wire(&g, f, t, port);
        }
        g
    }

    fn check_round_trip(g: StainGraph, corrupt: bool) {
        let st = state(g.clone());
        let mut text = serde_json::to_string(&st).expect("serialise");
        if corrupt {
            text = text.replacen("1.25", "1.5", 1);
        }
        let back: RenderState = serde_json::from_str(&text).expect("read back");
        assert_eq!(back, st, "the RenderState did not round-trip");
        // Ids, wires and params survive by value, not only by equality of the whole.
        let ids = |g: &StainGraph| {
            g.nodes()
                .map(|n| (n.id, n.kind, n.occupant.clone(), n.params.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&back.stain_graph), ids(&g));
        assert_eq!(back.stain_graph.wires(), g.wires());
    }

    #[test]
    fn stain_renderstate_roundtrip_full_graph() {
        let g = full();
        // The graph is not the default: it carries ids past OUT, wires and a param.
        assert!(g.nodes().count() >= 6 && g.wires().len() >= 6);
        assert!(g.nodes().any(|n| n.params.get("k") == Some(&vec![1.25])));
        check_round_trip(g, false);
    }

    negative_control!(
        stain_renderstate_roundtrip_full_graph,
        "a param changed in the text fails the round trip",
        expected = "did not round-trip",
        check_round_trip(full(), true)
    );

    /// Picking `occupant` for node `node`: one `SetField`, undoable, which one undo reverses whole. Returns the number of
    /// undo entries the pick made.
    fn check_pick(node_kind: NodeKind, occupant: Occupant, picks: usize) -> u32 {
        let g = full();
        let node = g.nodes().find(|n| n.kind == node_kind).unwrap().id;
        let mut store = StateStore::new(sim(), state(g.clone()));
        let before = store.snapshot().history;
        let set = apply(
            &g,
            &StainEdit::Occupant {
                node,
                occupant: occupant.clone(),
            },
        )
        .expect("the pick is accepted");
        assert!(!set.no_history, "the pick is not undoable");
        let next = written(&set).expect("the pick writes the stain graph");
        assert_eq!(next.node(node).unwrap().occupant, occupant);
        // Every other node, and the node's id, unchanged.
        for n in g.nodes().filter(|n| n.id != node) {
            assert_eq!(
                next.node(n.id),
                Some(n),
                "picking an occupant changed another node"
            );
        }
        for _ in 0..picks {
            store.set_field(set.clone());
        }
        assert_eq!(store.snapshot().render.stain_graph, next);
        let after = store.snapshot().history;
        let entries = after.undo_depth - before.undo_depth;
        store.undo();
        assert_eq!(
            entries, 1,
            "picking an occupant made {entries} undo entries"
        );
        assert_eq!(
            store.snapshot().render.stain_graph,
            g,
            "one undo did not restore the graph"
        );
        entries
    }

    #[test]
    fn stain_pick_occupant_one_setfield() {
        check_pick(NodeKind::Combiner, Occupant::Named("multiply".into()), 1);
        let other = assemble::source_fields()
            .unwrap()
            .into_iter()
            .find(|f| {
                *f != field_of(FieldSubtype::Scalar)
                    && assemble::field_subtype(f) == Ok(FieldSubtype::Scalar)
            })
            .expect("a second scalar field");
        check_pick(NodeKind::Source, Occupant::Field(other), 1);
    }

    negative_control!(
        stain_pick_occupant_one_setfield,
        "two picks sent make two entries, so the one-entry check fails",
        expected = "made 2 undo entries",
        {
            check_pick(NodeKind::Combiner, Occupant::Named("multiply".into()), 2);
        }
    );

    // ── the custom-stop ramp (colour_composition §9.4) ─────────────────────────────────────────────────────

    /// Ottosson (2020): linear sRGB → OKLab.
    fn ottosson_forward([r, g, b]: [f64; 3]) -> [f64; 3] {
        let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
        let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
        let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
        let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
        ]
    }

    /// Ottosson (2020): OKLab → linear sRGB.
    fn ottosson_inverse([l, a, b]: [f64; 3]) -> [f64; 3] {
        let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
        let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
        let s_ = l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
        let (l, m, s) = (l_.powi(3), m_.powi(3), s_.powi(3));
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
        ]
    }

    fn mix(a: [f64; 3], b: [f64; 3], u: f64) -> [f64; 3] {
        [0, 1, 2].map(|i| a[i] + u * (b[i] - a[i]))
    }

    /// Agreement of two f64 evaluations of the same formula: only rounding separates them, a few ulps of values of order
    /// 1, so 1e-12; the rgb-space control differs by order 1e-2.
    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() <= 1e-12)
    }

    const RED: [f64; 3] = [0.627_955, 0.224_863, 0.125_846];
    const BLUE: [f64; 3] = [0.452_014, -0.032_457, -0.311_528];
    const GREEN: [f64; 3] = [0.866_440, -0.233_888, 0.179_498];

    fn stop(position: f64, oklab: [f64; 3]) -> Stop {
        Stop { position, oklab }
    }

    fn two_stop(cyclic: bool) -> Ramp {
        Ramp::new(vec![stop(0.2, RED), stop(0.8, BLUE)], cyclic).expect("a ramp")
    }

    #[test]
    fn ottosson_transcription() {
        // Our forward transform reproduces the published OKLab of the sRGB primaries (Ottosson's reference values, as
        // tabulated to 6 decimals: the bound is half the last digit), and the crate's inverse inverts it to the precision
        // of the 10-digit published coefficients.
        for (rgb, lab) in [
            ([1.0, 0.0, 0.0], RED),
            ([0.0, 1.0, 0.0], GREEN),
            ([0.0, 0.0, 1.0], BLUE),
        ] {
            let f = ottosson_forward(rgb);
            for i in 0..3 {
                assert!(
                    (f[i] - lab[i]).abs() <= 5e-6,
                    "OKLab of {rgb:?} is {f:?}, not {lab:?}"
                );
            }
        }
        // The crate's OKLab → linear sRGB is Ottosson's inverse, transcribed here independently: only f64 rounding
        // separates the two, over the OKLab of the primaries, white, greys and mixed colours.
        for c in [
            [1.0, 0.0, 0.0],
            [0.2, 0.7, 0.1],
            [0.05, 0.4, 0.9],
            [1.0, 1.0, 1.0],
            [0.18, 0.18, 0.18],
        ] {
            let lab = ottosson_forward(c);
            let crate_ = crate::contract::stain::ramp::oklab_to_linear(lab);
            assert!(
                near(crate_, ottosson_inverse(lab)),
                "the crate's OKLab → linear of {lab:?} is {crate_:?}, not Ottosson's"
            );
            // And the round trip lands back on the colour to the precision Ottosson's 10-digit coefficients carry.
            for i in 0..3 {
                assert!(
                    (crate_[i] - c[i]).abs() <= 1e-6,
                    "{lab:?} does not invert to {c:?}"
                );
            }
        }
    }

    negative_control!(
        ottosson_transcription,
        "a digit changed in a primary's reference value fails",
        expected = "OKLab of",
        {
            let f = ottosson_forward([1.0, 0.0, 0.0]);
            let lab = [0.627_955, 0.224_863, 0.125_946];
            for i in 0..3 {
                assert!(
                    (f[i] - lab[i]).abs() <= 5e-6,
                    "OKLab of red is {f:?}, not {lab:?}"
                );
            }
        }
    );

    /// How a ramp is interpolated between neighbouring stops; `LinearRgb`, the other space, is the controls' alone.
    #[derive(Clone, Copy, Debug)]
    #[cfg_attr(not(feature = "controls"), allow(dead_code))] // Built only by the negative control, under `controls`.
    enum Space {
        Oklab,
        LinearRgb,
    }

    /// §9.4's colour between stops `a` and `b` at fraction `u`, in linear sRGB.
    fn expect(space: Space, a: [f64; 3], b: [f64; 3], u: f64) -> [f64; 3] {
        match space {
            Space::Oklab => ottosson_inverse(mix(a, b, u)),
            Space::LinearRgb => mix(ottosson_inverse(a), ottosson_inverse(b), u),
        }
    }

    /// The ramp's colour at each `t` against §9.4, worked by hand: (t, a, b, u).
    fn check_ramp(r: &Ramp, cases: &[(f64, [f64; 3], [f64; 3], f64)], space: Space) {
        for &(t, a, b, u) in cases {
            let got = r
                .linear_at(t)
                .unwrap_or_else(|| panic!("no colour at t = {t}"));
            let want = expect(space, a, b, u);
            assert!(
                near(got, want),
                "at t = {t} the ramp is {got:?}, not §9.4's {want:?}"
            );
        }
    }

    /// The two-stop ramp, stops at 0.2 (red) and 0.8 (blue), not cyclic.
    fn clamped_cases() -> Vec<(f64, [f64; 3], [f64; 3], f64)> {
        vec![
            (0.2, RED, BLUE, 0.0),
            (0.5, RED, BLUE, 0.5),
            (0.35, RED, BLUE, 0.25),
            (0.8, RED, BLUE, 1.0),
            // Below the first stop, the first's colour; at or past the last, the last's; `t` clamped to [0, 1].
            (0.0, RED, RED, 0.0),
            (0.1, RED, RED, 0.0),
            (-3.0, RED, RED, 0.0),
            (0.9, BLUE, BLUE, 0.0),
            (1.0, BLUE, BLUE, 0.0),
            (7.5, BLUE, BLUE, 0.0),
        ]
    }

    /// The same stops, cyclic: `t` mod 1, wrapping from blue at 0.8 to red at 1.2 (length 0.4).
    fn cyclic_cases() -> Vec<(f64, [f64; 3], [f64; 3], f64)> {
        vec![
            (0.2, RED, BLUE, 0.0),
            (0.5, RED, BLUE, 0.5),
            (1.5, RED, BLUE, 0.5),
            (-0.5, RED, BLUE, 0.5),
            (0.8, BLUE, RED, 0.0),
            (0.9, BLUE, RED, 0.25),
            (1.0, BLUE, RED, 0.5),
            (0.0, BLUE, RED, 0.5),
            (0.1, BLUE, RED, 0.75),
            (2.1, BLUE, RED, 0.75),
            (-0.9, BLUE, RED, 0.75),
        ]
    }

    #[test]
    fn ramp_evaluates_as_9_4() {
        check_ramp(&two_stop(false), &clamped_cases(), Space::Oklab);
        check_ramp(&two_stop(true), &cyclic_cases(), Space::Oklab);
        // OKLab is the ramp's own output too: oklab_at is the linear mix of the stops.
        let r = two_stop(false);
        let lab = r.oklab_at(0.5).expect("a colour");
        assert!(near(lab, mix(RED, BLUE, 0.5)));
    }

    negative_control!(
        ramp_evaluates_as_9_4,
        "a ramp interpolated in linear rgb, the other space, fails §9.4",
        expected = "not §9.4's",
        check_ramp(&two_stop(false), &clamped_cases(), Space::LinearRgb)
    );

    /// A hard edge: two stops at one position, `t` there taking the later stop's colour.
    fn check_hard_edge(later: [f64; 3]) {
        let r = Ramp::new(
            vec![
                stop(0.0, RED),
                stop(0.5, GREEN),
                stop(0.5, BLUE),
                stop(1.0, RED),
            ],
            false,
        )
        .expect("stops may share a position");
        let at = r.linear_at(0.5).unwrap();
        assert!(
            near(at, ottosson_inverse(later)),
            "at the shared position the ramp is {at:?}"
        );
        // Either side of the edge interpolates toward its own stop.
        check_ramp(
            &r,
            &[(0.25, RED, GREEN, 0.5), (0.75, BLUE, RED, 0.5)],
            Space::Oklab,
        );
        // Just below the edge is near green, not blue.
        let below = r.oklab_at(0.5 - 1e-9).unwrap();
        assert!(
            (below[1] - GREEN[1]).abs() < 1e-6,
            "just below the edge the ramp is not green"
        );
        // Cyclic, the same.
        let rc = Ramp::new(r.stops().to_vec(), true).unwrap();
        assert!(near(rc.linear_at(0.5).unwrap(), ottosson_inverse(later)));
    }

    #[test]
    fn ramp_hard_edge_takes_later_stop() {
        check_hard_edge(BLUE);
    }

    negative_control!(
        ramp_hard_edge_takes_later_stop,
        "the earlier stop's colour at the edge fails",
        expected = "at the shared position",
        check_hard_edge(GREEN)
    );

    /// A cyclic ramp whose first stop is at 0 and last at 1, one colour: seamless, its colour at 0 and at 1 agree.
    fn check_seamless(last: [f64; 3]) {
        let r = Ramp::new(vec![stop(0.0, RED), stop(0.5, BLUE), stop(1.0, last)], true).unwrap();
        // `t` mod 1 makes the colour at 1 the colour at 0 by construction; seamless is the colour just below 1 meeting
        // it. A step of 1e-9 moves a ramp whose stops differ by order 1 over a span of 0.5 by order 1e-9, so 1e-7 bounds
        // the continuous case and a seam of order 0.1 fails it.
        let (a, b) = (r.linear_at(0.0).unwrap(), r.linear_at(1.0 - 1e-9).unwrap());
        assert!(
            (0..3).all(|i| (a[i] - b[i]).abs() <= 1e-7),
            "the cyclic ramp's colour at 0 {a:?} and just below 1 {b:?} differ"
        );
        assert!(
            near(a, r.linear_at(1.0).unwrap()),
            "t = 1 is not t = 0 on a cyclic ramp"
        );
        // t and t + 1 are one colour across the range.
        for k in 0..20 {
            let t = f64::from(k) / 20.0 + 0.013;
            assert!(near(r.linear_at(t).unwrap(), r.linear_at(t + 1.0).unwrap()));
            assert!(near(r.linear_at(t).unwrap(), r.linear_at(t - 2.0).unwrap()));
        }
    }

    #[test]
    fn ramp_cyclic_seamless() {
        check_seamless(RED);
    }

    negative_control!(
        ramp_cyclic_seamless,
        "a last stop of another colour is not seamless",
        expected = "differ",
        check_seamless(GREEN)
    );

    /// A non-finite `t` gives no colour of the ramp (the invalid-pixel treatment).
    fn check_invalid(ts: &[f64]) {
        for cyclic in [false, true] {
            let r = two_stop(cyclic);
            for &t in ts {
                assert!(
                    r.linear_at(t).is_none(),
                    "t = {t} took a colour of the ramp"
                );
                assert!(r.oklab_at(t).is_none(), "t = {t} took a colour of the ramp");
            }
        }
    }

    #[test]
    fn ramp_invalid_t() {
        check_invalid(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY]);
    }

    negative_control!(
        ramp_invalid_t,
        "a finite t takes a colour",
        expected = "took a colour of the ramp",
        check_invalid(&[0.5])
    );

    /// §9.4's stops: two or more; positions in [0, 1], never decreasing; L in [0, 1]; every number finite.
    fn bad_ramps() -> Vec<(&'static str, Vec<Stop>)> {
        vec![
            ("one stop", vec![stop(0.5, RED)]),
            ("no stops", vec![]),
            ("a position below 0", vec![stop(-0.1, RED), stop(1.0, BLUE)]),
            ("a position above 1", vec![stop(0.0, RED), stop(1.1, BLUE)]),
            ("a NaN position", vec![stop(f64::NAN, RED), stop(1.0, BLUE)]),
            (
                "decreasing positions",
                vec![stop(0.6, RED), stop(0.4, BLUE)],
            ),
            (
                "L above 1",
                vec![stop(0.0, [1.2, 0.0, 0.0]), stop(1.0, BLUE)],
            ),
            (
                "L below 0",
                vec![stop(0.0, [-0.1, 0.0, 0.0]), stop(1.0, BLUE)],
            ),
            (
                "a NaN a",
                vec![stop(0.0, [0.5, f64::NAN, 0.0]), stop(1.0, BLUE)],
            ),
            (
                "an infinite b",
                vec![stop(0.0, [0.5, 0.0, f64::INFINITY]), stop(1.0, BLUE)],
            ),
        ]
    }

    fn check_bad_ramps(cases: Vec<(&'static str, Vec<Stop>)>) {
        for (what, stops) in cases {
            for cyclic in [false, true] {
                assert!(
                    Ramp::new(stops.clone(), cyclic).is_err(),
                    "a ramp with {what} was accepted"
                );
            }
        }
    }

    #[test]
    fn ramp_stops_checked() {
        check_bad_ramps(bad_ramps());
        // The edges are in: positions exactly 0 and 1, L exactly 0 and 1, equal positions.
        Ramp::new(
            vec![stop(0.0, [0.0, 0.0, 0.0]), stop(1.0, [1.0, 0.0, 0.0])],
            false,
        )
        .expect("the edges are stops");
        Ramp::new(vec![stop(0.3, RED), stop(0.3, BLUE)], true).expect("two stops at one position");
    }

    negative_control!(
        ramp_stops_checked,
        "a valid ramp is accepted, so listing it as bad fails",
        expected = "was accepted",
        check_bad_ramps(vec![(
            "nothing wrong",
            vec![stop(0.0, RED), stop(1.0, BLUE)]
        )])
    );

    /// The ramp is a colour node's param: it round-trips through `RenderState` and is refused on any other node and on
    /// reading an invalid one.
    fn check_ramp_round_trip(cyclic_in_text: bool) {
        let g = full();
        let st = state(g);
        let mut text = serde_json::to_string(&st).unwrap();
        if cyclic_in_text {
            text = text.replacen("\"cyclic\":true", "\"cyclic\":false", 1);
        }
        let back: RenderState = serde_json::from_str(&text).unwrap();
        let ramp = |s: &RenderState| {
            s.stain_graph
                .nodes()
                .find_map(|n| n.ramp.clone())
                .expect("a ramp")
        };
        assert_eq!(ramp(&back), ramp(&st), "the ramp did not round-trip");
        assert!(ramp(&back).cyclic());
        // The round-tripped ramp evaluates as before.
        for k in 0..=10 {
            let t = f64::from(k) / 10.0;
            assert_eq!(ramp(&back).linear_at(t), ramp(&st).linear_at(t));
        }
    }

    #[test]
    fn ramp_renderstate_roundtrip() {
        check_ramp_round_trip(false);
        // An invalid ramp in the text is refused on reading: positions decreasing.
        let st = state(full());
        let mut v = serde_json::to_value(&st).unwrap();
        let nodes = v["stain_graph"]["nodes"].as_array_mut().unwrap();
        let node = nodes
            .iter_mut()
            .find(|n| n.get("ramp").is_some())
            .expect("the ramp node");
        node["ramp"]["stops"][0]["position"] = json!(0.9);
        assert!(
            serde_json::from_value::<RenderState>(v).is_err(),
            "a ramp with decreasing stops was read"
        );
        // A ramp on a node that is no map is refused, as an edit.
        let g = full();
        let b = the(&g, NodeKind::Combiner);
        assert!(
            apply(
                &g,
                &StainEdit::Ramp {
                    node: b,
                    ramp: Some(two_stop(false))
                }
            )
            .is_err(),
            "a ramp on a combiner was accepted"
        );
    }

    negative_control!(
        ramp_renderstate_roundtrip,
        "a cyclic flag flipped in the text fails the round trip",
        expected = "did not round-trip",
        check_ramp_round_trip(true)
    );

    // ── the cyclic wrap with its stops a hair from the ends ────────────────────────────────────────────────

    /// One wrap case: (first, last, t, a, b, u).
    type WrapCase = (f64, f64, f64, [f64; 3], [f64; 3], f64);

    /// A cyclic ramp, `first` (red) and `last` (blue), its colour at each `t` against §9.4's wrap worked by hand: from the
    /// last stop to the first, one period on, `u` its fraction of the way. The positions are powers of two, so each `u`
    /// below is exact in f64: (first, last, t, a, b, u).
    fn check_wrap_hair(cases: &[WrapCase]) {
        for &(first, last, t, a, b, u) in cases {
            let r = Ramp::new(vec![stop(first, RED), stop(last, BLUE)], true).expect("a ramp");
            let got = r
                .oklab_at(t)
                .unwrap_or_else(|| panic!("no colour at t = {t}"));
            let want = mix(a, b, u);
            assert!(
            near(got, want),
            "stops at {first} and {last}: at t = {t} the cyclic ramp is {got:?}, not the wrap's {want:?}"
        );
        }
    }

    /// 2^-60, 2^-61, 2^-53, 2^-52: hairs from the ends, exact in f64.
    const H60: f64 = 1.0 / 1_152_921_504_606_846_976.0;
    const H61: f64 = H60 / 2.0;
    const H53: f64 = f64::EPSILON / 2.0;
    const H52: f64 = f64::EPSILON;

    fn wrap_hair_cases() -> Vec<WrapCase> {
        vec![
            // First stop a hair past 0, last at 1: the wrap spans the hair; at 0 its start, blue; half-way, the mix.
            (H60, 1.0, 0.0, BLUE, RED, 0.0),
            (H60, 1.0, H61, BLUE, RED, 0.5),
            (H60, 1.0, H60, RED, BLUE, 0.0),
            (H60, 1.0, 1.0, BLUE, RED, 0.0),
            (H60, 1.0, -2.0, BLUE, RED, 0.0),
            (H60, 1.0, 0.5, RED, BLUE, (0.5 - H60) / (1.0 - H60)),
            // A t a hair below 0 is the integer's, so 0: blue.
            (H60, 1.0, -H60, BLUE, RED, 0.0),
            // First at 0, last a hair below 1: the wrap spans the hair below 1.
            (0.0, 1.0 - H52, 1.0 - H52, BLUE, RED, 0.0),
            (0.0, 1.0 - H52, 1.0 - H53, BLUE, RED, 0.5),
            (0.0, 1.0 - H52, 0.0, RED, BLUE, 0.0),
            // Both a hair from their ends: the wrap spans the two hairs, 0 in its middle.
            (H53, 1.0 - H53, 0.0, BLUE, RED, 0.5),
            (H53, 1.0 - H53, 1.0 - H53, BLUE, RED, 0.0),
            (H53, 1.0 - H53, H53, RED, BLUE, 0.0),
            // A subnormal first stop, last at 1: at 0 the wrap's start.
            (5e-324, 1.0, 0.0, BLUE, RED, 0.0),
        ]
    }

    #[test]
    fn ramp_cyclic_wrap_at_hair_stops() {
        check_wrap_hair(&wrap_hair_cases());
    }

    negative_control!(
        ramp_cyclic_wrap_at_hair_stops,
        "the wrap's u at 0 shifted by one period, (0 + 1 - 1) / (2^-60 + 1 - 1), is not the wrap's",
        expected = "not the wrap's",
        check_wrap_hair(&[(
            H60,
            1.0,
            0.0,
            BLUE,
            RED,
            (0.0 + 1.0 - 1.0) / (H60 + 1.0 - 1.0)
        )])
    );
}

/// The custom-stop ramp's bound on OKLab a and b.
/// - `ramp_ab_bound_on_reading`: the bound holds where a ramp is read from text too (`RenderState` serialises the
///   ramp; §9.4 "serialised with the node"): `a` or `b` past `[−1, 1]` is refused, at `±1` read.
/// - `ramp_ab_bound_admits_srgb_gamut`: §9.4 says the bound "refuses no colour of the sRGB gamut": every corner and
///   edge sample of the linear sRGB cube, in OKLab, is a stop `Ramp::new` accepts.
/// - `ramp_ab_bound_keeps_rgb_finite`: §9.4 says within the bound the ramp's linear sRGB is finite, each component
///   at most 103 in magnitude: a property over stops anywhere in the bound and any `t`, with its control over the same
///   inputs.
/// - `ramp_ab_bound_corners_within_figure`: the same figure at each of the bound's corners, with its control.
///
/// The colours and `t` values are test inputs, not register constants.
mod ramp_ab_bound {
    use crate::contract::stain::ramp::{Ramp, Stop};
    use proptest::prelude::*;
    use serde_json::json;
    use validation::negative_control;

    // ── reading from text ───────────────────────────────────────────────────────────────────────────────────────────────

    /// A ramp's text, two stops, the second's OKLab `a` and `b` as given.
    fn ramp_text(a: f64, b: f64) -> serde_json::Value {
        json!({
            "stops": [
                { "position": 0.0, "oklab": [0.5, 0.0, 0.0] },
                { "position": 1.0, "oklab": [0.5, a, b] },
            ],
            "cyclic": false,
        })
    }

    /// Checks that each `(a, b)` is refused on reading.
    fn check_read_refused(cases: &[(f64, f64)]) {
        for &(a, b) in cases {
            assert!(
                serde_json::from_value::<Ramp>(ramp_text(a, b)).is_err(),
                "a ramp with a = {a}, b = {b} was read"
            );
        }
    }

    #[test]
    fn ramp_ab_bound_on_reading() {
        // Past the bound, on a or on b, either sign, and far past it (an a whose cube overflows f64): refused.
        check_read_refused(&[
            (1.5, 0.0),
            (-1.5, 0.0),
            (0.0, 1.5),
            (0.0, -1.5),
            (1e200, 0.0),
            (0.0, -1e200),
        ]);
        // At the bound, each sign: read, and the value kept.
        for (a, b) in [(1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)] {
            let r: Ramp = serde_json::from_value(ramp_text(a, b))
                .unwrap_or_else(|e| panic!("a ramp at a = {a}, b = {b} was refused: {e}"));
            assert_eq!(r.oklab_at(1.0), Some([0.5, a, b]));
        }
    }

    negative_control!(
        ramp_ab_bound_on_reading,
        "a stop at the bound, a = -1, b = 1, is read, so the refusal check must fail on it",
        expected = "was read",
        check_read_refused(&[(-1.0, 1.0)])
    );

    // ── the sRGB gamut lies inside the bound ────────────────────────────────────────────────────────────────────────────

    /// Ottosson (2020): linear sRGB → OKLab.
    fn ottosson_forward([r, g, b]: [f64; 3]) -> [f64; 3] {
        let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
        let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
        let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
        let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
        ]
    }

    /// The linear sRGB cube sampled on an `n`-step grid, each sample's OKLab clamped to `L ∈ [0, 1]` (white's `L` is 1
    /// up to rounding in the published coefficients; the bound under test is on `a` and `b`).
    fn gamut_samples(n: u32) -> Vec<[f64; 3]> {
        let step = |k: u32| f64::from(k) / f64::from(n);
        let mut out = Vec::new();
        for i in 0..=n {
            for j in 0..=n {
                for k in 0..=n {
                    let [l, a, b] = ottosson_forward([step(i), step(j), step(k)]);
                    out.push([l.clamp(0.0, 1.0), a, b]);
                }
            }
        }
        out
    }

    /// Checks that each colour is a stop `Ramp::new` accepts.
    fn check_accepted(colours: &[[f64; 3]]) {
        for &c in colours {
            let stops = vec![
                Stop {
                    position: 0.0,
                    oklab: c,
                },
                Stop {
                    position: 1.0,
                    oklab: [0.5, 0.0, 0.0],
                },
            ];
            assert!(
                Ramp::new(stops, false).is_ok(),
                "the sRGB colour at OKLab {c:?} was refused"
            );
        }
    }

    #[test]
    fn ramp_ab_bound_admits_srgb_gamut() {
        check_accepted(&gamut_samples(16));
    }

    negative_control!(
    ramp_ab_bound_admits_srgb_gamut,
    "red with its a doubled past the bound, a = 1.2, is refused, so the acceptance check must fail on it",
    expected = "was refused",
    check_accepted(&[[0.627_955, 1.2, 0.125_846]])
);

    // ── within the bound the linear sRGB is finite ──────────────────────────────────────────────────────────────────────

    /// §9.4's figure: within the bound each linear sRGB component is at most 103 in magnitude.
    const RGB_MAX: f64 = 103.0;

    /// Checks that the ramp of `stops` gives, at `t`, a finite linear sRGB colour, each component within `max`.
    fn check_finite(stops: Vec<Stop>, cyclic: bool, t: f64, max: f64) {
        let r = Ramp::new(stops.clone(), cyclic).expect("a ramp within the bound");
        let rgb = r.linear_at(t).expect("a finite t");
        assert!(
            rgb.iter().all(|c| c.is_finite() && c.abs() <= max),
            "stops {stops:?}, cyclic {cyclic}: at t = {t} the ramp is {rgb:?}, past {max}"
        );
    }

    fn in_bound_stop() -> impl Strategy<Value = Stop> {
        (0.0..=1.0f64, 0.0..=1.0f64, -1.0..=1.0f64, -1.0..=1.0f64).prop_map(|(p, l, a, b)| Stop {
            position: p,
            oklab: [l, a, b],
        })
    }

    /// The property's domain: two to five stops anywhere in the bound, some pushed to its corners, where the cubes are
    /// largest; either kind of ramp; any `t`, in and out of `[0, 1]`.
    fn in_bound_ramp() -> impl Strategy<Value = (Vec<Stop>, bool, f64)> {
        let stops = (
            prop::collection::vec(in_bound_stop(), 2..6),
            prop::collection::vec((any::<bool>(), any::<bool>(), any::<bool>()), 6),
        )
            .prop_map(|(mut stops, corners)| {
                for (s, &(push, sa, sb)) in stops.iter_mut().zip(&corners) {
                    if push {
                        s.oklab = [
                            s.oklab[0],
                            if sa { 1.0 } else { -1.0 },
                            if sb { 1.0 } else { -1.0 },
                        ];
                    }
                }
                stops.sort_by(|x, y| x.position.total_cmp(&y.position));
                stops
            });
        (stops, any::<bool>(), -2.0..=3.0f64)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn ramp_ab_bound_keeps_rgb_finite((stops, cyclic, t) in in_bound_ramp()) {
            check_finite(stops, cyclic, t, RGB_MAX);
        }
    }

    negative_control!(
    ramp_ab_bound_keeps_rgb_finite,
    "the property's own inputs reach large components (L = 1, a = b = -1 gives blue near 22), so with its limit at 9 \
     the property must fail on them; 9 and not 10, whose message would also match the real limit's, past 103",
    expected = "past 9",
    {
        // A runner of its own, seeded, so the control cannot pass or fail by luck, and persisting nothing: a failure
        // here is the point, and no regression file may be written for it.
        let config = ProptestConfig {
            cases: 512,
            max_shrink_iters: 0,
            failure_persistence: None,
            ..ProptestConfig::default()
        };
        let rng = proptest::test_runner::TestRng::deterministic_rng(proptest::test_runner::RngAlgorithm::ChaCha);
        let outcome = proptest::test_runner::TestRunner::new_with_rng(config, rng).run(
            &in_bound_ramp(),
            |(stops, cyclic, t)| {
                check_finite(stops, cyclic, t, 9.0);
                Ok(())
            },
        );
        if let Err(e) = outcome {
            panic!("{e}");
        }
    }
);

    #[test]
    fn ramp_ab_bound_corners_within_figure() {
        // Every corner of the bound, L at 0 and at 1: within §9.4's figure.
        for l in [0.0, 1.0] {
            for a in [-1.0, 1.0] {
                for b in [-1.0, 1.0] {
                    let c = [l, a, b];
                    check_finite(
                        vec![
                            Stop {
                                position: 0.0,
                                oklab: c,
                            },
                            Stop {
                                position: 1.0,
                                oklab: c,
                            },
                        ],
                        false,
                        0.5,
                        RGB_MAX,
                    );
                }
            }
        }
    }

    negative_control!(
    ramp_ab_bound_corners_within_figure,
    "at the corner L = 1, a = 1, b = -1 a component exceeds 1, so the check with its limit at 1 must fail",
    expected = "past 1",
    {
        let c = [1.0, 1.0, -1.0];
        check_finite(
            vec![Stop { position: 0.0, oklab: c }, Stop { position: 1.0, oklab: c }],
            false,
            0.5,
            1.0,
        )
    }
);
}
