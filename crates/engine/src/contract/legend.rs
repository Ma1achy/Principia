//! The legend's keys (gui_state_contract §2; render_gui_spec §G6): what the engine side sends for the Legend to draw,
//! generated from the stain the frame draws ([`drawn`]). The GUI holds no key of its own; it draws these, one per
//! dimension, in the order received.
//!
//! The "not yet" style, the hatch, the NaN / Inf style and the outcome palette, with the name of the source it is read
//! from, are re-exported here, so the GUI draws a "not yet" key as the style (R-399) and the debug view's "Debug" key's
//! entries as the hatch and the NaN / Inf style (R-136, R-467 D5, D6; render_gui_spec §G6), from the one source of
//! their calibrations (REQ-COL-053, REQ-COL-055, REQ-COL-064, REQ-COL-110 as proposed; colour_composition §1.4),
//! through the contract it is allowed to reach. `linear_to_srgb` is the sRGB
//! transfer (dd_colouring §3.1) the GUI encodes the hatch's linear colour with.
//!
//! A node's out-port gives its key by [`out_key`], from the field description it reads as or its own declarations.

pub mod drawn;

pub use render::colour::outcome::{name as outcome_palette, Palette, Swatch, K, SWATCHES};

use serde::{Deserialize, Serialize};

use ledger::display::fields::Kind;
use ledger::schema::RangeState;
use render::colour::palette;

use crate::contract::stain::describe::OutPort;
pub use render::present::{
    debug_invalid, debug_nan_inf, debug_not_yet, hatch_stripe, linear_to_srgb, nan_inf_square,
    not_yet_dot_at, NAN_INF_SRGB8, NOT_YET_CELL, NOT_YET_DOT, NOT_YET_DOT_SRGB8, NOT_YET_SRGB8,
};

/// The keys of the stain on show, one per dimension, in the order the evaluation walks back from OUT (render_gui_spec
/// §G6): the colour dimension's first, then what brightness, or any second channel, encodes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Legend {
    /// The keys, in order.
    pub keys: Vec<LegendKey>,
}

/// One dimension's key (render_gui_spec §G6). The kinds §G6 lists beyond these (direction, coordinate, post line
/// samples, ticks through a curve) join with TASK-M8-22's evaluation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LegendKey {
    /// Categorical: swatches, with their shares of the view.
    Categorical {
        /// What the dimension is, e.g. "colour · outcome class".
        title: String,
        /// The classes, in the stain's order.
        entries: Vec<LegendEntry>,
    },
    /// A field's number, or its vector or point, as text: its range (or the space it is a point of), its unit and what
    /// its "not set" value is, read from its field description or its node's declarations.
    Number {
        /// What the dimension is, e.g. "colour · Closest approach (d_min)".
        title: String,
        /// Its range as interval notation, `[0, 1]`, or what it is a point of; empty where nothing is declared.
        range: String,
        unit: Option<String>,
        /// What a value that means "not set" is, e.g. "∞ not set".
        not_set: Option<String>,
    },
    /// A bar: what a second channel (brightness, say) encodes over its declared input domain (R-53).
    Ramp {
        /// What the dimension is, e.g. "brightness · t_end (late fade)".
        title: String,
        /// The domain's low end.
        #[serde(with = "crate::wasm::wide")]
        lo: f64,
        /// The domain's high end.
        #[serde(with = "crate::wasm::wide")]
        hi: f64,
        /// What the low end reads as, e.g. "full".
        lo_note: String,
        /// What the high end reads as, e.g. "darkest".
        hi_note: String,
        /// The channel sampled at equal steps over `[lo, hi]`, pushed through the combiner: 8-bit sRGB.
        samples: Vec<[u8; 3]>,
    },
    /// Values by name, as text: the uniform echo's.
    Values {
        /// What they are, e.g. "march".
        title: String,
        /// The values, in the view's order.
        entries: Vec<LegendValue>,
    },
    /// Chart position's colour slot drawn over the target chart, and the hovered system's mark on it (state map SM9).
    Chart {
        /// What the dimension is, e.g. "State map · on the target chart".
        title: String,
        /// The slot's colours over the chart, in the chart's own aspect ratio, with no brightness.
        #[serde(with = "crate::wasm::picture")]
        picture: ChartPicture,
        /// Where the hovered system is now, or why it is not marked; none where no pixel is hovered.
        #[serde(with = "crate::wasm::picture::mark")]
        mark: Option<ChartMark>,
    },
}

pub use render::chart_position::legend::{
    Mark as ChartMark, Picture as ChartPicture, Shape as ChartShape,
};

impl Legend {
    /// The Chart position block's mark set to `mark`, on every such key.
    pub fn mark_chart(&mut self, mark: Option<ChartMark>) {
        for key in &mut self.keys {
            if let LegendKey::Chart { mark: m, .. } = key {
                *m = mark.clone();
            }
        }
    }

    /// Whether a key is a Chart position block, so the hovered system has somewhere to be marked.
    pub fn has_chart(&self) -> bool {
        self.keys
            .iter()
            .any(|k| matches!(k, LegendKey::Chart { .. }))
    }
}

/// One value of a [`LegendKey::Values`] key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegendValue {
    /// Its name.
    pub label: String,
    /// The value, or the two that should be one: `0.01 ≠ 0.02`, sent then received.
    pub value: String,
    /// Whether it is two.
    pub differs: bool,
}

/// One class of a categorical key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LegendEntry {
    /// Its label, as a person reads it: 1-based (R-449).
    pub label: String,
    /// How it is drawn.
    pub swatch: SwatchStyle,
    /// Its share of the view, in percent.
    #[serde(with = "crate::wasm::wide")]
    pub share: f64,
    /// The number of the figure's pixels drawn in it, where the key counts pixels, as the debug view's "Debug" key does
    /// (R-467 D5); `None` for a key that gives shares only.
    #[serde(with = "crate::wasm::wide")]
    pub count: Option<u64>,
}

/// How a class is drawn: a flat colour, the "not yet" style (R-399), the hatch (R-136) or the NaN / Inf style (R-467
/// D6), none of the three ever flat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwatchStyle {
    /// One flat colour, 8-bit sRGB.
    Flat([u8; 3]),
    /// The "not yet" style: [`debug_not_yet`], the grey with a fine dot stipple from the pixel position.
    NotYet,
    /// The hatch: [`debug_invalid`], the diagonal stripes from the pixel position, the debug view's "forbidden
    /// (chart)" and "decode or sim failure" entries (R-467 D5, F1; render_gui_spec §G6), compared as the style, not as
    /// one colour.
    Hatch,
    /// The NaN / Inf style: [`debug_nan_inf`], a checkerboard from the pixel position, the debug view's "NaN / Inf"
    /// entry (R-467 D5, D6; REQ-COL-110 as proposed, a placeholder until it is confirmed), compared as the style.
    NanInf,
}

/// The outcome key's label and swatch of the class whose param is `param` in `swatches`, a set of an outcome palette:
/// its class name and its colour, flat; `None` where no swatch has that param.
pub fn outcome_entry(swatches: &[Swatch; K], param: &str) -> Option<(String, SwatchStyle)> {
    swatches
        .iter()
        .find(|s| s.param == param)
        .map(|s| (s.label.to_owned(), SwatchStyle::Flat(s.srgb8)))
}

/// The key of a dimension fed by a node whose out-port is `out`, titled `title`, from the description of the field it
/// reads as (`ledger::display::fields`), else from its own declarations: a categorical field's classes as named
/// swatches; a flag's yes and no; a number's range, unit and "not set" value; a vector's components and a point's space.
/// `None` where it says nothing a key could show.
pub fn out_key(title: &str, out: &OutPort) -> Option<LegendKey> {
    let title = match &out.symbol {
        Some(s) => format!("{title} ({s})"),
        None => title.to_owned(),
    };
    let entries = |named: Vec<(String, [u8; 3])>| {
        named
            .into_iter()
            .map(|(label, rgb)| LegendEntry {
                label,
                swatch: SwatchStyle::Flat(rgb),
                share: 0.0,
                count: None,
            })
            .collect()
    };
    let encode = |c: [f64; 3]| c.map(render::colour::outcome::encode8);
    // A flag's two answers, and a custom's declared classes, take the generated index palette's colours.
    let indexed = |names: Vec<String>| {
        let n = names.len() as u32;
        names
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name, encode(palette::generated(i as u32, n))))
            .collect::<Vec<_>>()
    };
    let number = |range: String, not_set: Option<String>| LegendKey::Number {
        title: title.clone(),
        range,
        unit: out.unit.clone(),
        not_set,
    };
    let Some(f) = out.described() else {
        if !out.classes.is_empty() {
            let names = out.classes.iter().map(|(_, n)| n.clone()).collect();
            return Some(LegendKey::Categorical {
                title,
                entries: entries(indexed(names)),
            });
        }
        return (out.unit.is_some() || out.symbol.is_some()).then(|| number(String::new(), None));
    };
    Some(match &f.kind {
        Kind::Categorical { not_set, .. } => {
            let mut entries: Vec<LegendEntry> = entries(palette::named_swatches(&f.kind)?);
            if not_set.is_some() {
                entries.push(LegendEntry {
                    label: "not set".to_owned(),
                    swatch: SwatchStyle::NotYet,
                    share: 0.0,
                    count: None,
                });
            }
            LegendKey::Categorical { title, entries }
        }
        Kind::Flag { yes, no } => LegendKey::Categorical {
            entries: entries(indexed(vec![(*no).to_owned(), (*yes).to_owned()])),
            title,
        },
        Kind::Number {
            range, sentinel, ..
        } => number(
            match range {
                RangeState::Declared { range, .. } => range.to_string(),
                RangeState::Gap | RangeState::Provisional { .. } => "range not declared".to_owned(),
            },
            sentinel.map(|s| {
                if s.is_infinite() {
                    "∞ not set".to_owned()
                } else {
                    format!("{s} not set")
                }
            }),
        ),
        Kind::Vector { k } => number(format!("{k} components"), None),
        Kind::Point { space } => number(format!("a point on the {space}"), None),
    })
}
