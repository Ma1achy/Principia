//! The four known orbits and the sweep along a row (`principia_listen.md` §12).

use engine::contract::sample::{Sample, Start};
use engine::contract::sim_config::SimConfig;
use engine::inspector::sonify::start_at;

/// The known orbits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    Eight,
    EightPerturbed,
    Burrau,
    Lagrange,
}

impl Known {
    pub const ALL: [Known; 4] = [
        Known::Eight,
        Known::EightPerturbed,
        Known::Burrau,
        Known::Lagrange,
    ];

    /// Its button.
    pub fn label(self) -> &'static str {
        match self {
            Known::Eight => "figure-eight",
            Known::EightPerturbed => "figure-eight 1 %",
            Known::Burrau => "Burrau 3:4:5",
            Known::Lagrange => "Lagrange",
        }
    }

    /// Its start: total mass 1, `G = 1`, about its centre of mass.
    pub fn start(self) -> Start {
        let third = 1.0 / 3.0;
        let (m, r, p) = match self {
            Known::Eight | Known::EightPerturbed => {
                let r = [-0.97000436, 0.24308753];
                // The published velocities are at unit masses; at a third of each, time runs √3 slower.
                let s = 1.0 / libm::sqrt(3.0);
                let v = [-0.93240737 * s, -0.86473146 * s];
                let half = [-0.5 * v[0], -0.5 * v[1]];
                let kick = if self == Known::EightPerturbed {
                    1.01
                } else {
                    1.0
                };
                let v = [[half[0] * kick, half[1]], half, v];
                (
                    [third; 3],
                    [r, [-r[0], -r[1]], [0.0; 2]],
                    v.map(|v| v.map(|x| x * third)),
                )
            }
            Known::Burrau => {
                let m = [3.0, 4.0, 5.0].map(|m| m / 12.0);
                let r = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]];
                let c: [f64; 2] =
                    std::array::from_fn(|k| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>());
                (m, r.map(|r| [r[0] - c[0], r[1] - c[1]]), [[0.0; 2]; 3])
            }
            Known::Lagrange => {
                let omega = libm::sqrt(1.0 / (3.0 * libm::sqrt(3.0)));
                let r = [0.0, 1.0, 2.0].map(|i| {
                    let a = 2.0 * core::f64::consts::PI * i / 3.0;
                    [libm::cos(a), libm::sin(a)]
                });
                let p = r.map(|r| [-omega * r[1] * third, omega * r[0] * third]);
                ([third; 3], r, p)
            }
        };
        Start {
            m,
            r,
            p,
            degenerate: None,
        }
    }
}

/// The sample of an orbit not integrated yet, for the engine side to integrate from its `start`.
pub fn unread(start: Start) -> Sample {
    Sample {
        at: [0.5; 2],
        ic: [0.0; 8],
        start,
        fate: None,
        t_end: None,
        ftle: None,
        e0: 0.0,
        f2_word: String::new(),
        substeps: 0,
        min_separation: 0.0,
        energy_drift: 0.0,
        path_t: 0.0,
        shape: Vec::new(),
        bodies: Default::default(),
    }
}

/// The seconds a sweep may take.
pub const SECONDS: std::ops::RangeInclusive<f64> = 3.0..=30.0;

/// The view's edges a sweep keeps off.
const EDGE: f64 = 0.02;

/// The seconds from one point to the next.
const STEP: f64 = 0.060;

/// A sweep along a row of the view, from one side to the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    /// The time it began.
    began: f64,
    /// The row, `t` of the figure.
    row: f64,
    /// How long it takes, in seconds.
    seconds: f64,
}

impl Sweep {
    /// A sweep begun at `now` along `row`, the middle where there is none.
    pub fn begin(now: f64, row: Option<f64>, seconds: f64) -> Self {
        Self {
            began: now,
            row: row.unwrap_or(0.5).clamp(EDGE, 1.0 - EDGE),
            seconds,
        }
    }

    /// The figure point it is at, none once it is over.
    pub fn at(&self, now: f64) -> Option<[f64; 2]> {
        let steps = libm::floor((now - self.began).max(0.0) / STEP + 1e-6);
        let along = steps * STEP / self.seconds;
        (along <= 1.0 + 1e-9).then(|| [EDGE + (1.0 - 2.0 * EDGE) * along.min(1.0), self.row])
    }

    /// The start it hears now.
    pub fn start(&self, sim: &SimConfig, now: f64) -> Option<Start> {
        start_at(sim, self.at(now)?).ok()
    }
}
