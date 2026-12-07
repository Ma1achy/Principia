//! The stain graph (`engine::stain`; gui_state_contract §5; render_gui_spec Part II §3, §4, §6, §13): its edits, each
//! checked and atomic; its serialised form, checked when read; and its canonical form (lowering contract Part 5;
//! render contract Part 3; REQ-RENDER-075). The assembler's own tests (`crates/render/tests/assemble.rs`) cover the
//! lowering; these cover the graph type the engine defines. Each test registers its negative control (R-176).

use engine::contract::stain::assembled::node_source;
use engine::stain::{
    Canonical, GraphError, NodeId, NodeKind, Occupant, PortType, StainGraph, UniformType, Wire,
};
use validation::negative_control;

const SHOW_INPUT: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }";
const BRIGHTNESS: &str = "fn brightness(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";
const POST: &str = "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; }";
const COMBINE: &str = "fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> { return rgb * b; }";
const SOURCE: &str = "fn source(ctx: Ctx) -> Field { return Field(0.5, 0.0, 0.0, 0.0); }";

/// The ids [`StainGraph::new`] gives the combiner and `OUT`.
const COMBINER: NodeId = NodeId(0);
const OUT: NodeId = NodeId(1);

fn custom(text: &str) -> Occupant {
    Occupant::Custom(text.to_owned())
}

/// Every kind: a source (2) into a colour (3) and a brightness (4), the combiner (0) reading both, two posts (5, 6)
/// and OUT (1).
fn full() -> StainGraph {
    let mut g = StainGraph::new();
    let s = g
        .add(NodeKind::Source, Occupant::Field("ftle".into()))
        .expect("source");
    let c = g.add(NodeKind::Colour, custom(SHOW_INPUT)).expect("colour");
    let b = g
        .add(NodeKind::Brightness, custom(BRIGHTNESS))
        .expect("brightness");
    let p1 = g.add(NodeKind::Post, custom(POST)).expect("post");
    let p2 = g
        .add(NodeKind::Post, custom(&format!("{POST} // 2")))
        .expect("post");
    g.set_occupant(COMBINER, custom(COMBINE)).expect("combiner");
    for (from, to, port) in [
        (s, c, 0),
        (s, b, 0),
        (c, COMBINER, 0),
        (b, COMBINER, 1),
        (COMBINER, p1, 0),
        (p1, p2, 0),
        (p2, OUT, 0),
    ] {
        g.connect(from, to, port).expect("a backbone wire");
    }
    g
}

/// The canonical form's text with each node's kind, occupant and inputs, short.
fn summary(c: &Canonical) -> Vec<String> {
    c.nodes
        .iter()
        .map(|n| {
            let occupant = match &n.occupant {
                Occupant::None => "none".to_owned(),
                Occupant::Field(f) => format!("field {f}"),
                Occupant::Named(id) => format!("builtin {id}"),
                Occupant::Custom(t) => format!("custom {}", t.len()),
                Occupant::Pinned(p) => format!("pinned {}", p.id),
            };
            format!("{:?} {occupant} {:?}", n.kind, n.inputs)
        })
        .collect()
}

// ── Construction ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The backbone alone: the pass-through combiner wired to OUT; nodes take the next id.
fn check_new(g: &StainGraph, want: &[Wire]) {
    assert_eq!(g.wires(), want, "the backbone's wires");
    assert_eq!(g.node(COMBINER).map(|n| n.kind), Some(NodeKind::Combiner));
    assert_eq!(g.node(OUT).map(|n| n.kind), Some(NodeKind::Out));
    assert_eq!(
        g.node(COMBINER).map(|n| n.occupant.clone()),
        Some(Occupant::Named("pass_through".into()))
    );
}

#[test]
fn stain_graph_new_is_the_backbone() {
    let g = StainGraph::new();
    check_new(
        &g,
        &[Wire {
            from: COMBINER,
            to: OUT,
            port: 0,
        }],
    );
    assert_eq!(StainGraph::default(), g);
    let mut g = g;
    assert_eq!(g.add(NodeKind::Source, Occupant::None), Ok(NodeId(2)));
    assert_eq!(g.add(NodeKind::Source, Occupant::None), Ok(NodeId(3)));
    g.remove(NodeId(2)).expect("removed");
    assert_eq!(g.add(NodeKind::Source, Occupant::None), Ok(NodeId(4)));
    assert!(g.node(NodeId(2)).is_none());
}

negative_control!(
    stain_graph_new_is_the_backbone,
    "the backbone has a wire",
    expected = "the backbone's wires",
    check_new(&StainGraph::new(), &[])
);

/// Each edit on [`full`] is refused with `want` in its message and leaves the graph as it was.
fn check_refused(cases: &[(&str, &Edit)]) {
    for (want, edit) in cases {
        let mut g = full();
        let before = g.clone();
        let got = edit(&mut g);
        assert!(
            got.as_ref().is_err_and(|e| e.to_string().contains(want)),
            "the edit ({want}) gave {got:?}"
        );
        assert_eq!(g, before, "a refused edit ({want}) changed the graph");
    }
}

type Edit = dyn Fn(&mut StainGraph) -> Result<(), GraphError>;

fn refusals() -> Vec<(&'static str, Box<Edit>)> {
    vec![
        (
            "fixed singleton",
            Box::new(|g: &mut StainGraph| g.add(NodeKind::Combiner, custom(COMBINE)).map(|_| ())),
        ),
        (
            "fixed singleton",
            Box::new(|g: &mut StainGraph| g.add(NodeKind::Out, Occupant::None).map(|_| ())),
        ),
        (
            "never deleted",
            Box::new(|g: &mut StainGraph| g.remove(OUT)),
        ),
        (
            "never deleted",
            Box::new(|g: &mut StainGraph| g.remove(COMBINER)),
        ),
        (
            "no node 9",
            Box::new(|g: &mut StainGraph| g.remove(NodeId(9))),
        ),
        (
            "no node 9",
            Box::new(|g: &mut StainGraph| g.set_occupant(NodeId(9), Occupant::None)),
        ),
        (
            "no node 9",
            Box::new(|g: &mut StainGraph| g.set_param(NodeId(9), "x", vec![1.0])),
        ),
        (
            "names no node",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(9), NodeId(3), 0)),
        ),
        (
            "names no node",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(2), NodeId(9), 0)),
        ),
        (
            "no port 1",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(2), NodeId(3), 1)),
        ),
        (
            "cannot feed",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(5), NodeId(3), 0)),
        ),
        (
            "backbone",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(3), NodeId(5), 0)),
        ),
        (
            "backbone",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(6), COMBINER, 0)),
        ),
        (
            "acyclic",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(6), NodeId(5), 0)),
        ),
        (
            "acyclic",
            Box::new(|g: &mut StainGraph| g.connect(NodeId(5), NodeId(5), 0)),
        ),
        (
            "the combiner is required",
            Box::new(|g: &mut StainGraph| g.set_occupant(COMBINER, Occupant::None)),
        ),
        (
            "does not take",
            Box::new(|g: &mut StainGraph| {
                g.set_occupant(NodeId(3), Occupant::Field("ftle".into()))
            }),
        ),
        (
            "is no value",
            Box::new(|g: &mut StainGraph| g.set_param(NodeId(3), "gain", vec![1.0])),
        ),
    ]
}

#[test]
fn stain_graph_a_bad_edit_is_refused_and_changes_nothing() {
    let cases = refusals();
    let refs: Vec<(&str, &Edit)> = cases.iter().map(|(w, e)| (*w, e.as_ref())).collect();
    check_refused(&refs);
}

/// [`full`] with its chain grown to `posts` posts, all wired, and one more post wired from the last but not to OUT.
fn chain_of(posts: usize) -> (StainGraph, NodeId) {
    let mut g = full();
    let mut previous = NodeId(6);
    for _ in 2..posts {
        let p = g.add(NodeKind::Post, custom(POST)).expect("a post");
        g.connect(previous, p, 0).expect("chained");
        g.connect(p, OUT, 0).expect("to OUT");
        previous = p;
    }
    let p = g.add(NodeKind::Post, custom(POST)).expect("one more");
    g.connect(previous, p, 0).expect("chained, not yet live");
    (g, p)
}

/// The chain of `posts` posts grown by one is refused at the bound and leaves the graph as it was.
fn check_bound(posts: usize) {
    let (mut g, p) = chain_of(posts);
    let before = g.clone();
    let got = g.connect(p, OUT, 0);
    assert!(
        got.as_ref().is_err_and(|e| e.0.contains("at most 8")),
        "{posts} + 1 posts gave {got:?}"
    );
    assert_eq!(g, before);
}

#[test]
fn stain_graph_the_live_chain_holds_eight_posts() {
    check_bound(8);
    let (mut g, p) = chain_of(7);
    g.connect(p, OUT, 0).expect("eight posts");
}

negative_control!(
    stain_graph_the_live_chain_holds_eight_posts,
    "seven posts grown by one are eight",
    expected = "posts gave Ok",
    check_bound(7)
);

negative_control!(
    stain_graph_a_bad_edit_is_refused_and_changes_nothing,
    "a wire from the source into the brightness is taken",
    expected = "gave Ok",
    check_refused(&[("cannot feed", &|g: &mut StainGraph| g.connect(
        NodeId(2),
        NodeId(4),
        0
    ))])
);

/// Edits that keep a graph: last write wins on an in-port; a new occupant drops the wires to ports and the params it
/// lost; removing a node drops its wires; disconnecting empties an in-port.
#[test]
fn stain_graph_edits_keep_the_graph() {
    let mut g = full();
    let t = g
        .add(NodeKind::Source, custom(SOURCE))
        .expect("second source");
    g.connect(t, NodeId(3), 0).expect("last write wins");
    let into = |g: &StainGraph, to: NodeId| -> Vec<(NodeId, u32)> {
        g.wires()
            .iter()
            .filter(|w| w.to == to)
            .map(|w| (w.from, w.port))
            .collect()
    };
    assert_eq!(into(&g, NodeId(3)), [(t, 0)]);
    let two = format!("// @input a\n// @input b\n// @uniform k: f32 = 1.0\n{SHOW_INPUT}");
    g.set_occupant(NodeId(3), custom(&two)).expect("two inputs");
    g.connect(NodeId(2), NodeId(3), 1)
        .expect("the second input");
    g.set_param(NodeId(3), "k", vec![2.0]).expect("a param");
    assert!(
        g.set_param(NodeId(3), "j", vec![2.0]).is_err(),
        "a param the schema does not declare was taken"
    );
    // A new occupant keeps the params its schema still declares.
    let kept = format!("// @input a\n// @input b\n// @uniform k: f32 = 0.0\n{SHOW_INPUT}");
    g.set_occupant(NodeId(3), custom(&kept))
        .expect("the same schema");
    assert_eq!(
        g.node(NodeId(3)).and_then(|n| n.params.get("k").cloned()),
        Some(vec![2.0]),
        "a param of the schema went"
    );
    assert_eq!(into(&g, NodeId(3)), [(t, 0), (NodeId(2), 1)]);
    g.set_occupant(NodeId(3), custom(SHOW_INPUT))
        .expect("one input");
    assert_eq!(
        into(&g, NodeId(3)),
        [(t, 0)],
        "a wire to a lost port stayed"
    );
    assert!(
        g.node(NodeId(3)).is_some_and(|n| n.params.is_empty()),
        "a lost param stayed"
    );
    let wires = g.wires().len();
    g.remove(t).expect("removed");
    assert!(
        into(&g, NodeId(3)).is_empty(),
        "a removed node's wire stayed"
    );
    assert_eq!(g.wires().len(), wires - 1, "another node's wire went");
    g.connect(NodeId(2), NodeId(3), 0).expect("rewired");
    g.disconnect(NodeId(3), 0).expect("disconnected");
    assert!(into(&g, NodeId(3)).is_empty(), "the wire stayed");
    g.disconnect(NodeId(3), 0)
        .expect("an empty in-port stays empty");
    // Removing a node drops the wires out of it too.
    g.connect(NodeId(2), NodeId(3), 0).expect("rewired");
    g.remove(NodeId(5)).expect("a post removed");
    assert!(
        into(&g, NodeId(6)).is_empty(),
        "a wire from a removed node stayed"
    );
    assert!(g
        .wires()
        .iter()
        .all(|w| w.from != NodeId(5) && w.to != NodeId(5)));
}

negative_control!(
    stain_graph_edits_keep_the_graph,
    "the source's wire into the colour is the colour's only input",
    expected = "left: [",
    {
        let g = full();
        let into: Vec<NodeId> = g
            .wires()
            .iter()
            .filter(|w| w.to == NodeId(3))
            .map(|w| w.from)
            .collect();
        assert_eq!(into, [NodeId(4)]);
    }
);

// ── The serialised form ───────────────────────────────────────────────────────────────────────────────────────────

/// The graph reads back equal; each edit of its JSON text is refused when read.
fn check_serde(edits: &[(&str, &str)]) {
    let g = full();
    let json = serde_json::to_string(&g).expect("serialises");
    assert!(
        json.starts_with(r#"{"nodes":[{"id":0,"kind":"combiner""#),
        "{json}"
    );
    let back: StainGraph = serde_json::from_str(&json).expect("reads back");
    assert_eq!(back, g, "the graph does not read back");
    for (from, to) in edits {
        let broken = json.replacen(from, to, 1);
        assert!(broken != json, "`{from}` is not in {json}");
        let got = serde_json::from_str::<StainGraph>(&broken);
        assert!(got.is_err(), "a broken graph was read: {broken}");
    }
}

#[test]
fn stain_graph_a_serialised_graph_is_checked_when_read() {
    check_serde(&[
        (
            r#"{"from":3,"to":0,"port":0}"#,
            r#"{"from":6,"to":0,"port":0}"#,
        ),
        (r#""kind":"post""#, r#""kind":"out""#),
        (r#""id":6"#, r#""id":5"#),
        (
            r#"{"from":3,"to":0,"port":0}"#,
            r#"{"from":3,"to":0,"port":0},{"from":3,"to":0,"port":0}"#,
        ),
        (r#""params":{}"#, r#""params":{"x":[1.0]}"#),
        (r#""wires":["#, r#""wires":[{"from":1,"to":0,"port":0},"#),
        (r#""params":{}"#, r#""params":{},"extra":1"#),
    ]);
    let text = r#"{"nodes":[{"id":0,"kind":"combiner","occupant":{"builtin":"pass_through"}},{"id":1,"kind":"out","occupant":"none"}],"wires":[{"from":0,"to":1,"port":0}]}"#;
    let g: StainGraph = serde_json::from_str(text).expect("params default to none");
    assert_eq!(g, StainGraph::new());
}

negative_control!(
    stain_graph_a_serialised_graph_is_checked_when_read,
    "white space is no edit of the graph",
    expected = "a broken graph was read",
    check_serde(&[(
        r#"{"from":2,"to":3,"port":0}"#,
        r#"{"from":2,"to":3,"port":0} "#
    )])
);

#[test]
fn stain_graph_errors_name_the_problem() {
    let e = serde_json::from_str::<StainGraph>(
        r#"{"nodes":[{"id":0,"kind":"combiner","occupant":{"builtin":"pass_through"}},{"id":0,"kind":"out","occupant":"none"}],"wires":[]}"#,
    )
    .expect_err("an id twice");
    assert!(e.to_string().contains("node id 0 is used twice"), "{e}");
    let e = serde_json::from_str::<StainGraph>(
        r#"{"nodes":[{"id":0,"kind":"combiner","occupant":{"builtin":"pass_through"}},{"id":1,"kind":"out","occupant":"none"}],"wires":[{"from":0,"to":1,"port":0},{"from":0,"to":1,"port":0}]}"#,
    )
    .expect_err("a port wired twice");
    assert!(
        e.to_string().contains("node 1's in-port 0 has two wires"),
        "{e}"
    );
    let e = serde_json::from_str::<StainGraph>(
        r#"{"nodes":[{"id":0,"kind":"combiner","occupant":{"builtin":"pass_through"}},{"id":1,"kind":"out","occupant":"none"},{"id":2,"kind":"out","occupant":"none"}],"wires":[]}"#,
    )
    .expect_err("two OUTs");
    assert!(
        e.to_string().contains("one out node; this one has 2"),
        "{e}"
    );
    assert_eq!(GraphError("x".into()).to_string(), "x");
}

negative_control!(
    stain_graph_errors_name_the_problem,
    "an error's text is its message",
    expected = "assertion",
    assert_eq!(GraphError("x".into()).to_string(), "y")
);

// ── The canonical form ────────────────────────────────────────────────────────────────────────────────────────────

/// `g`'s canonical form, by kind, occupant and inputs.
fn check_canonical(g: &StainGraph, want: &[&str]) {
    assert_eq!(
        summary(&g.canonical().expect("a canonical form")),
        want,
        "the canonical form"
    );
}

#[test]
fn stain_graph_the_canonical_form_is_the_live_graph_in_order() {
    let g = full();
    check_canonical(
        &g,
        &[
            "Source field ftle []",
            &format!("Colour custom {} [Some(0)]", SHOW_INPUT.len()),
            &format!("Brightness custom {} [Some(0)]", BRIGHTNESS.len()),
            &format!("Combiner custom {} [Some(1), Some(2)]", COMBINE.len()),
            &format!("Post custom {} [Some(3)]", POST.len()),
            &format!("Post custom {} [Some(4)]", POST.len() + 5),
            "Out none [Some(5)]",
        ],
    );
    // The identity drops out: a None colour, a brightness whose source is None, a None post; a post's absent colour
    // reads the combiner.
    let mut h = g.clone();
    h.set_occupant(NodeId(3), Occupant::None)
        .expect("colour None");
    h.set_occupant(NodeId(5), Occupant::None)
        .expect("post None");
    let t = h
        .add(NodeKind::Source, Occupant::None)
        .expect("a None source");
    h.connect(t, NodeId(4), 0).expect("into the brightness");
    check_canonical(
        &h,
        &[
            &format!("Combiner custom {} [None, None]", COMBINE.len()),
            &format!("Post custom {} [Some(0)]", POST.len() + 5),
            "Out none [Some(1)]",
        ],
    );
    let mut k = g.clone();
    k.disconnect(NodeId(6), 0).expect("the chain cut");
    k.add(NodeKind::Brightness, custom(BRIGHTNESS))
        .expect("a dead brightness");
    check_canonical(
        &k,
        &[
            "Source field ftle []",
            &format!("Colour custom {} [Some(0)]", SHOW_INPUT.len()),
            &format!("Brightness custom {} [Some(0)]", BRIGHTNESS.len()),
            &format!("Combiner custom {} [Some(1), Some(2)]", COMBINE.len()),
            &format!("Post custom {} [Some(3)]", POST.len() + 5),
            "Out none [Some(4)]",
        ],
    );
    // Two sources, in order of first use: the colour's, then the brightness's, then a post's field input.
    let mut m = g.clone();
    let u = m
        .add(NodeKind::Source, custom(SOURCE))
        .expect("a second source");
    m.connect(u, NodeId(4), 0).expect("into the brightness");
    m.set_occupant(NodeId(5), custom(&format!("// @input mask\n{POST}")))
        .expect("a post with a field");
    m.connect(NodeId(2), NodeId(5), 1)
        .expect("the first source into the post");
    let w = m
        .add(NodeKind::Source, Occupant::Field("S".into()))
        .expect("a third source");
    m.set_occupant(NodeId(6), custom(&format!("// @input mask\n{POST} // 2")))
        .expect("a second post with a field");
    m.connect(NodeId(6), OUT, 0).expect("unchanged");
    m.connect(w, NodeId(6), 1)
        .expect("the third source into the second post");
    check_canonical(
        &m,
        &[
            "Source field ftle []",
            &format!("Source custom {} []", SOURCE.len()),
            "Source field S []",
            &format!("Colour custom {} [Some(0)]", SHOW_INPUT.len()),
            &format!("Brightness custom {} [Some(1)]", BRIGHTNESS.len()),
            &format!("Combiner custom {} [Some(3), Some(4)]", COMBINE.len()),
            &format!("Post custom {} [Some(5), Some(0)]", POST.len() + 15),
            &format!("Post custom {} [Some(6), Some(2)]", POST.len() + 20),
            "Out none [Some(7)]",
        ],
    );
}

negative_control!(
    stain_graph_the_canonical_form_is_the_live_graph_in_order,
    "the empty backbone is not the full graph",
    expected = "the canonical form",
    check_canonical(&StainGraph::new(), &["Source field ftle []"])
);

/// The canonical text, its keys and the assembler's stain agree with the form.
fn check_keys(g: &StainGraph) {
    let c = g.canonical().expect("a canonical form");
    let text = c.text();
    assert!(
        text.starts_with(r#"{"nodes":[{"inputs":[],"kind":"source","occupant":{"code":"// A read-side field as a source"#),
        "{text}"
    );
    for kind in ["colour", "brightness", "combiner", "post", "out"] {
        assert!(
            text.contains(&format!(r#""kind":"{kind}""#)),
            "no {kind} in {text}"
        );
    }
    assert!(text.contains(r#""occupant":{"code":"fn colour"#));
    assert!(text.contains(r#""occupant":null"#));
    assert_eq!(
        c.fragment_key(),
        ledger::version::fnv1a64(text.as_bytes()),
        "the fragment key"
    );
    assert_eq!(
        c.render_key(),
        ledger::version::fnv1a64(c.render_text().as_bytes()),
        "the render key"
    );
    assert!(
        c.render_text().contains(r#""params":{}"#),
        "{}",
        c.render_text()
    );
    assert_ne!(c.render_text(), text);
    let stain = c.stain();
    assert_eq!(stain.nodes().len(), c.nodes.len(), "the stain's nodes");
    assert_eq!(stain.nodes()[1].kind, render::assemble::Kind::Colour);
    assert_eq!(stain.nodes()[6].kind, render::assemble::Kind::Out);
    assert_eq!(
        stain.nodes()[0].occupant,
        render::assemble::Occupant::Custom(
            render::assemble::occupant_code(
                render::assemble::Kind::Source,
                &render::assemble::Occupant::Field("ftle".into())
            )
            .expect("the field's code")
            .expect("its text")
        ),
        "a field source reaches the assembler as the code of its field"
    );
    assert_eq!(stain.nodes()[3].inputs, [Some(1), Some(2)]);
    let mut builtin = g.clone();
    builtin
        .set_occupant(COMBINER, Occupant::Named("pass_through".into()))
        .expect("built-in");
    let builtin = builtin.canonical().expect("a canonical form");
    let pass_through = node_source(NodeKind::Combiner, &Occupant::Named("pass_through".into()))
        .expect("the pass-through")
        .expect("its text");
    let code = serde_json::to_string(&render::assemble::key_text(&pass_through)).expect("JSON");
    assert!(builtin
        .text()
        .contains(&format!(r#""occupant":{{"code":{code}}}"#)));
    assert_eq!(
        builtin.stain().nodes()[3].occupant,
        render::assemble::Occupant::Named("pass_through".into())
    );
    let mut none = g.clone();
    none.set_occupant(NodeId(4), Occupant::None)
        .expect("brightness None");
    let none = none.canonical().expect("a canonical form");
    assert!(none.text().contains(r#""inputs":[1,null]"#));
    assert_eq!(
        none.stain().nodes()[1].occupant,
        render::assemble::Occupant::Custom(SHOW_INPUT.into())
    );
}

#[test]
fn stain_graph_the_text_and_keys_are_the_forms() {
    check_keys(&full());
}

negative_control!(
    stain_graph_the_text_and_keys_are_the_forms,
    "the backbone alone has no source",
    expected = "\"nodes\"",
    check_keys(&StainGraph::new())
);

/// Params are the render key's, with the schema's default where unset; never the fragment key's.
fn check_params(set: f64, want_same: bool) {
    let mut g = full();
    g.set_occupant(
        NodeId(3),
        custom(&format!(
            "// @uniform gain: f32 = 1.0 [0.0, 4.0]\n{SHOW_INPUT}"
        )),
    )
    .expect("a schema");
    let before = g.canonical().expect("a canonical form");
    g.set_param(NodeId(3), "gain", vec![set]).expect("set");
    let after = g.canonical().expect("a canonical form");
    assert_eq!(
        before.fragment_key(),
        after.fragment_key(),
        "the fragment key moved"
    );
    assert_eq!(
        before.render_key() == after.render_key(),
        want_same,
        "the render key"
    );
    assert!(
        before.render_text().contains(r#""params":{"gain":[1]}"#),
        "{}",
        before.render_text()
    );
    assert_eq!(after.nodes[1].params.get("gain"), Some(&vec![set]));
}

#[test]
fn stain_graph_params_are_the_render_keys() {
    check_params(2.5, false);
    check_params(1.0, true);
}

negative_control!(
    stain_graph_params_are_the_render_keys,
    "another value moves the render key",
    expected = "the render key",
    check_params(2.5, true)
);

/// The canonical text of a source into a colour of `colour` is the engine's JCS (gui_state_contract §2, R-318) of the
/// form's value with the colour's text `written`: the assembler writes the text, and the two serialisers agree.
fn check_jcs(colour: &str, written: &str) {
    let mut g = StainGraph::new();
    let s = g
        .add(NodeKind::Source, Occupant::Field("d_min".into()))
        .expect("a source");
    let c = g.add(NodeKind::Colour, custom(colour)).expect("a colour");
    g.connect(s, c, 0).expect("source → colour");
    g.connect(c, COMBINER, 0).expect("colour → combiner");
    let code = |kind: NodeKind, o: Occupant| {
        let text = render::assemble::occupant_code(kind.into(), &(&o).into())
            .expect("a source")
            .expect("its text");
        render::assemble::key_text(&text).into_owned()
    };
    let want = engine::contract::canonical::json_to_string(&serde_json::json!({ "nodes": [
        { "inputs": [], "kind": "source", "occupant": { "code": code(NodeKind::Source, Occupant::Field("d_min".into())) } },
        { "inputs": [0], "kind": "colour", "occupant": { "code": written } },
        { "inputs": [1, null], "kind": "combiner", "occupant": { "code": code(NodeKind::Combiner, Occupant::Named("pass_through".into())) } },
        { "inputs": [2], "kind": "out", "occupant": null },
    ] }))
    .expect("JCS");
    let got = g.canonical().expect("a canonical form").text();
    assert_eq!(got, want, "the canonical text is not the JCS of the form");
}

/// A colour whose text holds every class of character JCS escapes or keeps.
fn escaped() -> String {
    format!("{SHOW_INPUT} // \"q\" \\ \t \u{1} \u{8} \u{c} \r \u{1f} \u{7f} é ☃ \u{2028}\n")
}

#[test]
fn stain_graph_the_text_is_jcs() {
    check_jcs(&escaped(), &escaped());
}

negative_control!(
    stain_graph_the_text_is_jcs,
    "another colour's text is another text",
    expected = "is not the JCS of the form",
    check_jcs(&escaped(), SHOW_INPUT)
);

// ── What an editor draws ──────────────────────────────────────────────────────────────────────────────────────────

/// Each node's ports and uniforms on [`full`] with the colour given a uniform: `kinds` the out-port types by kind in
/// [`NodeKind`]'s order, `ins` the in-ports by node id.
fn check_ports(g: &StainGraph, outs: &[Option<PortType>], ins: &[(NodeId, Vec<PortType>)]) {
    let kinds = [
        NodeKind::Source,
        NodeKind::Colour,
        NodeKind::Brightness,
        NodeKind::Combiner,
        NodeKind::Post,
        NodeKind::Out,
    ];
    let got: Vec<_> = kinds.iter().map(|k| k.output()).collect();
    assert_eq!(got, outs, "the out-ports");
    for (id, want) in ins {
        assert_eq!(g.in_ports(*id).as_ref(), Ok(want), "node {id:?}'s in-ports");
    }
}

#[test]
fn stain_graph_ports_and_uniforms_are_the_editors() {
    use PortType::{Field, Vec3, F32};
    let mut g = full();
    check_ports(
        &g,
        &[
            Some(Field),
            Some(Vec3),
            Some(F32),
            Some(Vec3),
            Some(Vec3),
            None,
        ],
        &[
            (NodeId(2), vec![]),
            (NodeId(3), vec![Field]),
            (NodeId(4), vec![Field]),
            (COMBINER, vec![Vec3, F32]),
            (NodeId(5), vec![Vec3]),
            (OUT, vec![Vec3]),
        ],
    );
    assert!(g.in_ports(NodeId(99)).is_err(), "no node 99");
    // The uniforms the occupant declares, with default and range; none for a node without.
    g.set_occupant(
        NodeId(3),
        custom(&format!(
            "// @uniform gain: f32 = 1.5 [0.0, 4.0]\n{SHOW_INPUT}"
        )),
    )
    .expect("a schema");
    let us = g.uniforms(NodeId(3)).expect("the colour's uniforms");
    assert_eq!(us.len(), 1);
    assert_eq!(
        (
            us[0].name.as_str(),
            us[0].ty,
            us[0].default.clone(),
            us[0].range
        ),
        ("gain", UniformType::F32, vec![1.5], Some((0.0, 4.0)))
    );
    assert_eq!(g.uniforms(NodeId(4)), Ok(vec![]));
    assert!(g.uniforms(NodeId(99)).is_err(), "no node 99");
}

negative_control!(
    stain_graph_ports_and_uniforms_are_the_editors,
    "OUT given an out-port",
    expected = "the out-ports",
    check_ports(&full(), &[None; 6], &[])
);

/// The stain graph's backbone, its canonical hash and declared parameters.
/// Every test has its negative control.
mod graph_backbone {
    use engine::stain::{NodeId, NodeKind, Occupant, StainGraph};
    use serde_json::Value;
    use validation::negative_control;

    const COMBINER: NodeId = NodeId(0);
    const OUT: NodeId = NodeId(1);

    fn custom(text: &str) -> Occupant {
        Occupant::Custom(text.to_owned())
    }

    fn src(v: f32) -> Occupant {
        custom(&format!(
            "fn source(ctx: Ctx) -> Field {{ return Field({v:?}, 0.0, 0.0, 0.0); }}"
        ))
    }

    const COLOUR: &str = "// @uniform gain: f32 = 0.5 [0.0, 2.0]\nfn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x * uniforms.gain); }";
    const BRIGHT: &str = "fn brightness(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";
    const POST_A: &str =
        "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb + vec3<f32>(0.1); }";
    const POST_B: &str = "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 2.0; }";
    const COMBINE: &str = "fn combine(rgb: vec3<f32>, b: f32) -> vec3<f32> { return rgb * b; }";

    fn ok<T>(r: Result<T, engine::stain::GraphError>) -> T {
        r.unwrap_or_else(|e| panic!("a legal edit refused: {e}"))
    }

    /// A full graph, built source-first: s(0.3) → colour, s(0.7) → brightness, multiply, posts A then B, OUT. Its ids.
    struct Built {
        g: StainGraph,
        colour: NodeId,
        post_a: NodeId,
        post_b: NodeId,
    }

    fn forward() -> Built {
        let mut g = StainGraph::new();
        ok(g.set_occupant(COMBINER, custom(COMBINE)));
        let s0 = ok(g.add(NodeKind::Source, src(0.3)));
        let s1 = ok(g.add(NodeKind::Source, src(0.7)));
        let c = ok(g.add(NodeKind::Colour, custom(COLOUR)));
        let b = ok(g.add(NodeKind::Brightness, custom(BRIGHT)));
        ok(g.connect(s0, c, 0));
        ok(g.connect(s1, b, 0));
        ok(g.connect(c, COMBINER, 0));
        ok(g.connect(b, COMBINER, 1));
        let pa = ok(g.add(NodeKind::Post, custom(POST_A)));
        let pb = ok(g.add(NodeKind::Post, custom(POST_B)));
        ok(g.connect(COMBINER, pa, 0));
        ok(g.connect(pa, pb, 0));
        ok(g.connect(pb, OUT, 0));
        Built {
            g,
            colour: c,
            post_a: pa,
            post_b: pb,
        }
    }

    /// The same graph built backward: posts first, then the brightness, a dead colour and a dead source, the live colour,
    /// the sources last; with a None post wired into the chain.
    fn backward() -> StainGraph {
        let mut g = StainGraph::new();
        let pb = ok(g.add(NodeKind::Post, custom(POST_B)));
        let none = ok(g.add(NodeKind::Post, Occupant::None));
        let pa = ok(g.add(NodeKind::Post, custom(POST_A)));
        ok(g.connect(pb, OUT, 0));
        ok(g.connect(none, pb, 0));
        ok(g.connect(pa, none, 0));
        ok(g.connect(COMBINER, pa, 0));
        let b = ok(g.add(NodeKind::Brightness, custom(BRIGHT)));
        let dead_c = ok(g.add(NodeKind::Colour, custom(COLOUR)));
        let dead_s = ok(g.add(NodeKind::Source, src(0.9)));
        ok(g.connect(dead_s, dead_c, 0));
        let c = ok(g.add(NodeKind::Colour, custom(COLOUR)));
        let s1 = ok(g.add(NodeKind::Source, src(0.7)));
        let s0 = ok(g.add(NodeKind::Source, src(0.3)));
        ok(g.connect(s1, b, 0));
        ok(g.connect(s0, c, 0));
        ok(g.connect(b, COMBINER, 1));
        ok(g.connect(c, COMBINER, 0));
        ok(g.set_occupant(COMBINER, custom(COMBINE)));
        g
    }

    // ── the editable graph ───────────────────────────────────────────────────────────────────────────

    type Edit = Box<dyn Fn(&mut StainGraph, &Built) -> Result<(), engine::stain::GraphError>>;

    fn breakers() -> Vec<(&'static str, Edit)> {
        vec![
            (
                "add a second combiner",
                Box::new(|g, _| g.add(NodeKind::Combiner, custom(COMBINE)).map(|_| ())),
            ),
            (
                "add a second OUT",
                Box::new(|g, _| g.add(NodeKind::Out, Occupant::None).map(|_| ())),
            ),
            ("delete the combiner", Box::new(|g, _| g.remove(COMBINER))),
            ("delete OUT", Box::new(|g, _| g.remove(OUT))),
            (
                "feed a post into the combiner's colour",
                Box::new(|g, b| g.connect(b.post_b, COMBINER, 0)),
            ),
            (
                "feed a post into a colour",
                Box::new(|g, b| g.connect(b.post_a, b.colour, 0)),
            ),
            (
                "feed the colour straight to OUT",
                Box::new(|g, b| g.connect(b.colour, OUT, 0)),
            ),
            (
                "feed the colour into a post",
                Box::new(|g, b| g.connect(b.colour, b.post_a, 0)),
            ),
            (
                "close the post chain on itself",
                Box::new(|g, b| g.connect(b.post_b, b.post_a, 0)),
            ),
            (
                "feed a post into itself",
                Box::new(|g, b| g.connect(b.post_a, b.post_a, 0)),
            ),
            (
                "wire into a port the node does not have",
                Box::new(|g, b| g.connect(COMBINER, b.post_a, 1)),
            ),
            (
                "make the combiner None",
                Box::new(|g, _| g.set_occupant(COMBINER, Occupant::None)),
            ),
            (
                "give OUT an occupant",
                Box::new(|g, _| g.set_occupant(OUT, custom(POST_A))),
            ),
            (
                "a ninth live post",
                Box::new(|g, b| {
                    let mut prev = b.post_b;
                    for _ in 0..7 {
                        let p = g.add(NodeKind::Post, custom(POST_A))?;
                        g.connect(prev, p, 0)?;
                        prev = p;
                    }
                    g.connect(prev, OUT, 0)
                }),
            ),
        ]
    }

    fn check_refused(cases: Vec<(&'static str, Edit)>) {
        for (what, edit) in cases {
            let built = forward();
            let mut g = built.g.clone();
            let before = g.clone();
            assert!(
                edit(&mut g, &built).is_err(),
                "{what}: accepted, but the backbone forbids it"
            );
            // The last step of a multi-step edit is the refused one; the single-step edits leave the graph as it was.
            if what != "a ninth live post" {
                assert_eq!(g, before, "{what}: the refused edit changed the graph");
            }
        }
    }

    #[test]
    fn stain_graph_no_edit_breaks_the_backbone() {
        check_refused(breakers());
        // Eight live posts are legal.
        let built = forward();
        let mut g = built.g.clone();
        let mut prev = built.post_b;
        for _ in 0..6 {
            let p = ok(g.add(NodeKind::Post, custom(POST_A)));
            ok(g.connect(prev, p, 0));
            prev = p;
        }
        ok(g.connect(prev, OUT, 0));
    }

    negative_control!(
        stain_graph_no_edit_breaks_the_backbone,
        "a legal edit, wiring the colour to the combiner again, offered as a breaker",
        expected = "accepted, but the backbone forbids it",
        check_refused(vec![(
            "rewire the colour",
            Box::new(|g: &mut StainGraph, b: &Built| g.connect(b.colour, COMBINER, 0)) as Edit,
        )])
    );

    /// A loaded graph is checked as an edit is: `wire` added to a legal graph's serialised form.
    fn check_loaded_refused(wire: impl Fn(&Built) -> Value) {
        let built = forward();
        let mut v = serde_json::to_value(&built.g).expect("serialises");
        v["wires"]
            .as_array_mut()
            .expect("wires")
            .retain(|w| !(w["to"] == serde_json::json!(COMBINER.0) && w["port"] == 0));
        v["wires"].as_array_mut().expect("wires").push(wire(&built));
        let back: Result<StainGraph, _> = serde_json::from_value(v);
        assert!(
            back.is_err(),
            "a loaded graph wired post → combiner colour is accepted"
        );
    }

    #[test]
    fn stain_graph_a_loaded_graph_cannot_break_the_backbone() {
        // The legal graph round-trips.
        let built = forward();
        let text = serde_json::to_string(&built.g).expect("serialises");
        let back: StainGraph = serde_json::from_str(&text).expect("a legal graph loads");
        assert_eq!(back, built.g);
        check_loaded_refused(
            |b| serde_json::json!({"from": b.post_b.0, "to": COMBINER.0, "port": 0}),
        );
    }

    negative_control!(
        stain_graph_a_loaded_graph_cannot_break_the_backbone,
        "the colour, rewired to the combiner, loads",
        expected = "is accepted",
        check_loaded_refused(
            |b| serde_json::json!({"from": b.colour.0, "to": COMBINER.0, "port": 0})
        )
    );

    // ── the canonical form's keys ──────────────────────────────────────────────────────────────────────

    /// FNV-1a, 64-bit, from its definition (offset basis 0xcbf29ce484222325, prime 0x100000001b3).
    fn fnv1a64(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    fn check_same(a: &StainGraph, b: &StainGraph) {
        let (ca, cb) = (ok(a.canonical()), ok(b.canonical()));
        assert!(
            ca.text() == cb.text(),
            "two constructions of one graph differ:\n{}\n{}",
            ca.text(),
            cb.text()
        );
        assert_eq!(
            ca.fragment_key(),
            cb.fragment_key(),
            "two constructions of one graph: fragment keys differ"
        );
        assert_eq!(
            ca.render_key(),
            cb.render_key(),
            "two constructions of one graph: render keys differ"
        );
    }

    #[test]
    fn canonical_hash_construction_order_and_ids_are_not_in_it() {
        let f = forward().g;
        let b = backward();
        check_same(&f, &b);
        // A dead node added and removed again, so the ids shift, changes nothing.
        let mut g = forward().g;
        let dead = ok(g.add(NodeKind::Source, src(0.1)));
        ok(g.remove(dead));
        check_same(&f, &g);
    }

    negative_control!(
        canonical_hash_construction_order_and_ids_are_not_in_it,
        "posts A and B swapped is another graph",
        expected = "two constructions of one graph differ",
        {
            let built = forward();
            let mut g = built.g.clone();
            ok(g.connect(COMBINER, built.post_b, 0));
            ok(g.connect(built.post_b, built.post_a, 0));
            ok(g.connect(built.post_a, OUT, 0));
            check_same(&built.g, &g)
        }
    );

    fn check_keys(gain: f64, render_moves: bool) {
        let built = forward();
        let base = ok(built.g.canonical());
        let mut g = built.g.clone();
        ok(g.set_param(built.colour, "gain", vec![gain]));
        let c = ok(g.canonical());
        assert_eq!(
            c.fragment_key(),
            base.fragment_key(),
            "a param edit moved the fragment key: params are uniforms (lowering Part 5)"
        );
        assert_eq!(
            c.render_key() != base.render_key(),
            render_moves,
            "gain {gain}: the render key {} with the param (render contract Part 3)",
            if render_moves {
                "does not move"
            } else {
                "moves"
            }
        );
        assert_eq!(
            c.fragment_key(),
            fnv1a64(c.text().as_bytes()),
            "the fragment key is not FNV-1a 64 of the text"
        );
        assert_eq!(
            c.render_key(),
            fnv1a64(c.render_text().as_bytes()),
            "the render key is not FNV-1a 64 of its text"
        );
    }

    #[test]
    fn canonical_hash_params_move_the_render_key_only() {
        check_keys(1.25, true);
        // The schema's default where none is set: setting the default is no change.
        check_keys(0.5, false);
    }

    negative_control!(
        canonical_hash_params_move_the_render_key_only,
        "a changed gain claimed not to move the render key",
        expected = "the render key moves with the param",
        check_keys(1.25, false)
    );

    /// The render text is JCS (RFC 8785): it re-serialises to itself with keys sorted and no white space, each live node
    /// carrying `params`, a number written in its shortest form (`1`, not `1.0`).
    fn check_render_text(gain: f64, want: &str) {
        let built = forward();
        let mut g = built.g.clone();
        ok(g.set_param(built.colour, "gain", vec![gain]));
        let text = ok(g.canonical()).render_text();
        let v: Value = serde_json::from_str(&text).expect("the render text is JSON");
        let nodes = v["nodes"].as_array().expect("nodes");
        for node in nodes {
            let keys: Vec<&String> = node
                .as_object()
                .expect("a node is an object")
                .keys()
                .collect();
            assert_eq!(
                keys,
                ["inputs", "kind", "occupant", "params"],
                "a node's keys"
            );
        }
        let kinds: Vec<&str> = nodes.iter().map(|n| n["kind"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "source",
                "source",
                "colour",
                "brightness",
                "combiner",
                "post",
                "post",
                "out"
            ],
            "lowering Part 5's order"
        );
        assert_eq!(
            serde_json::to_string(&v).expect("re-serialises"),
            text,
            "the render text is not in sorted-key, white-space-free form"
        );
        assert!(
            text.contains(want),
            "the render text does not hold `{want}`:\n{text}"
        );
    }

    #[test]
    fn canonical_hash_the_render_text_is_jcs() {
        check_render_text(1.0, r#""params":{"gain":[1]}"#);
    }

    negative_control!(
        canonical_hash_the_render_text_is_jcs,
        "a number written `1.0` is not JCS",
        expected = "the render text does not hold",
        check_render_text(1.0, r#""params":{"gain":[1.0]}"#)
    );

    // ── params are values of the schema ──────────────────────────────────────────────────────────────────

    fn check_params_refused(cases: &[(&str, Vec<f64>)]) {
        for (name, value) in cases {
            let built = forward();
            let mut g = built.g.clone();
            assert!(
                g.set_param(built.colour, name, value.clone()).is_err(),
                "`{name}` = {value:?} accepted, but gui_state_contract §3 refuses it"
            );
            assert_eq!(g, built.g, "a refused param changed the graph");
        }
    }

    #[test]
    fn declaration_a_param_outside_its_schema_is_refused() {
        check_params_refused(&[
            ("gain", vec![2.5]),
            ("gain", vec![-0.1]),
            ("gain", vec![0.5, 0.5]),
            ("gain", vec![f64::NAN]),
            ("gain", vec![]),
            ("other", vec![0.5]),
        ]);
        let built = forward();
        let mut g = built.g.clone();
        ok(g.set_param(built.colour, "gain", vec![2.0]));
        ok(g.set_param(built.colour, "gain", vec![0.0]));
    }

    negative_control!(
        declaration_a_param_outside_its_schema_is_refused,
        "a gain inside its range offered as refused",
        expected = "accepted, but",
        check_params_refused(&[("gain", vec![1.0])])
    );
}
