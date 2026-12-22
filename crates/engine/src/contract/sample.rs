//! The sample under the cursor (gui_state_contract §2; R-72, R-390 "Contract fields"): GUI-sized, what the hover
//! label (render_gui_spec §G2) and the Trajectory panel's "under cursor" tab read for the IC at the cursor
//! ([`Hover`](crate::contract::render_state::Hover)). The engine integrates that IC on the CPU (trajectory_viewing §3)
//! and summarises it across; the path it draws on the figure, the hover trace, stays engine-side, drawn by the
//! compositor. The real engine's is TASK-M8-10's and TASK-M8-11's; until then its snapshot carries none.

use kernel::decode::{decode, degenerate, Degenerate, Ic};
use kernel::generated::links::Defaults;
use serde::{Deserialize, Serialize};

use crate::contract::sim_config::Latent;

/// The state an orbit starts from, in plain numbers, as a snapshot carries it to the page.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Start {
    /// The masses.
    #[serde(with = "crate::wasm::wide")]
    pub m: [f64; 3],
    /// The positions.
    #[serde(with = "crate::wasm::wide")]
    pub r: [[f64; 2]; 3],
    /// The momenta.
    #[serde(with = "crate::wasm::wide")]
    pub p: [[f64; 2]; 3],
    /// Why its decode is degenerate, if it is, as the reason's place in [`degenerate::ALL`]: the march refuses some of
    /// those.
    pub degenerate: Option<u32>,
}

impl Start {
    /// The start at the state `ic`, as it was decoded.
    pub fn new(ic: &Ic<f64>, degenerate: Option<Degenerate>) -> Self {
        Self {
            m: ic.m,
            r: ic.r,
            p: ic.p,
            degenerate: degenerate.map(|why| why as u32),
        }
    }

    /// The start at the latent point `z` under the default links.
    pub fn of_latent(z: Latent) -> Self {
        let out = decode::<Defaults, f64>(&kernel::decode::Latent::new(z));
        Self::new(&out.ic, out.degenerate)
    }

    /// The state.
    pub fn ic(&self) -> Ic<f64> {
        Ic {
            m: self.m,
            r: self.r,
            p: self.p,
        }
    }

    /// Why its decode is degenerate, if it is.
    pub fn degenerate(&self) -> Option<Degenerate> {
        let why = self.degenerate?;
        degenerate::ALL.into_iter().find(|d| *d as u32 == why)
    }

    /// Whether every number in it is finite.
    pub fn is_finite(&self) -> bool {
        self.m
            .iter()
            .chain(self.r.as_flattened())
            .chain(self.p.as_flattened())
            .all(|x| x.is_finite())
    }
}

/// One sample: the IC at a point of the figure and its orbit, summarised (gui_state_contract §2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// The figure point it is the IC of, `(s, t)`, as the hover gave it.
    #[serde(with = "crate::wasm::wide")]
    pub at: [f64; 2],
    /// Its IC, `z(s, t)` (chart_decoder_contract Part 3).
    #[serde(with = "crate::wasm::wide")]
    pub ic: Latent,
    /// The state its orbit starts from. Don't march `ic` for this orbit: `ic` is this state's encode under the default
    /// links, which clamps what they don't reach, and a decode under other links or a hold is another state.
    pub start: Start,
    /// Its fate once decided at the playhead, a terminal `state` or `bounded` at the horizon (payload §2): the display
    /// name of its `state` and `detail`, 1-based ("escape body 1", "collision 1–2", "bounded"), from the one conversion
    /// function ([`crate::contract::display::name`]; R-449). `None` while it is still interacting.
    pub fate: Option<String>,
    /// The time its fate was decided, `t_end`; `None` while it is still interacting.
    #[serde(with = "crate::wasm::wide")]
    pub t_end: Option<f64>,
    /// Its finite-time Lyapunov exponent, FTLE; none where the engine did not compute it (the real hover does not).
    #[serde(with = "crate::wasm::wide")]
    pub ftle: Option<f64>,
    /// Its energy `E₀`.
    #[serde(with = "crate::wasm::wide")]
    pub e0: f64,
    /// Its F₂ word, as the symbolic-dynamics contract writes it.
    pub f2_word: String,
    /// The integrator's substeps so far (R-329: a count is an explicit u64).
    #[serde(with = "crate::wasm::wide")]
    pub substeps: u64,
    /// The minimum pairwise separation so far.
    #[serde(with = "crate::wasm::wide")]
    pub min_separation: f64,
    /// The relative energy drift so far, `|ΔE/E|`.
    #[serde(with = "crate::wasm::wide")]
    pub energy_drift: f64,
    /// How far in `t` the paths below run: from 0 to this, in equal steps of `t`.
    #[serde(with = "crate::wasm::wide")]
    pub path_t: f64,
    /// The shape-sphere path, `(θ, φ)` in radians, `θ` the azimuth and `φ` the polar angle, `n = (sin φ cos θ,
    /// sin φ sin θ, cos φ)` (chart_reference §3.3).
    #[serde(with = "crate::wasm::wide")]
    pub shape: Vec<[f64; 2]>,
    /// The three bodies' paths in real space, centre-of-mass frame, each `(x, y)`, body `k`'s at index `k`, 0-based
    /// (R-22); shown as body `k + 1` ([`crate::contract::display::body_name`]; R-449).
    #[serde(with = "crate::wasm::wide")]
    pub bodies: [Vec<[f64; 2]>; 3],
}
