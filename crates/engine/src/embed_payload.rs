//! The embedded record's payload from the engine's state (`principia_dd_image_embedding.md` §6): the decoder's identity,
//! the payload filled from `SimConfig`, `SimUniforms`, `RenderState` and the choices they do not hold, and the
//! recreate check against this build. The payload's own type and checks are `render::embed::payload`.

use std::collections::BTreeMap;

use kernel::chart::{Chart as _, Latent as LatentChart};
use kernel::decode::{decode, Ic, Latent as Controls};
use kernel::generated::links::{Defaults, NAMES};
use kernel::occupant::{DebugOccupant, Occupant as Stepper, Selection};
use kernel::payload::PAYLOAD_SCHEMA_VERSION;
use kernel::regularisation::pairs::{Choice, HeggieTime, LogHMode};
use ledger::version::fnv1a64;
use render::embed::payload::{
    Brightness, Build, Chart, Colour, Ensemble, EntryIdentity, Escape, FastMath,
    IntegratorOccupant, Node, Payload, Reader, Recreation, Refusal, Sim, Slice, Tier, FORMAT,
    LATENT_LEN,
};
use render::registry;

use crate::chart_record::ChartRecord;
use crate::contract::fast_math::FastMath as EngineFastMath;
use crate::contract::render_state::{NodeKind, Occupant, RenderState};
use crate::contract::sim_config::{Links, SimConfig};
use crate::contract::sim_uniforms::SimUniforms;
use crate::contract::stain::saved::FIELD_ID;
use crate::first_slice::SliceChart;

/// The decoder's identity: the 64-bit FNV-1a of what this build's decode and charts do, not of how they are written.
///
/// It hashes the bits of the decode of 64 fixed latents under the default links (masses, positions and
/// momenta), the same latents placed by the latent chart's plane, and the names of the link entries and of the charts.
/// A change to the decode or the latent chart changes a bit of some output; a build change that leaves them alone, a
/// comment, a renamed helper, a GUI edit, leaves the hash as it was. Don't hash the decode's source text or the
/// commit: either changes with unrelated edits and would refuse records the build can still recreate.
///
/// The plan is unclear here; chose the default links and the latent chart as the probed decode, because a record's
/// other links and charts travel as their ids and parameters, whose per-link hashes are the link-identity task's.
pub fn decoder_identity() -> u64 {
    fingerprint(&|z| decode::<Defaults, f64>(z).ic)
}

/// [`decoder_identity`] with the decode given: the seam a test perturbs to show a decode change alters the hash.
pub fn fingerprint(decode: &dyn Fn(&Controls<f64>) -> Ic<f64>) -> u64 {
    let mut bytes = Vec::new();
    for name in NAMES {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
    }
    for name in [
        <kernel::chart::Latent<f32> as SliceChart>::NAME,
        <kernel::chart::ShapeSphere<f32> as SliceChart>::NAME,
        <kernel::chart::InvariantLE<f32> as SliceChart>::NAME,
    ] {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
    }
    let chart = LatentChart {
        z0: probe(5),
        q1: probe(11),
        q2: probe(17),
    };
    // 64 probes: enough to put every block at a spread of values.
    for i in 0..64 {
        let z = probe(i);
        let (u, v) = ((z[0] + 1.0) / 2.0, (z[1] + 1.0) / 2.0);
        let direct = decode(&Controls::new(z));
        let placed = decode(&chart.map::<f64>(u, v).z);
        for ic in [direct, placed] {
            let words =
                ic.m.into_iter()
                    .chain(ic.r.into_iter().flatten())
                    .chain(ic.p.into_iter().flatten());
            for x in words {
                bytes.extend_from_slice(&x.to_bits().to_le_bytes());
            }
        }
    }
    fnv1a64(&bytes)
}

/// The `i`th probe latent: integers spread over each control's useful range, so no value is a literal in the code.
fn probe(i: u64) -> [f64; LATENT_LEN] {
    std::array::from_fn(|k| {
        let n = (i * 7 + k as u64 * 13 + 3) % 19;
        (n as f64 - 9.0) / 9.0
    })
}

/// A u64 as the payload writes it: sixteen lowercase hex digits.
pub fn hex(x: u64) -> String {
    format!("{x:016x}")
}

/// This build's decoder identity and schema version, as the reader compares them.
fn identity() -> (String, String) {
    (hex(decoder_identity()), hex(PAYLOAD_SCHEMA_VERSION))
}

/// This build's identity as a record of `links` writes it: the decoder identity, the schema version and, for each
/// block, the entry hash of the link it records, a u64 as a decimal string. A link this build's registry lacks has no
/// hash to write, so the record is refused rather than written with a made-up one.
pub fn build_for(links: &Links) -> Result<Build, String> {
    let mut entries = BTreeMap::new();
    for (block, choice) in [
        ("mass", &links.mass),
        ("alpha", &links.alpha),
        ("beta", &links.beta),
        ("momenta", &links.momenta),
    ] {
        let hash = ledger::version::entry_hash(&choice.id).ok_or_else(|| {
            format!(
                "links.{block}: `{}` is not in this build's registry",
                choice.id
            )
        })?;
        entries.insert(block.to_owned(), hash.to_string());
    }
    let (decoder, schema) = identity();
    Ok(Build {
        decoder,
        schema,
        format: FORMAT.to_owned(),
        entries,
    })
}

/// [`build_for`] as the profiler header's `decoder` object: the build hash, the schema version and the entry hashes.
pub fn decoder_record(links: &Links) -> Result<serde_json::Value, String> {
    serde_json::to_value(build_for(links)?).map_err(|e| e.to_string())
}

/// This build's registry entry `id` as the reader compares it.
pub fn entry(id: &str) -> Option<EntryIdentity> {
    let hash = ledger::version::entry_hash(id)?;
    Some(EntryIdentity {
        hash: hash.to_string(),
        constants: ledger::version::entry_constants_named(id)?
            .into_iter()
            .map(str::to_owned)
            .collect(),
    })
}

/// What the payload holds that neither `SimConfig` nor `RenderState` does.
pub struct Settings<'a> {
    /// The wrapper's loop parameters.
    pub uniforms: &'a SimUniforms,
    /// The compute fast-math setting.
    pub fast_math: EngineFastMath,
    /// The ensemble's `E` and `N`.
    pub ensemble: (u32, u32),
    /// The brightness field's polarity and ramp window, where the colouring has a brightness field.
    pub brightness: Option<Brightness>,
    /// The quality settings used, by name.
    pub quality: BTreeMap<String, f64>,
}

/// The payload of `sim` and `render` under `settings`, this build's, for the latent chart with no edge override;
/// [`payload_for`] for any other chart.
pub fn payload(
    sim: &SimConfig,
    render: &RenderState,
    settings: &Settings<'_>,
) -> Result<Payload, String> {
    payload_for(sim, &ChartRecord::default(), render, settings)
}

/// The payload of `sim`, its chart `chart` and `render` under `settings`, this build's: a built-in chart by its id, any
/// other by its full definition (`engine::chart_record`), and the escape group beside the sim settings.
pub fn payload_for(
    sim: &SimConfig,
    chart: &ChartRecord,
    render: &RenderState,
    settings: &Settings<'_>,
) -> Result<Payload, String> {
    let json = |v: &dyn erased::Ser| v.value();
    let u = settings.uniforms;
    let delta = sim.lock.excursion(&sim.plane.z0);
    Ok(Payload {
        build: build_for(&sim.links)?,
        slice: Slice {
            chart: chart_entry(sim, chart)?,
            z0: sim.plane.z0,
            q1: sim.plane.q1,
            q2: sim.plane.q2,
            frame: json(&sim.slice.frame)?,
            lock: sim.lock.locked,
            z_locked: sim.lock.z_locked,
            delta,
            blocks: json(&sim.links)?,
        },
        sim: Sim {
            t_horizon: u.t_horizon,
            dt_macro: u.dt_macro,
            n_max: u.n_max,
            r_sub: u.r_sub,
            gamma_sub: u.gamma_sub,
            r_coll: u.r_coll,
            r_close: u.r_close,
            eps_e: u.eps_e,
            eps_l: u.eps_l,
            tau: u.tau,
            escape_window: u.escape_window,
            integrator: IntegratorOccupant {
                stepper: stepper_id(sim.integrator.pair().stepper).to_owned(),
                regularisation: regularisation_id(sim.integrator.pair().regularisation).to_owned(),
            },
            fast_math: match settings.fast_math {
                EngineFastMath::Off => FastMath::Off,
                EngineFastMath::On => FastMath::On,
            },
            escape: Escape {
                rule: sim.escape.rule.id().to_owned(),
                params: sim.escape.params.clone(),
                stop_on_escape: sim.escape.stop_on_escape,
            },
        },
        ensemble: Ensemble {
            e: settings.ensemble.0,
            n: settings.ensemble.1,
        },
        colour: colour(render, settings.brightness.clone()),
        tier: Tier {
            settings: settings.quality.clone(),
        },
    })
}

/// The payload's chart entry: the record's id, `sim`'s chart params, and the definition and edge kinds the record holds.
///
/// The id is the chart's own: `latent` for the latent chart, a registry chart's name, or `saved`, `blend` or `builder`.
fn chart_entry(sim: &SimConfig, chart: &ChartRecord) -> Result<Chart, String> {
    let text = chart.to_value();
    let take = |key: &str| text.get(key).cloned().unwrap_or(serde_json::Value::Null);
    let edges: [[Option<String>; 2]; 2] =
        serde_json::from_value(take("edges")).map_err(|e| e.to_string())?;
    Ok(Chart {
        id: chart.id(),
        params: erased::Ser::value(&sim.chart)?,
        definition: match take("definition") {
            serde_json::Value::Null => None,
            d => Some(d),
        },
        edges,
    })
}

/// The chart a payload records, read back: a built-in by its id, any other by its definition; refused where the record
/// does not hold what its id says.
pub fn chart_of(payload: &Payload) -> Result<ChartRecord, String> {
    let c = &payload.slice.chart;
    ChartRecord::from_value(serde_json::json!({
        "id": c.id,
        "definition": c.definition,
        "edges": c.edges,
    }))
    .map_err(|e| format!("the record's chart does not read: {e:?}"))
}

/// The escape group a payload records, read back: refused for a rule this build does not have or parameters the rule does
/// not take.
pub fn escape_of(payload: &Payload) -> Result<crate::contract::sim_config::Escape, String> {
    let e = &payload.sim.escape;
    serde_json::from_value(serde_json::json!({
        "rule": e.rule,
        "params": e.params,
        "stop_on_escape": e.stop_on_escape,
    }))
    .map_err(|e| format!("the record's escape rule does not read: {e}"))
}

/// The stain graph as a colour spec: a shipped node by its id and parameters, a custom or pinned node with its source.
fn colour(render: &RenderState, brightness: Option<Brightness>) -> Colour {
    let graph = &render.stain_graph;
    let nodes = graph
        .nodes()
        .map(|n| {
            let (occupant, source) = match &n.occupant {
                Occupant::None => (None, None),
                Occupant::Field(f) => (Some(format!("{FIELD_ID}{f}")), None),
                Occupant::Named(id) => (Some(id.clone()), None),
                Occupant::Custom(text) => (None, Some(text.clone())),
                Occupant::Pinned(p) => (Some(p.id.clone()), Some(p.source.clone())),
            };
            Node {
                id: n.id.0,
                kind: kind_name(n.kind).to_owned(),
                occupant,
                params: n.params.clone(),
                source,
            }
        })
        .collect();
    let wires = graph
        .wires()
        .iter()
        .map(|w| [w.from.0, w.to.0, w.port])
        .collect();
    Colour {
        nodes,
        wires,
        brightness,
    }
}

/// The stepper's id as the record stores it: a fixed table, not the enum's `Debug` text, so renaming a variant never
/// changes what an old record says.
pub fn stepper_id(s: Selection) -> &'static str {
    match s {
        Selection::Debug(DebugOccupant::Euler) => "euler",
        Selection::Production(Stepper::Kdk) => "kdk",
        Selection::Production(Stepper::Yoshida4) => "yoshida4",
        Selection::Production(Stepper::Yoshida6) => "yoshida6",
        Selection::Production(Stepper::Rk4) => "rk4",
    }
}

/// The regularisation's id as the record stores it (see [`stepper_id`]).
pub fn regularisation_id(c: Choice) -> &'static str {
    match c {
        Choice::None => "none",
        Choice::AarsethZare => "aarseth_zare",
        Choice::Heggie(HeggieTime::Eq20) => "heggie_eq20",
        Choice::Heggie(HeggieTime::Eq22) => "heggie_eq22",
        Choice::LogH(LogHMode::LogH) => "logh",
        Choice::LogH(LogHMode::Ttl) => "logh_ttl",
    }
}

fn kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Source => "source",
        NodeKind::Colour => "colour",
        NodeKind::Brightness => "brightness",
        NodeKind::Combiner => "combiner",
        NodeKind::Post => "post",
        NodeKind::Out => "out",
    }
}

/// Whether this build ships a node of `kind` named `id`: a field source by its field, any other by the registry.
fn has_occupant(kind: &str, id: &str) -> bool {
    if id.starts_with(FIELD_ID) {
        return true;
    }
    let slot = match kind {
        "source" => render::assemble::Kind::Source,
        "colour" => render::assemble::Kind::Colour,
        "brightness" => render::assemble::Kind::Brightness,
        "combiner" => render::assemble::Kind::Combiner,
        "post" => render::assemble::Kind::Post,
        "out" => render::assemble::Kind::Out,
        // A kind this build does not have has no occupant to find.
        _ => return false,
    };
    registry::named(slot, id).is_ok()
}

/// Recreates `payload` under this build, or refuses it.
pub fn recreate(payload: &Payload) -> Result<Recreation, Refusal> {
    let (decoder, schema) = identity();
    payload.recreate(&Reader {
        decoder: &decoder,
        schema: &schema,
        entry: &entry,
        has_occupant: &has_occupant,
    })
}

/// A serialisable value, as the JSON the payload's groups carry.
mod erased {
    use serde::Serialize;
    use serde_json::Value;

    pub trait Ser {
        fn value(&self) -> Result<Value, String>;
    }

    impl<T: Serialize> Ser for T {
        fn value(&self) -> Result<Value, String> {
            serde_json::to_value(self).map_err(|e| e.to_string())
        }
    }
}
