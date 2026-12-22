//! What an embedded record carries (`principia_dd_image_embedding.md` §6): the build's decoder identity, the slice, the
//! sim settings, the ensemble, the colour spec and the tier settings, each field named as the contracts name it
//! (`principia_gui_state_contract.md` §2, `principia_integrator_contract.md` Part 3), and the recreate-side checks:
//! the decoder refusal, and the visible fallback for a colour the reading build does not have.
//!
//! The payload is data. `engine` owns `SimConfig`, `RenderState` and `SimUniforms` and depends on this crate, so the
//! payload cannot name them: `engine::embed_payload` fills a [`Payload`] from them, and the groups `SimConfig`
//! already serialises ([`Slice::frame`], [`Slice::links`], [`Chart::params`]) travel as that serialisation's own JSON.
//!
//! The plan is unclear here; chose to refuse a jitter key at any depth of the payload, because the JSON-valued groups
//! could otherwise carry one in.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::tiers::{Tier as Held, Tiered};

/// The latent's length: `z₀`, `q₁`, `q₂` and `z_locked` are 8-vectors (chart_decoder_contract Part 2).
pub const LATENT_LEN: usize = 8;

/// The format this build writes and reads: the record's fields as they stand. A record of any other is refused by its
/// name.
pub const FORMAT: &str = "principia-image-record-v5";

/// The format a record with no `build.format` is read as: its fields have no escape group or chart definition.
pub const FIRST_FORMAT: &str = "principia-image-record-v1";

/// A key the payload never carries: the footprint fixes the copies' offsets, so there is no jitter.
const NO_JITTER: &str = "jitter_frac";

/// The embedded record's payload: one JSON object, keys sorted, written by [`Payload::to_bytes`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    /// The decoder the record was written under, and the schema its stored payload words were laid out by.
    pub build: Build,
    /// The slice: chart, `z₀`, `q₁`, `q₂`, slice values, the lock and the links.
    pub slice: Slice,
    /// The sim settings.
    pub sim: Sim,
    /// The ensemble.
    pub ensemble: Ensemble,
    /// The colour spec; `None` in a record that holds the physics alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    /// The quality settings actually used.
    pub tier: Tier,
}

/// What a record's decoder is, and the layout of the words a stored payload holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// The decoder's identity: sixteen lowercase hex digits, a u64 written as a string. It changes when the decode
    /// or a chart changes and when nothing else does (§6, "The decoder's identity").
    pub decoder: String,
    /// The payload's schema version, sixteen lowercase hex digits.
    pub schema: String,
    /// The format of the record's own fields, [`FORMAT`]: a record that names another, or none, is refused by that name
    /// before a field is read ([`Payload::from_bytes`]). Don't fold it into `schema`: that one is the generated hash of
    /// the stored payload's words, which no field of this record changes.
    pub format: String,
    /// Each block's recorded link's entry hash, a u64 as a decimal string, keyed by the block ([`BLOCKS`]). Required: a
    /// record without them is not a payload ([`Payload::from_bytes`]).
    pub entries: BTreeMap<String, String>,
}

/// The blocks a record's links and entry hashes are keyed by, in the order a refusal lists them.
pub const BLOCKS: [&str; 4] = ["mass", "alpha", "beta", "momenta"];

/// The slice (`gui_state_contract` §2): the chart, the plane, the slice values, the lock and the links.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slice {
    /// Chart id and params.
    pub chart: Chart,
    /// `z₀`, the slice centre over the 8-D latent.
    pub z0: [f64; LATENT_LEN],
    /// `q₁`, the basis vector along `s`; zoom is `q₁` and `q₂`'s common scale, so it has no field of its own.
    pub q1: [f64; LATENT_LEN],
    /// `q₂`, the basis vector along `t`.
    pub q2: [f64; LATENT_LEN],
    /// The slice values: the slice frame (normal, tilt targets, tilt map and angles) as `SimConfig` serialises it.
    pub frame: Value,
    /// The lock flag.
    pub lock: bool,
    /// The anchor `z_locked`.
    pub z_locked: [f64; LATENT_LEN],
    /// `δ = z₀ − z_locked` while locked; `None` while free.
    pub delta: Option<[f64; LATENT_LEN]>,
    /// Each block's link id and parameter values, as `Links` serialises them; written under the key `links`. The field is
    /// not named `links`: that name is `Links`' alone in the typed state, and this is only its text.
    #[serde(rename = "links")]
    pub blocks: Value,
}

/// Chart id and params.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    /// The chart's id: the latent chart's, a registry chart's name, or `saved`, `blend` or `builder` where the chart is
    /// given by its definition.
    pub id: String,
    /// The chart's params (window, axis mappings) as `SimConfig` serialises them.
    pub params: Value,
    /// The chart's full definition where it is not a built-in (a saved chart by its words, a blend by its ends, a Chart
    /// builder chart by its axes), as `engine::chart_record` serialises it; `None` for a built-in, which its id names.
    pub definition: Option<Value>,
    /// The kind the view asks for on each edge, `[axis][side]`, by id; `None` takes the chart's own.
    pub edges: [[Option<String>; 2]; 2],
}

/// The compute shaders' fast-math setting. Off by default; on only as an opt-in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FastMath {
    /// Off, the default.
    #[default]
    Off,
    /// On.
    On,
}

/// The sim settings (`integrator_contract` Part 3), each named as the contract names it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sim {
    pub t_horizon: f64,
    pub dt_macro: f64,
    /// The sampling grid, in time units.
    pub delta_sync: f64,
    pub n_max: u32,
    pub r_sub: f64,
    pub gamma_sub: f64,
    pub r_coll: f64,
    pub r_close: f64,
    pub eps_e: f64,
    pub eps_l: f64,
    pub tau: f64,
    /// The escape window, in time units.
    pub escape_window: f64,
    /// The integrator occupant: the stepper and the regularisation it runs under.
    pub integrator: IntegratorOccupant,
    /// The kernel variant, as `SimConfig` serialises it.
    pub kernel_variant: Value,
    /// The quality group: the split threshold and the add-ons.
    pub quality: Quality,
    /// The compute shaders' fast-math setting.
    pub fast_math: FastMath,
    /// The escape rule and the stop option.
    pub escape: Escape,
}

/// The quality group: the split threshold and whether each add-on runs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    pub tau: f64,
    pub spread_copy: bool,
    pub ftle: bool,
}

/// The escape group (`gui_state_contract` §2): the rule by its id, its parameters by name, and whether the first
/// escape label stops the march.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Escape {
    pub rule: String,
    pub params: BTreeMap<String, f64>,
    pub stop_on_escape: bool,
}

/// The integrator occupant as stepper × regularisation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntegratorOccupant {
    pub stepper: String,
    pub regularisation: String,
}

/// The ensemble: `E` and `N`. There is no jitter field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ensemble {
    #[serde(rename = "E")]
    pub e: u32,
    #[serde(rename = "N")]
    pub n: u32,
}

/// The colour spec: every node by id and parameters, and the brightness field with its polarity and ramp window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colour {
    /// The stain graph's nodes, in id order.
    pub nodes: Vec<Node>,
    /// The graph's wires, `[from, to, port]`.
    pub wires: Vec<[u32; 3]>,
    /// The brightness field, its polarity and the ramp window; `None` where the colouring has no brightness field.
    pub brightness: Option<Brightness>,
    /// The chart's time axis while it has one, as `RenderState` serialises it.
    pub time_axis: Option<Value>,
    /// The rest of the render key (overlays, playhead, hover, debug view), as `RenderState` serialises it; `None` in a
    /// record without its view tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Value>,
}

/// One colour node: what occupies it, by id, and its parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: u32,
    /// The node's slot (`source`, `colour`, `brightness`, `combiner`, `post`, `out`).
    pub kind: String,
    /// The shipped entry's registry id, or the preset's id: an enum id, never source. `None` for a custom node.
    pub occupant: Option<String>,
    /// Each parameter's name and components.
    pub params: BTreeMap<String, Vec<f64>>,
    /// The node's own colour ramp, where it has one.
    pub ramp: Option<Value>,
    /// Whether the node ran a text no build ships. Kept apart from `source`: a record without its custom source still
    /// says which nodes had one, so none is drawn as something else in silence.
    pub custom: bool,
    /// A custom node's WGSL source, where the record holds it.
    pub source: Option<String>,
}

/// Which end of the brightness field is bright.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Polarity {
    High,
    Low,
}

/// The brightness field with its polarity and the ramp window it was drawn over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brightness {
    pub field: String,
    pub polarity: Polarity,
    /// The ramp window `[lo, hi]`, the values as drawn, never re-measured on read.
    pub ramp_window: [f64; 2],
}

/// The quality settings actually used, by name.
///
/// The plan is unclear here; chose a name → value map because `SimConfig`'s quality group has no fields yet, so a
/// typed record would have nothing to mirror.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tier {
    pub settings: BTreeMap<String, f64>,
}

/// Why a payload is not one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayloadError(pub String);

impl std::fmt::Display for PayloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PayloadError {}

impl Payload {
    /// The payload's bytes: JSON, keys sorted, no whitespace. Refused if it holds a key it must not.
    pub fn to_bytes(&self) -> Result<Vec<u8>, PayloadError> {
        // Don't drop this check: serde_json writes a NaN or infinity as `null`, which `from_bytes` then refuses, so a
        // bad record would be embedded and never readable.
        self.check_finite()?;
        let value = serde_json::to_value(self).map_err(|e| PayloadError(e.to_string()))?;
        Self::check_keys(&value)?;
        serde_json::to_vec(&value).map_err(|e| PayloadError(e.to_string()))
    }

    /// Refuses a non-finite number anywhere the payload holds a float.
    fn check_finite(&self) -> Result<(), PayloadError> {
        let s = &self.slice;
        let sim = &self.sim;
        let mut floats: Vec<(&str, f64)> = Vec::new();
        for (name, v) in [
            ("z0", &s.z0),
            ("q1", &s.q1),
            ("q2", &s.q2),
            ("z_locked", &s.z_locked),
        ] {
            floats.extend(v.iter().map(|&x| (name, x)));
        }
        if let Some(d) = &s.delta {
            floats.extend(d.iter().map(|&x| ("delta", x)));
        }
        for (name, x) in [
            ("t_horizon", sim.t_horizon),
            ("dt_macro", sim.dt_macro),
            ("delta_sync", sim.delta_sync),
            ("quality.tau", sim.quality.tau),
            ("r_sub", sim.r_sub),
            ("gamma_sub", sim.gamma_sub),
            ("r_coll", sim.r_coll),
            ("r_close", sim.r_close),
            ("eps_e", sim.eps_e),
            ("eps_l", sim.eps_l),
            ("tau", sim.tau),
            ("escape_window", sim.escape_window),
        ] {
            floats.push((name, x));
        }
        floats.extend(
            sim.escape
                .params
                .values()
                .map(|&x| ("an escape parameter", x)),
        );
        for n in self.colour.iter().flat_map(|c| &c.nodes) {
            floats.extend(
                n.params
                    .values()
                    .flatten()
                    .map(|&x| ("a colour parameter", x)),
            );
        }
        if let Some(b) = self.colour.as_ref().and_then(|c| c.brightness.as_ref()) {
            floats.extend(b.ramp_window.iter().map(|&x| ("ramp_window", x)));
        }
        floats.extend(self.tier.settings.values().map(|&x| ("a tier setting", x)));
        match floats.iter().find(|(_, x)| !x.is_finite()) {
            Some((name, x)) => Err(PayloadError(format!("{name} is {x}: not embedded"))),
            None => Ok(()),
        }
    }

    /// The payload `bytes` hold; refused if they are not one, name a field the contracts do not, or hold a jitter.
    pub fn from_bytes(bytes: &[u8]) -> Result<Payload, PayloadError> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|e| PayloadError(format!("not a payload: {e}")))?;
        // Name the format before any field is read: a record of another format lacks the fields this one has, and the
        // typed read would say only that one is missing.
        let format = value
            .pointer("/build/format")
            .map_or(Some(FIRST_FORMAT), Value::as_str);
        if format != Some(FORMAT) {
            return Err(PayloadError(format!(
                "the record is `{}`, and this build reads `{FORMAT}`",
                format.unwrap_or("not a name")
            )));
        }
        Self::check_keys(&value)?;
        serde_json::from_value(value).map_err(|e| PayloadError(format!("not a payload: {e}")))
    }

    /// Whether any object at any depth has the jitter key.
    fn check_keys(value: &Value) -> Result<(), PayloadError> {
        match value {
            Value::Object(map) => {
                if map.contains_key(NO_JITTER) {
                    return Err(PayloadError(format!(
                        "the payload has a `{NO_JITTER}` field: the footprint fixes the copies' offsets, so none travels"
                    )));
                }
                map.values().try_for_each(Self::check_keys)
            }
            Value::Array(items) => items.iter().try_for_each(Self::check_keys),
            _ => Ok(()),
        }
    }

    /// Whether some node's custom source is here.
    pub fn carries_source(&self) -> bool {
        self.colour
            .iter()
            .flat_map(|c| &c.nodes)
            .any(|n| n.source.is_some())
    }

    /// The last tier the payload holds, by what is in it: what its record's flags must say.
    pub fn held(&self) -> Held {
        match &self.colour {
            None => Held::Physics,
            Some(_) if self.carries_source() => Held::Source,
            Some(c) if c.view.is_some() => Held::View,
            Some(_) => Held::Colour,
        }
    }

    /// The payload cut to the tiers up to `upto`: without its custom source, then its view, then its colour.
    pub fn cut(&self, upto: Held) -> Payload {
        let mut cut = self.clone();
        if upto < Held::Colour {
            cut.colour = None;
        }
        if let (true, Some(colour)) = (upto < Held::View, &mut cut.colour) {
            colour.view = None;
        }
        if upto < Held::Source {
            for n in cut.colour.iter_mut().flat_map(|c| &mut c.nodes) {
                n.source = None;
            }
        }
        cut
    }

    /// The payload's bytes at each number of tiers.
    pub fn tiered(&self) -> Result<Tiered, PayloadError> {
        let upto = |tier| self.cut(tier).to_bytes();
        Ok(Tiered {
            physics: upto(Held::Physics)?,
            colour: upto(Held::Colour)?,
            view: upto(Held::View)?,
            source: self
                .carries_source()
                .then(|| upto(Held::Source))
                .transpose()?,
        })
    }
}

/// The reading build: its decoder identity and schema, and which shipped ids it has.
pub struct Reader<'a> {
    pub decoder: &'a str,
    pub schema: &'a str,
    /// This build's registry entry `id`: its hash and the registry constants that hash covers; `None` for an id the
    /// build lacks.
    pub entry: &'a dyn Fn(&str) -> Option<EntryIdentity>,
    /// Whether this build ships a node with this `kind` and occupant id.
    pub has_occupant: &'a dyn Fn(&str, &str) -> bool,
}

/// What the reading build knows of one registry entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryIdentity {
    /// The entry hash, a u64 as a decimal string.
    pub hash: String,
    /// The registry constants the hash covers (`tanh_sat`, `eps_m01`, `delta_lambda`, `eps_w`).
    pub constants: Vec<String>,
}

/// One block whose recorded link the reading build cannot stand behind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkProblem {
    /// The block, one of [`BLOCKS`].
    pub block: String,
    /// The link id the record names for it.
    pub id: String,
    /// `None` where the build has no such entry; else the constants its hash covers, to name with the link.
    pub constants: Option<Vec<String>>,
}

/// Why a record is not recreated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The decoder the record was written under is not this build's: a slice config means something only relative to
    /// its decoder, so the record is state present that cannot be recreated.
    DecoderChanged { record: String, reader: String },
    /// A recorded link is unknown to this build or its entry hash differs from this build's entry of that id: exactly
    /// these links, each with the constants its hash covers. `lead` is set when every block mismatches: the constants
    /// all four hashes cover, which may be what changed.
    LinkChanged {
        links: Vec<LinkProblem>,
        lead: Vec<String>,
    },
    /// The record's links and entry hashes do not name the same four blocks.
    LinksMalformed(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::DecoderChanged { record, reader } => write!(
                f,
                "state present, cannot recreate: the decoder changed (record {record}, this build {reader})"
            ),
            Refusal::LinkChanged { links, lead } => {
                write!(f, "state present, cannot recreate:")?;
                if !lead.is_empty() {
                    write!(
                        f,
                        " every link differs, so one of {} may be what changed;",
                        lead.join(", ")
                    )?;
                }
                for l in links {
                    match &l.constants {
                        None => write!(f, " {} link `{}` is not in this build;", l.block, l.id)?,
                        Some(c) => write!(
                            f,
                            " {} link `{}` changed (its entry, or {});",
                            l.block,
                            l.id,
                            c.join(", ")
                        )?,
                    }
                }
                Ok(())
            }
            Refusal::LinksMalformed(why) => {
                write!(f, "state present, cannot recreate: the record's links are unreadable ({why})")
            }
        }
    }
}

impl std::error::Error for Refusal {}

/// A colouring the record or the reading build does not have, said aloud.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// The record holds no colour: the default stain is drawn.
    NoColour,
    /// The record holds no view: the overlays, playhead and hover are the defaults.
    NoView,
    /// A custom node's source was not embedded: the node is drawn with its slot empty.
    NoSource { node: u32, kind: String },
    /// This build has no such occupant: the node is drawn with its slot's default.
    Unknown {
        node: u32,
        kind: String,
        unknown: String,
    },
}

impl std::fmt::Display for Fallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fallback::NoColour => f.write_str("colour not embedded, drawn with the default stain"),
            Fallback::NoView => f.write_str("view not embedded, overlays and playhead at their defaults"),
            Fallback::NoSource { node, kind } => write!(
                f,
                "colour node {node} ({kind}): custom source not embedded, drawn without it"
            ),
            Fallback::Unknown {
                node,
                kind,
                unknown,
            } => write!(
                f,
                "colour node {node} ({kind}): `{unknown}` is not in this build, drawn with the slot's default"
            ),
        }
    }
}

/// What recreating a record restores.
#[derive(Clone, Debug, PartialEq)]
pub struct Recreation {
    /// The compute fast-math setting, as the record had it.
    pub fast_math: FastMath,
    /// Every colouring that falls back, each to be shown.
    pub fallbacks: Vec<Fallback>,
    /// Whether a stored payload the record holds may be reused: only under the schema version it was written by. Across
    /// a schema change that left the links alone the view re-integrates instead.
    pub reuse_stored: bool,
}

impl Payload {
    /// Recreates the record under `reader`, or refuses it. The decoder is checked first and alone decides a refusal on
    /// the decode's account; each recorded link is then checked against its entry hash. A colour id the
    /// reader lacks is not a refusal: it is listed in [`Recreation::fallbacks`].
    pub fn recreate(&self, reader: &Reader<'_>) -> Result<Recreation, Refusal> {
        if self.build.decoder != reader.decoder {
            return Err(Refusal::DecoderChanged {
                record: self.build.decoder.clone(),
                reader: reader.decoder.to_owned(),
            });
        }
        self.check_links(&self.build.entries, reader)?;
        let reuse_stored = self.build.schema == reader.schema;
        let fallbacks = match &self.colour {
            None => vec![Fallback::NoColour],
            Some(colour) => colour
                .nodes
                .iter()
                .filter_map(|n| fallback(n, reader))
                .chain(colour.view.is_none().then_some(Fallback::NoView))
                .collect(),
        };
        Ok(Recreation {
            fast_math: self.sim.fast_math,
            fallbacks,
            reuse_stored,
        })
    }

    /// Each block's recorded link against this build's entry of that id.
    fn check_links(
        &self,
        entries: &BTreeMap<String, String>,
        reader: &Reader<'_>,
    ) -> Result<(), Refusal> {
        let keys: Vec<&str> = entries.keys().map(String::as_str).collect();
        let mut sorted = BLOCKS;
        sorted.sort_unstable();
        if keys != sorted {
            return Err(Refusal::LinksMalformed(format!(
                "entry hashes for {keys:?}, not the four blocks"
            )));
        }
        let mut problems = Vec::new();
        let mut covered: Vec<Vec<String>> = Vec::new();
        for block in BLOCKS {
            let id = self.slice.blocks[block]["id"].as_str().ok_or_else(|| {
                Refusal::LinksMalformed(format!("the {block} block names no link id"))
            })?;
            match (reader.entry)(id) {
                None => problems.push(LinkProblem {
                    block: block.to_owned(),
                    id: id.to_owned(),
                    constants: None,
                }),
                Some(mine) => {
                    covered.push(mine.constants.clone());
                    if mine.hash != entries[block] {
                        problems.push(LinkProblem {
                            block: block.to_owned(),
                            id: id.to_owned(),
                            constants: Some(mine.constants),
                        });
                    }
                }
            }
        }
        if problems.is_empty() {
            return Ok(());
        }
        let lead = if problems.len() == BLOCKS.len() && covered.len() == BLOCKS.len() {
            covered[0]
                .iter()
                .filter(|c| covered.iter().all(|k| k.contains(c)))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        Err(Refusal::LinkChanged {
            links: problems,
            lead,
        })
    }
}

/// What `n` is drawn with instead under `reader`, if not itself.
fn fallback(n: &Node, reader: &Reader<'_>) -> Option<Fallback> {
    if n.source.is_some() {
        return None;
    }
    if n.custom {
        return Some(Fallback::NoSource {
            node: n.id,
            kind: n.kind.clone(),
        });
    }
    let id = n.occupant.as_ref()?;
    (!(reader.has_occupant)(&n.kind, id)).then(|| Fallback::Unknown {
        node: n.id,
        kind: n.kind.clone(),
        unknown: id.clone(),
    })
}
