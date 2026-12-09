//! Saved stains: a stain is saved with each node's code by value, and opens to the same graph, draws the same code and
//! writes itself again byte for byte.
//!
//! - `outcome.json` is the outcome preset, `debug_view.json` a debug view, and `mixed.json` a graph of a field source and
//!   a custom source, a colour map on a custom-stop ramp, the outcome map and a combiner with a parameter.
//! - A stain saved when a shipped source was other code draws as saved and is offered the update.
//! - A saved node whose hash is not its text's is refused.
//!
//! `pinned.txt` holds each fixture's fragment and render keys and code digest. `PRINCIPIA_BLESS=1` rewrites the
//! fixtures from today's library and `pinned.txt`: only for a change meant to change what they draw.

use std::fmt::Write as _;
use std::path::PathBuf;

use engine::contract::stain::assembled::node_source;
use engine::contract::stain::assembled::{assemble, ramp_fields, Tier};
use engine::contract::stain::graph::{NodeId, NodeKind, Occupant, Ramp, StainGraph};
use engine::contract::stain::saved::hash;
use validation::negative_control;

const FIXTURES: [&str; 3] = ["outcome", "debug_view", "mixed"];

/// The combiner of `mixed`: the shipped `combiner/mix` with its `weight` set.
const COMBINER: NodeId = NodeId(5);

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/saved_stains")
}

fn bless() -> bool {
    std::env::var_os("PRINCIPIA_BLESS").is_some()
}

fn open(name: &str, text: &str) -> StainGraph {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{name} does not open: {e}"))
}

fn save(g: &StainGraph) -> String {
    serde_json::to_string_pretty(g).unwrap_or_else(|e| panic!("{e}")) + "\n"
}

fn ok<T, E: std::fmt::Display>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| panic!("{e}"))
}

/// The graph of fixture `name` as today's library and nodes make it: what a bless run saves.
fn built(name: &str) -> StainGraph {
    match name {
        "outcome" => ok(engine::presets::outcome()),
        "debug_view" => ok(engine::presets::named_view("debug/derived/energy_drift")),
        "mixed" => {
            let mut g = StainGraph::new();
            let out = NodeId(0);
            let field = ok(g.add(NodeKind::Source, Occupant::Field("state".into())));
            let outcome = ok(g.add(NodeKind::Map, Occupant::Named("outcome_state".into())));
            let custom = ok(g.add(
                NodeKind::Source,
                Occupant::Custom(
                    "// @name Constant field\n// @group Source\nfn source(ctx: Ctx) -> Field { return Field(0.25, 0.5, 0.75, 0.0); }\n"
                        .into(),
                ),
            ));
            let ramp = ok(g.add(NodeKind::Map, Occupant::Named("field_ramp".into())));
            let ftle = ok(ramp_fields())
                .iter()
                .position(|f| f == "ftle")
                .expect("the ftle field") as f64;
            ok(g.set_param(ramp, "field", vec![ftle]));
            ok(g.set_param(ramp, "ramp", vec![5.0]));
            ok(g.set_ramp(
                ramp,
                Some(ok(Ramp::new(
                    vec![
                        stop(0.0, [0.2, 0.05, -0.1]),
                        stop(0.6, [0.6, -0.1, 0.1]),
                        stop(1.0, [0.95, 0.0, 0.05]),
                    ],
                    false,
                ))),
            ));
            let mix = ok(g.add(NodeKind::Combiner, Occupant::Named("mix".into())));
            ok(g.set_param(mix, "weight", vec![0.25]));
            assert_eq!(mix, COMBINER, "the fixture's combiner moved");
            ok(g.connect(field, outcome, 0));
            ok(g.connect(custom, ramp, 0));
            ok(g.connect(outcome, mix, 0));
            ok(g.connect(ramp, mix, 1));
            ok(g.connect(mix, out, 0));
            g
        }
        _ => unreachable!("{name}"),
    }
}

fn stop(position: f64, oklab: [f64; 3]) -> engine::contract::stain::ramp::Stop {
    engine::contract::stain::ramp::Stop { position, oklab }
}

/// Fixture `name`'s text; a bless run writes it from [`built`] first.
fn read(name: &str) -> String {
    let path = dir().join(format!("{name}.json"));
    if bless() {
        std::fs::write(&path, save(&built(name))).unwrap_or_else(|e| panic!("{e}"));
    }
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The FNV-1a digest of the graph's own assembled code, comments dropped, as sixteen hex digits.
fn code(name: &str, g: &StainGraph) -> String {
    let a = assemble(g, Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
    let code: String = a
        .code
        .lines()
        .map(|l| l.split_once("//").map_or(l, |(c, _)| c).trim_end())
        .filter(|l| !l.trim().is_empty())
        .map(|l| format!("{l}\n"))
        .collect();
    format!("{:016x}", ledger::version::fnv1a64(code.as_bytes()))
}

/// One line per fixture, read by `text`: its name, fragment key, render key and code digest.
fn pins(text: &dyn Fn(&str) -> String) -> String {
    let mut out = String::new();
    for name in FIXTURES {
        let g = open(name, &text(name));
        let a = assemble(&g, Tier::FULL).unwrap_or_else(|e| panic!("{name}: {e}"));
        let render = ok(g.canonical()).render_key();
        let _ = writeln!(
            out,
            "{name} {:016x} {render:016x} {}",
            a.key,
            code(name, &g)
        );
    }
    out
}

#[test]
fn saved_stains_open_and_draw_the_same() {
    let got = pins(&read);
    let path = dir().join("pinned.txt");
    if bless() {
        std::fs::write(&path, &got).unwrap_or_else(|e| panic!("{e}"));
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(got, want, "a saved stain draws differently");
}

negative_control!(
    saved_stains_open_and_draw_the_same,
    "a saved field read as another field",
    expected = "a saved stain draws differently",
    {
        let got = pins(&|name| read(name).replace("\"state\"", "\"E_0\""));
        let want =
            std::fs::read_to_string(dir().join("pinned.txt")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(got, want, "a saved stain draws differently");
    }
);

/// Each fixture opens, and `alter` its saved form opens to the graph it was, node by node.
fn check_round_trip(alter: &dyn Fn(StainGraph) -> StainGraph) {
    for name in FIXTURES {
        let text = read(name);
        let g = open(name, &text);
        assert_eq!(save(&g), text, "{name} writes other bytes");
        let again = open(name, &save(&alter(g.clone())));
        for n in g.nodes() {
            let back = again.node(n.id).expect("the node");
            assert!(
                back == n,
                "{name}'s node {} comes back as {back:?}, not {n:?}",
                n.id.0
            );
        }
        assert_eq!(again.wires(), g.wires(), "{name}'s wires");
    }
}

#[test]
fn a_saved_stain_opens_to_the_same_graph_and_writes_itself_again() {
    check_round_trip(&|g| g);
}

negative_control!(
    a_saved_stain_opens_to_the_same_graph_and_writes_itself_again,
    "a writer that loses the combiner's parameter",
    expected = "comes back as",
    check_round_trip(&|mut g| {
        if g.node(COMBINER)
            .is_some_and(|n| n.kind == NodeKind::Combiner)
        {
            ok(g.set_param(COMBINER, "weight", vec![0.5]));
        }
        g
    })
);

/// Every kind of node the fixtures are meant to hold is in one: a shipped source, a field, a custom text, a node with
/// params and a node with a ramp or gradient.
fn check_forms(want: &dyn Fn(&StainGraph) -> [bool; 5]) {
    let mut seen = [false; 5];
    for name in FIXTURES {
        for (s, w) in seen.iter_mut().zip(want(&open(name, &read(name)))) {
            *s |= w;
        }
    }
    assert_eq!(seen, [true; 5], "a form no fixture holds");
}

#[test]
fn the_fixtures_hold_each_form_of_node() {
    check_forms(&|g| {
        let any = |f: &dyn Fn(&engine::stain::Node) -> bool| g.nodes().any(f);
        [
            any(&|n| matches!(n.occupant, Occupant::Named(_))),
            any(&|n| matches!(n.occupant, Occupant::Field(_))),
            any(&|n| matches!(n.occupant, Occupant::Custom(_))),
            any(&|n| n.kind == NodeKind::Combiner && !n.params.is_empty()),
            any(&|n| g.ramp_of(n.id).ok().flatten().is_some()),
        ]
    });
}

negative_control!(
    the_fixtures_hold_each_form_of_node,
    "a fixture set with no custom node",
    expected = "a form no fixture holds",
    check_forms(&|g| {
        let any = |f: &dyn Fn(&engine::stain::Node) -> bool| g.nodes().any(f);
        [
            any(&|n| matches!(n.occupant, Occupant::Named(_))),
            any(&|n| matches!(n.occupant, Occupant::Field(_))),
            false,
            any(&|n| n.kind == NodeKind::Combiner && !n.params.is_empty()),
            any(&|n| g.ramp_of(n.id).ok().flatten().is_some()),
        ]
    })
);

/// `mixed` as it was saved when `combiner/mix` was other code: its saved text with the blend's operands swapped.
fn before_change() -> StainGraph {
    let mut v: serde_json::Value = serde_json::from_str(&read("mixed")).expect("JSON");
    let node = v["nodes"]
        .as_array_mut()
        .expect("nodes")
        .iter_mut()
        .find(|n| n["id"] == COMBINER.0)
        .expect("the combiner");
    let shader = &mut node["occupant"]["shader"];
    assert_eq!(shader["id"], "combiner/mix");
    let text = shader["source"].as_str().expect("text");
    let before = text.replace(
        "mix(ctx.inputs[0].xyz, ctx.inputs[1].xyz, uniforms.weight)",
        "mix(ctx.inputs[1].xyz, ctx.inputs[0].xyz, uniforms.weight)",
    );
    assert_ne!(before, text, "mix's blend is not the one swapped");
    shader["hash"] = hash(&before).into();
    shader["source"] = before.into();
    open("before_change", &serde_json::to_string(&v).expect("JSON"))
}

/// `load`ed, the stain draws the code it was saved with, not today's file; it is offered the update, and applied that
/// draws today's `mixed` and offers nothing.
fn check_before_change(load: &dyn Fn() -> StainGraph) {
    let g = load();
    let Some(Occupant::Pinned(p)) = g.node(COMBINER).map(|n| &n.occupant) else {
        panic!("the saved combiner does not draw as it was saved: it reads as today's file");
    };
    assert_eq!(p.id, "combiner/mix");
    let mut as_custom = g.clone();
    ok(as_custom.set_occupant(COMBINER, Occupant::Custom(p.source.clone())));
    let saved = ok(assemble(&g, Tier::FULL));
    let custom = ok(assemble(&as_custom, Tier::FULL));
    assert_eq!(saved.code, custom.code, "it does not draw its saved code");
    assert_eq!(saved.key, custom.key, "it is not keyed by its saved code");
    let today = open("mixed", &read("mixed"));
    let now = ok(assemble(&today, Tier::FULL));
    assert_ne!(saved.code, now.code, "the saved code is today's");
    assert_ne!(saved.key, now.key, "two codes share a key");
    let offers = g.updates();
    assert_eq!(offers.len(), 1, "{offers:?}");
    let u = &offers[0];
    assert_eq!((u.node, u.id.as_str()), (COMBINER, "combiner/mix"));
    assert!(u.code_changed, "the code changed but the offer says not");
    assert_eq!(u.occupant, Occupant::Named("mix".into()));
    let mut updated = g.clone();
    let done = ok(updated.update(COMBINER));
    assert!(done.reset.is_empty(), "{done:?}");
    assert_eq!(updated, today, "updated, it is not today's stain");
    assert!(
        updated.updates().is_empty(),
        "updated, it is still offered one"
    );
    assert!(updated.update(COMBINER).is_err(), "an update applied twice");
    // Saving keeps it pinned: the saved code survives a save and a reopen.
    assert_eq!(
        open("before_change", &save(&g)),
        g,
        "a pinned node does not survive a save"
    );
}

#[test]
fn a_stain_saved_before_a_shipped_source_changed_draws_as_saved_and_offers_the_update() {
    check_before_change(&before_change);
}

negative_control!(
    a_stain_saved_before_a_shipped_source_changed_draws_as_saved_and_offers_the_update,
    "a reader that resolves a saved node by its id",
    expected = "does not draw as it was saved",
    check_before_change(&|| {
        let mut g = before_change();
        for offer in g.updates() {
            let _ = g.update(offer.node);
        }
        g
    })
);

/// `mixed` with one byte of its saved combiner's text changed and its hash left: refused, naming why.
fn check_damaged(open_it: &dyn Fn(&str) -> Result<StainGraph, String>) {
    let text = read("mixed").replace("uniforms.weight", "uniforms.weighs");
    assert_ne!(text, read("mixed"), "the fixture holds no such code");
    match open_it(&text) {
        Ok(_) => panic!("a damaged saved node opened"),
        Err(e) => assert!(e.contains("is damaged"), "{e}"),
    }
}

fn from_str(text: &str) -> Result<StainGraph, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

#[test]
fn a_damaged_saved_node_is_refused() {
    check_damaged(&from_str);
}

/// `text` with every saved shader's hash made that of its source as it now reads: a reader that did not check it.
#[cfg(feature = "controls")]
fn restamped(text: &str) -> String {
    let mut v: serde_json::Value = serde_json::from_str(text).expect("JSON");
    for n in v["nodes"].as_array_mut().expect("nodes") {
        if let Some(s) = n["occupant"].get_mut("shader") {
            let source = s["source"].as_str().expect("a source").to_owned();
            s["hash"] = hash(&source).into();
        }
    }
    serde_json::to_string(&v).expect("JSON")
}

negative_control!(
    a_damaged_saved_node_is_refused,
    "a reader that does not check the hash",
    expected = "a damaged saved node opened",
    check_damaged(&|t| from_str(&restamped(t)))
);

/// A saved custom node that holds a version but no id is refused with that reason: a version labels a source with an id.
fn check_versioned_custom(version: serde_json::Value) {
    let mut g: serde_json::Value = serde_json::from_str(&read("mixed")).expect("JSON");
    let custom = g["nodes"]
        .as_array_mut()
        .expect("nodes")
        .iter_mut()
        .find_map(|n| {
            n["occupant"]
                .get_mut("shader")
                .filter(|s| s["id"].is_null())
        })
        .expect("a custom");
    custom["version"] = version;
    let e = from_str(&serde_json::to_string(&g).expect("JSON"))
        .expect_err("a version with no id opened");
    assert!(e.contains("no id"), "{e}");
}

#[test]
fn a_saved_version_with_no_id_is_refused() {
    check_versioned_custom("2".into());
}

negative_control!(
    a_saved_version_with_no_id_is_refused,
    "a custom with no version, which is no fault",
    expected = "a version with no id opened",
    check_versioned_custom(serde_json::Value::Null)
);

/// A shipped node and its pasted text share the render key as they share the fragment key: `mixed`'s combiner, given
/// as `text`.
fn check_render_key(text: &dyn Fn(&str) -> String) {
    let g = open("mixed", &read("mixed"));
    let file = node_source(NodeKind::Combiner, &Occupant::Named("mix".into()))
        .unwrap_or_else(|e| panic!("{e}"))
        .expect("mix's text");
    let mut pasted = g.clone();
    ok(pasted.set_occupant(COMBINER, Occupant::Custom(text(&file))));
    let keys = |g: &StainGraph| {
        let c = ok(g.canonical());
        (c.fragment_key(), c.render_key())
    };
    assert!(
        keys(&g) == keys(&pasted),
        "a shipped node and its pasted text have two render keys"
    );
}

#[test]
fn a_shipped_node_and_its_pasted_text_share_the_render_key() {
    check_render_key(&|t| t.to_owned());
}

negative_control!(
    a_shipped_node_and_its_pasted_text_share_the_render_key,
    "other code pasted",
    expected = "have two render keys",
    check_render_key(&|t| t.replace("return sum / f32", "return sum * 2.0 / f32"))
);
