//! A shader opens as a graph: the text of a graph gives the graph back, an edit inside one function changes that node
//! alone, and text with no graph form stays code and still draws. Pass criteria, fixed before the first run:
//! - Every row (every registry entry in its slot, every built-in source's field, every field's default ramp in either
//!   slot with the brightness ramp's style post) written as text and opened from that text alone gives the same nodes,
//!   kinds, wires and occupants (`Stain` equality, which holds each node's code and declarations), and the same code
//!   assembled with nothing dropped, bit for bit, on every eighth row (assembling all of them takes minutes). Zero rows
//!   may differ.
//! - Appending a constant to the code of node `k` of a row, in the text, gives that row with node `k`'s occupant the
//!   custom text of its code with the constant, and every other node (kind, occupant, wires) equal. Zero rows, zero
//!   nodes may differ. A row from each kind of slot still assembles with the edit.
//! - Text that is no graph's (a whole `shade`, a graph text with a line added, a block with no end, a wire to a node
//!   the text lacks) opens as code, or as a graph whose wires the assembler refuses; the stain it was opened over
//!   assembles to the same code after.
//! - A text with no header and one slot function opens as one node of that slot's kind; two slot functions, none, or a
//!   function of the wrong signature do not.

use render::assemble::{self, Kind, Node, Occupant, Stain, Tier, View};
use render::codegen::Slot;
use render::colour::defaults::{self, Resolve};
use render::graph_text::{self, Opened};
use render::registry::{self, ZERO};
use validation::negative_control;

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// A node of `kind` and `occupant`, every field input fed by node 0, the zero source; a post's colour by `colour`.
fn fed(kind: Kind, occupant: Occupant, colour: Option<usize>) -> Node {
    let d = assemble::declaration(kind, &occupant).unwrap_or_else(|e| panic!("{e}"));
    let mut inputs: Vec<Option<usize>> = vec![Some(0); d.inputs.len()];
    if kind == Kind::Post {
        inputs.insert(0, colour);
    }
    node(kind, occupant, &inputs)
}

const SHOW: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }";

fn zero() -> Node {
    node(Kind::Source, Occupant::BuiltIn(ZERO.to_owned()), &[])
}

fn pass_through() -> Occupant {
    Occupant::BuiltIn("pass_through".into())
}

/// The graph that shows `occupant` in a node of `kind`: the zero source into it, the rest of the backbone the
/// identity or the pass-through combiner.
fn showing(kind: Kind, occupant: Occupant) -> Vec<Node> {
    let mut g = vec![zero()];
    match kind {
        Kind::Source => {
            g[0] = node(Kind::Source, occupant, &[]);
            g.push(fed(Kind::Colour, Occupant::Custom(SHOW.into()), None));
            g.push(node(Kind::Combiner, pass_through(), &[Some(1), None]));
            g.push(node(Kind::Out, Occupant::None, &[Some(2)]));
        }
        Kind::Colour => {
            g.push(fed(Kind::Colour, occupant, None));
            g.push(node(Kind::Combiner, pass_through(), &[Some(1), None]));
            g.push(node(Kind::Out, Occupant::None, &[Some(2)]));
        }
        Kind::Brightness => {
            g.push(fed(Kind::Brightness, occupant, None));
            g.push(node(Kind::Combiner, pass_through(), &[None, Some(1)]));
            g.push(node(Kind::Out, Occupant::None, &[Some(2)]));
        }
        Kind::Combiner => {
            g.push(fed(Kind::Colour, Occupant::Custom(SHOW.into()), None));
            g.push(node(Kind::Combiner, occupant, &[Some(1), None]));
            g.push(node(Kind::Out, Occupant::None, &[Some(2)]));
        }
        Kind::Post => {
            g.push(fed(Kind::Colour, Occupant::Custom(SHOW.into()), None));
            g.push(node(Kind::Combiner, pass_through(), &[Some(1), None]));
            g.push(fed(Kind::Post, occupant, Some(2)));
            g.push(node(Kind::Out, Occupant::None, &[Some(3)]));
        }
        Kind::Out => unreachable!("OUT has no occupant"),
    }
    g
}

fn sim_key(name: &str) -> Option<f64> {
    matches!(name, "eps_E" | "eps_L").then_some(1.0 / 1_048_576.0)
}

/// Every row, by its name, as a graph.
fn rows() -> Vec<(String, Vec<Node>)> {
    let mut out = Vec::new();
    for e in registry::registry().unwrap_or_else(|e| panic!("{e}")) {
        let occupant = Occupant::BuiltIn(e.name().to_owned());
        out.push((format!("registry {}", e.id), showing(e.slot, occupant)));
    }
    for f in assemble::source_fields().unwrap_or_else(|e| panic!("{e}")) {
        out.push((
            format!("field {f}"),
            showing(Kind::Source, Occupant::Field(f)),
        ));
    }
    let l = ledger::payload::ledger();
    let resolve = Resolve { sim_key: &sim_key };
    for e in ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}")) {
        for slot in [Slot::Colour, Slot::Brightness] {
            let Ok(ramp) = defaults::field_ramp(&e, slot, &resolve) else {
                continue;
            };
            let (kind, occupant) = ramp.occupant();
            let mut g = showing(kind, occupant);
            if slot == Slot::Brightness {
                let out = g.pop().expect("OUT");
                let p = g.len();
                g.push(fed(
                    Kind::Post,
                    Occupant::Custom(ramp.style_post()),
                    out.inputs[0],
                ));
                g.push(node(Kind::Out, Occupant::None, &[Some(p)]));
            }
            out.push((format!("ramp {} {}", e.name, slot.kind().name()), g));
        }
    }
    out
}

/// One row in this many is assembled as well as compared.
const SAMPLE: usize = 8;
static SAMPLED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The edit made to a node's code: a constant of its own.
const EDIT: &str = "\nconst EDITED_BY_HAND: f32 = 1.0;";

/// Row `name` written, `edit` applied to the text, opened from the text alone; the stain it gives must be the row.
fn check_round_trip(name: &str, g: Vec<Node>, edit: &dyn Fn(&str) -> String) {
    let stain = Stain::new(g).unwrap_or_else(|e| panic!("{name}: {e}"));
    let text = graph_text::write(&graph_text::entries_of(&stain))
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let Opened::Graph(entries) = graph_text::open(&edit(&text)) else {
        panic!("{name}: the round trip changed the graph: its text is code");
    };
    let back = graph_text::stain_of(&entries);
    let back = back.unwrap_or_else(|e| panic!("{name}: the round trip changed the graph: {e}"));
    assert!(back == stain, "{name}: the round trip changed the graph");
    // `Stain` equality holds each node's code, so the assembled code is the same; assembling every row twice takes
    // minutes, so one row in `SAMPLE` is assembled and compared as well.
    if SAMPLED
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .is_multiple_of(SAMPLE)
    {
        let kept = |s: &Stain| {
            assemble::assemble_kept(s, Tier::FULL, View::Presentation).map(|f| f.source)
        };
        assert!(
            kept(&back).unwrap_or_default() == kept(&stain).unwrap_or_default(),
            "{name}: the round trip changed the code"
        );
    }
}

/// `text` without its first declaring line.
#[cfg(feature = "controls")]
fn drop_a_declaration(text: &str) -> String {
    let mut dropped = false;
    text.lines()
        .filter(|l| {
            let hit = !dropped && l.starts_with("// @uniform");
            dropped |= hit;
            !hit
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

#[test]
fn graph_to_text_to_graph_is_the_identity_on_every_row() {
    let rows = rows();
    assert!(rows.len() > 100, "{} rows", rows.len());
    for (name, g) in rows {
        check_round_trip(&name, g, &|t| t.to_owned());
    }
}

negative_control!(
    graph_to_text_to_graph_is_the_identity_on_every_row,
    "a declaration dropped from the text",
    expected = "the round trip changed the graph",
    {
        let mut hit = 0;
        for (name, g) in rows() {
            let has = g.iter().any(|n| {
                assemble::occupant_source(n.kind, &n.occupant)
                    .ok()
                    .flatten()
                    .is_some_and(|s| s.contains("// @uniform"))
            });
            if has {
                hit += 1;
                check_round_trip(&name, g, &|t| drop_a_declaration(t));
            }
        }
        assert!(hit > 0, "no row declares a uniform");
    }
);

/// The text of row `g` with node `k`'s block, and each of `also`, ended by the edit.
fn edited(text: &str, blocks: &[usize]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("// @node ") {
            at += 1;
        }
        if line == "// @end\n" && blocks.contains(&(at - 1)) {
            out.pop();
            out.push_str(EDIT);
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

/// Editing the code of node `k` of `g` in its text, and also that of `also`, opens as `g` with node `k` alone changed.
fn check_edit_changes_one(name: &str, g: &[Node], k: usize, also: &[usize]) {
    let stain = Stain::new(g.to_vec()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let was = graph_text::entries_of(&stain);
    let text = graph_text::write(&was).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut blocks = vec![k];
    blocks.extend_from_slice(also);
    let Opened::Graph(now) = graph_text::open(&edited(&text, &blocks)) else {
        panic!("{name}: the edit of node {k} made the text code");
    };
    assert_eq!(now.len(), was.len(), "{name}: nodes came or went");
    for (j, (a, b)) in was.iter().zip(&now).enumerate() {
        if j == k {
            let source = assemble::occupant_source(a.kind, &a.occupant)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .unwrap_or_default();
            assert!(
                (a.kind, &a.inputs, a.id) == (b.kind, &b.inputs, b.id)
                    && b.occupant == Occupant::Custom(format!("{source}{EDIT}")),
                "{name}: node {k} is not its code with the edit: {:?}",
                b.occupant
            );
        } else {
            assert!(a == b, "{name}: an edit of node {k} changed node {j}");
        }
    }
}

/// The nodes of `g` with code to edit.
fn editable(g: &[Node]) -> Vec<usize> {
    (0..g.len())
        .filter(|&k| {
            matches!(
                assemble::occupant_source(g[k].kind, &g[k].occupant),
                Ok(Some(_))
            )
        })
        .collect()
}

#[test]
fn an_edit_inside_one_function_changes_that_node_only() {
    let mut edits = 0;
    for (name, g) in rows() {
        for k in editable(&g) {
            check_edit_changes_one(&name, &g, k, &[]);
            edits += 1;
        }
    }
    assert!(edits > 400, "{edits} edits");
    // The edited graph still assembles, over one row of each slot.
    for kind in [
        Kind::Source,
        Kind::Colour,
        Kind::Brightness,
        Kind::Combiner,
        Kind::Post,
    ] {
        let (name, g) = rows()
            .into_iter()
            .find(|(_, g)| {
                g.iter()
                    .any(|n| n.kind == kind && n.occupant != Occupant::None)
            })
            .expect("a row of every slot");
        let stain = Stain::new(g.clone()).unwrap_or_else(|e| panic!("{e}"));
        let k = g
            .iter()
            .position(|n| n.kind == kind && n.occupant != Occupant::None)
            .expect("the node");
        let text =
            graph_text::write(&graph_text::entries_of(&stain)).unwrap_or_else(|e| panic!("{e}"));
        let Opened::Graph(entries) = graph_text::open(&edited(&text, &[k])) else {
            panic!("{name}: code");
        };
        let s = graph_text::stain_of(&entries).unwrap_or_else(|e| panic!("{name}: {e}"));
        assemble::assemble(&s, Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

negative_control!(
    an_edit_inside_one_function_changes_that_node_only,
    "an edit that reaches the next node's code too",
    expected = "changed node",
    {
        let (name, g) = rows()
            .into_iter()
            .find(|(_, g)| editable(g).len() >= 2)
            .expect("a row with two nodes of code");
        let ks = editable(&g);
        check_edit_changes_one(&name, &g, ks[0], &[ks[1]]);
    }
);

/// A stain of the first row, and its text.
fn first() -> (Stain, String) {
    let (_, g) = rows().remove(0);
    let stain = Stain::new(g).unwrap_or_else(|e| panic!("{e}"));
    let text = graph_text::write(&graph_text::entries_of(&stain)).unwrap_or_else(|e| panic!("{e}"));
    (stain, text)
}

/// Whether `text` stays code, with `stain` still assembling to the code it did.
fn check_stays_code(text: &str, stain: &Stain) {
    let before = assemble::assemble(stain, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"))
        .source;
    match graph_text::open(text) {
        Opened::Code(_) => {}
        Opened::Graph(entries) if graph_text::stain_of(&entries).is_err() => {}
        other => panic!("opened as a graph or a node, not code: {:?}", other),
    }
    let after = assemble::assemble(stain, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"))
        .source;
    assert!(before == after, "the stain drew other code after");
}

#[test]
fn a_shader_with_no_graph_form_stays_code_and_still_draws() {
    let (stain, text) = first();
    let whole = "fn shade(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(0.5);\n}\n";
    check_stays_code(whole, &stain);
    check_stays_code(&format!("{text}// stray\n"), &stain);
    check_stays_code(&text.replace("// @end\n", ""), &stain);
    check_stays_code(&text.replace("<- 0", "<- 9"), &stain);
    check_stays_code(&format!("// a note\n{text}"), &stain);
    check_stays_code("", &stain);
}

negative_control!(
    a_shader_with_no_graph_form_stays_code_and_still_draws,
    "a graph's own text offered as code",
    expected = "opened as a graph or a node",
    {
        let (stain, text) = first();
        check_stays_code(&text, &stain);
    }
);

#[test]
fn one_function_of_ours_opens_as_one_node() {
    let colour = "fn colour(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(ctx.inputs[0].x);\n}\n";
    assert_eq!(
        graph_text::open(colour),
        Opened::Single {
            kind: Kind::Colour,
            text: colour.to_owned()
        }
    );
    let two = format!("{colour}fn brightness(ctx: Ctx) -> f32 {{ return 0.5; }}\n");
    assert!(
        matches!(graph_text::open(&two), Opened::Code(_)),
        "two slots are no node"
    );
    let wrong = "fn colour(ctx: Ctx) -> f32 { return 0.5; }\n";
    assert!(
        matches!(graph_text::open(wrong), Opened::Code(_)),
        "a wrong signature is no node"
    );
    assert!(
        matches!(graph_text::open("fn helper() {}\n"), Opened::Code(_)),
        "no slot is no node"
    );
}

negative_control!(
    one_function_of_ours_opens_as_one_node,
    "a whole shade offered as one node",
    expected = "left_of_node",
    {
        let whole = "fn shade(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.5); }\n";
        assert!(
            matches!(graph_text::open(whole), Opened::Single { .. }),
            "left_of_node"
        );
    }
);
