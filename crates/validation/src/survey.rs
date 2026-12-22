//! The uniform-grid survey (parity contract § 5): one region computed uniformly (`engine::prebake`) on the GPU at f32 and
//! on the CPU at f32 and f64, and compared on what a survey is quoted for, not sample by sample.
//!
//! **The statistics** ([`compare`]), each a distance between two surveys of one grid size, 0 for equal ones:
//! - the **share** of each outcome class, `|p_a − p_b|`, over every sample;
//! - the **boundary**: the share of the two surveys' boundary texels with none of the other's within [`REACH`] texels;
//! - the **boundary by class**: the same, a boundary texel matched only by one of its own class. Don't drop it for the
//!   plain count, nor the plain count for it: on the zero view the mirror `z_β → −z_β` exchanges bodies 0 and 1, so a
//!   picture upside down, or with those two ids swapped, keeps every share and every edge, and only the class shows it;
//!   and its noise is the larger, so the plain count sees the smaller shift.
//! - the **decay times**: the greatest gap between the two cumulative distributions of when a sample's march ended in a
//!   collision or, under the stop option, an escape (Kolmogorov and Smirnov's distance).
//!
//! **The sampling noise** ([`calibrate`]) is measured, not modelled: [`COPIES`] CPU f32 surveys of the region, each the
//! whole grid shifted by under one spacing, are as many finite samplings of one map. A statistic's threshold is the
//! greatest distance between any two of them, and at least 3 samples of what it counts: a rate that came out 0 can be
//! `3/N` at 95%. Don't use the binomial `√(p(1 − p)/N)`: a grid is no random draw, and its noise on a smooth basin is
//! well under that. The boundary's 3 texels are of one survey's, and its distance is a share of both surveys' together,
//! so where no two surveys differed it allows about 6 stray texels.
//!
//! **The criteria, fixed before the first run.** A statistic is a PASS where the GPU's distance from the CPU f32 survey is
//! at most its threshold. Past it, it is an EXPLAINED DIVERGENCE where the CPU's own f32 and f64 surveys are past it
//! too, on the same statistic, and the GPU's distance is at most [`K`] times theirs: rounding alone moves it so far.
//! Otherwise it is UNEXPLAINED. A share whose threshold is
//! at least the class's own share is marked blind: the class could vanish and pass. A blind share is not quoted.
//!
//! **A quoted share** has first converged: doubling the grid to the size quoted moved it by at most the threshold of the
//! coarser grid ([`Table::converged`]).
//!
//! **What a pass says** is bounded by the thresholds: a fault that moves every statistic by less is not seen. The two
//! surveys share their sample points, so agreement well inside the threshold is expected of a healthy backend. Texels
//! shuffled within a few of their places pass, since on a fine-grained map nearly every one has a boundary texel of its
//! class at hand. So the samples whose class differs ([`differing`]) are counted beside the verdicts, the GPU's next to
//! the f64 survey's: a count, with no threshold, since two samplings of one map share no sample to compare.
//!
//! Island prevalence, the contract's other statistic, is not here: nothing in the engine computes it.
//!
//! **Domain** (pitfalls §10): the zero view, the default pair, the horizons of [`CASES`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use engine::contract::sim_config::SimConfig;
use engine::field::{Cancel, Cpu, FieldBackend, FieldError, Outcome, Stored};
use engine::first_slice::uniforms_for;
use engine::prebake::Prebake;
use kernel::payload::{
    tm_t_end_step, STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE,
    STATE_RUNNING, STATE_SIM_FAILED,
};
use serde::{Deserialize, Serialize};

use crate::three_arm::{edges, march_f64, misplaced, records_of, zero_view, Occupant, K};

/// The surveys the sampling noise is measured over, the centres among them.
pub const COPIES: u32 = 8;

/// How far a boundary texel may be from the other survey's, in texels: the contract's "within a pixel or two".
pub const REACH: usize = 2;

/// The fewest samples a threshold stands for.
pub const LEAST: f64 = 3.0;

/// The samples across one quad of the prebake.
pub const QUAD: usize = 16;

/// One survey's region and march: the zero view to the horizon `t`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Case {
    /// The horizon.
    pub t: f64,
    /// Whether a march ends at its first escape label. Without it an escape has no end time, and the decay times are
    /// the collisions' alone.
    pub stop_on_escape: bool,
}

/// The surveys measured and run.
pub const CASES: [Case; 2] = [
    Case {
        t: 10.0,
        stop_on_escape: false,
    },
    Case {
        t: 50.0,
        stop_on_escape: true,
    },
];

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let on = if self.stop_on_escape {
            "stopping on escape"
        } else {
            "escapes live"
        };
        write!(f, "T = {}, {on}", self.t)
    }
}

impl Case {
    /// The sim key: [`zero_view`]'s.
    pub fn sim(&self) -> SimConfig {
        let mut sim = zero_view(self.t);
        sim.escape.stop_on_escape = self.stop_on_escape;
        sim
    }

    /// The prebake of this case at `n × n` samples.
    pub fn prebake(&self, n: usize) -> Result<Prebake, FieldError> {
        let quads = n / QUAD;
        if !quads.is_power_of_two() || quads * QUAD != n {
            return Err(FieldError::Shape(format!(
                "a survey {n} across: {QUAD} times a power of two"
            )));
        }
        Prebake::new(&self.sim(), quads.trailing_zeros(), QUAD)
    }

    /// The survey at `n × n` samples by `backend`, every sample at copy `copy`'s offset.
    pub fn survey(
        &self,
        backend: &dyn FieldBackend,
        n: usize,
        copy: u32,
    ) -> Result<Survey, FieldError> {
        let stored = self
            .prebake(n)?
            .at_copy(copy)
            .run(backend, &Cancel::new())?
            .ok_or_else(|| FieldError::Shape("a survey with no cancel flag stopped".into()))?;
        Ok(Survey::of(&stored))
    }

    /// The survey at `n × n` samples by the CPU at f64, from the f32 surveys' own starts widened
    /// ([`march_f64`]): arithmetic alone parts it from them.
    ///
    /// The plan is unclear here; chose to march it beside the prebake because a stored record holds f32 values only.
    pub fn survey_f64(&self, n: usize) -> Survey {
        let sim = self.sim();
        let key = uniforms_for(&sim).expect("the zero view's march key");
        let slots = records_of(&sim, n);
        let ends = march_f64(Occupant::Default, &sim, &slots)
            .into_iter()
            .map(|e| {
                let (state, detail) = e.class;
                (Outcome { state, detail }, e.t_end)
            })
            .collect();
        Survey::ended(n, ends, key.loop_values.horizon_steps)
    }
}

/// One survey: what is compared of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Survey {
    n: usize,
    classes: Vec<Outcome>,
    decays: Vec<u32>,
}

impl Survey {
    /// The survey of `n × n` samples ending in `classes`, row by row from the bottom left, and decaying at the ticks
    /// `decays`.
    ///
    /// # Panics
    ///
    /// Where `classes` is not `n²` long.
    pub fn new(n: usize, classes: Vec<Outcome>, mut decays: Vec<u32>) -> Self {
        assert_eq!(classes.len(), n * n, "not an {n} × {n} survey");
        decays.sort_unstable();
        Self { n, classes, decays }
    }

    /// The survey in a square field's records.
    pub fn of(stored: &Stored) -> Self {
        let ends = stored
            .field
            .outcomes
            .iter()
            .zip(&stored.records)
            .map(|(o, r)| (*o, tm_t_end_step(r.sim.times)))
            .collect();
        Self::ended(stored.field.size[0], ends, stored.read.horizon_steps)
    }

    /// The survey of `ends`, each a class and the tick its march ended at, `top` the horizon's tick.
    fn ended(n: usize, ends: Vec<(Outcome, u32)>, top: u32) -> Self {
        let decays = ends
            .iter()
            // An escape under the live label ends at the horizon: its end time is no decay time.
            .filter(|(o, t)| o.state == STATE_COLLISION || (o.state == STATE_ESCAPE && *t < top))
            .map(|(_, t)| *t)
            .collect();
        Self::new(n, ends.into_iter().map(|(o, _)| o).collect(), decays)
    }

    /// The samples across.
    pub fn n(&self) -> usize {
        self.n
    }

    /// Every sample's class, row by row from the bottom left.
    pub fn classes(&self) -> &[Outcome] {
        &self.classes
    }

    /// The decay times in ticks, in order.
    pub fn decays(&self) -> &[u32] {
        &self.decays
    }

    fn share(&self, class: Outcome) -> f64 {
        self.classes.iter().filter(|&&c| c == class).count() as f64 / self.classes.len() as f64
    }

    fn edges(&self) -> Vec<bool> {
        edges(self.n, |i| self.classes[i])
    }
}

/// What two surveys are compared on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Statistic {
    /// The share of the class of this `state` and `detail`.
    Share {
        /// The outcome's state.
        state: u32,
        /// Its detail.
        detail: u32,
    },
    /// The boundary texels far from the other survey's.
    Boundary,
    /// The boundary texels far from any of the other survey's of their own class.
    ClassBoundary,
    /// The decay times' distribution.
    Decay,
}

impl fmt::Display for Statistic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Share { state, detail } => {
                let name = match state {
                    STATE_ESCAPE => "escape",
                    STATE_BOUNDED => "bounded",
                    STATE_COLLISION => "collision",
                    STATE_RUNNING => "running",
                    STATE_SIM_FAILED => "sim_failed",
                    STATE_DECODE_FAILED => "decode_failed",
                    _ => "unknown",
                };
                write!(f, "share of {name}/{detail}")
            }
            Self::Boundary => write!(f, "boundary"),
            Self::ClassBoundary => write!(f, "boundary by class"),
            Self::Decay => write!(f, "decay times"),
        }
    }
}

/// The greatest gap between the cumulative distributions of `a` and `b`, each in order: 0 where both are empty, 1 where
/// one is.
fn gap(a: &[u32], b: &[u32]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return if a.len() == b.len() { 0.0 } else { 1.0 };
    }
    let below = |s: &[u32], x: u32| s.partition_point(|&t| t <= x) as f64 / s.len() as f64;
    a.iter()
        .chain(b)
        .map(|&x| (below(a, x) - below(b, x)).abs())
        .fold(0.0, f64::max)
}

/// Every statistic between `a` and `b`, a share for each class either has.
///
/// # Panics
///
/// Where the grids differ in size.
pub fn compare(a: &Survey, b: &Survey) -> BTreeMap<Statistic, f64> {
    assert_eq!(a.n, b.n, "surveys of two grid sizes");
    let classes: BTreeSet<Outcome> = a.classes.iter().chain(&b.classes).copied().collect();
    let mut out: BTreeMap<Statistic, f64> = classes
        .iter()
        .map(|&c| {
            let of = Statistic::Share {
                state: c.state,
                detail: c.detail,
            };
            (of, (a.share(c) - b.share(c)).abs())
        })
        .collect();
    let (ea, eb) = (a.edges(), b.edges());
    let texels = ea.iter().chain(&eb).filter(|&&e| e).count();
    let far = misplaced(&ea, &eb, a.n, REACH);
    out.insert(Statistic::Boundary, far as f64 / texels.max(1) as f64);
    let of = |s: &Survey, edges: &[bool], class: Outcome| -> Vec<bool> {
        let texels = edges.iter().zip(&s.classes);
        texels.map(|(&e, &c)| e && c == class).collect()
    };
    let far: usize = classes
        .iter()
        .map(|&c| misplaced(&of(a, &ea, c), &of(b, &eb, c), a.n, REACH))
        .sum();
    out.insert(Statistic::ClassBoundary, far as f64 / texels.max(1) as f64);
    out.insert(Statistic::Decay, gap(&a.decays, &b.decays));
    out
}

/// The samples of `a` that end in another class than `b`'s.
///
/// # Panics
///
/// Where the grids differ in size.
pub fn differing(a: &Survey, b: &Survey) -> usize {
    assert_eq!(a.n, b.n, "surveys of two grid sizes");
    let pairs = a.classes.iter().zip(&b.classes);
    pairs.filter(|(x, y)| x != y).count()
}

/// One statistic's calibration.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    /// The statistic.
    pub statistic: Statistic,
    /// The class's share in the survey at the centres; for the others, the texels or decays counted there.
    pub value: f64,
    /// The greatest distance between two of the surveys.
    pub noise: f64,
    /// The greatest distance that is sampling noise.
    pub threshold: f64,
}

/// One case's calibration at one grid size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// The case.
    pub case: Case,
    /// The samples across.
    pub n: usize,
    /// Every statistic the surveys gave.
    pub levels: Vec<Level>,
}

impl Row {
    fn level(&self, statistic: Statistic) -> Option<&Level> {
        self.levels.iter().find(|l| l.statistic == statistic)
    }

    /// `statistic`'s threshold: a class none of the surveys had is allowed what a rate of 0 is.
    pub fn threshold(&self, statistic: Statistic) -> f64 {
        self.level(statistic)
            .map_or(LEAST / (self.n * self.n) as f64, |l| l.threshold)
    }

    /// `statistic`'s value at the centres, 0 for a class none of the surveys had.
    pub fn value(&self, statistic: Statistic) -> f64 {
        self.level(statistic).map_or(0.0, |l| l.value)
    }
}

/// The calibration of `surveys`, the centres' first, as samplings of one map under `case`.
///
/// # Panics
///
/// Where there are fewer than two surveys, or of two grid sizes.
pub fn calibrate(case: Case, surveys: &[Survey]) -> Row {
    assert!(surveys.len() > 1, "no two surveys to compare");
    let mut noise: BTreeMap<Statistic, f64> = BTreeMap::new();
    for (i, a) in surveys.iter().enumerate() {
        for b in &surveys[..i] {
            for (s, d) in compare(a, b) {
                let worst = noise.entry(s).or_insert(0.0);
                *worst = worst.max(d);
            }
        }
    }
    let centres = &surveys[0];
    let samples = centres.classes.len() as f64;
    let texels = centres.edges().iter().filter(|&&e| e).count() as f64;
    let levels = noise
        .into_iter()
        .map(|(statistic, noise)| {
            let (value, counted) = match statistic {
                Statistic::Share { state, detail } => {
                    (centres.share(Outcome { state, detail }), samples)
                }
                Statistic::Boundary | Statistic::ClassBoundary => (texels, texels),
                Statistic::Decay => (centres.decays.len() as f64, centres.decays.len() as f64),
            };
            Level {
                statistic,
                value,
                noise,
                threshold: noise.max(LEAST / counted.max(LEAST)),
            }
        })
        .collect();
    Row {
        case,
        n: centres.n,
        levels,
    }
}

/// The calibration `case` gives at `n × n` samples: [`COPIES`] CPU f32 surveys.
pub fn measure(case: Case, n: usize) -> Result<Row, FieldError> {
    let surveys = (0..COPIES)
        .map(|copy| case.survey(&Cpu, n, copy))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(calibrate(case, &surveys))
}

/// The committed calibration.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// Every case at every size measured.
    pub rows: Vec<Row>,
}

impl Table {
    /// The row of `case` at `n`.
    pub fn row(&self, case: Case, n: usize) -> Option<&Row> {
        self.rows.iter().find(|r| r.case == case && r.n == n)
    }

    /// Whether the share `statistic` of `case` has converged at `n`: doubling the grid to `n` moved it by at most the
    /// threshold at `n/2`. `None` where either size is not measured.
    pub fn converged(&self, case: Case, n: usize, statistic: Statistic) -> Option<bool> {
        let (fine, coarse) = (self.row(case, n)?, self.row(case, n / 2)?);
        let moved = (fine.value(statistic) - coarse.value(statistic)).abs();
        Some(moved <= coarse.threshold(statistic))
    }
}

/// What a statistic says of the GPU's survey ([the module](self)'s criteria).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Within the sampling noise.
    Pass,
    /// Past it, and the CPU's own two precisions are too, at least 1/[`K`] as far apart.
    Explained,
    /// Past it, and they are not.
    Unexplained,
}

/// One statistic judged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// The statistic.
    pub statistic: Statistic,
    /// The GPU's distance from the CPU f32 survey.
    pub distance: f64,
    /// The CPU f64 survey's distance from it.
    pub rounding: f64,
    /// The threshold.
    pub threshold: f64,
    /// The verdict.
    pub verdict: Verdict,
    /// Whether the threshold covers the class's whole share.
    pub blind: bool,
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let verdict = match self.verdict {
            Verdict::Pass => "PASS",
            Verdict::Explained => "EXPLAINED DIVERGENCE",
            Verdict::Unexplained => "UNEXPLAINED",
        };
        write!(
            f,
            "{}: {verdict}: GPU f32 to CPU f32 {:.5}, allowed {:.5}; CPU f64 to CPU f32 {:.5}{}",
            self.statistic,
            self.distance,
            self.threshold,
            self.rounding,
            if self.blind {
                " (blind: the class could vanish and pass)"
            } else {
                ""
            }
        )
    }
}

/// The survey `gpu` judged against the CPU's at f32 and f64 under `row`.
pub fn judge(gpu: &Survey, cpu: &Survey, cpu_f64: &Survey, row: &Row) -> Result<Vec<Line>, String> {
    if [gpu, cpu, cpu_f64].iter().any(|s| s.n != row.n) {
        return Err(format!("a survey is not {} across, the row's size", row.n));
    }
    let rounding = compare(cpu_f64, cpu);
    Ok(compare(gpu, cpu)
        .into_iter()
        .map(|(statistic, distance)| {
            let threshold = row.threshold(statistic);
            let rounding = rounding.get(&statistic).copied().unwrap_or(0.0);
            let verdict = if distance <= threshold {
                Verdict::Pass
            } else if rounding > threshold && distance <= K * rounding {
                Verdict::Explained
            } else {
                Verdict::Unexplained
            };
            Line {
                statistic,
                distance,
                rounding,
                threshold,
                verdict,
                blind: matches!(statistic, Statistic::Share { .. })
                    && threshold >= row.value(statistic),
            }
        })
        .collect())
}
