//! A stain's layout and its structure edits: places, collapse, comments, reroutes, copy and paste.
//!
//! - Saved and opened, a graph is the same graph, its layout with it, whatever its nodes hold.
//! - Laying it out, or a reroute on a wire, leaves the assembled text and both keys byte for byte: nothing it computes
//!   changed. The other arm each time: the same edit without the rewiring, or a setting changed, changes them.
//! - A paste adds the nodes copied, the wires between them and their layout, all under new ids, and nothing else.

use std::collections::{BTreeMap, BTreeSet};

use engine::contract::legend::drawn::{legend, Frame};
use engine::contract::stain::assembled::{assemble, Tier};
use engine::contract::stain::graph::{NodeId, NodeKind, StainGraph};
use engine::contract::stain::layout::{Clip, Comment, CommentId, Pasted, Point};
use engine::field::{Field, Outcome};
use validation::negative_control;

const TITLE: &str = "Escapes, \"by\" φ";

fn ok<T, E: std::fmt::Display>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| panic!("{e}"))
}

/// The graphs every test runs over: shipped nodes alone, and custom code beside them.
fn graphs() -> Vec<(&'static str, StainGraph)> {
    let mut custom = ok(engine::presets::outcome());
    let map = custom
        .nodes()
        .find(|n| n.kind == NodeKind::Map)
        .expect("a map")
        .id;
    let copy = ok(custom.duplicate_as_custom(map));
    let from = custom.feeder(map, 0).expect("the map is wired");
    ok(custom.connect(from, copy, 0));
    let read = custom.wires().into_iter().find(|w| w.from == map);
    let read = read.expect("the map is read");
    ok(custom.connect(copy, read.to, read.port as usize));
    vec![
        ("built-in", ok(engine::presets::outcome())),
        ("custom", custom),
    ]
}

/// The id of `g`'s `OUT`.
fn out(g: &StainGraph) -> NodeId {
    let out = g.nodes().find(|n| n.kind == NodeKind::Out);
    out.expect("a graph has an OUT").id
}

/// The text a graph assembles to, and its two keys.
fn drawn(g: &StainGraph) -> (String, u64, u64) {
    let c = ok(g.canonical());
    let code = ok(assemble(g, Tier::FULL)).code;
    (code, c.fragment_key(), c.render_key())
}

/// `g` with every node placed, one collapsed and two comments.
fn laid_out(mut g: StainGraph) -> StainGraph {
    let ids: Vec<NodeId> = g.nodes().map(|n| n.id).collect();
    ok(g.arrange(|l| {
        for (k, id) in ids.iter().enumerate() {
            l.places
                .insert(*id, [k as f64 * 210.0 - 35.0, 0.25 - k as f64]);
        }
        l.collapsed.insert(ids[1]);
        l.add_comment(TITLE, [0x2f, 0x6f, 0x8f], [-60.0, -44.0], [500.0, 320.5]);
        l.add_comment("Comment", [90, 90, 90], [0.0, 0.0], [120.0, 60.0]);
    }));
    g
}

/// Each graph laid out, saved by `save` and opened again, is itself, and writes the same text.
fn check_round_trip(save: &dyn Fn(&StainGraph) -> String) {
    for (name, g) in graphs() {
        let g = laid_out(g);
        let text = save(&g);
        let back: StainGraph = ok(serde_json::from_str(&text));
        assert_eq!(back.layout(), g.layout(), "{name}: the layout opened");
        assert_eq!(back, g, "{name}: the graph opened");
        assert_eq!(save(&back), text, "{name}: its text again");
    }
}

fn saved(g: &StainGraph) -> String {
    ok(serde_json::to_string(g))
}

#[test]
fn a_laid_out_stain_opens_as_it_was_saved() {
    check_round_trip(&saved);
}
negative_control!(
    a_laid_out_stain_opens_as_it_was_saved,
    "The layout is left out of what is saved.",
    expected = "the layout opened",
    check_round_trip(&|g| {
        let mut v: serde_json::Value = ok(serde_json::to_value(g));
        v.as_object_mut().expect("an object").remove("layout");
        v.to_string()
    })
);

/// A graph with nothing laid out is saved with no `layout`.
fn check_none_saved(g: &StainGraph) {
    let v: serde_json::Value = ok(serde_json::from_str(&saved(g)));
    let keys: Vec<&String> = v.as_object().expect("an object").keys().collect();
    assert!(!keys.iter().any(|k| *k == "layout"), "saved: {keys:?}");
}

#[test]
fn a_graph_never_laid_out_saves_no_layout() {
    check_none_saved(&ok(engine::presets::outcome()));
}
negative_control!(
    a_graph_never_laid_out_saves_no_layout,
    "A graph with a layout.",
    expected = "saved:",
    check_none_saved(&laid_out(ok(engine::presets::outcome())))
);

/// The five ways a layout can be none of its graph: a node 99 for its `places`, a node 98 `collapsed`,
/// a node placed twice, a comment's number used twice, a comment with no width. `mended` puts each right.
fn layouts(mended: bool) -> [(serde_json::Value, &'static str); 5] {
    let id = out(&ok(engine::presets::outcome())).0;
    let either = |good: u32, bad: u32| if mended { good } else { bad };
    let place = |node: u32| serde_json::json!({ "node": node, "at": [0.0, 0.0] });
    let comment = |id: u32, w: u32| serde_json::json!({ "id": id, "title": "", "colour": [0, 0, 0], "at": [0.0, 0.0], "size": [w, 60.0] });
    [
        (
            serde_json::json!({ "places": [place(either(id, 99))] }),
            "names no node: 99",
        ),
        (
            serde_json::json!({ "collapsed": [either(id, 98)] }),
            "names no node: 98",
        ),
        (
            if mended {
                serde_json::json!({ "places": [place(id)] })
            } else {
                serde_json::json!({ "places": [place(id), place(id)] })
            },
            "two places",
        ),
        (
            serde_json::json!({ "comments": [comment(1, 9), comment(either(2, 1), 9)] }),
            "used twice",
        ),
        (
            serde_json::json!({ "comments": [comment(1, either(9, 0))] }),
            "no rectangle",
        ),
    ]
}

/// The outcome stain saved with each of `layouts` is refused, for its reason.
fn check_refused(layouts: &[(serde_json::Value, &str)]) {
    let mut opened = Vec::new();
    for (layout, why) in layouts {
        let mut v = ok(serde_json::to_value(ok(engine::presets::outcome())));
        v["layout"] = layout.clone();
        match serde_json::from_str::<StainGraph>(&v.to_string()) {
            Ok(_) => opened.push(*why),
            Err(e) => assert!(
                e.to_string().contains(why),
                "refused for `{e}`, not `{why}`"
            ),
        }
    }
    assert!(opened.is_empty(), "opened, not refused: {opened:?}");
}

#[test]
fn a_layout_that_is_none_of_its_graph_is_refused() {
    check_refused(&layouts(false));
}
negative_control!(
    a_layout_that_is_none_of_its_graph_is_refused,
    "Each of the five layouts put right.",
    expected = r#"opened, not refused: ["names no node: 99", "names no node: 98", "two places", "used twice", "no rectangle"]"#,
    check_refused(&layouts(true))
);

/// `edit` of each graph leaves what it draws byte for byte, though it changes the graph.
fn check_draws_the_same(edit: &dyn Fn(&mut StainGraph)) {
    for (name, g) in graphs() {
        let mut next = g.clone();
        edit(&mut next);
        assert_ne!(next, g, "{name}: the edit did nothing");
        assert_eq!(drawn(&next), drawn(&g), "{name}: what is drawn changed");
    }
}

#[test]
fn a_layout_leaves_the_shader_as_it_is() {
    check_draws_the_same(&|g| *g = laid_out(g.clone()));
}
negative_control!(
    a_layout_leaves_the_shader_as_it_is,
    "A wire removed with the layout.",
    expected = "what is drawn changed",
    check_draws_the_same(&|g| {
        *g = laid_out(g.clone());
        let to = out(g);
        ok(g.disconnect(to, 0));
    })
);

/// Puts a reroute on every wire of `g`, one more on `OUT`'s, and `then` does its part to each.
fn rerouted(g: &mut StainGraph, then: &dyn Fn(&mut StainGraph, NodeId)) {
    let mut wires = g.wires();
    wires.extend(g.wires().into_iter().filter(|w| w.to == out(g)));
    for w in wires {
        let id = ok(g.insert_reroute(w.to, w.port as usize, [10.0, 20.0]));
        then(g, id);
    }
}

#[test]
fn a_reroute_on_a_wire_leaves_the_shader_as_it_is() {
    check_draws_the_same(&|g| rerouted(g, &|_, _| {}));
}
negative_control!(
    a_reroute_on_a_wire_leaves_the_shader_as_it_is,
    "Each reroute deleted again and its wire not put back.",
    expected = "what is drawn changed",
    check_draws_the_same(&|g| {
        let w = g
            .wires()
            .into_iter()
            .find(|w| w.to == out(g))
            .expect("OUT is wired");
        let id = ok(g.insert_reroute(w.to, w.port as usize, [0.0, 0.0]));
        ok(g.remove(id));
    })
);

/// A reroute put on `OUT`'s wire is where it was asked, fed by what fed `OUT` and feeding it, and gives the subtype
/// that arrives at it.
fn check_reroute(insert: &dyn Fn(&mut StainGraph) -> NodeId) {
    let mut g = ok(engine::presets::outcome());
    let from = g.feeder(out(&g), 0).expect("OUT is wired");
    let id = insert(&mut g);
    assert_eq!(g.node(id).map(|n| n.kind), Some(NodeKind::Reroute));
    assert_eq!(
        (g.feeder(id, 0), g.feeder(out(&g), 0)),
        (Some(from), Some(id)),
        "its wires"
    );
    assert_eq!(g.layout().places.get(&id), Some(&[30.0, -7.0]), "its place");
    let fields = g
        .wires()
        .into_iter()
        .filter(|w| g.node(w.from).is_some_and(|n| n.kind == NodeKind::Source));
    let mut asked = 0;
    for w in fields {
        let was = ok(g.ports_of(w.from)).outputs[0].subtype;
        let mut with = g.clone();
        let r = ok(with.insert_reroute(w.to, w.port as usize, [0.0, 0.0]));
        assert_eq!(ok(with.ports_of(r)).outputs[0].subtype, was, "its subtype");
        asked += usize::from(was.is_some());
    }
    assert!(asked > 0, "no source states a subtype");
    assert!(
        g.insert_reroute(id, 7, [0.0, 0.0]).is_err(),
        "an unwired port took one"
    );
}

#[test]
fn a_reroute_goes_between_the_two_ends_of_its_wire() {
    check_reroute(&|g| ok(g.insert_reroute(out(g), 0, [30.0, -7.0])));
}
negative_control!(
    a_reroute_goes_between_the_two_ends_of_its_wire,
    "A reroute added beside the wire.",
    expected = "its wires",
    check_reroute(&|g| {
        let none = engine::contract::stain::graph::Occupant::None;
        let id = ok(g.add(NodeKind::Reroute, none));
        ok(g.arrange(|l| {
            l.places.insert(id, [30.0, -7.0]);
        }));
        id
    })
);

/// The legend's keys of `g`, as the app draws them, on samples of every outcome.
fn keys_of(g: &StainGraph) -> String {
    let outcomes = (0..32u32).map(|i| Outcome {
        state: i % 8,
        detail: (i / 8 + i) % 4,
    });
    let field = Field {
        size: [8, 4],
        outcomes: outcomes.collect(),
    };
    let frame = Frame {
        graph: g,
        field: &field,
        records: None,
        ranges: &BTreeMap::new(),
        horizon_steps: 100,
        bar_samples: 16,
    };
    format!("{:?}", legend(&frame, &[1; 32]))
}

fn check_legend(reroute: &dyn Fn(&mut StainGraph)) {
    let g = ok(engine::presets::outcome());
    let mut with = g.clone();
    reroute(&mut with);
    let keys = keys_of(&g);
    assert!(keys.contains("label"), "the stain has no key: {keys}");
    assert_eq!(keys_of(&with), keys, "the legend");
}

#[test]
fn a_rerouted_stain_keeps_its_legend() {
    check_legend(&|g| rerouted(g, &|_, _| {}));
}
negative_control!(
    a_rerouted_stain_keeps_its_legend,
    "The reroute before OUT unwired.",
    expected = "the legend",
    check_legend(&|g| rerouted(g, &|g, id| ok(g.disconnect(id, 0))))
);

/// A node removed takes its place and its collapse with it.
fn check_forgets(remove: &dyn Fn(&mut StainGraph, NodeId)) {
    let mut g = laid_out(ok(engine::presets::outcome()));
    let id = *g
        .layout()
        .collapsed
        .iter()
        .next()
        .expect("one is collapsed");
    remove(&mut g, id);
    let l = g.layout();
    assert!(
        !l.places.contains_key(&id) && !l.collapsed.contains(&id),
        "still laid out"
    );
    assert_eq!(
        l.places.len(),
        g.nodes().count(),
        "the others keep their places"
    );
}

#[test]
fn a_removed_node_leaves_no_place() {
    check_forgets(&|g, id| ok(g.remove(id)));
}
negative_control!(
    a_removed_node_leaves_no_place,
    "The node is unwired, not removed.",
    expected = "still laid out",
    check_forgets(&|g, id| ok(g.disconnect(id, 0)))
);

/// A comment added beside one numbered `taken` has a number of its own.
fn check_free(add: &dyn Fn(&mut StainGraph)) {
    for taken in [0, 1, u32::MAX] {
        let mut g = ok(engine::presets::outcome());
        ok(g.arrange(|l| {
            l.add_comment("first", [0; 3], [0.0; 2], [1.0; 2]);
            l.comments[0].id = CommentId(taken);
        }));
        add(&mut g);
        let ids: BTreeSet<_> = g.layout().comments.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 2, "two numbers beside {taken}");
    }
}

#[test]
fn a_comment_added_has_a_number_of_its_own() {
    check_free(&|g| {
        ok(g.arrange(|l| {
            l.add_comment("second", [0; 3], [0.0; 2], [1.0; 2]);
        }))
    });
}
negative_control!(
    a_comment_added_has_a_number_of_its_own,
    "No comment added.",
    expected = "two numbers beside",
    check_free(&|_| {})
);

type Pasting = dyn Fn(&mut StainGraph, &Clip, Point) -> Pasted;

/// Everything but `OUT` and the first comment copied, through its text, and pasted at a place.
fn check_paste(paste: &Pasting) {
    for (name, g) in graphs() {
        let g = laid_out(g);
        let all: BTreeSet<NodeId> = g.nodes().map(|n| n.id).collect();
        let titled = BTreeSet::from([g.layout().comments[0].id]);
        let clip = ok(g.clip(&all, &titled));
        let clip: Clip = ok(serde_json::from_str(&ok(serde_json::to_string(&clip))));
        let mut next = g.clone();
        let made = paste(&mut next, &clip, [1000.0, 2000.0]);

        let from: Vec<NodeId> = all.iter().copied().filter(|id| *id != out(&g)).collect();
        assert_eq!(made.nodes.len(), from.len(), "{name}: every node but OUT");
        let to: BTreeMap<NodeId, NodeId> = from
            .iter()
            .copied()
            .zip(made.nodes.iter().copied())
            .collect();
        for (was, id) in &to {
            assert!(!all.contains(id), "{name}: node {} is an old id", id.0);
            let (a, b) = (
                g.node(*was).expect("copied"),
                next.node(*id).expect("pasted"),
            );
            assert_eq!(
                (a.kind, &a.occupant, &a.params, &a.ramp),
                (b.kind, &b.occupant, &b.params, &b.ramp),
                "{name}: node {} is not its copy",
                id.0
            );
            assert_eq!(
                g.layout().collapsed.contains(was),
                next.layout().collapsed.contains(id),
                "{name}: its collapse"
            );
        }
        let old: BTreeSet<_> = g.wires().into_iter().collect();
        let new: BTreeSet<_> = next
            .wires()
            .into_iter()
            .filter(|w| !old.contains(w))
            .collect();
        let want: BTreeSet<_> = old
            .iter()
            .filter(|w| w.to != out(&g))
            .map(|w| engine::contract::stain::graph::Wire {
                from: to[&w.from],
                to: to[&w.to],
                port: w.port,
            })
            .collect();
        assert_eq!(new, want, "{name}: the wires between them");
        assert_eq!(drawn(&next), drawn(&g), "{name}: the picture");

        // The copy's corner is where it was put, and everything keeps its place in it.
        let (was, now) = (g.layout(), next.layout());
        let c = &was.comments[0];
        let put: &Comment = now.comment(made.comments[0]).expect("the comment");
        assert_ne!(put.id, c.id, "{name}: the comment's id");
        assert_eq!(
            (&put.title, put.colour, put.size),
            (&c.title, c.colour, c.size)
        );
        assert_eq!(put.at, [1000.0, 2000.0], "{name}: the corner");
        for (a, b) in &to {
            for k in 0..2 {
                assert_eq!(
                    now.places[b][k] - put.at[k],
                    was.places[a][k] - c.at[k],
                    "{name}: node {}'s place",
                    b.0
                );
            }
        }
        assert_eq!(
            now.comments.len(),
            was.comments.len() + 1,
            "{name}: one comment"
        );
    }
}

#[test]
fn a_paste_adds_the_copy_under_its_own_ids() {
    check_paste(&|g, clip, at| ok(g.paste(clip, at)));
}
negative_control!(
    a_paste_adds_the_copy_under_its_own_ids,
    "The nodes pasted without the wires between them.",
    expected = "the wires between them",
    check_paste(&|g, clip, at| {
        let made = ok(g.paste(clip, at));
        for w in g.wires() {
            if made.nodes.contains(&w.to) {
                ok(g.disconnect(w.to, w.port as usize));
            }
        }
        made
    })
);

/// The copy of `nodes` alone holds `count` nodes and no comment.
fn check_clip(nodes: &dyn Fn(&StainGraph) -> BTreeSet<NodeId>, count: usize) {
    let g = laid_out(ok(engine::presets::outcome()));
    let clip = ok(g.clip(&nodes(&g), &BTreeSet::<CommentId>::new()));
    assert_eq!(clip.nodes(), count, "nodes copied");
    assert_eq!(clip.is_empty(), count == 0);
    assert!(clip.graph().layout().comments.is_empty());
}

#[test]
fn a_copy_leaves_out_behind() {
    check_clip(&|g| BTreeSet::from([out(g)]), 0);
}
negative_control!(
    a_copy_leaves_out_behind,
    "Another node beside OUT.",
    expected = "nodes copied",
    check_clip(&|g| g.nodes().map(|n| n.id).collect(), 0)
);
