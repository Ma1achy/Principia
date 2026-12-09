//! A stain graph opens from its text (`engine::contract::stain::opened`): over every preset and library graph, the text
//! gives the graph back with its values, a pasted text gives its nodes with their code, an edit inside one function
//! changes that node alone, and text with no graph form leaves the graph drawing as it did. Pass criteria, fixed before
//! the first run:
//! - Opened over the graph it was written from, the text gives that graph exactly: nodes, occupants, values, ramps and
//!   wires. Zero graphs may differ.
//! - Opened over the bare backbone (a paste), it gives the same nodes (id, kind, occupant) and wires. Zero graphs may
//!   differ.
//! - A constant appended to node `k`'s code, in the text, gives the graph with node `k` the custom occupant of its code
//!   with the constant and every other node and wire as it was, and the node's values kept where its declaration still
//!   has them. Zero graphs, zero nodes may differ; the edited graph assembles.
//! - Text that is no graph's gives `Opened::Code`, and the graph it was opened over assembles to the same code and key.

use engine::contract::stain::assembled::{self, assemble, Tier};
use engine::contract::stain::graph::{NodeId, Occupant, StainGraph};
use engine::contract::stain::opened::{self, Opened};
use engine::contract::stain::preset;
use validation::negative_control;

const EDIT: &str = "\nconst EDITED_BY_HAND: f32 = 1.0;";

/// Every preset's graph, and every library entry's.
fn graphs() -> Vec<(String, StainGraph)> {
    let mut out: Vec<(String, StainGraph)> = preset::library()
        .expect("the presets")
        .into_iter()
        .map(|p| (format!("preset {}", p.id), p.graph))
        .collect();
    for e in assembled::library().expect("the library") {
        if let Some(g) = e.graph {
            out.push((format!("library {}", e.id), g));
        }
    }
    out
}

fn text(g: &StainGraph) -> String {
    opened::graph_text(g).expect("a graph writes")
}

/// `g`'s nodes' ids, kinds and occupants, and its wires: what a text holds.
fn shape(g: &StainGraph) -> String {
    let nodes: Vec<String> = g
        .nodes()
        .map(|n| format!("{} {:?} {:?}", n.id.0, n.kind, n.occupant))
        .collect();
    format!("{nodes:?} {:?}", g.wires())
}

fn check_round_trip(over_itself: bool, edit: &dyn Fn(&str) -> String) {
    let graphs = graphs();
    assert!(graphs.len() > 20, "{} graphs", graphs.len());
    for (name, g) in graphs {
        let over = if over_itself {
            g.clone()
        } else {
            StainGraph::new()
        };
        let Opened::Graph(back) = opened::open(&over, &edit(&text(&g))).expect("opens") else {
            panic!("{name}: the round trip changed the graph: its text is code");
        };
        let same = if over_itself {
            back == g
        } else {
            shape(&back) == shape(&g)
        };
        assert!(same, "{name}: the round trip changed the graph");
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
fn a_graph_opens_from_its_text_over_itself() {
    check_round_trip(true, &|t| t.to_owned());
}

negative_control!(
    a_graph_opens_from_its_text_over_itself,
    "a declaration dropped from the text",
    expected = "the round trip changed the graph",
    check_round_trip(true, &|t| drop_a_declaration(t))
);

#[test]
fn a_pasted_text_opens_as_its_nodes() {
    check_round_trip(false, &|t| t.to_owned());
}

negative_control!(
    a_pasted_text_opens_as_its_nodes,
    "a declaration dropped from the text",
    expected = "the round trip changed the graph",
    check_round_trip(false, &|t| drop_a_declaration(t))
);

/// The text with the edit at the end of the blocks numbered in `blocks`.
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

/// Editing node `k` (and the nodes `also`) in `g`'s text opens as `g` with node `k` alone changed.
fn check_edit_changes_one(name: &str, g: &StainGraph, k: usize, also: &[usize]) {
    let ids: Vec<NodeId> = g.nodes().map(|n| n.id).collect();
    let mut blocks = vec![k];
    blocks.extend_from_slice(also);
    let Opened::Graph(back) = opened::open(g, &edited(&text(g), &blocks)).expect("opens") else {
        panic!("{name}: the edit of node {k} made the text code");
    };
    assert_eq!(back.wires(), g.wires(), "{name}: the wires moved");
    for (j, id) in ids.iter().enumerate() {
        let (was, now) = (g.node(*id).expect("node"), back.node(*id).expect("node"));
        if j == k {
            let source = engine::contract::stain::assembled::node_source(was.kind, &was.occupant)
                .expect("source")
                .unwrap_or_default();
            assert!(
                now.occupant == Occupant::Custom(format!("{source}{EDIT}")),
                "{name}: node {} is not its code with the edit",
                id.0
            );
            assert_eq!(now.kind, was.kind, "{name}: node {} changed kind", id.0);
            // A value stays where the edited declaration still has it.
            for (param, value) in &was.params {
                let declared = back.uniforms(*id).expect("uniforms");
                if declared.iter().any(|u| &u.name == param) {
                    assert_eq!(now.params.get(param), Some(value), "{name}: {param} lost");
                }
            }
        } else {
            assert!(was == now, "{name}: an edit of node {k} changed node {j}");
        }
    }
}

/// The positions of `g`'s nodes with code to edit.
fn editable(g: &StainGraph) -> Vec<usize> {
    g.nodes()
        .enumerate()
        .filter(|(_, n)| assembled::node_source(n.kind, &n.occupant).is_ok_and(|s| s.is_some()))
        .map(|(k, _)| k)
        .collect()
}

#[test]
fn an_edit_inside_one_function_changes_that_node_only() {
    let mut edits = 0;
    for (name, g) in graphs() {
        for k in editable(&g) {
            check_edit_changes_one(&name, &g, k, &[]);
            edits += 1;
        }
    }
    assert!(edits > 50, "{edits} edits");
    // The edited graph assembles, over the first graph with code.
    let (name, g) = graphs().into_iter().next().expect("a graph");
    let k = editable(&g)[0];
    let Opened::Graph(back) = opened::open(&g, &edited(&text(&g), &[k])).expect("opens") else {
        panic!("{name}: code");
    };
    assemble(&back, Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
}

negative_control!(
    an_edit_inside_one_function_changes_that_node_only,
    "an edit that reaches a second node too",
    expected = "changed node",
    {
        let (name, g) = graphs()
            .into_iter()
            .find(|(_, g)| editable(g).len() >= 2)
            .expect("a graph with two nodes of code");
        let ks = editable(&g);
        check_edit_changes_one(&name, &g, ks[0], &[ks[1]]);
    }
);

/// `text` opens as code, and `g` assembles to what it did.
fn check_stays_code(text: &str, g: &StainGraph) {
    let before = assemble(g, Tier::FULL).expect("assembles");
    match opened::open(g, text).expect("opens") {
        Opened::Code(_) => {}
        other => panic!("opened as a graph or a node, not code: {other:?}"),
    }
    let after = assemble(g, Tier::FULL).expect("assembles");
    assert!(before == after, "the graph drew other code after");
}

/// `text` with its first wire read from node 99, which the text does not hold.
fn dangling(text: &str) -> String {
    let at = text
        .match_indices(" <- ")
        .map(|(i, m)| i + m.len())
        .find(|&i| text[i..].starts_with(|c: char| c.is_ascii_digit()))
        .expect("a wire");
    let end = at
        + text[at..]
            .find(|c: char| !c.is_ascii_digit())
            .expect("its end");
    format!("{}99{}", &text[..at], &text[end..])
}

#[test]
fn a_shader_with_no_graph_form_stays_code_and_still_draws() {
    let (_, g) = graphs().remove(0);
    let t = text(&g);
    check_stays_code(
        "fn shade(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(0.5);\n}\n",
        &g,
    );
    check_stays_code(&format!("{t}// stray\n"), &g);
    check_stays_code(&t.replace("// @end\n", ""), &g);
    check_stays_code(&dangling(&t), &g);
    check_stays_code("", &g);
}

negative_control!(
    a_shader_with_no_graph_form_stays_code_and_still_draws,
    "a graph's own text offered as code",
    expected = "opened as a graph or a node",
    {
        let (_, g) = graphs().remove(0);
        check_stays_code(&text(&g), &g);
    }
);

#[test]
fn one_function_opens_as_one_node_on_the_backbone() {
    let colour = "fn colour(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(0.25);\n}\n";
    let Opened::Node(g) = opened::open(&StainGraph::new(), colour).expect("opens") else {
        panic!("not a node");
    };
    assemble(&g, Tier::FULL).expect("the node assembles");
    let held: Vec<_> = g
        .nodes()
        .filter(|n| n.occupant == Occupant::Custom(colour.to_owned()))
        .collect();
    assert_eq!(held.len(), 1, "one node holds the code");
    assert!(
        g.wires().iter().any(|w| w.from == held[0].id),
        "the colour is wired in"
    );
}

negative_control!(
    one_function_opens_as_one_node_on_the_backbone,
    "a node that is wired to nothing",
    expected = "the colour is wired in",
    {
        let g = {
            let mut g = StainGraph::new();
            g.add(
                engine::contract::stain::graph::NodeKind::Map,
                Occupant::Custom(
                    "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.25); }\n".into(),
                ),
            )
            .expect("add");
            g
        };
        let held = g
            .nodes()
            .find(|n| matches!(n.occupant, Occupant::Custom(_)))
            .expect("node");
        assert!(
            g.wires().iter().any(|w| w.from == held.id),
            "the colour is wired in"
        );
    }
);

/// A colour and a value of custom code, both into a combiner and `OUT`, each with one declared value set off its default: the colour's `gain`
/// 0.9 in [0, 1], the value map's `lift` 0.7 in [0, 1].
fn valued() -> StainGraph {
    use engine::contract::stain::graph::NodeKind;
    let colour = "// @uniform gain: f32 = 0.5 [0, 1]\nfn colour(ctx: Ctx) -> vec3<f32> {\n    return vec3<f32>(uniforms.gain);\n}\n";
    let brightness = "// @uniform lift: f32 = 0.2 [0, 1]\nfn value(ctx: Ctx) -> f32 {\n    return uniforms.lift;\n}\n";
    let mut g = StainGraph::new();
    let c = g
        .add(NodeKind::Map, Occupant::Custom(colour.into()))
        .expect("colour");
    let b = g
        .add(NodeKind::Map, Occupant::Custom(brightness.into()))
        .expect("brightness");
    let combiner = g
        .add(NodeKind::Combiner, Occupant::Named("replace_l".into()))
        .expect("combiner");
    g.connect(c, combiner, 0).expect("wire");
    g.connect(b, combiner, 1).expect("wire");
    g.connect(combiner, NodeId(0), 0).expect("wire");
    g.set_param(c, "gain", vec![0.9]).expect("gain");
    g.set_param(b, "lift", vec![0.7]).expect("lift");
    g
}

/// The colour's range narrowed in the text to [0, 0.5], which its 0.9 no longer fits: that node returns to its default
/// and the value map, untouched, keeps its 0.7. `open` is what the window calls.
fn check_untouched_values_stay(open: &dyn Fn(&StainGraph, &str) -> StainGraph) {
    let g = valued();
    let narrowed = text(&g).replace("= 0.5 [0, 1]", "= 0.5 [0, 0.5]");
    assert_ne!(narrowed, text(&g), "the text holds the declaration");
    let back = open(&g, &narrowed);
    let value = |g: &StainGraph, id: u32, name: &str| {
        g.node(NodeId(id)).and_then(|n| n.params.get(name).cloned())
    };
    assert_eq!(
        value(&back, 1, "gain"),
        None,
        "the refused value went back to its default"
    );
    assert_eq!(
        value(&back, 2, "lift"),
        Some(vec![0.7]),
        "an untouched node kept its values"
    );
}

fn opened_graph(g: &StainGraph, t: &str) -> StainGraph {
    match opened::open(g, t).expect("opens") {
        Opened::Graph(g) => g,
        other => panic!("not a graph: {other:?}"),
    }
}

#[test]
fn a_refused_value_returns_that_node_alone_to_its_default() {
    check_untouched_values_stay(&opened_graph);
}

negative_control!(
    a_refused_value_returns_that_node_alone_to_its_default,
    "every node's values reset when one refuses",
    expected = "an untouched node kept its values",
    check_untouched_values_stay(&|_, t| {
        // The reading a blanket fallback gives: the graph with no node's values carried.
        let bare = StainGraph::new();
        match opened::open(&bare, t).expect("opens") {
            Opened::Graph(blank) => blank,
            other => panic!("not a graph: {other:?}"),
        }
    })
);
