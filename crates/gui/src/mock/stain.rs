//! The mock's stain (R-390, ORDER item 6): the graph it starts with, the look its preview is drawn in, and the Stain
//! editor's content it serves. The library, the choices, each node's description and its code are the registry's, and
//! the Pipeline WGSL view's the assembler's; the code under the canvas and the Problems pane's lines are placeholders.
//! The graph is a real stain graph, checked as every edit of it is (gui_state_contract §5; `engine::stain`), made of
//! 02_stain.png's nodes: the outcome state and `t_end` as sources, the outcome palette as colour, a late fade as
//! brightness, multiplied at the combiner into `OUT`.

use std::collections::BTreeMap;
use std::sync::Mutex;

use engine::contract::render_state::{Node, NodeId, NodeKind, Occupant, StainGraph};

use crate::stain::catalogue::catalogue;
use crate::stain::{described, node_code, Content};

/// The source of the outcome class: the payload's `state` (02_stain.png's "Outcome state").
pub const OUTCOME_FIELD: &str = "state";
/// The source of the time of fate: the payload's `t_end_step` (02_stain.png's "Time of fate", `ctx.t_end`).
pub const FATE_FIELD: &str = "t_end_step";
/// The late fade's param: how dark the latest fates go, as a fraction of full.
pub const FADE: &str = "fade";
/// The late fade: full brightness for an early fate, fading to `fade` at the horizon.
pub const LATE_FADE: &str = "// @name Late fade
// @group Value
// @about Full brightness for an early fate, fading towards the horizon.
// @maps t_end [lin, 0 to 50]
// @glyph ramp
// @input t_end [0, 50]
// @uniform fade: f32 = 0.12 [0, 1]
// @control fade slider \"Fade\"
fn value(ctx: Ctx) -> f32 {
    return mix(1.0, uniforms.fade, clamp(ctx.inputs[0].x / 50.0, 0.0, 1.0));
}
";

/// `OUT`'s id: a new graph holds it alone.
pub const OUT: NodeId = NodeId(0);
/// The combiner's id: the mock's first node after `OUT`.
pub const COMBINER: NodeId = NodeId(1);

/// The mock's graph: 02_stain.png's six nodes, wired as it draws them.
pub fn default_graph() -> StainGraph {
    let mut g = StainGraph::new();
    let checked = "the mock's graph is a stain graph";
    let combiner = g
        .add(
            NodeKind::Combiner,
            Occupant::Named(engine::render::registry::MULTIPLY.into()),
        )
        .expect(checked);
    debug_assert_eq!(combiner, COMBINER);
    let outcome = g
        .add(NodeKind::Source, Occupant::Field(OUTCOME_FIELD.into()))
        .expect(checked);
    let fate = g
        .add(NodeKind::Source, Occupant::Field(FATE_FIELD.into()))
        .expect(checked);
    let palette = g
        .add(
            NodeKind::Map,
            Occupant::Named(engine::contract::legend::outcome_palette().into()),
        )
        .expect(checked);
    let fade = g
        .add(NodeKind::Map, Occupant::Custom(LATE_FADE.into()))
        .expect(checked);
    for (from, to, port) in [
        (outcome, palette, 0),
        (fate, fade, 0),
        (palette, COMBINER, 0),
        (fade, COMBINER, 1),
        (COMBINER, OUT, 0),
    ] {
        g.connect(from, to, port).expect(checked);
    }
    g
}

/// The look the preview is drawn in, from the graph (placeholder content): `[colour, darkest, combiner, phase]`.
/// `colour` is 1 while a colour node feeds the combiner, its field wired, else 0 (a grey ramp); `darkest` the live
/// brightness node's `fade`, 1 with none; `combiner` 0 for Multiply, 1 for Replace-L, 2 for anything else; `phase` the
/// colour's source field's place among the fields a source reads over their count, so a new field shifts the picture.
pub type Look = [f32; 4];

/// The look of `g` ([`Look`]).
pub fn look(g: &StainGraph) -> Look {
    let wires = g.wires();
    let feeding = |to: NodeId, port: u32| {
        wires
            .iter()
            .find(|w| w.to == to && w.port == port)
            .map(|w| w.from)
    };
    let live = |id: Option<NodeId>| {
        id.and_then(|id| g.node(id))
            .filter(|n| n.occupant != Occupant::None && feeding(n.id, 0).is_some())
    };
    let colour = live(feeding(COMBINER, 0));
    let field = colour
        .and_then(|n| feeding(n.id, 0))
        .and_then(|id| g.node(id))
        .and_then(source_field)
        .and_then(|f| {
            crate::stain::controls::field_names()
                .iter()
                .position(|s| *s == f)
        });
    let darkest = live(feeding(COMBINER, 1)).map_or(1.0, |n| {
        let declared = g
            .uniforms(n.id)
            .ok()
            .and_then(|us| us.into_iter().find(|u| u.name == FADE))
            .map_or(1.0, |u| u.default[0]);
        n.params.get(FADE).map_or(declared, |v| v[0])
    });
    let combiner = match g.node(COMBINER).map(|n| &n.occupant) {
        Some(Occupant::Named(id)) if id == engine::render::registry::MULTIPLY => 0.0,
        Some(Occupant::Named(id)) if id == engine::render::registry::REPLACE_L => 1.0,
        _ => 2.0,
    };
    [
        if colour.is_some() { 1.0 } else { 0.0 },
        darkest as f32,
        combiner,
        field.map_or(0.0, |i| {
            i as f32 / crate::stain::controls::field_names().len().max(1) as f32
        }),
    ]
}

/// The occupant as the placeholder code reads it.
fn occupant_name(o: &Occupant) -> &str {
    match o {
        Occupant::None => "none",
        Occupant::Field(f) => f,
        Occupant::Named(id) => id,
        Occupant::Custom(_) => "custom",
        Occupant::Pinned(p) => &p.id,
    }
}

/// The field the node `to`'s first in-port reads, through its source, or `none`.
fn field_into(g: &StainGraph, to: Option<NodeId>) -> String {
    to.and_then(|to| g.wires().into_iter().find(|w| w.to == to && w.port == 0))
        .and_then(|w| g.node(w.from))
        .map_or_else(
            || "none".to_owned(),
            |n| source_field(n).unwrap_or_else(|| occupant_name(&n.occupant).to_owned()),
        )
}

/// The field source node `n` reads: the one its field setting picked, else its occupant's.
fn source_field(n: &Node) -> Option<String> {
    let picked = n.params.get("field").and_then(|v| v.first());
    let picked = picked.and_then(|&j| crate::stain::controls::field_names().get(j as usize));
    match (picked, &n.occupant) {
        (Some(f), _) => Some(f.clone()),
        (None, Occupant::Field(f)) => Some(f.clone()),
        _ => None,
    }
}

/// The assembled code the Stain page shows under the canvas (placeholder content in 02_stain.png's form): it reads
/// the graph's combiner and the fields its colour and brightness read, so an edit shows in it.
pub fn assembled(g: &StainGraph) -> String {
    let wires = g.wires();
    let into = |port: u32| {
        wires
            .iter()
            .find(|w| w.to == COMBINER && w.port == port)
            .map(|w| w.from)
    };
    let (colour, brightness) = (into(0), into(1));
    let combine = match g.node(COMBINER).map(|n| occupant_name(&n.occupant)) {
        Some(engine::render::registry::MULTIPLY) => "c * b",
        Some(engine::render::registry::REPLACE_L) => "with_l(c, b)",
        _ => "c",
    };
    format!(
        "// stain: outcome class — generated from the graph · node bounds\n\
         fn colour(cls: u32) -> vec3<f32> {{ return PAL[cls]; }}\n\
         fn brightness(t: f32) -> f32 {{ return curve(range_norm(t, 0.0, 50.0)); }}\n\
         fn combine(c: vec3<f32>, b: f32) -> vec3<f32> {{ return {combine}; }}\n\
         fn shade(ctx: SampleCtx) -> vec3<f32> {{\n  \
         return combine(colour(ctx.{}), brightness(ctx.{}));\n}}\n",
        field_into(g, colour),
        field_into(g, brightness),
    )
}

/// The assembler's graph part and whole pipeline for `g`, where it assembles.
fn assembler(g: &StainGraph) -> Option<(String, String)> {
    // Assembling takes far longer than a frame, and a param edit changes no code: kept by the code's key, not the graph.
    static KEPT: Mutex<BTreeMap<u64, (String, String)>> = Mutex::new(BTreeMap::new());
    let key = crate::stain::catalogue::key(g);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(texts) = key.and_then(|k| kept.get(&k)) {
        return Some(texts.clone());
    }
    let a = engine::contract::stain::assembled::assemble(g, crate::real::stain::TIER).ok()?;
    let texts = (a.code, a.pipeline);
    if let Some(k) = key {
        if kept.len() >= 64 {
            kept.clear();
        }
        kept.insert(k, texts.clone());
    }
    Some(texts)
}

/// The code under the canvas: the assembler's graph part for `g`, as the real side shows; the placeholder
/// ([`assembled`]) where it does not assemble.
pub fn code(g: &StainGraph) -> String {
    assembler(g).map_or_else(|| assembled(g), |(code, _)| code)
}

/// The whole pipeline's code, the Pipeline WGSL view: the assembler's text for `g`, so a capture shows real code; a
/// placeholder of each node, by id, where it does not assemble.
pub fn pipeline(g: &StainGraph) -> String {
    if let Some((_, pipeline)) = assembler(g) {
        return pipeline;
    }
    let mut text =
        String::from("// pipeline WGSL (mock): the prelude, each node's function, then shade()\n");
    text.push_str("#import prelude::{Ctx, SampleCtx, PAL, curve, range_norm, with_l}\n\n");
    for n in g.nodes() {
        text.push_str(&format!(
            "// node {} · {:?} · {}\n",
            n.id.0,
            n.kind,
            occupant_name(&n.occupant)
        ));
    }
    text.push('\n');
    text.push_str(&assembled(g));
    text
}

/// The compile status line (placeholder content, 02_stain.png's).
pub const COMPILED: &str = "✔ compiled · 3.1 ms · pipeline cached";

/// The Problems pane's note (placeholder content, 02_stain.png's), said while a brightness holding a shader feeds the
/// combiner ([`notes`]).
pub const NOTE: &str = "note: brightness range fixed [0, 50]";

/// The Problems pane's notes for `g`: [`NOTE`] while a brightness node holding a shader feeds the combiner, none
/// once it is None or unwired.
pub fn notes(g: &StainGraph) -> Vec<String> {
    let live = g
        .wires()
        .into_iter()
        .find(|w| w.to == COMBINER && w.port == 1)
        .and_then(|w| g.node(w.from))
        .is_some_and(|n| n.kind == NodeKind::Map && n.occupant != Occupant::None);
    live.then(|| NOTE.to_owned()).into_iter().collect()
}

/// What the mock logs when asked to recompile.
pub const RECOMPILED: &str = "stain recompiled · 3.1 ms (mock)";

/// The editor's content for `g`, made once a graph.
pub fn content(g: &StainGraph) -> Content {
    static LAST: Mutex<Option<(StainGraph, Content)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, content)) = last.as_ref().filter(|(of, _)| of == g) {
        return content.clone();
    }
    let content = made(g);
    *last = Some((g.clone(), content.clone()));
    content
}

/// [`crate::stain::needs::reads`], kept by shader: a param's drag changes the graph every frame, and what it reads only
/// where it picks a field ([`crate::stain::needs::read_as`]).
fn kept_reads(kind: NodeKind, occupant: &Occupant) -> Option<crate::stain::needs::Reads> {
    type Kept = std::collections::HashMap<(NodeKind, Occupant), Option<crate::stain::needs::Reads>>;
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(Default::default);
    let key = (kind, occupant.clone());
    if let Some(r) = kept.get(&key) {
        return r.clone();
    }
    if kept.len() >= 256 {
        kept.clear();
    }
    let r = crate::stain::needs::reads(kind, occupant);
    kept.insert(key, r.clone());
    r
}

fn made(g: &StainGraph) -> Content {
    let held = catalogue();
    let tables = &held.tables;
    let (described, undescribed) = described(g);
    let mut problems = held.problems.clone();
    problems.extend(undescribed);
    Content {
        library: tables.groups.clone(),
        modes: tables.modes,
        loaded: held.loaded(g),
        code: code(g),
        pipeline: pipeline(g),
        described,
        standing: Default::default(),
        node_code: node_code(g),
        status: Default::default(),
        compiled: COMPILED.to_owned(),
        compiling: false,
        problems,
        notes: notes(g),
        choices: tables.choices.clone(),
        graphs: tables.graphs.clone(),
        yours: Default::default(),
        // The mock assembles on the frame already; its run holds no records, so nothing is said missing.
        reads: g
            .nodes()
            .filter_map(|n| {
                let read_as = crate::stain::needs::node_read_as(g, n);
                Some((n.id, kept_reads(n.kind, &read_as)?))
            })
            .collect(),
        run: None,
        ranges: Default::default(),
    }
}
