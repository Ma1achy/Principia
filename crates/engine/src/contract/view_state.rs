//! The ViewState record (REQ-SYS-011; chart_decoder_contract Part 2.5, "Integrity: the link is part of the experiment",
//! and Part 4, "The operation table"): what an export writes so any chart, tilted or not, restores exactly and a
//! figure's provenance pins its links. It is `SimConfig`'s canonical serialisation (`sim`), `(z₀, q₁, q₂)`, the chart
//! params (the nonlinear chart's window among them), each block's link id and tunable parameter values, the escape rule
//! and the stop option all ride in it, and beside it the chart as [`ChartRecord`] holds it (`chart`): a built-in
//! chart by its id, a saved, blended or Chart builder chart by its full definition, and the per-edge kinds. The record
//! names the format it is written in (`schema`).
//!
//! [`restore`] is the inverse: it reads the text back, bitwise (the canonical numbers are the shortest that read back
//! to the same `f64`), and refuses a record of another format by that format's name, before it reads a field, then one
//! whose links do not each name a registry entry with exactly that entry's parameters
//! ([`Links::check`](super::sim_config::Links::check)): a parameter stripped from a record is never read back under a
//! default.

use serde::Serialize;
use serde_json::Value;

use crate::chart_record::{ChartRecord, RecordText};
use crate::contract::canonical;
use crate::contract::sim_config::SimConfig;

/// The format a record written by this build names: `sim` holds the escape group, the quality group (the split
/// threshold `tau` and the Potato and Low add-ons), each curved chart's tilt and the held `K`'s warp on Burrau θ × L_z
/// (`held_k`), the compute math mode and the collision radius, `chart` the chart's definition. A
/// `principia-view-state-v6` record has no collision radius, a `principia-view-state-v5` record no math mode, a `principia-view-state-v4` record no add-ons, a
/// `principia-view-state-v3` record no `held_k`, and a `principia-view-state-v2` record no `tau`; each is refused by its
/// name: don't give any of these fields a serde default to read them, since `sim_config.rs` defaults no field.
pub const SCHEMA_ID: &str = "principia-view-state-v7";

/// The format of a record with no `schema` member: a bare `SimConfig`, which has no escape group or chart definition.
pub const FIRST_SCHEMA: &str = "principia-view-state-v1";

#[derive(Serialize)]
struct Record<'a> {
    schema: &'static str,
    sim: &'a SimConfig,
    // Typed, not a `Value`: the canonical text writes a `Value`'s integers as strings.
    chart: RecordText,
}

/// The ViewState record of `sim` with the latent chart and no edge override: its canonical serialisation.
pub fn export(sim: &SimConfig) -> Result<String, canonical::Error> {
    export_chart(sim, &ChartRecord::default())
}

/// The ViewState record of `sim` and its chart `chart`.
pub fn export_chart(sim: &SimConfig, chart: &ChartRecord) -> Result<String, canonical::Error> {
    canonical::to_string(&Record {
        schema: SCHEMA_ID,
        sim,
        chart: chart.text(),
    })
}

/// The format `record` names, [`FIRST_SCHEMA`] where it names none; `Err` for a text that is not a JSON object.
pub fn schema_of(record: &Value) -> Result<String, String> {
    let object = record
        .as_object()
        .ok_or("the ViewState record does not restore: it is not an object")?;
    match object.get("schema") {
        None => Ok(FIRST_SCHEMA.to_owned()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => {
            Err("the ViewState record does not restore: its schema is not a name".to_owned())
        }
    }
}

/// The `SimConfig` a ViewState record holds; `Err`, naming why, for a text that is not one, a record of another format
/// (named), a group or field missing or unknown, or links the registry cannot read as written. The chart it carries is
/// [`restore_chart`]'s.
pub fn restore(record: &str) -> Result<SimConfig, String> {
    restore_chart(record).map(|(sim, _)| sim)
}

/// The `SimConfig` and the chart a ViewState record holds; refused as [`restore`] refuses.
pub fn restore_chart(record: &str) -> Result<(SimConfig, ChartRecord), String> {
    let mut value: Value = serde_json::from_str(record)
        .map_err(|e| format!("the ViewState record does not restore: {e}"))?;
    // Name the format before any field is read: a record of another format lacks the groups this one has, and a typed
    // read would say only that a field is missing.
    let schema = schema_of(&value)?;
    if schema != SCHEMA_ID {
        return Err(format!(
            "the ViewState record does not restore: it is `{schema}`, and this build reads `{SCHEMA_ID}`"
        ));
    }
    let object = value.as_object_mut().expect("schema_of read an object");
    let mut take = |name: &str| {
        object
            .remove(name)
            .ok_or_else(|| format!("the ViewState record does not restore: no `{name}`"))
    };
    let (sim, chart) = (take("sim")?, take("chart")?);
    if let Some(extra) = object.keys().find(|k| *k != "schema") {
        return Err(format!(
            "the ViewState record does not restore: unknown member `{extra}`"
        ));
    }
    let sim = serde_json::from_value(sim)
        .map_err(|e| format!("the ViewState record does not restore: {e}"))?;
    let chart = ChartRecord::from_value(chart)
        .map_err(|e| format!("the ViewState record does not restore: {e:?}"))?;
    Ok((sim, chart))
}
