//! The tier of every field of [`SimConfig`] and [`RenderState`], and the image record cut to its tiers
//! (`principia_dd_image_embedding.md` §6, "Tiers").
//!
//! [`TIERS`] is one table, read by the writer ([`state_upto`]) and the tests. It is exhaustive at compile time: the macro
//! that writes it also builds each struct from its rows with no `..`, so a field added to one of them without a tier here
//! stops the build with the field named (E0063), and a field listed twice does too (E0062). A field whose type hides its own
//! fields, an enum or a map, has one tier for all of it.
//!
//! **The stain graph** is colour, but for its nodes' source text. A node this build ships travels as its id and its
//! text's hash, never the text, in every tier: an old copy would override a fixed file. A custom node's text, and one
//! held by value because its file differs, is the custom source. [`restore`] puts each shipped text back, and says of
//! every node it could not give the text the picture was drawn with.

use render::embed::payload::Build;
use render::embed::tiers::{Tier, Tiered};
use serde_json::{Map, Value};

use crate::contract::canonical;
use crate::contract::render_state::{
    Hover, NodeKind, Occupant, Overlays, Palette, Playhead, RenderState, StainGraph, TimeAxisSpec,
};
use crate::contract::sim_config::{
    Chart, Collision, Escape, Horizon, Integrator, LinkChoice, Links, Lock, Plane, Quality,
    SimConfig, Slice, SliceFrame, Window,
};
use crate::contract::stain::saved;

/// One field's place in the table, by its serialised name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The field, whole, at one tier.
    Leaf(&'static str, Tier),
    /// A struct's fields, each at its own.
    Group(&'static str, &'static [Row]),
    /// A field at one tier but for the part at a path below it (through arrays, each element's), at another.
    Cut {
        /// The field.
        name: &'static str,
        /// Its tier.
        tier: Tier,
        /// The path to the part.
        part: &'static [&'static str],
        /// The part's tier.
        part_tier: Tier,
    },
}

/// The two structs' rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    /// [`SimConfig`]'s: what is integrated and how, so all of it is physics.
    pub sim: &'static [Row],
    /// [`RenderState`]'s.
    pub render: &'static [Row],
}

/// A struct's rows, and the struct expression that holds them to its fields. A row is `Tier`; `(Struct { … })`, that
/// struct's own rows; `(Struct {} Tier)`, a struct with no field yet; `[ROWS]`, rows checked on their own, for a field
/// the expression cannot see into (an `Option`); or `[Tier, a.b => Tier]`, a field with a part cut out.
///
/// Don't destructure the struct instead: of a pattern written by a macro the compiler does not name the field left out.
macro_rules! rows {
    ($ty:ident { $($field:ident: $row:tt),+ $(,)? }) => {{
        const _: fn() -> $ty = || built!($ty { $($field: $row,)+ });
        &[$(row!($field $row)),+]
    }};
}

macro_rules! row {
    ($field:ident ($ty:ident {} $tier:ident)) => {
        Row::Leaf(stringify!($field), Tier::$tier)
    };
    ($field:ident ($ty:ident { $($inner:ident: $row:tt),+ $(,)? })) => {
        Row::Group(stringify!($field), &[$(row!($inner $row)),+])
    };
    ($field:ident [$rows:ident]) => {
        Row::Group(stringify!($field), $rows)
    };
    ($field:ident [$tier:ident, $($part:ident).+ => $part_tier:ident]) => {
        Row::Cut {
            name: stringify!($field),
            tier: Tier::$tier,
            part: &[$(stringify!($part)),+],
            part_tier: Tier::$part_tier,
        }
    };
    ($field:ident $tier:ident) => {
        Row::Leaf(stringify!($field), Tier::$tier)
    };
}

/// The struct with every field the rows name, each never evaluated.
macro_rules! built {
    ($ty:ident { $($field:ident: $row:tt),+ $(,)? }) => {
        $ty { $($field: built!(@ $row)),+ }
    };
    (@ ($ty:ident {} $tier:ident)) => {
        $ty {}
    };
    (@ ($ty:ident { $($inner:tt)+ })) => {
        built!($ty { $($inner)+ })
    };
    (@ $row:tt) => {
        never()
    };
}

/// A value of any type, for an expression that is checked and never run.
fn never<T>() -> T {
    unreachable!("the table's struct expressions are only compiled")
}

const TIME_AXIS: &[Row] = rows!(TimeAxisSpec {
    time_vertical: Colour,
    ic_axis: Colour,
    t_lo: Colour,
    t_hi: Colour,
    log: Colour,
    rows: Colour,
});

/// Every field's tier.
///
/// The plan is unclear here; chose colour for the time axis, because without it the picture is another chart's, and view
/// for the debug view, which is drawn over the stain as an overlay is.
pub const TIERS: Table = Table {
    sim: rows!(SimConfig {
        chart: (Chart {
            id: Physics,
            window: (Window {
                centre: Physics,
                half: Physics,
            }),
            mapping: Physics,
            lz_star: Physics,
        }),
        plane: (Plane {
            z0: Physics,
            q1: Physics,
            q2: Physics,
        }),
        slice: (Slice {
            frame: (SliceFrame {
                normal: Physics,
                tilt_x: Physics,
                tilt_y: Physics,
                tilt_map: Physics,
                tau1: Physics,
                tau2: Physics,
            }),
        }),
        lock: (Lock {
            locked: Physics,
            z_locked: Physics,
        }),
        links: (Links {
            mass: (LinkChoice {
                id: Physics,
                params: Physics,
            }),
            alpha: (LinkChoice {
                id: Physics,
                params: Physics,
            }),
            beta: (LinkChoice {
                id: Physics,
                params: Physics,
            }),
            momenta: (LinkChoice {
                id: Physics,
                params: Physics,
            }),
        }),
        integrator: (Integrator {
            regularisation: Physics,
            stepper: Physics,
        }),
        kernel_variant: Physics,
        fast_math: Physics,
        horizon: (Horizon {
            t: Physics,
            delta_sync: Physics,
        }),
        collision: (Collision { r_coll: Physics }),
        escape: (Escape {
            rule: Physics,
            params: Physics,
            stop_on_escape: Physics,
        }),
        quality: (Quality {
            tau: Physics,
            spread_copy: Physics,
            ftle: Physics,
            checkerboard: Physics,
        }),
    }),
    render: rows!(RenderState {
        stain_graph: [Colour, nodes.occupant.shader.source => Source],
        overlays: (Overlays {
            quad_lines: View,
            texel_grid: View,
            quad_labels: View,
            queue_ranks: View,
            cancelled_quads: View,
            cache_state: View,
            depth_colouring: View,
            priority_heatmap: View,
            unresolved: View,
            split_merge_activity: View,
            substep_density: View,
            substep_cap_hits: View,
            nan_invalid_pixels: View,
            energy_drift: View,
            forbidden_region: View,
            grid: View,
            burrau_lattice: View,
            clamped_saturated: View,
            chart_outline: View,
            class_edges: View,
            t_end_contours: View,
        }),
        palette: (Palette {} Colour),
        playhead: (Playhead { t: View, }),
        hover: (Hover { at: View, }),
        debug_view: View,
        time_axis: [TIME_AXIS],
    }),
};

/// Every leaf of `rows`: its path under `root`, dot-separated, and its tier. A cut field gives two, itself and its part.
pub fn leaves(root: &str, rows: &[Row]) -> Vec<(String, Tier)> {
    let mut out = Vec::new();
    for row in rows {
        match *row {
            Row::Leaf(name, tier) => out.push((format!("{root}.{name}"), tier)),
            Row::Group(name, inner) => out.extend(leaves(&format!("{root}.{name}"), inner)),
            Row::Cut {
                name,
                tier,
                part,
                part_tier,
            } => {
                out.push((format!("{root}.{name}"), tier));
                out.push((format!("{root}.{name}.{}", part.join(".")), part_tier));
            }
        }
    }
    out
}

/// `value`'s fields at tiers up to `upto` by `rows`; `None` where none is. A field `rows` does not list is an error.
fn keep(rows: &[Row], value: &Value, upto: Tier) -> Result<Option<Value>, String> {
    let Value::Object(members) = value else {
        // An absent `Option` group, written `null`: no field to keep.
        return Ok(None);
    };
    let mut out = Map::new();
    for (name, v) in members {
        let row = rows
            .iter()
            .find(|r| match r {
                Row::Leaf(n, _) | Row::Group(n, _) | Row::Cut { name: n, .. } => n == name,
            })
            .ok_or_else(|| format!("`{name}` has no tier"))?;
        let kept = match *row {
            Row::Leaf(_, tier) => (tier <= upto).then(|| v.clone()),
            Row::Group(_, inner) => {
                keep(inner, v, upto).map_err(|e| format!("in `{name}`: {e}"))?
            }
            Row::Cut {
                tier,
                part,
                part_tier,
                ..
            } => (tier <= upto).then(|| {
                let mut v = v.clone();
                if part_tier > upto {
                    remove(&mut v, part);
                }
                v
            }),
        };
        if let Some(kept) = kept {
            out.insert(name.clone(), kept);
        }
    }
    Ok((!out.is_empty()).then_some(Value::Object(out)))
}

/// Removes the member at `path` below `value`, in each element where the path passes an array.
fn remove(value: &mut Value, path: &[&str]) {
    match (value, path) {
        (Value::Array(items), _) => items.iter_mut().for_each(|v| remove(v, path)),
        (Value::Object(members), [last]) => {
            members.remove(*last);
        }
        (Value::Object(members), [first, rest @ ..]) => {
            if let Some(v) = members.get_mut(*first) {
                remove(v, rest);
            }
        }
        _ => {}
    }
}

/// Whether `occupant`'s text is the custom source: a node no build ships, or one held by value.
fn is_custom(occupant: &Occupant) -> bool {
    matches!(occupant, Occupant::Custom(_) | Occupant::Pinned(_))
}

/// Whether `graph` holds custom source, so a record of it has a source tier.
pub fn has_source(graph: &StainGraph) -> bool {
    graph.nodes().any(|n| is_custom(&n.occupant))
}

/// `value` as JSON whose text is its canonical one.
fn json<T: serde::Serialize + ?Sized>(value: &T) -> Result<Value, String> {
    // Through the canonical text, which writes a u64 as a string: `to_value` would give a number.
    let text = canonical::to_string(value).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// `sim` and `render` cut to the tiers up to `upto` by `table`; each `None` where nothing of it is kept.
pub fn state_upto(
    table: &Table,
    sim: &SimConfig,
    render: &RenderState,
    upto: Tier,
) -> Result<[Option<Value>; 2], String> {
    let mut kept = [
        keep(table.sim, &json(sim)?, upto).map_err(|e| format!("sim: {e}"))?,
        keep(table.render, &json(render)?, upto).map_err(|e| format!("render: {e}"))?,
    ];
    let nodes = kept[1]
        .as_mut()
        .and_then(|r| r.pointer_mut("/stain_graph/nodes"))
        .and_then(Value::as_array_mut);
    // The nodes are written in id order, the order the graph gives them.
    for (node, text) in render.stain_graph.nodes().zip(nodes.into_iter().flatten()) {
        if !is_custom(&node.occupant) {
            remove(text, &["occupant", "shader", "source"]);
        }
    }
    Ok(kept)
}

/// A view as an image's record carries it.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// The writer's build, with the record's format and each link's entry hash.
    pub build: &'a Build,
    /// The writer's march constants ([`crate::embed_payload::march_identity`]).
    pub march: &'a str,
    /// The sim key.
    pub sim: &'a SimConfig,
    /// The occupant's warning, `None` where its pair was measured to work.
    pub warning: Option<&'a str>,
    /// The render key.
    pub render: &'a RenderState,
    /// F3's fill mode, as the view's sidecar names it.
    pub f3_fill: &'a str,
}

impl View<'_> {
    /// The record at each number of tiers: one canonical JSON object. Physics is `build`, `march`, `sim` and `warning`;
    /// colour adds `render` with the stain, view the rest of `render` and `f3_fill`; the custom source is in the stain's
    /// nodes.
    pub fn tiered(&self) -> Result<Tiered, String> {
        self.tiered_by(&TIERS)
    }

    /// [`View::tiered`] by `table`: the seam a test breaks the table through.
    pub fn tiered_by(&self, table: &Table) -> Result<Tiered, String> {
        let upto = |tier: Tier| -> Result<Vec<u8>, String> {
            let [sim, render] = state_upto(table, self.sim, self.render, tier)?;
            let mut out = Map::new();
            out.insert("build".to_owned(), json(self.build)?);
            out.insert("march".to_owned(), json(self.march)?);
            out.insert("warning".to_owned(), json(&self.warning)?);
            if tier >= Tier::View {
                out.insert("f3_fill".to_owned(), json(self.f3_fill)?);
            }
            out.extend(sim.map(|v| ("sim".to_owned(), v)));
            out.extend(render.map(|v| ("render".to_owned(), v)));
            let text = canonical::json_to_string(&Value::Object(out)).map_err(|e| e.to_string())?;
            Ok(text.into_bytes())
        };
        Ok(Tiered {
            physics: upto(Tier::Physics)?,
            colour: upto(Tier::Colour)?,
            view: upto(Tier::View)?,
            source: has_source(&self.render.stain_graph)
                .then(|| upto(Tier::Source))
                .transpose()?,
        })
    }
}

/// A record's `render`, read back, with a line for each part that is not what the picture was drawn with, to be shown.
///
/// The fields at tiers past `held`, the last the record holds, are `default`'s. Every shipped node is given this build's
/// text; a node with no text to give is its slot's identity, and where the graph does not stand with those it is
/// `default`'s.
pub fn restore(
    render: Option<Value>,
    held: Tier,
    default: &RenderState,
) -> Result<(RenderState, Vec<String>), String> {
    if held < Tier::Colour {
        return Ok((
            default.clone(),
            vec![
                "colour, time axis and view not embedded, drawn with the default stain at the horizon".to_owned(),
            ],
        ));
    }
    let mut render = render.ok_or("no `render`")?;
    let mut notes = Vec::new();
    let defaults = json(default)?;
    if held < Tier::View {
        notes.push(
            "view not embedded, overlays at their defaults and the playhead at the horizon"
                .to_owned(),
        );
        let had = keep(TIERS.render, &defaults, held)?.unwrap_or_default();
        let members = render.as_object_mut().ok_or("`render` is no object")?;
        for (name, v) in defaults.as_object().into_iter().flatten() {
            if had.get(name).is_none() {
                members.entry(name.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    let nodes = render
        .pointer_mut("/stain_graph/nodes")
        .and_then(Value::as_array_mut)
        .ok_or("`render` has no stain graph")?;
    let mut changed = Vec::new();
    for node in nodes {
        changed.extend(fill(node)?);
    }
    let read = |v: &Value| {
        serde_json::from_value::<RenderState>(v.clone()).map_err(|e| format!("render: {e}"))
    };
    let state = match read(&render) {
        Err(_) if !changed.is_empty() => {
            changed.push("the default stain is drawn".to_owned());
            render["stain_graph"] = defaults["stain_graph"].clone();
            read(&render)?
        }
        // Nothing was changed, so the reason is the record's own.
        read => read?,
    };
    notes.extend(changed);
    Ok((state, notes))
}

/// Gives a node's shader the text the record left out: what to say of it where that is not the text it was drawn with.
fn fill(node: &mut Value) -> Result<Option<String>, String> {
    let kind: NodeKind =
        serde_json::from_value(node["kind"].clone()).map_err(|e| format!("a node's kind: {e}"))?;
    let at = node["id"].clone();
    let Some(shader) = node
        .pointer_mut("/occupant/shader")
        .and_then(Value::as_object_mut)
        .filter(|s| !s.contains_key("source"))
    else {
        return Ok(None);
    };
    let id = shader.get("id").and_then(Value::as_str).map(str::to_owned);
    let Some((_, text)) = id.as_deref().and_then(|id| saved::current(kind, id)) else {
        node["occupant"] = "none".into();
        node["params"] = Value::Object(Map::new());
        let what = id.map_or("custom source".to_owned(), |id| format!("`{id}`"));
        return Ok(Some(format!(
            "node {at}: {what} not embedded, drawn without it"
        )));
    };
    let hash = Value::from(saved::hash(&text));
    let same = shader.get("hash") == Some(&hash);
    shader.insert("source".to_owned(), text.into());
    if same {
        return Ok(None);
    }
    // Never this build's text in silence where the picture was drawn with another.
    shader.insert("hash".to_owned(), hash);
    shader.remove("edited");
    Ok(Some(format!(
        "node {at}: `{}` drawn with this build's text, not the record's",
        id.unwrap_or_default()
    )))
}
