//! The IC record, `principia.ic/1` (ic_save §3.1, §3.2): one initial condition as a JSON object in JCS, written,
//! read back and judged.
//!
//! **What it holds.** `as_built`, the constructor's own `(m, r, v)` in its own frame, is the primary, built or picked;
//! `canonical` holds what is re-derived from it on load and compared: `z = E(C(as_built))` under the links named beside
//! it with their entry hashes, and `hemisphere` and `mirrored`. `source` says whether the IC was built or picked at a
//! pixel; `sim` is the sim key; `build`, `schema`, `label` and `made` say where and when it was made, `made` outside the
//! identity, so a re-save of an opened record keeps it and writes the same bytes.
//!
//! **Bitwise at f64.** JCS writes the shortest decimal that reads back to the same double for every finite f64 but −0,
//! which it writes `0`. So −0 is normalised to +0 at entry ([`enter`]), in the constructor, on paste and on open, as well
//! as on write: the IC in memory, `C`'s input and the record always hold the same bits, and the residual on the saving
//! build is exactly 0. A non-finite value is refused at entry, naming its field, and on load: a number token past
//! f64's range (`1e999`) is named ([`overflowing`]), and a bare `NaN` does not parse.
//!
//! **The hemisphere** ([`hemisphere`]). `C` has no mirror step; it decides on its input which side of `ρ̃` the third
//! body lies on (`kernel::canon::Canonical::signs`, the sign of `ρ × Λ` in exact-product arithmetic) and moves no
//! coordinate for it. `hemisphere` is that one decision: −1 where `λ̃_y < 0`, 0 where `λ̃_y = 0` (the collinear seam),
//! +1 otherwise; `mirrored` is `hemisphere = −1`, the side a mirror step would have reflected. Don't read the sign of
//! the rotated float `λ̃_y`: at a collinear state it is a rounding residue whose sign is a backend's own, and the record
//! would contradict the encode's `β`.
//!
//! **Three outcomes on open** ([`Outcome`]): recovered, with the residual `‖z − z′‖₂` on ℝ⁸ shown; physics only, where a
//! block's entry hash, link or parameters are not this build's, `as_built` loaded and locating refused naming the
//! link; corrupt, where the text does not parse, a field is missing or not finite, a link is unknown to the registry, a re-derived field contradicts the stored
//! one, or the residual is past [`RESIDUAL_BOUND`].

use std::collections::BTreeMap;

use kernel::canon::{canonicalise, LambdaSigns};
use kernel::generated::links::Defaults;
use kernel::payload::PAYLOAD_SCHEMA_VERSION;
use serde::{Deserialize, Serialize};

use crate::contract::canonical;
use crate::contract::sim_config::{ChartId, Latent, Links, SimConfig};
use crate::embed_payload::{decoder_identity, hex};
use crate::inspector::ic_edit::PlainIc;
use crate::inspector::readouts::as_built;

/// The record's format name.
pub const FORMAT: &str = "principia.ic/1";
/// The record's `bodies` line: its indices are 0-based, and shown 1-based.
pub const BODIES: &str = "0-based; shown as bodies 1, 2, 3";
/// A saved record's file name ends so: `<label>.principia-ic.json`.
pub const EXTENSION: &str = ".principia-ic.json";

/// The bound on the residual `‖z − z′‖₂` a record is recovered within (the register's `ic_residual_bound`).
pub const RESIDUAL_BOUND: f64 = ledger::constants::IC_RESIDUAL_BOUND.number();

/// The IC as the constructor holds it: masses in any unit, positions and lab-frame velocities, 0-based.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsBuilt {
    /// The masses.
    pub m: [f64; 3],
    /// The positions.
    pub r: [[f64; 2]; 3],
    /// The velocities; `p = m·v` is derived, never stored.
    pub v: [[f64; 2]; 3],
}

impl From<&PlainIc> for AsBuilt {
    fn from(ic: &PlainIc) -> Self {
        Self {
            m: ic.m,
            r: ic.r,
            v: ic.v,
        }
    }
}

impl From<&AsBuilt> for PlainIc {
    fn from(a: &AsBuilt) -> Self {
        Self {
            m: a.m,
            r: a.r,
            v: a.v,
        }
    }
}

/// What is re-derived from `as_built` on load and compared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanonicalPart {
    /// `E(C(as_built))` under `links`.
    pub z: Latent,
    /// `hemisphere = −1`.
    pub mirrored: bool,
    /// −1, 0 or +1 ([`hemisphere`]).
    pub hemisphere: i8,
    /// The links `z` was encoded under, each block's entry and its parameters.
    pub links: Links,
    /// Each block's link entry hash, a u64 as a decimal string, by block.
    pub entry_hashes: BTreeMap<String, String>,
}

/// Where the IC came from: built in the constructor, or picked at a pixel of a chart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Source {
    /// Built in the constructor (or edited): `as_built` is the primary.
    Built,
    /// Picked at the chart point `uv` of `chart`, unedited.
    Pixel {
        /// The chart picked on.
        chart: ChartId,
        /// The point picked, post-flip, Y-up.
        uv: [f64; 2],
    },
}

/// `principia.ic/1` (the module's note).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IcRecord {
    /// [`FORMAT`].
    pub format: String,
    /// [`BODIES`].
    pub bodies: String,
    /// The primary of a built IC.
    pub as_built: AsBuilt,
    /// What is re-derived from `as_built`.
    pub canonical: CanonicalPart,
    /// Built, or a pixel.
    pub source: Source,
    /// The sim key.
    pub sim: SimConfig,
    /// The decoder identity of the build that wrote it, sixteen hex digits.
    pub build: String,
    /// The payload schema version of the build that wrote it, sixteen hex digits.
    pub schema: String,
    /// The label its file is named by.
    pub label: String,
    /// When the IC was made: kept by a re-save.
    pub made: String,
}

/// A value refused at entry: its field, named as the record names it, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    /// The field, `as_built.v[1][0]`.
    pub field: String,
    /// Why.
    pub why: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.why)
    }
}

/// `x` with −0 written +0; every other value as it is.
pub fn plus_zero(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

/// Every value of `ic` with its field's name, in the record's order.
fn fields(ic: &PlainIc) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = (0..3)
        .map(|k| (format!("as_built.m[{k}]"), ic.m[k]))
        .collect();
    for (name, rows) in [("r", &ic.r), ("v", &ic.v)] {
        for (k, row) in rows.iter().enumerate() {
            for (c, x) in row.iter().enumerate() {
                out.push((format!("as_built.{name}[{k}][{c}]"), *x));
            }
        }
    }
    out
}

/// The constructor's entry: `ic` with every −0 made +0, or the first value that is not finite, or a mass not above 0,
/// refused by its field. Every way an IC enters (an edit, a paste, an open) passes through it.
pub fn enter(ic: &PlainIc) -> Result<PlainIc, Refused> {
    for (field, x) in fields(ic) {
        if !x.is_finite() {
            return Err(Refused {
                field,
                why: format!("{x} is not a finite number"),
            });
        }
    }
    if let Some(k) = (0..3).find(|&k| ic.m[k] <= 0.0) {
        return Err(Refused {
            field: format!("as_built.m[{k}]"),
            why: "a mass must be above 0".to_owned(),
        });
    }
    Ok(PlainIc {
        m: ic.m.map(plus_zero),
        r: ic.r.map(|r| r.map(plus_zero)),
        v: ic.v.map(|v| v.map(plus_zero)),
    })
}

/// The hemisphere of `ic` (the module's note): `C`'s own decision on its input, −1, 0 on the seam, or +1. `None` where
/// `ic` has no state `C` reads.
pub fn hemisphere(ic: &PlainIc) -> Option<i8> {
    Some(of_signs(canonicalise(&as_built(ic)?).signs))
}

/// The hemisphere `signs` decide.
pub fn of_signs(signs: LambdaSigns) -> i8 {
    if signs.y_zero {
        0
    } else if signs.y_negative {
        -1
    } else {
        1
    }
}

/// The links `z` is encoded under: the selection [`PlainIc::latent`] encodes with.
fn encoding_links() -> Links {
    Links::of::<Defaults>().expect("the default selection's momentum controls share one link")
}

/// The record of `ic` (entered first, [`enter`]), from `source`, under `sim`, labelled `label`, made at `made`.
/// Refused where a value is refused at entry or `ic` has no latent point.
///
/// The plan is unclear here (a record's `z` is required, but an IC with its bodies coincident has none); chose to
/// refuse the save, naming why, because any stand-in `z` would be read back as the IC's.
pub fn record(
    ic: &PlainIc,
    source: Source,
    sim: &SimConfig,
    label: &str,
    made: &str,
) -> Result<IcRecord, Refused> {
    let ic = enter(ic)?;
    let no_z = || Refused {
        field: "canonical.z".to_owned(),
        why: "the IC has no latent point (its bodies coincide)".to_owned(),
    };
    let z = ic.latent().ok_or_else(no_z)?;
    let hemisphere = hemisphere(&ic).ok_or_else(no_z)?;
    let links = encoding_links();
    let entry_hashes = links
        .blocks()
        .into_iter()
        .map(|(block, choice)| {
            let hash =
                ledger::version::entry_hash(&choice.id).map_or_else(String::new, |h| h.to_string());
            (block.to_owned(), hash)
        })
        .collect();
    Ok(IcRecord {
        format: FORMAT.to_owned(),
        bodies: BODIES.to_owned(),
        as_built: AsBuilt::from(&ic),
        canonical: CanonicalPart {
            z: z.map(plus_zero),
            mirrored: hemisphere == -1,
            hemisphere,
            links,
            entry_hashes,
        },
        source,
        sim: sim.clone(),
        build: hex(decoder_identity()),
        schema: hex(PAYLOAD_SCHEMA_VERSION),
        label: label.to_owned(),
        made: made.to_owned(),
    })
}

/// `record` as its JCS text, −0 written `0`.
pub fn to_json(record: &IcRecord) -> Result<String, String> {
    canonical::to_string(record).map_err(|e| e.to_string())
}

/// The file a record labelled `label` is saved as: `<label>.principia-ic.json`, a path separator or a control
/// character in the label written `_`, an empty label `ic`.
pub fn file_name(label: &str) -> String {
    let safe: String = label
        .trim()
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c == ':' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let stem = if safe.is_empty() { "ic" } else { safe.as_str() };
    format!("{stem}{EXTENSION}")
}

/// How an opened record reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Every check holds: the residual `‖z − z′‖₂`, within [`RESIDUAL_BOUND`].
    Recovered {
        /// `‖z − z′‖₂`.
        residual: f64,
    },
    /// A block's entry hash, link or parameters are not this build's: `as_built` loads, and locating is refused.
    PhysicsOnly {
        /// The block, `beta`.
        block: String,
        /// The link entry it names.
        link: String,
        /// Why it is refused.
        why: String,
    },
    /// The record cannot be read as an IC.
    Corrupt {
        /// Why, naming the field where there is one.
        why: String,
    },
}

/// A record opened: its outcome and, unless corrupt, the record with its `as_built` entered.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// How it reads.
    pub outcome: Outcome,
    /// The record; `None` where corrupt.
    pub record: Option<IcRecord>,
}

impl Opened {
    fn corrupt(why: impl Into<String>) -> Self {
        Self {
            outcome: Outcome::Corrupt { why: why.into() },
            record: None,
        }
    }

    /// The IC it opens to: `as_built`; `None` where corrupt.
    pub fn ic(&self) -> Option<PlainIc> {
        self.record.as_ref().map(|r| PlainIc::from(&r.as_built))
    }

    /// Why locating it on a chart is refused: a physics-only record's link; `None` otherwise.
    pub fn locate_refused(&self) -> Option<String> {
        match &self.outcome {
            Outcome::PhysicsOnly { block, link, why } => Some(format!(
                "locate on this chart refused: links.{block} `{link}` {why}"
            )),
            _ => None,
        }
    }
}

/// The path of the first number token in `text` that overflows f64 (`1e999`), as the record names fields
/// (`as_built.v[1][0]`); `None` where there is none. A minimal scan of JSON's structure: strings, keys, objects, arrays
/// and number tokens, nothing else checked, for [`open`] to name the field serde's parser cannot.
pub fn overflowing(text: &str) -> Option<String> {
    enum Frame {
        Object {
            key: Option<String>,
            wants_key: bool,
        },
        Array {
            index: usize,
        },
    }
    let path = |stack: &[Frame]| {
        let mut out = String::new();
        for f in stack {
            match f {
                Frame::Object { key: Some(k), .. } => {
                    if !out.is_empty() {
                        out.push('.');
                    }
                    out.push_str(k);
                }
                Frame::Object { key: None, .. } => {}
                Frame::Array { index } => out.push_str(&format!("[{index}]")),
            }
        }
        out
    };
    let bytes = text.as_bytes();
    let mut stack: Vec<Frame> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => stack.push(Frame::Object {
                key: None,
                wants_key: true,
            }),
            b'[' => stack.push(Frame::Array { index: 0 }),
            b'}' | b']' => {
                stack.pop();
            }
            b',' => match stack.last_mut() {
                Some(Frame::Object { wants_key, .. }) => *wants_key = true,
                Some(Frame::Array { index }) => *index += 1,
                None => {}
            },
            b':' => {
                if let Some(Frame::Object { wants_key, .. }) = stack.last_mut() {
                    *wants_key = false;
                }
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                let raw = text.get(start..=i.min(bytes.len() - 1)).unwrap_or("");
                if let Some(Frame::Object {
                    key,
                    wants_key: true,
                }) = stack.last_mut()
                {
                    *key = Some(serde_json::from_str::<String>(raw).unwrap_or_default());
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                while i + 1 < bytes.len()
                    && matches!(bytes[i + 1], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                let token = &text[start..=i];
                if token.parse::<f64>().is_ok_and(|x| !x.is_finite()) {
                    return Some(path(&stack));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Opens the record `text` (the module's note): its outcome, and the record unless corrupt, its `as_built` entered.
pub fn open(text: &str) -> Opened {
    open_within(text, RESIDUAL_BOUND)
}

/// [`open`] with the residual judged against `bound`.
pub fn open_within(text: &str, bound: f64) -> Opened {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => {
            return match overflowing(text) {
                Some(field) => Opened::corrupt(format!("{field}: the number is not finite")),
                None => Opened::corrupt(format!("the record does not parse: {e}")),
            };
        }
    };
    let format = value.get("format").and_then(|f| f.as_str());
    if format.is_some_and(|f| f != FORMAT) {
        return Opened::corrupt(format!(
            "the record is `{}`, and this build reads `{FORMAT}`",
            format.unwrap_or_default()
        ));
    }
    let mut record: IcRecord = match serde_json::from_value(value) {
        Ok(r) => r,
        Err(e) => return Opened::corrupt(format!("the record does not read: {e}")),
    };
    let ic = match enter(&PlainIc::from(&record.as_built)) {
        Ok(ic) => ic,
        Err(r) => return Opened::corrupt(r.to_string()),
    };
    record.as_built = AsBuilt::from(&ic);
    for (i, z) in record.canonical.z.iter().enumerate() {
        if !z.is_finite() {
            return Opened::corrupt(format!("canonical.z[{i}]: {z} is not a finite number"));
        }
    }
    let Some(hemisphere) = hemisphere(&ic) else {
        return Opened::corrupt("as_built: no state to canonicalise");
    };
    if record.canonical.hemisphere != hemisphere {
        return Opened::corrupt(format!(
            "canonical.hemisphere: stored {}, re-derived {hemisphere}",
            record.canonical.hemisphere
        ));
    }
    if record.canonical.mirrored != (hemisphere == -1) {
        return Opened::corrupt(format!(
            "canonical.mirrored: stored {}, re-derived {}",
            record.canonical.mirrored,
            hemisphere == -1
        ));
    }
    if let Some(refusal) = link_refusal(&record.canonical) {
        return Opened {
            outcome: refusal,
            record: Some(record),
        };
    }
    let Some(again) = ic.latent() else {
        return Opened::corrupt("canonical.z: as_built has no latent point to compare with");
    };
    let residual = libm::sqrt(
        record
            .canonical
            .z
            .iter()
            .zip(&again)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f64>(),
    );
    if residual.is_nan() || residual > bound {
        return Opened::corrupt(format!(
            "canonical.z: the stored z is {residual:e} from the recomputed, past the bound {bound:e}"
        ));
    }
    Opened {
        outcome: Outcome::Recovered { residual },
        record: Some(record),
    }
}

/// The physics-only outcome of `canonical`'s links, the first block whose link this build cannot encode with as the
/// record did: its entry hash another, or not the link, at those parameters, this build encodes the block with. A link
/// the registry does not know never reaches here: [`Links`] refuses it as the record is read.
fn link_refusal(canonical: &CanonicalPart) -> Option<Outcome> {
    let ours = encoding_links();
    for ((block, theirs), (_, ours)) in canonical.links.blocks().into_iter().zip(ours.blocks()) {
        let refuse = |why: &str| {
            Some(Outcome::PhysicsOnly {
                block: block.to_owned(),
                link: theirs.id.clone(),
                why: why.to_owned(),
            })
        };
        let hash = ledger::version::entry_hash(&theirs.id).map(|h| h.to_string());
        if hash.is_none() || canonical.entry_hashes.get(block) != hash.as_ref() {
            return refuse("has another entry hash in this build");
        }
        if theirs != ours {
            return refuse(
                "is not the link, at these parameters, this build encodes the block with",
            );
        }
    }
    None
}

/// Copy as text: a table read by a person, bodies numbered 1, 2, 3 (the record's own fields are 0-based).
pub fn table(ic: &PlainIc) -> String {
    let names = ledger::display::body_numbers();
    let mut out = String::from("body\tm\tx\ty\tvx\tvy\n");
    for (k, name) in names.iter().enumerate() {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            name, ic.m[k], ic.r[k][0], ic.r[k][1], ic.v[k][0], ic.v[k][1]
        ));
    }
    out
}

#[cfg(test)]
mod tests;
