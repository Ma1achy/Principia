//! The uniform-grid survey's two gates ([`crate::survey`], which states the criteria): `survey-statistic` measures the
//! sampling noise and writes the thresholds, `aggregate-survey` runs the GPU's survey against the CPU's under them.
//!
//! Both are measurement gates ([`super::MeasurementGate`]): `gate <name>` runs the controls, which need no GPU and march
//! nothing. `gate survey-statistic --measure [--write]` calibrates, on the CPU; `gate aggregate-survey --run [<n>]` runs
//! the survey, `n × n` samples, and reports: a divergence is printed, never an error. Both want an optimised build:
//! `cargo run --release -p validation --bin gate -- --root . <name> <flags>`.

use std::path::Path;
use std::time::Instant;

use engine::field::Outcome;
use engine::quadtree::gpu::{module_dir, Modules, OnGpu, SurveyField};

use super::{MeasurementConfig, MeasurementControl, MeasurementGate, Verdict};
use crate::gpu::GpuHarness;
use crate::survey::{
    calibrate, differing, judge, measure, Case, Line, Row, Statistic, Survey, Table,
    Verdict as Found, CASES,
};

/// The calibration, under the workspace root.
pub const FILE: &str = "fixtures/gates/survey_statistic.json";

/// The grid sizes calibrated.
pub const SIZES: [usize; 4] = [16, 32, 64, 128];

/// The grid size `aggregate-survey` runs when none is named.
pub const DEFAULT_SIZE: usize = 64;

/// Reads the calibration under `root`.
pub fn read(root: &Path) -> Result<Table, String> {
    let path = root.join(FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The calibration as the file holds it.
pub fn render(table: &Table) -> String {
    let mut text = serde_json::to_string_pretty(table).expect("a table of numbers");
    text.push('\n');
    text
}

/// The GPU's field on `gpu`, its survey modules as `cargo xtask build-kernel` wrote them.
pub fn gpu_field(gpu: &GpuHarness) -> Result<SurveyField<OnGpu>, String> {
    let modules = Modules::read(&module_dir())?;
    OnGpu::new(gpu.device(), gpu.queue(), &modules.base, modules.loader())
        .map(SurveyField::new)
        .map_err(|e| e.0)
}

fn run_measure(root: &Path, write: bool) -> Result<(), String> {
    let mut table = Table::default();
    for case in CASES {
        for n in SIZES {
            let start = Instant::now();
            let row = measure(case, n).map_err(|e| e.to_string())?;
            println!("{case}, {n} × {n}, {:.0} s", start.elapsed().as_secs_f64());
            table.rows.push(row);
            for l in &table.rows.last().expect("the row").levels {
                let converged = match (l.statistic, table.converged(case, n, l.statistic)) {
                    (Statistic::Share { .. }, Some(true)) => ", converged",
                    (Statistic::Share { .. }, Some(false)) => ", NOT converged",
                    _ => "",
                };
                println!(
                    "  {}: {:.5}, noise {:.5}, threshold {:.5}{converged}",
                    l.statistic, l.value, l.noise, l.threshold
                );
            }
        }
    }
    if write {
        let path = root.join(FILE);
        std::fs::write(&path, render(&table)).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// `lines` as a report on the surveys they judge, a share quoted only where it has converged and its line is not blind.
pub fn report(
    table: &Table,
    case: Case,
    [gpu, cpu, cpu_f64]: [&Survey; 3],
    lines: &[Line],
) -> String {
    let mut out = format!(
        "  samples in another class, of {}, counted, not judged: GPU f32 to CPU f32 {}; CPU f64 to CPU f32 {}\n",
        gpu.classes().len(),
        differing(gpu, cpu),
        differing(cpu_f64, cpu),
    );
    for l in lines {
        out += &format!("  {l}\n");
        let Statistic::Share { state, detail } = l.statistic else {
            continue;
        };
        if l.blind {
            out += "    not quoted: blind\n";
            continue;
        }
        out += &match table.converged(case, gpu.n(), l.statistic) {
            Some(true) => {
                let count = gpu
                    .classes()
                    .iter()
                    .filter(|&&c| c == Outcome { state, detail })
                    .count();
                let share = count as f64 / gpu.classes().len() as f64;
                format!("    the GPU's share: {share:.5}\n")
            }
            Some(false) => "    not quoted: the share still moves as the grid doubles\n".to_owned(),
            None => "    not quoted: no coarser grid is calibrated\n".to_owned(),
        };
    }
    out
}

fn run_survey(root: &Path, n: usize) -> Result<(), String> {
    let table = read(root)?;
    let gpu = GpuHarness::new().map_err(|e| e.to_string())?;
    let field = gpu_field(&gpu)?;
    println!("{}", gpu.adapter_info());
    let mut unexplained = 0;
    for case in CASES {
        let row = table
            .row(case, n)
            .ok_or_else(|| format!("no calibration of {case} at {n}: sizes {SIZES:?}"))?;
        let start = Instant::now();
        let on_gpu = case.survey(&field, n, 0).map_err(|e| e.to_string())?;
        let gpu_s = start.elapsed().as_secs_f64();
        let on_cpu = case
            .survey(&engine::field::Cpu, n, 0)
            .map_err(|e| e.to_string())?;
        let on_f64 = case.survey_f64(n);
        let lines = judge(&on_gpu, &on_cpu, &on_f64, row)?;
        unexplained += lines
            .iter()
            .filter(|l| l.verdict == Found::Unexplained)
            .count();
        println!("{case}, {n} × {n}, the GPU in {gpu_s:.0} s");
        print!(
            "{}",
            report(&table, case, [&on_gpu, &on_cpu, &on_f64], &lines)
        );
    }
    println!("{unexplained} statistics UNEXPLAINED; reported, not judged");
    Ok(())
}

// ── The controls, which march nothing ─────────────────────────────────────────────────────────────────────────

const N: usize = 32;

/// Two basins parted at column `edge`, and the ticks at which the right one's samples decay.
fn basins(edge: usize, late: u32) -> Survey {
    let class = |i: usize| Outcome {
        state: if i % N < edge { 1 } else { 2 },
        detail: 0,
    };
    let decays = (0..N as u32 * 4).map(|t| t + late).collect();
    Survey::new(N, (0..N * N).map(class).collect(), decays)
}

/// The samplings a control calibrates on: the edge a column either way.
fn samplings() -> Row {
    calibrate(CASES[0], &[basins(16, 0), basins(15, 2), basins(17, 4)])
}

/// The basins with class 1 in a square of `side` at the corner far from the edge too.
fn with_island(side: usize) -> Survey {
    let plain = basins(16, 0);
    let mut classes = plain.classes().to_vec();
    for (i, class) in classes.iter_mut().enumerate() {
        if i % N >= N - side && i / N >= N - side {
            class.state = 1;
        }
    }
    Survey::new(N, classes, plain.decays().to_vec())
}

fn verdicts(gpu: &Survey, f64s: &Survey) -> Result<Vec<Line>, String> {
    judge(gpu, &basins(16, 0), f64s, &samplings())
}

fn aggregate_control(case: &str) -> Result<(String, bool, Vec<Line>), String> {
    let same = basins(16, 0);
    let (what, lines) = match case {
        "within-noise" => ("the edge a column off", verdicts(&basins(17, 0), &same)?),
        "share-off" => (
            "the edge four columns off",
            verdicts(&basins(20, 0), &same)?,
        ),
        "boundary-off" => (
            "a small island far from any boundary, the shares within the noise",
            verdicts(&with_island(5), &same)?,
        ),
        "decays-late" => (
            "every decay an eighth of the span late",
            verdicts(&basins(16, 16), &same)?,
        ),
        "rounding-moves-it" => (
            "past the noise, and the CPU's f64 survey is too",
            verdicts(&basins(20, 0), &basins(20, 0))?,
        ),
        "far-past-rounding" => (
            "past the noise, and the CPU's f64 survey is just past it",
            verdicts(&basins(30, 0), &basins(19, 0))?,
        ),
        "another-size" => {
            let small = Survey::new(2, vec![Outcome::default(); 4], Vec::new());
            ("a survey of another size", verdicts(&small, &same)?)
        }
        other => return Err(format!("unknown control case `{other}`")),
    };
    let ok = lines.iter().all(|l| l.verdict != Found::Unexplained);
    Ok((what.to_owned(), ok, lines))
}

fn statistic_control(case: &str) -> Result<(String, bool), String> {
    let bounded = Statistic::Share {
        state: 1,
        detail: 0,
    };
    let half = |edge: usize| {
        let classes = (0..N * N / 4)
            .map(|i| Outcome {
                state: if i % (N / 2) < edge { 1 } else { 2 },
                detail: 0,
            })
            .collect();
        Survey::new(N / 2, classes, vec![0; 8])
    };
    let table = |coarse_edge: usize| Table {
        rows: vec![
            calibrate(CASES[0], &[half(coarse_edge), half(coarse_edge + 1)]),
            samplings(),
        ],
    };
    Ok(match case {
        "threshold-covers-noise" => (
            "every threshold is at least the greatest distance between two samplings".to_owned(),
            samplings().levels.iter().all(|l| l.threshold >= l.noise),
        ),
        "no-noise-seen" => (
            "samplings that agree leave a threshold of 0".to_owned(),
            calibrate(CASES[0], &[basins(16, 0), basins(16, 0)])
                .levels
                .iter()
                .any(|l| l.threshold == 0.0),
        ),
        "doubling-holds" => (
            "a share that doubling the grid leaves in the noise is quoted".to_owned(),
            table(8).converged(CASES[0], N, bounded) == Some(true),
        ),
        "doubling-moves" => (
            "a share that doubling the grid moves past the noise is quoted".to_owned(),
            table(5).converged(CASES[0], N, bounded) == Some(true),
        ),
        other => return Err(format!("unknown control case `{other}`")),
    })
}

fn case_of(fixture: &serde_json::Value) -> Result<&str, String> {
    fixture
        .get("case")
        .and_then(|c| c.as_str())
        .ok_or_else(|| "no \"case\"".to_owned())
}

fn controlled(name: &str, description: String, ok: bool, lines: &[Line]) -> MeasurementControl {
    let table: String = lines.iter().map(|l| format!("- {l}\n")).collect();
    MeasurementControl {
        markdown: format!("# {name}\n\n{description}\n\n{table}"),
        description,
        verdict: if ok { Verdict::Pass } else { Verdict::Fail },
    }
}

/// `survey-statistic`.
pub struct SurveyStatisticGate;
/// `aggregate-survey`.
pub struct AggregateSurveyGate;

impl MeasurementGate for SurveyStatisticGate {
    fn name(&self) -> &'static str {
        "survey-statistic"
    }

    fn control(
        &self,
        _: &MeasurementConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        let (description, ok) = statistic_control(case_of(fixture)?)?;
        Ok(controlled(name, description, ok, &[]))
    }

    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--measure"] => run_measure(root, false),
            ["--measure", "--write"] => run_measure(root, true),
            _ => Err("usage: gate survey-statistic --measure [--write]".to_owned()),
        }
    }
}

impl MeasurementGate for AggregateSurveyGate {
    fn name(&self) -> &'static str {
        "aggregate-survey"
    }

    fn control(
        &self,
        _: &MeasurementConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        let (description, ok, lines) = aggregate_control(case_of(fixture)?)?;
        Ok(controlled(name, description, ok, &lines))
    }

    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        let usage = || format!("usage: gate aggregate-survey --run [<n>], n of {SIZES:?}");
        match args {
            ["--run"] => run_survey(root, DEFAULT_SIZE),
            ["--run", n] => run_survey(root, n.parse().map_err(|_| usage())?),
            _ => Err(usage()),
        }
    }
}
