//! The tier table (`engine::contract::tiers`; `principia_dd_image_embedding.md` §6, "Tiers").
//!
//! Pass criteria, fixed before any run:
//! - `tier_table_covers_every_leaf`: in a populated state's JSON every leaf lies under exactly one of the table's
//!   fields, and every field of the table is there; every field of `SimConfig` is physics.
//! - `tier_table_writes_the_record`: the record's physics holds `sim` whole, equal to the canonical text's, and no
//!   `render`; each member of `render` first appears at its table's tier; a table with one field moved writes a record
//!   with that field moved.
//! - `tier_table_restore`: a record read back at each number of tiers is the state it was written from where it holds
//!   it, and the default, said, where it does not; a node whose text this build lacks or has changed is said.
//! - `tier_table_march_identity`: the march's identity is the same on every call, another for each constant changed
//!   (the substep law, a threshold, each step-control value at either width), and the same under another horizon, `Δ_sync`,
//!   `r_coll` or stop option, which the sim key holds.

use engine::contract::canonical;
use engine::contract::render_state::{Occupant, RenderState};
use engine::contract::sim_config::SimConfig;
use engine::contract::sim_uniforms::SimUniforms;
#[cfg(feature = "controls")]
use engine::contract::tiers::Row;
use engine::contract::tiers::{leaves, restore, state_upto, Table, View, TIERS};
use engine::embed_payload::{build_for, march_fingerprint, march_identity, step_control};
use kernel::regularisation::heggie::HgParams;
use kernel::regularisation::pairs::HeggieTime;
use render::embed::tiers::Tier;
use serde_json::Value;
use validation::embed_capacity::{default_stain, tier2_typical_stain, tilted_sim, with_source};
use validation::negative_control;

/// A state with every group filled: a tilted view, a stain off its defaults with a custom node, a time axis and a
/// hover.
fn state() -> (SimConfig, RenderState) {
    let mut render = with_source(tier2_typical_stain().expect("the stain")).expect("a node");
    render.hover.at = Some([0.25, -0.5]);
    render.time_axis = Some(engine::contract::render_state::TimeAxisSpec {
        time_vertical: true,
        ic_axis: "z0".to_owned(),
        t_lo: 0.0,
        t_hi: 25.0,
        log: false,
        rows: 64,
    });
    (tilted_sim().expect("the view"), render)
}

fn value<T: serde::Serialize>(of: &T) -> Value {
    serde_json::from_str(&canonical::to_string(of).expect("canonical")).expect("JSON")
}

// --- tier_table_covers_every_leaf ----------------------------------------------------------------------------------

/// Every leaf of `v`: its path under `at`, an array's elements not told apart.
fn json_leaves(at: &str, v: &Value, out: &mut std::collections::BTreeSet<String>) {
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (k, v) in m {
                json_leaves(&format!("{at}.{k}"), v, out);
            }
        }
        Value::Array(a) if a.iter().any(Value::is_object) => {
            a.iter().for_each(|v| json_leaves(at, v, out));
        }
        _ => {
            out.insert(at.to_owned());
        }
    }
}

fn check_covers(table: &Table) {
    let (sim, render) = state();
    for (root, v, rows) in [
        ("sim", value(&sim), table.sim),
        ("render", value(&render), table.render),
    ] {
        let mut found = Default::default();
        json_leaves(root, &v, &mut found);
        let fields = leaves(root, rows);
        let under = |leaf: &str, field: &str| {
            leaf.strip_prefix(field)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        for leaf in &found {
            // A cut's part lies under its field: the field's row is the outer one.
            let outer: Vec<&str> = fields
                .iter()
                .map(|(f, _)| f.as_str())
                .filter(|f| under(leaf, f))
                .filter(|f| !fields.iter().any(|(g, _)| g != f && under(f, g)))
                .collect();
            assert_eq!(
                outer.len(),
                1,
                "`{leaf}` lies under {outer:?}, not one field"
            );
        }
        for (field, _) in &fields {
            assert!(
                found.iter().any(|leaf| under(leaf, field)),
                "`{field}` has a tier and is not in the state"
            );
        }
    }
    for (field, tier) in leaves("sim", table.sim) {
        assert_eq!(tier, Tier::Physics, "`{field}` is not physics");
    }
}

#[test]
fn tier_table_covers_every_leaf() {
    check_covers(&TIERS);
}

/// `rows` with the field named `name` replaced by `with`, or dropped.
#[cfg(feature = "controls")]
fn replaced(rows: &[Row], name: &str, with: Option<Row>) -> &'static [Row] {
    let named = |r: &Row| match r {
        Row::Leaf(n, _) | Row::Group(n, _) | Row::Cut { name: n, .. } => *n == name,
    };
    assert!(rows.iter().any(named), "no `{name}` to replace");
    let out: Vec<Row> = rows
        .iter()
        .filter_map(|r| if named(r) { with } else { Some(*r) })
        .collect();
    Box::leak(out.into_boxed_slice())
}

negative_control!(
    tier_table_covers_every_leaf,
    "a table without the horizon's row must fail",
    expected = "not one field",
    check_covers(&Table {
        sim: replaced(TIERS.sim, "horizon", None),
        ..TIERS
    })
);

// --- tier_table_writes_the_record ----------------------------------------------------------------------------------

/// The record's tiers as the writer cuts them by `table`.
fn record(table: &Table, sim: &SimConfig, render: &RenderState) -> [Value; 4] {
    let tiered = View {
        build: &build_for(&sim.links).expect("the build"),
        march: &march_identity(),
        sim,
        warning: None,
        render,
        f3_fill: "fit",
    }
    .tiered_by(table)
    .expect("a record");
    Tier::ALL.map(|t| serde_json::from_slice(tiered.upto(t).expect("every tier")).expect("JSON"))
}

fn check_written(table: &Table) {
    let (sim, render) = state();
    let [physics, colour, view, source] = record(table, &sim, &render);
    assert_eq!(
        physics["sim"],
        value(&sim),
        "the physics does not hold the sim key whole"
    );
    let names = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&physics), ["build", "march", "sim", "warning"]);
    assert_eq!(
        names(&colour["render"]),
        ["palette", "stain_graph", "time_axis"]
    );
    assert_eq!(names(&view["render"]), names(&value(&render)));
    assert!(colour.get("f3_fill").is_none() && view.get("f3_fill").is_some());
    let sources = |v: &Value| v["render"].to_string().matches("\"source\":").count();
    // The custom node is the only one no build ships.
    assert_eq!([&colour, &view, &source].map(sources), [0, 0, 1]);
}

#[test]
fn tier_table_writes_the_record() {
    check_written(&TIERS);
}

negative_control!(
    tier_table_writes_the_record,
    "a table that gives the escape rule a later tier must write a physics without it",
    expected = "does not hold the sim key whole",
    check_written(&Table {
        sim: replaced(TIERS.sim, "escape", Some(Row::Leaf("escape", Tier::Source))),
        ..TIERS
    })
);

// --- tier_table_restore --------------------------------------------------------------------------------------------

/// `render` cut to the tiers up to `held`, `edit` made to it, read back against the default stain.
fn read_back(
    render: &RenderState,
    held: Tier,
    edit: impl FnOnce(&mut Value),
) -> (RenderState, Vec<String>) {
    let sim = tilted_sim().expect("the view");
    let [_, cut] = state_upto(&TIERS, &sim, render, held).expect("the state is JSON");
    let mut cut = cut.unwrap_or_default();
    edit(&mut cut);
    let default = default_stain().expect("the stain");
    restore(Some(cut), held, &default).expect("the record reads")
}

/// `got` is `want`, with a line for each of `notes` and no other.
fn check_restored(got: (RenderState, Vec<String>), want: &RenderState, notes: &[&str]) {
    let (state, said) = got;
    assert_eq!(value(&state), value(want), "not the state expected");
    assert_eq!(
        said.len(),
        notes.len(),
        "what is said: {said:?}, not {notes:?}"
    );
    for (said, note) in said.iter().zip(notes) {
        assert!(said.contains(note), "{said:?} does not say {note:?}");
    }
}

/// The first shipped node's shader in a cut `render`.
fn shader(v: &mut Value) -> &mut Value {
    v["stain_graph"]["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find_map(|n| {
            n.pointer_mut("/occupant/shader")
                .filter(|s| s["id"].is_string())
        })
        .expect("a shipped node")
}

#[test]
fn tier_table_restore() {
    let default = default_stain().unwrap();
    let (_, custom) = state();
    let mut plain = tier2_typical_stain().unwrap();
    plain.time_axis = custom.time_axis.clone();
    let same = |_: &mut Value| {};

    check_restored(read_back(&custom, Tier::Source, same), &custom, &[]);
    check_restored(read_back(&plain, Tier::View, same), &plain, &[]);
    let coloured = RenderState {
        stain_graph: plain.stain_graph.clone(),
        time_axis: plain.time_axis.clone(),
        ..default.clone()
    };
    check_restored(
        read_back(&plain, Tier::Colour, same),
        &coloured,
        &["view not embedded"],
    );
    check_restored(
        read_back(&plain, Tier::Physics, same),
        &default,
        &["colour, time axis and view not embedded"],
    );

    // Without its text the custom node stays in the graph, its slot empty.
    let (got, said) = read_back(&custom, Tier::View, same);
    let last = custom.stain_graph.nodes().last().unwrap().id;
    let node = got.stain_graph.nodes().find(|n| n.id == last).unwrap();
    assert_eq!(node.occupant, Occupant::None, "the node with no text");
    assert!(
        said.len() == 1 && said[0].contains("custom source not embedded"),
        "{said:?}"
    );

    // A shipped file changed after the picture: this build's text, and it is said.
    check_restored(
        read_back(&plain, Tier::View, |v| shader(v)["hash"] = "0".into()),
        &plain,
        &["this build's text"],
    );
    // One this build does not have.
    let (_, said) = read_back(&plain, Tier::View, |v| {
        shader(v)["id"] = "from_a_later_build".into();
    });
    assert!(said[0].contains("from_a_later_build"), "{said:?}");
}

negative_control!(
    tier_table_restore,
    "a changed shipped file checked as if it were the same must fail",
    expected = "what is said",
    {
        let plain = tier2_typical_stain().unwrap();
        check_restored(
            read_back(&plain, Tier::View, |v| shader(v)["hash"] = "0".into()),
            &plain,
            &[],
        )
    }
);

// --- tier_table_march_identity -------------------------------------------------------------------------------------

/// The identity under `uniforms`, its step control edited at f64 and at f32.
fn march_of(
    uniforms: &SimUniforms,
    at_f64: impl FnOnce(&mut HgParams<f64>),
    at_f32: impl FnOnce(&mut HgParams<f32>),
) -> String {
    let (mut wide, mut narrow) = (step_control(), step_control());
    at_f64(&mut wide);
    at_f32(&mut narrow);
    march_fingerprint(uniforms, &wide, &narrow)
}

fn check_march(changed: &str) {
    assert_ne!(
        changed,
        march_identity(),
        "a constant changed and the march's identity did not"
    );
}

#[test]
fn tier_table_march_identity() {
    assert_eq!(march_identity(), march_identity());
    let base = SimUniforms::default();
    assert_eq!(march_of(&base, |_| {}, |_| {}), march_identity());

    for (r_sub, gamma_sub, n_max) in [
        (base.r_sub * 2.0, base.gamma_sub, base.n_max),
        (base.r_sub, base.gamma_sub * 2.0, base.n_max),
        (base.r_sub, base.gamma_sub, base.n_max / 2),
    ] {
        let law = base.with_substep_law(r_sub, gamma_sub, n_max);
        check_march(&march_of(&law.expect("a substep law"), |_| {}, |_| {}));
    }
    let tau = SimUniforms {
        tau: base.tau * 2.0,
        ..base
    };
    check_march(&march_of(&tau, |_| {}, |_| {}));

    let edits: [fn(&mut HgParams<f64>); 10] = [
        |p| p.eta *= 2.0,
        |p| p.delta_ref *= 2.0,
        |p| p.tiny *= 2.0,
        |p| p.predictive_f *= 2.0,
        |p| p.step_budget_rate *= 2.0,
        |p| p.n_min += 1,
        |p| p.clamp = !p.clamp,
        |p| p.secant_tries += 1,
        |p| p.bisect_tries += 1,
        |p| p.time = HeggieTime::Eq20,
    ];
    for edit in edits {
        check_march(&march_of(&base, edit, |_| {}));
    }
    check_march(&march_of(&base, |_| {}, |p| p.tiny *= 2.0));

    // What the sim key holds is no part of it.
    let held = SimUniforms {
        delta_sync: base.delta_sync * 2.0,
        r_coll: base.r_coll * 2.0,
        stop_on_escape: !base.stop_on_escape,
        ..base.with_horizon(100.0)
    };
    assert_ne!(held.dt_macro, base.dt_macro);
    assert_eq!(
        march_of(&held, |p| p.delta_sync *= 2.0, |_| {}),
        march_identity(),
        "a value the sim key holds changed the march's identity"
    );
}

negative_control!(
    tier_table_march_identity,
    "the same constants must fail the check for a change",
    expected = "the march's identity did not",
    check_march(&march_of(&SimUniforms::default(), |_| {}, |_| {}))
);
