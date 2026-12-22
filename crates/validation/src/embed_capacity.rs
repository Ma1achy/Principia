//! What an image holds of a view's record, tier by tier (`principia_dd_image_embedding.md` §7): the views measured and
//! the table of tiles.
//!
//! The record is the app's own ([`View::tiered`]). Two sim keys: the start view's ([`plain_sim`]), and one with a
//! tilted curved chart by value, a non-default link with its parameter moved, a lock and full-mantissa bases
//! ([`tilted_sim`]), which deflate has the least to say about. Two stains: the app's default, and
//! [`tier2_typical_stain`]. A custom source is a shipped file of ordinary size, held as a custom node.

use std::fmt::Write as _;

use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState};
use engine::contract::sim_config::{
    Chart, ChartId, ChartTilt, Collision, Escape, EscapeRule, Horizon, Integrator, KernelVariant,
    Links, Lock, Mapping, Plane, Quality, Slice, SliceFrame, TiltMap, Window, Z_Q3,
};
use engine::contract::stain::preset;
use engine::contract::tiers::View;
// render's tests read the engine's table and state through here: render does not depend on engine.
pub use engine::contract::canonical;
pub use engine::contract::sim_config::SimConfig;
pub use engine::contract::tiers::{Row, Table, TIERS};
use engine::embed_payload::{build_for, march_identity};
use engine::stain::{NodeId, NodeKind, Occupant, StainGraph};
use kernel::generated::links::{PeriodicBeta, Select, SigmoidQ, SoftmaxTanh, TanhAlpha};
use render::embed::record::{placed_records, record_len};
use render::embed::tiers::{compress, Tier, Tiered};
use render::lines::model::{ContourSet, Levels, LineRef, Lines, ReadAt, SCREEN_CONTOUR};
use render::presets::file::Section;

/// The sides §7's table gives.
pub const SIDES: [u32; 5] = [64, 128, 256, 512, 1024];

/// The custom source the last tier carries.
pub const SHADER: &str = include_str!("../../render/shaders/wgsl/frag/map/value_ramp.wgsl");

type TanhAlphaLinks =
    Select<SoftmaxTanh, TanhAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

/// The start view's sim key: the latent chart on two axes, unlocked, every link the default.
pub fn plain_sim() -> SimConfig {
    let axis = |k: usize| -> [f64; 8] { std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 }) };
    SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            id: ChartId::Latent,
            mapping: Default::default(),
            lz_star: None,
        },
        plane: Plane {
            z0: [
                0.180,
                0.317_576_937_557_013_44,
                0.0,
                -0.227,
                0.0,
                0.312,
                0.333,
                0.333,
            ],
            q1: axis(0),
            q2: axis(1),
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
        horizon: Horizon::at(50.0),
        collision: Collision::default(),
        escape: Default::default(),
        quality: Quality::default(),
    }
}

/// A sim key with every group off its default and full-mantissa numbers wherever a view would have them.
pub fn tilted_sim() -> Result<SimConfig, String> {
    let spread = |k: u32| -> [f64; 8] {
        std::array::from_fn(|i| libm::sin(f64::from(k) + 1.7 * i as f64) * 0.8)
    };
    let mut links = Links::of::<TanhAlphaLinks>()?;
    links.mass.params.insert("mu_max".to_owned(), 4.0);
    Ok(SimConfig {
        chart: Chart {
            id: ChartId::InvariantLe {
                z_cfg: [libm::sin(0.3), libm::cos(0.7)],
                z_mass: [libm::sin(1.1), libm::cos(1.9)],
                k_max: 2.5,
                gamma_k: 1.5,
                tilt: Some(ChartTilt {
                    tau1: 30.0,
                    tau2: 20.0,
                    map: TiltMap::Lean,
                    x: 4,
                    y: 6,
                    pivot: [libm::sin(0.4), libm::sin(0.6)],
                }),
            },
            window: Window {
                centre: [libm::sin(0.35), libm::sin(0.65)],
                half: [0.125, 0.25],
            },
            mapping: [Mapping::Linear, Mapping::Warped],
            lz_star: None,
        },
        plane: Plane {
            z0: spread(0),
            q1: spread(1),
            q2: spread(2),
        },
        slice: Slice {
            frame: SliceFrame {
                normal: 7,
                tilt_x: 4,
                tilt_y: 6,
                tilt_map: TiltMap::Lean,
                tau1: 30.0,
                tau2: 20.0,
            },
        },
        lock: Lock {
            locked: true,
            z_locked: spread(3),
        },
        links,
        integrator: Integrator::default(),
        kernel_variant: KernelVariant::Physics,
        fast_math: Default::default(),
        horizon: Horizon::at(37.5),
        collision: Collision::default(),
        escape: Escape {
            rule: EscapeRule::Chazy,
            params: Default::default(),
            stop_on_escape: true,
        },
        quality: Quality {
            spread_copy: true,
            ftle: true,
            ..Quality::default()
        },
    })
}

/// `graph` drawn with nothing else changed.
fn drawn(graph: StainGraph) -> RenderState {
    RenderState {
        stain_graph: graph,
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 50.0 },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    }
}

/// The app's default stain.
pub fn default_stain() -> Result<RenderState, String> {
    engine::presets::outcome()
        .map(drawn)
        .map_err(|e| e.to_string())
}

/// A stain as a user leaves one: a built-in colour mode other than the default, every parameter off its default, the
/// ramp's window fixed, two overlays on. Its line system is [`typical_lines`].
pub fn tier2_typical_stain() -> Result<RenderState, String> {
    let mut graph =
        preset::graph(Section::Production, "outcome_ftle").map_err(|e| e.to_string())?;
    let ids: Vec<NodeId> = graph.nodes().map(|n| n.id).collect();
    for id in ids {
        for u in graph.uniforms(id).map_err(|e| e.to_string())? {
            let value = off_default(&u)
                .ok_or_else(|| format!("node {}'s `{}` has no other value", id.0, u.name))?;
            graph
                .set_param(id, &u.name, value)
                .map_err(|e| e.to_string())?;
        }
    }
    let mut render = drawn(graph);
    render.overlays.grid = true;
    render.overlays.class_edges = true;
    render.playhead.t = 12.375;
    Ok(render)
}

/// A value of `u` that is not its default: the ends fixed by value and the window `[0.125, 3.5]` for a ramp.
fn off_default(u: &engine::stain::Uniform) -> Option<Vec<f64>> {
    if u.name == "range" {
        return Some(vec![0.125, 3.5]);
    }
    let at = u.default.clone();
    let shifted = |d: f64| at.iter().map(|x| x + d).collect::<Vec<f64>>();
    [-1.0, 1.0, 0.37, -0.37, 0.05, -0.05]
        .into_iter()
        .map(shifted)
        .find(|v| *v != at && u.admits(v))
}

/// The line system of a typical view: the style library with its Grid preset, and one contour set of three levels.
pub fn typical_lines() -> Lines {
    Lines {
        contours: vec![ContourSet {
            name: "Energy".to_owned(),
            visible: true,
            expr: "E".to_owned(),
            read_at: ReadAt::StartingState,
            levels: Levels::List(vec![-0.75, -0.5, -0.25]),
            log_spacing: false,
            follow_view: false,
            line: LineRef::named(SCREEN_CONTOUR),
        }],
        ..Lines::default()
    }
}

/// `render` with one custom node beside its graph.
pub fn with_source(mut render: RenderState) -> Result<RenderState, String> {
    render
        .stain_graph
        .add(NodeKind::Map, Occupant::Custom(SHADER.to_owned()))
        .map_err(|e| e.to_string())?;
    Ok(render)
}

/// The app's record of `sim` and `render`.
pub fn record(sim: &SimConfig, render: &RenderState) -> Result<Tiered, String> {
    record_by(&TIERS, sim, render)
}

/// [`record`], cut to its tiers by `table`.
pub fn record_by(table: &Table, sim: &SimConfig, render: &RenderState) -> Result<Tiered, String> {
    View {
        build: &build_for(&sim.links)?,
        march: &march_identity(),
        sim,
        warning: None,
        render,
        f3_fill: "extend",
    }
    .tiered_by(table)
}

/// One row of the table: a record's sizes and the RGB tiles each side holds of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Measured {
    /// The JSON's bytes.
    pub json: usize,
    /// The record's bytes: the header, the compressed JSON and its CRC.
    pub record: usize,
    /// The tiles at each of [`SIDES`].
    pub tiles: [u16; 5],
}

/// Measures the record holding `json`.
pub fn measure(json: &[u8]) -> Measured {
    let payload = compress(json).len();
    Measured {
        json: json.len(),
        record: record_len(payload),
        tiles: SIDES.map(|side| placed_records(side, side, payload)),
    }
}

/// `json`, a record's object, with the typical line system as a member of its own.
///
/// The line system is the window's and not yet `RenderState`'s, so no record holds it: this is the size of one that
/// will.
pub fn with_lines(json: &[u8]) -> Result<Vec<u8>, String> {
    let mut value: serde_json::Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    value["render"]["lines"] =
        serde_json::from_str(&typical_lines().to_json()).map_err(|e| e.to_string())?;
    serde_json::to_vec(&value).map_err(|e| e.to_string())
}

/// §7's rows: each view's name and measure.
pub fn table() -> Result<Vec<(String, Measured)>, String> {
    let mut rows = Vec::new();
    let stains = [
        ("default stain", default_stain()?),
        ("typical stain", tier2_typical_stain()?),
    ];
    for (view, sim) in [("start view", plain_sim()), ("tilted view", tilted_sim()?)] {
        for (at, (stain, render)) in stains.iter().enumerate() {
            let tiers = record(&sim, &with_source(render.clone())?)?;
            // Without the custom node, whose place in the graph is colour.
            let plain = record(&sim, render)?;
            if at == 0 {
                rows.push((format!("{view}: tier 1"), measure(&plain.physics)));
            }
            rows.push((
                format!("{view}: tiers 1, 2a, {stain}"),
                measure(&plain.colour),
            ));
            rows.push((format!("{view}: tiers 1, 2, {stain}"), measure(&plain.view)));
            if at == 1 {
                rows.push((
                    format!("{view}: tiers 1, 2, {stain}, line system"),
                    measure(&with_lines(&plain.view)?),
                ));
            }
            let whole = tiers
                .upto(Tier::Source)
                .ok_or("a custom node gives no source tier")?;
            rows.push((format!("{view}: all tiers, {stain}"), measure(whole)));
        }
    }
    Ok(rows)
}

/// [`table`] as Markdown.
pub fn markdown(rows: &[(String, Measured)]) -> String {
    let mut out = String::from("| record | JSON | record bytes |");
    for side in SIDES {
        let _ = write!(out, " {side}² |");
    }
    out.push_str("\n|---|---|---|---|---|---|---|---|\n");
    for (name, m) in rows {
        let _ = write!(out, "| {name} | {} | {} |", m.json, m.record);
        for t in m.tiles {
            let _ = write!(out, " {t} |");
        }
        out.push('\n');
    }
    out
}
