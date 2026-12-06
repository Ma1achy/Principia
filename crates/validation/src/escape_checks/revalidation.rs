//! `cargo xtask gate escape-revalidation` and `cargo xtask gate escape-precision`: the escape rule's precision and
//! recall re-measured with `E_rel` against check 2's independent ground truth (pitfalls §2.2).
//!
//! **`escape-revalidation`** ([`EscapeRevalidationGate`]): an input names a slice or two and a rule; it passes where the
//! precision is at least the gate's threshold over at least [`check2::MIN_DECIDED_FIRINGS`] decided firings and, for the
//! detector, the replay at the register's rule is the detector's own firing on every trajectory
//! ([`replay::reproduces`]). Recall is recorded, not judged: late rather than wrong.
//!
//! **`escape-precision`** ([`EscapePrecisionGate`]): on the re-validation set, the firings whose ground truth is bound
//! (or another body's escape) are counted; it passes where that count is at most the gate's threshold, `0`. Its
//! controls are criteria that fire earlier: a larger `tau`, and the pre-fix energy-and-receding rule. Each has false
//! positives, so each fails.

use std::sync::{Arc, OnceLock};

use serde::Deserialize;

use kernel::generated::links::Defaults;

use crate::gate::{Gate, GateConfig, GateReport, RegionCount, Regions, Verdict};

use super::check2::{self, Tally};
use super::gate::{energy_receding, Marched};
use super::march::{self, PostEscape};
use super::replay::{self, Rule};
use super::tau_gap::{self, Slice};
use super::GroundTruthOccupant;

/// `escape-revalidation`'s name.
pub const REVALIDATION_NAME: &str = "escape-revalidation";
/// `escape-precision`'s name.
pub const PRECISION_NAME: &str = "escape-precision";

/// The pixels per side of the re-validation set (the sample of record, fixed before it was run).
pub const REVALIDATION_N: usize = 64;

/// The re-validation set, check 2's populations: `config_stability` at its own `r_coll`, `config_basin` at 0 (at its
/// own `r_coll = 0.02` every `config_basin` march ends in a collision by `t = 0.25`, which would leave nothing to
/// score), and `deep interior` at check 3's.
pub fn revalidation_slices() -> [Slice; 3] {
    [
        Slice {
            slice: "config_stability".into(),
            n: REVALIDATION_N,
            r_coll: None,
        },
        Slice {
            slice: "config_basin".into(),
            n: REVALIDATION_N,
            r_coll: Some(0.0),
        },
        Slice {
            slice: "deep_interior".into(),
            n: REVALIDATION_N,
            r_coll: Some(super::check3::R_COLL),
        },
    ]
}

/// Which firings an input scores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scored {
    /// The detector as it is.
    Detector,
    /// The rule replayed at a `tau` and window.
    Replay(Rule),
    /// The pre-fix rule, `E_rel > 0` and receding.
    EnergyReceding,
}

/// An input of either gate.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    description: String,
    populations: Vec<Slice>,
    /// `detector`, `replay` or `energy_receding`.
    rule: String,
    /// For `replay`: the `tau`; null for the register's.
    #[serde(default)]
    tau: Option<f64>,
    /// For `replay`: the window; null for the register's.
    #[serde(default)]
    window: Option<f64>,
}

impl Input {
    fn scored(&self) -> Result<Scored, String> {
        match self.rule.as_str() {
            "detector" => Ok(Scored::Detector),
            "energy_receding" => Ok(Scored::EnergyReceding),
            "replay" => Ok(Scored::Replay(Rule {
                tau: self.tau.unwrap_or(Rule::register().tau),
                window: self.window.unwrap_or(Rule::register().window),
            })),
            other => Err(format!(
                "no rule `{other}` (detector, replay, energy_receding)"
            )),
        }
    }
}

/// `m`'s marches under `scored`.
pub fn firings(m: &Marched, scored: Scored) -> Vec<PostEscape> {
    match scored {
        Scored::Detector => m.runs.clone(),
        Scored::Replay(rule) => replay::all_under(&m.runs, &m.pop.ics, rule),
        Scored::EnergyReceding => m.runs.iter().map(energy_receding).collect(),
    }
}

/// How many of `m`'s trajectories the replay at the register's rule does not reproduce, with the first.
pub fn unreproduced(m: &Marched) -> (usize, Option<String>) {
    let bad: Vec<String> = m
        .runs
        .iter()
        .zip(&m.pop.ics)
        .enumerate()
        .filter_map(|(i, (r, ic))| {
            replay::reproduces(r, ic)
                .err()
                .map(|e| format!("pixel {i}: {e}"))
        })
        .collect();
    (bad.len(), bad.into_iter().next())
}

/// A tally's line.
pub fn tally_line(t: &Tally) -> String {
    let fmt = |x: Option<f64>| x.map_or("none".into(), |x| format!("{x:.4}"));
    format!(
        "TP {} FP {} FN {} (of which fired later: {}) TN {}; censored {} fired, {} not; precision {}, recall {}",
        t.tp,
        t.fp,
        t.fn_,
        t.fn_late,
        t.tn,
        t.fired_censored,
        t.censored,
        fmt(t.precision()),
        fmt(t.recall())
    )
}

/// Sums tallies.
pub fn sum(ts: &[Tally]) -> Tally {
    ts.iter().fold(Tally::default(), |a, t| Tally {
        n: a.n + t.n,
        tp: a.tp + t.tp,
        fp: a.fp + t.fp,
        fired_censored: a.fired_censored + t.fired_censored,
        fn_: a.fn_ + t.fn_,
        fn_late: a.fn_late + t.fn_late,
        tn: a.tn + t.tn,
        censored: a.censored + t.censored,
    })
}

/// An input's populations marched, and its rule.
fn read(
    name: &str,
    fixture: &serde_json::Value,
) -> Result<(Input, Scored, Vec<Arc<Marched>>), String> {
    let input = Input::deserialize(fixture).map_err(|e| format!("refused: {name}: {e}"))?;
    let scored = input
        .scored()
        .map_err(|e| format!("refused: {name}: {e}"))?;
    if input.populations.is_empty() {
        return Err(format!("refused: {name}: no population"));
    }
    let pops = input
        .populations
        .iter()
        .map(Slice::marched)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("refused: {name}: {e}"))?;
    Ok((input, scored, pops))
}

/// `escape-revalidation` (the module's note).
pub struct EscapeRevalidationGate;

impl Gate for EscapeRevalidationGate {
    fn name(&self) -> &'static str {
        REVALIDATION_NAME
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let (input, scored, pops) = read(name, fixture)?;
        let mut scatter = vec![format!("rule {scored:?}")];
        let mut negative = Vec::new();
        let mut tallies = Vec::new();
        let mut reproduced = true;
        for m in &pops {
            let runs = firings(m, scored);
            let scores = check2::score(&m.pop, &runs);
            scatter.push(check2::report(m.pop.name, &m.pop, &runs, &scores));
            let t = check2::tally(&scores, false);
            if scored == Scored::Detector {
                let (bad, first) = unreproduced(m);
                reproduced &= bad == 0;
                negative.push(format!(
                    "{}: the replay at the register's rule is the detector's own firing on {} of {} trajectories{}",
                    m.pop.name,
                    m.runs.len() - bad,
                    m.runs.len(),
                    first.map_or(String::new(), |f| format!(" (first: {f})"))
                ));
            }
            tallies.push(t);
        }
        let all = sum(&tallies);
        let verdict = check2::judge(&all, config.threshold.value);
        scatter.push(format!("pooled: {}", tally_line(&all)));
        negative.push(match &verdict {
            Ok(line) => format!("{line}: met"),
            Err(line) => format!("{line}: not met"),
        });
        let pass = verdict.is_ok() && reproduced;
        Ok(GateReport {
            gate: REVALIDATION_NAME.to_owned(),
            input: name.to_owned(),
            description: input.description,
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            threshold: config.threshold.clone(),
            scatter,
            regions: Some(Regions {
                count: RegionCount::Recorded((all.tp + all.fp) as u32),
                minimum: config.min_regions.clone(),
            }),
            negative_results: negative,
        })
    }
}

/// `escape-precision` (the module's note).
pub struct EscapePrecisionGate;

impl Gate for EscapePrecisionGate {
    fn name(&self) -> &'static str {
        PRECISION_NAME
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let (input, scored, pops) = read(name, fixture)?;
        let mut scatter = vec![format!("rule {scored:?}")];
        let mut tallies = Vec::new();
        for m in &pops {
            let runs = firings(m, scored);
            let t = check2::tally(&check2::score(&m.pop, &runs), false);
            let fired: Vec<f64> = runs.iter().filter_map(|r| r.firing.map(|f| f.t)).collect();
            scatter.push(format!(
                "{}: {}; firing times {}",
                m.pop.name,
                tally_line(&t),
                super::spread(&fired)
            ));
            tallies.push(t);
        }
        let all = sum(&tallies);
        let pass = all.fp as f64 <= config.threshold.value && all.tp > 0;
        Ok(GateReport {
            gate: PRECISION_NAME.to_owned(),
            input: name.to_owned(),
            description: input.description,
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            threshold: config.threshold.clone(),
            scatter,
            regions: Some(Regions {
                count: RegionCount::Recorded((all.tp + all.fp) as u32),
                minimum: config.min_regions.clone(),
            }),
            negative_results: vec![format!(
                "firings whose check-2 truth is bound or another body's escape: {} (criterion ≤ {}), over {} \
                 decided firings (precision {}): {}",
                all.fp,
                config.threshold.value,
                all.tp + all.fp,
                all.precision().map_or("none".into(), |p| format!("{p:.4}")),
                if pass { "met" } else { "not met" }
            )],
        })
    }
}

/// The Burrau anchor's start and key as the label tests march it (`ground_truth::tiers::burrau`, the test's key at
/// [`crate::ground_truth::BENCHMARK_R_COLL`]), marched by the harness to 170 of Szebehely & Peters' units, with the time
/// scale; once per process.
pub fn burrau() -> &'static (kernel::decode::Ic<f64>, PostEscape, f64) {
    static ONCE: OnceLock<(kernel::decode::Ic<f64>, PostEscape, f64)> = OnceLock::new();
    ONCE.get_or_init(|| {
        let start = crate::ground_truth::tiers::burrau();
        let x = crate::import::unit_state(&start).expect("the Burrau start");
        let scale = crate::ground_truth::burrau_time_scale();
        let key = crate::ground_truth::march_key(
            crate::ground_truth::tiers::BURRAU_HORIZON * scale,
            crate::ground_truth::BENCHMARK_R_COLL,
        )
        .expect("the Burrau key");
        let ic = crate::ground_truth::path_a::check1::<Defaults>(&x).decoded;
        let steps = (BURRAU_MARCH * scale / key.loop_values.dt_macro).round() as u32;
        let run = march::march_past::<GroundTruthOccupant>(&ic, &key, steps);
        (ic, run, scale)
    })
}

/// How far the Burrau harness march runs, Szebehely & Peters' units: past the provisional `tau`'s firing near 158.
pub const BURRAU_MARCH: f64 = 170.0;

/// The Burrau escape label's firing under `rule`: its time in Szebehely & Peters' units and its escaper.
pub fn burrau_firing(rule: Rule) -> Option<(f64, u32)> {
    let (ic, run, scale) = burrau();
    replay::replay(run, ic, rule).map(|f| (f.t / scale, f.escaper))
}

/// `tau-gap --propose` (REQ-EVT-025): the confirmed `tau` the gap sets, with the gap, the outcomes across its middle,
/// precision and recall at it on check 2's ground truth, and the Burrau anchor.
pub fn propose_tau() -> Result<String, String> {
    let slices = revalidation_slices();
    let pops = slices
        .iter()
        .map(Slice::marched)
        .collect::<Result<Vec<_>, _>>()?;
    let window = Rule::register().window;
    let (gap, each) = tau_gap::measure(&pops, window);
    let mut out =
        format!("REQ-EVT-025, the confirmed tau, proposed from the gap (window {window}):\n");
    for (_, r) in &each {
        out += &format!("{r}\n");
    }
    let chosen = gap.chosen();
    let [lo, hi] = gap.middle();
    out += &format!(
        "\nThe gap over the populations: L {:.4e}, U {:.4e}, U/L {:.3}; the middle half [{lo:.4e}, {hi:.4e}]; \
         √(L·U) = {:.4e}, to one figure {chosen:e} ({}).\n",
        gap.l,
        gap.u,
        gap.ratio(),
        (gap.l * gap.u).sqrt(),
        if gap.exists() && gap.in_middle(chosen) {
            "inside the middle half"
        } else {
            "NOT inside the middle half"
        }
    );
    for m in &pops {
        let x = tau_gap::across_middle(m, lo, hi, window);
        out += &format!(
            "- {} across the middle half: {} labels differ, {} of them escapes gained; false positives {} and {}\n",
            m.pop.name, x.changed, x.gained, x.fp_low, x.fp_high
        );
    }
    out += "\nPrecision and recall by tau (check 2, judged firings by T_h/2):\n";
    let mut taus = vec![
        1e-3,
        2e-3,
        3e-3,
        5e-3,
        chosen,
        1e-2,
        gap.u,
        2e-2,
        5e-2,
        1e-1,
        f64::INFINITY,
    ];
    taus.sort_by(f64::total_cmp);
    taus.dedup();
    for tau in taus {
        let rule = Rule { tau, window };
        let mut line = format!("- tau {tau:.4e}:");
        for m in &pops {
            let runs = firings(m, Scored::Replay(rule));
            let t = check2::tally(&check2::score(&m.pop, &runs), false);
            line += &format!(" {} TP {} FP {} FN {}", m.pop.name, t.tp, t.fp, t.fn_);
            line += ";";
        }
        line += &format!(
            " Burrau fires at {:?} (S&P units, escaper)",
            burrau_firing(rule)
        );
        out += &format!("{line}\n");
    }
    Ok(out)
}
