//! A map's modes (`engine::contract::stain::modes`), the range of a map that reads its wire, and a reroute's place in
//! the code. Pass criteria, written before the first run:
//!
//! - **settings**: a node taken through every mode, each with a setting changed, and back has in each mode exactly the
//!   settings it was left with; the same after it is saved and read back; and the settings kept change neither the
//!   graph's fragment key nor its canonical form;
//! - **following**: a wire of a type the mode does not take puts the node in the mode it last held that takes it, or
//!   the first that does and gives what the mode gave; wired back, it is the node it was, bit for bit; so does a
//!   source set to another field, and either through a reroute. A mode picked against its wire, a custom map and a map
//!   that reads the sample stay;
//! - **the range**: a colour ramp fed a field of one number a sample takes that field's range, past a reroute too: the
//!   least and greatest finite value read, not the field's view's;
//! - **a reroute**: put on any wire of any shipped preset, the shader's text is the text without it.
//!
//! Controls: a node whose kept settings are dropped, wires made without following, and a node put on the wire that is
//! no reroute, each fail its test.

use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::set_field::{Edit, RenderField};
use engine::contract::stain::describe::wired_field;
use engine::contract::stain::edit::{apply, StainEdit};
use engine::contract::stain::modes::{names, takes, Arriving};
use engine::contract::stain::preset;
use render::assemble::declare::Accepts;
use validation::negative_control;

fn named(name: &str) -> Occupant {
    Occupant::Named(name.into())
}

fn done(g: &StainGraph, edit: StainEdit) -> StainGraph {
    match apply(g, &edit)
        .unwrap_or_else(|e| panic!("{edit:?}: {e}"))
        .edit
    {
        Edit::Render(RenderField::StainGraph(g)) => g,
        other => panic!("{other:?}"),
    }
}

/// A graph of the field sources `fields`, a map in `mode` fed by the first, and `OUT` fed by the map.
fn graph(fields: &[&str], mode: Occupant) -> (StainGraph, Vec<NodeId>, NodeId) {
    let mut g = StainGraph::new();
    let sources: Vec<NodeId> = fields
        .iter()
        .map(|f| {
            g.add(NodeKind::Source, Occupant::Field((*f).into()))
                .unwrap_or_else(|e| panic!("{f}: {e}"))
        })
        .collect();
    let map = g.add(NodeKind::Map, mode).unwrap_or_else(|e| panic!("{e}"));
    g.connect(sources[0], map, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    g.connect(map, NodeId(0), 0)
        .unwrap_or_else(|e| panic!("{e}"));
    (g, sources, map)
}

/// Mode `mode`'s first number control moved off its default.
fn setting(g: &StainGraph, map: NodeId) -> Option<(String, Vec<f64>)> {
    g.uniforms(map)
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find_map(|u| {
            let mut v = u.default.clone();
            let x = v.first_mut()?;
            *x = [*x + 1.0, *x - 1.0, *x * 0.5]
                .into_iter()
                .find(|x| u.admits(&[&[*x], &u.default[1..]].concat()))?;
            Some((u.name, v))
        })
}

fn check_settings(forget: bool) {
    let modes = names().expect("the modes");
    let (mut g, _, map) = graph(&["state"], named(modes[0]));
    let mut left = Vec::new();
    for mode in modes {
        if g.node(map).map(|n| &n.occupant) != Some(&named(mode)) {
            g = done(
                &g,
                StainEdit::Occupant {
                    node: map,
                    occupant: named(mode),
                },
            );
        }
        if let Some((name, value)) = setting(&g, map) {
            g = done(
                &g,
                StainEdit::Param {
                    node: map,
                    name,
                    value,
                },
            );
        }
        left.push((mode, g.node(map).expect("the map").params.clone()));
    }
    assert!(
        left.iter().filter(|(_, p)| !p.is_empty()).count() >= 10,
        "too few modes have a setting: {left:?}"
    );
    let saved = serde_json::to_string(&g).expect("saves");
    let mut opened: StainGraph = serde_json::from_str(&saved).expect("opens");
    assert_eq!(opened, g, "saved and read back");
    if forget {
        let mut nodes: Vec<_> = opened.nodes().cloned().collect();
        nodes.iter_mut().for_each(|n| n.modes.clear());
        opened = StainGraph::from_parts(nodes, opened.wires()).expect("a graph");
    }
    for (mode, params) in left {
        opened.set_occupant(map, named(mode)).expect("a mode");
        assert_eq!(
            opened.node(map).expect("the map").params,
            params,
            "{mode}'s settings"
        );
        let mut bare: Vec<_> = opened.nodes().cloned().collect();
        bare.iter_mut().for_each(|n| n.modes.clear());
        let bare = StainGraph::from_parts(bare, opened.wires()).expect("a graph");
        let key = |g: &StainGraph| {
            let c = g.canonical().expect("lowers");
            (c.fragment_key(), c.render_text())
        };
        assert_eq!(
            key(&opened),
            key(&bare),
            "{mode}: the kept settings are in the key"
        );
    }
}

#[test]
fn every_modes_settings_stay_on_the_node() {
    check_settings(false);
}

negative_control!(
    every_modes_settings_stay_on_the_node,
    "the settings of the modes not held dropped",
    expected = "'s settings",
    check_settings(true)
);

/// The mode the map is in.
fn mode(g: &StainGraph, map: NodeId) -> String {
    match &g.node(map).expect("the map").occupant {
        Occupant::Named(n) => n.clone(),
        other => format!("{other:?}"),
    }
}

fn check_following(wire: &dyn Fn(&StainGraph, NodeId, NodeId) -> StainGraph) {
    // `state` is categorical, `energy_drift` a scalar, `n` a point: each a type apart.
    let (g, s, map) = graph(&["state", "energy_drift", "n"], named("palette"));
    let g = done(
        &g,
        StainEdit::Param {
            node: map,
            name: "classes".into(),
            value: vec![6.0],
        },
    );
    let first = g.clone();
    let g = wire(&g, s[1], map);
    assert_eq!(mode(&g, map), "colour_ramp", "a scalar into a palette");
    let g = wire(&g, s[2], map);
    assert_eq!(mode(&g, map), "hue_wheel", "a point into a ramp");
    // The mode last held for the type, not the first that takes it.
    let g = done(
        &g,
        StainEdit::Occupant {
            node: map,
            occupant: named("two_channels"),
        },
    );
    let g = wire(&g, s[0], map);
    assert_eq!(mode(&g, map), "palette", "a class again");
    assert_eq!(
        (&g.node(map).unwrap().params, g.wires()),
        (&first.node(map).unwrap().params, first.wires()),
        "wired back"
    );
    let g = wire(&g, s[2], map);
    assert_eq!(mode(&g, map), "two_channels", "a point again");
}

#[test]
fn a_map_follows_what_is_wired_in() {
    check_following(&|g, from, to| done(g, StainEdit::Wire { from, to, port: 0 }));

    // A mode that gives a value goes to one that does.
    let (g, s, map) = graph(&["state", "energy_drift"], named("class_value"));
    let g = done(
        &g,
        StainEdit::Wire {
            from: s[1],
            to: map,
            port: 0,
        },
    );
    assert_eq!(mode(&g, map), "value_curve");

    // The source set to another field, and the map behind a reroute.
    let (mut g, s, map) = graph(&["state"], named("palette"));
    let r = g.add(NodeKind::Reroute, Occupant::None).expect("a reroute");
    g.connect(s[0], r, 0).expect("into the reroute");
    g.connect(r, map, 0).expect("out of it");
    let scalar = done(
        &g,
        StainEdit::Occupant {
            node: s[0],
            occupant: Occupant::Field("energy_drift".into()),
        },
    );
    assert_eq!(mode(&scalar, map), "colour_ramp");

    // What is no shipped mode, or was picked against its wire, stays.
    let custom =
        Occupant::Custom("fn colour(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }".into());
    for occupant in [custom, named("outcome_state"), named("field_ramp")] {
        let (g, s, map) = graph(&["state", "n"], occupant.clone());
        let g = done(
            &g,
            StainEdit::Wire {
                from: s[1],
                to: map,
                port: 0,
            },
        );
        assert_eq!(g.node(map).unwrap().occupant, occupant);
    }
    let (g, _, map) = graph(&["state"], named("palette"));
    let g = done(
        &g,
        StainEdit::Occupant {
            node: map,
            occupant: named("value_bands"),
        },
    );
    let g = done(
        &g,
        StainEdit::Param {
            node: map,
            name: "bands".into(),
            value: vec![3.0],
        },
    );
    assert_eq!(mode(&g, map), "value_bands");
}

negative_control!(
    a_map_follows_what_is_wired_in,
    "a wire made without the map following it",
    expected = "a scalar into a palette",
    check_following(&|g, from, to| {
        let mut g = g.clone();
        g.connect(from, to, 0).expect("a wire");
        g
    })
);

#[test]
fn every_type_has_a_mode() {
    check_every_type(&names().expect("the modes"));
}

negative_control!(
    every_type_has_a_mode,
    "no mode of a class",
    expected = "no mode takes Field(Categorical)",
    check_every_type(&["colour_ramp", "hue_wheel", "lightness_range"])
);

fn check_every_type(modes: &[&str]) {
    for what in [
        Arriving::Field(Accepts::Scalar),
        Arriving::Field(Accepts::Vector),
        Arriving::Field(Accepts::Position),
        Arriving::Field(Accepts::Value),
        Arriving::Colour,
        Arriving::Field(Accepts::Categorical),
    ] {
        assert!(
            modes.iter().any(|m| takes(m, what).expect("a mode")),
            "no mode takes {what:?}"
        );
    }
}

fn check_wired(at: usize) {
    let (mut g, s, map) = graph(&["energy_drift", "n"], named("colour_ramp"));
    g.connect(s[at], map, 0).expect("a wire");
    assert_eq!(
        wired_field(&g, map).as_deref(),
        Some("energy_drift"),
        "the field the range is of"
    );
    let r = g.add(NodeKind::Reroute, Occupant::None).expect("a reroute");
    g.connect(s[at], r, 0).expect("into the reroute");
    g.connect(r, map, 0).expect("out of it");
    assert_eq!(wired_field(&g, map).as_deref(), Some("energy_drift"));
}

/// The raw range of `field` over a small run's records is the largest energy drifts', read by hand.
fn check_raw(field: &str) {
    use engine::contract::sim_config::{Horizon, SimConfig, Window};
    use engine::field::{Cpu, FieldBackend};
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = engine::first_slice::Quad {
        chart: kernel::chart::Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    let config = SimConfig {
        horizon: Horizon::at(50.0),
        ..quad.sim_key()
    };
    let s = Cpu.stored(&config, [4, 4]).expect("the records");
    let drifts: Vec<f64> = s
        .records
        .iter()
        .map(|r| f64::from(r.read(&s.read).dE_max))
        .filter(|x| x.is_finite())
        .collect();
    let want = [
        drifts.iter().copied().fold(f64::INFINITY, f64::min),
        drifts.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ];
    assert!(want[0] < want[1], "one value has no range to tell apart");
    assert_eq!(s.measured_raw(field), Some(want), "the raw range");
    assert_eq!(s.measured_raw("r"), None, "a vector has none");
}

#[test]
fn a_raw_range_is_the_values_own() {
    check_raw("dE_max");
}

negative_control!(
    a_raw_range_is_the_values_own,
    "another field's range",
    expected = "the raw range",
    check_raw("t_end_step")
);

#[test]
fn a_ramps_range_is_of_the_field_wired_in() {
    check_wired(0);
}

negative_control!(
    a_ramps_range_is_of_the_field_wired_in,
    "a vector, which has no range",
    expected = "the field the range is of",
    check_wired(1)
);

/// Every shipped preset and every node the library shows as a graph, by name.
fn shipped() -> Vec<(String, StainGraph)> {
    let presets = preset::library().expect("the presets");
    let nodes = engine::contract::stain::assembled::library().expect("the library");
    presets
        .into_iter()
        .map(|p| (p.name, p.graph))
        .chain(nodes.into_iter().filter_map(|e| Some((e.id, e.graph?))))
        .chain(
            render::structural::VIEWS
                .map(|v| (v.to_owned(), engine::structural::view(v).expect("a view"))),
        )
        .collect()
}

/// Every wire of every shipped preset with a node of `kind` holding `occupant` put on it: the shader's text stays.
fn check_reroute(kind: NodeKind, occupant: &Occupant) {
    for (name, graph) in shipped() {
        let text = |g: &StainGraph| {
            let stain = g.lower().unwrap_or_else(|e| panic!("{}: {e}", name));
            render::assemble::assemble(&stain, render::assemble::Tier::FULL)
                .unwrap_or_else(|e| panic!("{}: {e}", name))
                .source
        };
        let plain = text(&graph);
        assert!(!graph.wires().is_empty(), "{name} has no wire to test");
        for w in graph.wires() {
            let mut g = graph.clone();
            let r = g.add(kind, occupant.clone()).expect("a node");
            g.connect(w.from, r, 0).expect("into it");
            g.connect(r, w.to, w.port as usize).expect("out of it");
            assert!(
                text(&g) == plain,
                "{}: a node on {w:?} changed the shader's text",
                name
            );
        }
    }
}

#[test]
fn a_reroute_leaves_the_shader_as_it_was() {
    check_reroute(NodeKind::Reroute, &Occupant::None);
}

negative_control!(
    a_reroute_leaves_the_shader_as_it_was,
    "a lightness range put on the wire",
    expected = "changed the shader's text",
    check_reroute(NodeKind::Map, &named("palette"))
);
