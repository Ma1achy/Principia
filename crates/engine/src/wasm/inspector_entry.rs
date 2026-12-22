//! The inspector worker: a wasm context of its own, which traces the pixel it is asked for at f64 and posts the trace back,
//! so the march never runs on the page's thread nor in the engine's frame. It holds nothing between requests.
//!
//! The page keeps the newest request only (`web/skeleton/inspector.js`). A march in hand is told to stop through one shared
//! word, the number of the request the page now wants. Without shared memory there is no way in to a running march: it
//! ends, and its answer, no longer the one wanted, is dropped.

use serde::{Deserialize, Serialize};

use crate::contract::sample::Start;
use crate::contract::sim_config::SimConfig;
use crate::hover::{trace, HoverKey, Trace};
use crate::wasm::membrane::{decode, encode, Refused};

/// A pixel to trace: [`HoverKey`]'s fields, by value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: u32,
    pub sim: SimConfig,
    pub size: [u32; 2],
    pub texel: [u32; 2],
    pub budget: Option<u32>,
    pub gap: f64,
    pub view: [f64; 4],
    pub start: Option<Start>,
}

impl Request {
    pub fn new(id: u32, key: &HoverKey) -> Self {
        Self {
            id,
            sim: key.sim.clone(),
            size: key.size.map(|n| n as u32),
            texel: key.texel.map(|n| n as u32),
            budget: key.budget,
            gap: key.gap,
            view: key.view,
            start: key.start,
        }
    }

    pub fn key(&self) -> HoverKey {
        HoverKey {
            sim: self.sim.clone(),
            size: self.size.map(|n| n as usize),
            texel: self.texel.map(|n| n as usize),
            budget: self.budget,
            gap: self.gap,
            view: self.view,
            start: self.start,
        }
    }
}

/// The answer to the request `id`: the trace, or why there is none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub id: u32,
    pub result: Result<Inspected, String>,
}

/// A trace as it crosses: [`Trace`]'s fields under their names, each state as `m`, `r`, `p` in one row of fifteen, the
/// outcome as `[state, detail]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inspected {
    pub texel: [u32; 2],
    #[serde(with = "crate::wasm::wide")]
    pub uv: [f64; 2],
    #[serde(with = "crate::wasm::wide")]
    pub ic: [f64; 15],
    #[serde(with = "crate::wasm::wide")]
    pub ic64: [f64; 15],
    #[serde(with = "crate::wasm::wide")]
    pub times: Vec<f64>,
    #[serde(with = "crate::wasm::wide")]
    pub states: Vec<[f64; 15]>,
    #[serde(with = "crate::wasm::wide")]
    pub points: Vec<Option<[f64; 2]>>,
    #[serde(with = "crate::wasm::wide")]
    pub ink: Vec<f32>,
    pub marks: Vec<(f64, u32)>,
    pub outcome: Option<[u32; 2]>,
    pub complete: bool,
    #[serde(with = "crate::wasm::wide")]
    pub parts_at: Option<f64>,
    pub seams: u32,
    #[serde(with = "crate::wasm::wide")]
    pub steps: u64,
    #[serde(with = "crate::wasm::wide")]
    pub closest: f64,
    pub word: Option<[u32; 4]>,
}

impl From<&Trace> for Inspected {
    fn from(t: &Trace) -> Self {
        let row = |ic: &kernel::decode::Ic<f64>| {
            let pairs = ic.r.iter().chain(&ic.p).flatten();
            let mut all = ic.m.iter().chain(pairs).copied();
            std::array::from_fn(|_| all.next().unwrap_or(f64::NAN))
        };
        Self {
            texel: t.texel.map(|n| n as u32),
            uv: t.uv,
            ic: row(&t.ic),
            ic64: row(&t.ic64),
            times: t.times.clone(),
            states: t.states.iter().map(row).collect(),
            points: t.points.clone(),
            ink: t.ink.clone(),
            marks: t.marks.iter().map(|(t, i)| (*t, *i as u32)).collect(),
            outcome: t.outcome.as_ref().map(|o| [o.state, o.detail]),
            complete: t.complete,
            parts_at: t.parts_at,
            seams: t.seams as u32,
            steps: t.steps,
            closest: t.closest,
            word: t.word,
        }
    }
}

/// Traces the pixel the request `text` asks for, while `wanted` (the number of the request the page now wants) is still
/// its own, and gives the answer's text.
pub fn answer(text: &str, wanted: &dyn Fn() -> Option<u32>) -> Result<String, Refused> {
    let request: Request = decode(text)?;
    let stop = || wanted().is_some_and(|id| id != request.id);
    encode(&Answer {
        id: request.id,
        result: trace(&request.key(), &stop)
            .map(|t| Inspected::from(&t))
            .map_err(|e| e.to_string()),
    })
}
