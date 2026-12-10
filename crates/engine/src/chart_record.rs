//! The chart as a saved record holds it: a built-in chart by its id, any other chart by its full definition, and the
//! per-edge kinds the view asks for. `SimConfig` names only the latent chart or the third-body plane and its masses (`ChartId`), so the ViewState record
//! and the embedded image record carry this beside it.
//!
//! **What is a definition.** A saved chart (Save view as chart, curved slices included), a blend of two views and a
//! Chart builder chart (`chart_authoring::registry::ChartSpec`: its axes, warps, extensions, holds, pair map,
//! constraints, slice, and the computed axes, `Primitive::Typed`). The latent chart and a registry chart are built in:
//! the id and `SimConfig`'s chart params (a third-body plane's masses among them) name them.
//!
//! **The serialisation.** The plan is unclear here; chose the engine's own frame-record text (`path::record`: JSON,
//! the saved chart's words and every other float written as the hex of its IEEE bits) for the definitions, not the
//! canonical text, because JCS writes `−0` as `0` and a chart must give back the bits it decodes with. The text is
//! nested inside the canonical record as plain JSON strings and arrays, which the canonical text carries unchanged.
//! Every field is written, none defaulted by serde, so a record with a field dropped is refused.

use kernel::chart::REGISTRY;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chart_authoring::registry::{
    AxisSpec, ChartSpec, Constraints, Expr, Extension, PairMap, Primitive, Warp,
};
use crate::chart_authoring::symmetry::{Declaration, Symmetry};
use crate::contract::sim_config::Latent;
use crate::edge::key::EdgeKinds;
use crate::edge::Kind;
use crate::path::record::{map_of, map_text, BlendText, MapText};
use crate::path::{KernelMap, Map, PathError};

/// The latent chart's id.
pub const LATENT: &str = "latent";
/// The ids of the charts that are saved by value, which the registry names none of.
pub const SAVED: &str = "saved";
/// See [`SAVED`].
pub const BLEND: &str = "blend";
/// See [`SAVED`].
pub const BUILDER: &str = "builder";

/// A chart: a map of the chart path (the latent chart and a registry chart are built in, a saved chart and a blend are
/// by value), or a Chart builder chart, by value.
#[derive(Clone, Debug, PartialEq)]
pub enum Chart {
    /// A map.
    Map(Map),
    /// A Chart builder chart, by value.
    Builder(Box<ChartSpec>),
}

impl From<Map> for Chart {
    fn from(map: Map) -> Self {
        Chart::Map(map)
    }
}

/// The chart and the edge kinds the view asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartRecord {
    /// The chart.
    pub chart: Chart,
    /// The per-edge override.
    pub edges: EdgeKinds,
}

impl Default for ChartRecord {
    fn default() -> Self {
        ChartRecord {
            chart: Chart::Map(Map::Latent),
            edges: EdgeKinds::default(),
        }
    }
}

/// A chart's definition as text.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Definition {
    Saved(Vec<String>),
    Blend(Box<BlendText>),
    Builder(Box<SpecText>),
}

/// The record as text: the id, the definition where the chart is not built in, and the edge kinds.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecordText {
    id: String,
    definition: Option<Definition>,
    edges: [[Option<String>; 2]; 2],
}

fn record_err(what: &str) -> PathError {
    PathError::Record(what.to_owned())
}

fn hex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

fn unhex(s: &str) -> Result<f64, PathError> {
    u64::from_str_radix(s, 16)
        .map(f64::from_bits)
        .map_err(|e| PathError::Record(e.to_string()))
}

fn latent_text(v: &Latent) -> Vec<String> {
    v.iter().map(|x| hex(*x)).collect()
}

fn latent_of(v: &[String]) -> Result<Latent, PathError> {
    let words: Vec<f64> = v.iter().map(|s| unhex(s)).collect::<Result<_, _>>()?;
    words
        .try_into()
        .map_err(|_| record_err("a latent vector's length"))
}

/// An edge kind's id.
pub fn kind_id(k: Kind) -> &'static str {
    match k {
        Kind::Affine => "affine",
        Kind::Wrap => "wrap",
        Kind::PoleCrossing => "pole_crossing",
        Kind::Repeat => "repeat",
        Kind::Unfold => "unfold",
        Kind::Clamp => "clamp",
        Kind::Saturate => "saturate",
        Kind::Blank => "blank",
    }
}

fn kind_of(id: &str) -> Result<Kind, PathError> {
    [
        Kind::Affine,
        Kind::Wrap,
        Kind::PoleCrossing,
        Kind::Repeat,
        Kind::Unfold,
        Kind::Clamp,
        Kind::Saturate,
        Kind::Blank,
    ]
    .into_iter()
    .find(|k| kind_id(*k) == id)
    .ok_or_else(|| PathError::Record(format!("an unknown edge kind, `{id}`")))
}

// ── The builder chart as text ─────────────────────────────────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SpecText {
    axes: [AxisText; 2],
    pair_map: PairText,
    constraints: ConstraintsText,
    slice: Vec<String>,
    symmetries: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AxisText {
    primitive: PrimitiveText,
    warp: WarpText,
    extension: Option<ExtensionText>,
    holds: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PrimitiveText {
    Direction(Vec<String>),
    Pick(String),
    Typed(ExprText),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ExprText {
    Row(String),
    Const(String),
    Add(Box<ExprText>, Box<ExprText>),
    Mul(Box<ExprText>, Box<ExprText>),
    Div(Box<ExprText>, Box<ExprText>),
    Neg(Box<ExprText>),
    Exp(Box<ExprText>),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WarpText {
    Feasibility,
    Linear,
    Power(String),
    Log,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ExtensionText {
    Affine,
    Bounded,
    Periodic,
    None,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PairText {
    Independent,
    Polar { pole_crossing: bool },
    LogPolar,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConstraintsText {
    hold_e: Option<String>,
    hold_lz: Option<String>,
}

fn expr_text(e: &Expr) -> ExprText {
    let two = |a: &Expr, b: &Expr| (Box::new(expr_text(a)), Box::new(expr_text(b)));
    match e {
        Expr::Row(n) => ExprText::Row(n.clone()),
        Expr::Const(c) => ExprText::Const(hex(*c)),
        Expr::Add(a, b) => {
            let (a, b) = two(a, b);
            ExprText::Add(a, b)
        }
        Expr::Mul(a, b) => {
            let (a, b) = two(a, b);
            ExprText::Mul(a, b)
        }
        Expr::Div(a, b) => {
            let (a, b) = two(a, b);
            ExprText::Div(a, b)
        }
        Expr::Neg(a) => ExprText::Neg(Box::new(expr_text(a))),
        Expr::Exp(a) => ExprText::Exp(Box::new(expr_text(a))),
    }
}

fn expr_of(t: &ExprText) -> Result<Expr, PathError> {
    let two = |a: &ExprText, b: &ExprText| -> Result<_, PathError> {
        Ok((Box::new(expr_of(a)?), Box::new(expr_of(b)?)))
    };
    Ok(match t {
        ExprText::Row(n) => Expr::Row(n.clone()),
        ExprText::Const(c) => Expr::Const(unhex(c)?),
        ExprText::Add(a, b) => {
            let (a, b) = two(a, b)?;
            Expr::Add(a, b)
        }
        ExprText::Mul(a, b) => {
            let (a, b) = two(a, b)?;
            Expr::Mul(a, b)
        }
        ExprText::Div(a, b) => {
            let (a, b) = two(a, b)?;
            Expr::Div(a, b)
        }
        ExprText::Neg(a) => Expr::Neg(Box::new(expr_of(a)?)),
        ExprText::Exp(a) => Expr::Exp(Box::new(expr_of(a)?)),
    })
}

fn axis_text(a: &AxisSpec) -> AxisText {
    AxisText {
        primitive: match &a.primitive {
            Primitive::Direction(q) => PrimitiveText::Direction(latent_text(q)),
            Primitive::Pick(n) => PrimitiveText::Pick(n.clone()),
            Primitive::Typed(e) => PrimitiveText::Typed(expr_text(e)),
        },
        warp: match a.warp {
            Warp::Feasibility => WarpText::Feasibility,
            Warp::Linear => WarpText::Linear,
            Warp::Power(g) => WarpText::Power(hex(g)),
            Warp::Log => WarpText::Log,
        },
        extension: a.extension.map(|e| match e {
            Extension::Affine => ExtensionText::Affine,
            Extension::Bounded => ExtensionText::Bounded,
            Extension::Periodic => ExtensionText::Periodic,
            Extension::None => ExtensionText::None,
        }),
        holds: a.holds.clone(),
    }
}

fn axis_of(t: &AxisText) -> Result<AxisSpec, PathError> {
    Ok(AxisSpec {
        primitive: match &t.primitive {
            PrimitiveText::Direction(q) => Primitive::Direction(latent_of(q)?),
            PrimitiveText::Pick(n) => Primitive::Pick(n.clone()),
            PrimitiveText::Typed(e) => Primitive::Typed(expr_of(e)?),
        },
        warp: match &t.warp {
            WarpText::Feasibility => Warp::Feasibility,
            WarpText::Linear => Warp::Linear,
            WarpText::Power(g) => Warp::Power(unhex(g)?),
            WarpText::Log => Warp::Log,
        },
        extension: t.extension.as_ref().map(|e| match e {
            ExtensionText::Affine => Extension::Affine,
            ExtensionText::Bounded => Extension::Bounded,
            ExtensionText::Periodic => Extension::Periodic,
            ExtensionText::None => Extension::None,
        }),
        holds: t.holds.clone(),
    })
}

fn spec_text(s: &ChartSpec) -> SpecText {
    SpecText {
        axes: [axis_text(&s.axes[0]), axis_text(&s.axes[1])],
        pair_map: match s.pair_map {
            PairMap::Independent => PairText::Independent,
            PairMap::Polar { pole_crossing } => PairText::Polar { pole_crossing },
            PairMap::LogPolar => PairText::LogPolar,
        },
        constraints: ConstraintsText {
            hold_e: s.constraints.hold_e.map(hex),
            hold_lz: s.constraints.hold_lz.map(hex),
        },
        slice: latent_text(&s.slice),
        symmetries: s
            .symmetries
            .list()
            .iter()
            .map(|&x| match x {
                Symmetry::Mirror => "mirror".to_owned(),
                Symmetry::Swap(a, b) => format!("swap {a} {b}"),
            })
            .collect(),
    }
}

fn symmetry_of(text: &str) -> Result<Symmetry, PathError> {
    let bad = || PathError::Record(format!("an unknown symmetry, `{text}`"));
    let words: Vec<&str> = text.split(' ').collect();
    match words.as_slice() {
        ["mirror"] => Ok(Symmetry::Mirror),
        ["swap", a, b] => Ok(Symmetry::Swap(
            a.parse().map_err(|_| bad())?,
            b.parse().map_err(|_| bad())?,
        )),
        _ => Err(bad()),
    }
}

fn spec_of(t: &SpecText) -> Result<ChartSpec, PathError> {
    let opt = |s: &Option<String>| s.as_deref().map(unhex).transpose();
    Ok(ChartSpec {
        axes: [axis_of(&t.axes[0])?, axis_of(&t.axes[1])?],
        pair_map: match t.pair_map {
            PairText::Independent => PairMap::Independent,
            PairText::Polar { pole_crossing } => PairMap::Polar { pole_crossing },
            PairText::LogPolar => PairMap::LogPolar,
        },
        constraints: Constraints {
            hold_e: opt(&t.constraints.hold_e)?,
            hold_lz: opt(&t.constraints.hold_lz)?,
        },
        slice: latent_of(&t.slice)?,
        symmetries: Declaration::new(
            &t.symmetries
                .iter()
                .map(|x| symmetry_of(x))
                .collect::<Result<Vec<_>, _>>()?,
        )
        .map_err(|e| PathError::Record(e.to_string()))?,
    })
}

// ── The record ────────────────────────────────────────────────────────────────────────────────────────────────────

impl ChartRecord {
    /// The chart's id: the latent chart's, the registry chart's name, or the kind of definition.
    pub fn id(&self) -> String {
        match &self.chart {
            Chart::Map(Map::Latent) => LATENT.to_owned(),
            Chart::Map(Map::Kernel(k)) => REGISTRY[k.registry as usize].to_owned(),
            Chart::Map(Map::Blend(_)) => BLEND.to_owned(),
            Chart::Map(Map::Saved(_)) => SAVED.to_owned(),
            Chart::Builder(_) => BUILDER.to_owned(),
        }
    }

    /// Whether the chart is built in, so that its id names it.
    pub fn built_in(&self) -> bool {
        matches!(self.chart, Chart::Map(Map::Latent | Map::Kernel(_)))
    }

    pub(crate) fn text(&self) -> RecordText {
        let definition = match &self.chart {
            Chart::Map(map) => match map_text(map) {
                MapText::Saved(words) => Some(Definition::Saved(words)),
                MapText::Blend(b) => Some(Definition::Blend(b)),
                MapText::Latent | MapText::Kernel(_) => None,
            },
            Chart::Builder(spec) => Some(Definition::Builder(Box::new(spec_text(spec)))),
        };
        RecordText {
            id: self.id(),
            definition,
            edges: self
                .edges
                .over
                .map(|side| side.map(|k| k.map(|k| kind_id(k).to_owned()))),
        }
    }

    /// The record as JSON: `{"definition", "edges", "id"}`.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self.text()).expect("a chart record serialises")
    }

    /// The record `value` holds; refused where it is not one, a definition's words do not read, or the id does not name
    /// what the definition is (a built-in id with a definition, or a definition's id without one).
    pub fn from_value(value: Value) -> Result<Self, PathError> {
        let t: RecordText =
            serde_json::from_value(value).map_err(|e| PathError::Record(e.to_string()))?;
        let chart = match t.definition {
            None => match t.id.as_str() {
                LATENT => Chart::Map(Map::Latent),
                id => Chart::Map(Map::Kernel(KernelMap::named(id).map_err(|_| {
                    PathError::Record(format!(
                        "the chart `{id}` is neither built in nor given with its definition"
                    ))
                })?)),
            },
            Some(def) => {
                let (chart, id) = match def {
                    Definition::Saved(w) => (Chart::Map(map_of(MapText::Saved(w))?), SAVED),
                    Definition::Blend(b) => (Chart::Map(map_of(MapText::Blend(b))?), BLEND),
                    Definition::Builder(s) => (Chart::Builder(Box::new(spec_of(&s)?)), BUILDER),
                };
                if t.id != id {
                    return Err(PathError::Record(format!(
                        "the chart's id `{}` does not name its definition, a {id} chart",
                        t.id
                    )));
                }
                chart
            }
        };
        let mut over = [[None; 2]; 2];
        for (a, side) in t.edges.iter().enumerate() {
            for (s, k) in side.iter().enumerate() {
                over[a][s] = k.as_deref().map(kind_of).transpose()?;
            }
        }
        Ok(ChartRecord {
            chart,
            edges: EdgeKinds { over },
        })
    }
}
