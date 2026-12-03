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

/// The latent's length: `z₀`, `q₁`, `q₂` and `z_locked` are 8-vectors (chart_decoder_contract Part 2).
pub const LATENT_LEN: usize = 8;

/// The format this build writes and reads: the record's fields as they stand, the escape group (`sim.escape`) and the
/// chart's definition and edge kinds (`slice.chart`) included.
pub const FORMAT: &str = "principia-image-record-v2";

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
    /// The colour spec.
    pub colour: Colour,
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
}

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
    /// The compute shaders' fast-math setting.
    pub fast_math: FastMath,
    /// The escape rule and the stop option.
    pub escape: Escape,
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
    /// An ejected node's WGSL source; `None` for every shipped node.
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
        for n in &self.colour.nodes {
            floats.extend(
                n.params
                    .values()
                    .flatten()
                    .map(|&x| ("a colour parameter", x)),
            );
        }
        if let Some(b) = &self.colour.brightness {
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

    /// Whether the record's header must say it carries source: some node is ejected WGSL.
    pub fn carries_source(&self) -> bool {
        self.colour.nodes.iter().any(|n| n.source.is_some())
    }
}

/// The reading build: its decoder identity and schema, and which shipped ids it has.
pub struct Reader<'a> {
    pub decoder: &'a str,
    pub schema: &'a str,
    /// Whether this build ships a node with this `kind` and occupant id.
    pub has_occupant: &'a dyn Fn(&str, &str) -> bool,
}

/// Why a record is not recreated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The decoder the record was written under is not this build's: a slice config means something only relative to
    /// its decoder, so the record is state present that cannot be recreated.
    DecoderChanged { record: String, reader: String },
    /// The schema differs and the record holds no per-link hashes to show the links unchanged.
    SchemaChanged { record: String, reader: String },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::DecoderChanged { record, reader } => write!(
                f,
                "state present, cannot recreate: the decoder changed (record {record}, this build {reader})"
            ),
            Refusal::SchemaChanged { record, reader } => write!(
                f,
                "state present, cannot recreate: the schema changed (record {record}, this build {reader}), so its links may have"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// A colouring the reading build does not have, said aloud: the node is drawn with its slot's default instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fallback {
    pub node: u32,
    pub kind: String,
    pub unknown: String,
}

impl std::fmt::Display for Fallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "colour node {} ({}): `{}` is not in this build, drawn with the slot's default",
            self.node, self.kind, self.unknown
        )
    }
}

/// What recreating a record restores.
#[derive(Clone, Debug, PartialEq)]
pub struct Recreation {
    /// The compute fast-math setting, as the record had it.
    pub fast_math: FastMath,
    /// Every colouring that falls back, each to be shown.
    pub fallbacks: Vec<Fallback>,
}

impl Payload {
    /// Recreates the record under `reader`, or refuses it. The decoder is checked first and alone decides a refusal on
    /// the decode's account; a record with no per-link hashes is also refused across a schema change. A colour id the
    /// reader lacks is not a refusal: it is listed in [`Recreation::fallbacks`].
    pub fn recreate(&self, reader: &Reader<'_>) -> Result<Recreation, Refusal> {
        if self.build.decoder != reader.decoder {
            return Err(Refusal::DecoderChanged {
                record: self.build.decoder.clone(),
                reader: reader.decoder.to_owned(),
            });
        }
        if self.build.schema != reader.schema {
            return Err(Refusal::SchemaChanged {
                record: self.build.schema.clone(),
                reader: reader.schema.to_owned(),
            });
        }
        let fallbacks = self
            .colour
            .nodes
            .iter()
            .filter_map(|n| match (&n.occupant, &n.source) {
                (Some(id), None) if !(reader.has_occupant)(&n.kind, id) => Some(Fallback {
                    node: n.id,
                    kind: n.kind.clone(),
                    unknown: id.clone(),
                }),
                _ => None,
            })
            .collect();
        Ok(Recreation {
            fast_math: self.sim.fast_math,
            fallbacks,
        })
    }
}
