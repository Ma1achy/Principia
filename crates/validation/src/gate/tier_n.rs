//! The three Tier N gates (parity contract § "Tier N", § 4): `tier-n-tolerances` measures the spread per quantity class on
//! the session's adapter and writes its rows into `fixtures/gates/tier_n_tolerances.toml`; `tier-n` checks the GPU
//! against the CPU at f32 and `gpu-vs-f64` against the CPU at f64, each against the row of the backend it ran on.
//!
//! They are measurement gates ([`super::MeasurementGate`]): `gate <name>` runs the controls, which need no GPU and judge
//! the file's own rules; the GPU run is `gate <name> --run` (`--measure` for the tolerances, with `--write` to write the
//! file). The tolerance file is their threshold, so `--run` fails on a measured row it exceeds; a backend with no
//! measured row is reported as such and checks nothing (`harness::tier_n::Verdict::NotMeasured`).
//! The plan is unclear here: it lists these as gates that pass or fail, and the Mac's and the Windows runner's rows are
//! measured later; chose to report an unmeasured backend without failing, so a backend never turns the gate red for
//! want of a row and never passes for want of one.

use std::path::Path;

use super::{MeasurementConfig, MeasurementControl, MeasurementGate, Verdict};
use crate::gpu::GpuHarness;
use crate::harness::tier_n::Verdict as Found;
use crate::harness::tier_n::{
    backend_id, check, judge, measure, measure_seeds, tolerance_for, Line, Measured, Row, Table,
    ARMS, GATE_SEED, MEASURE_SEEDS,
};
use crate::harness::Parity;

/// The tolerance file, under the workspace root.
pub const FILE: &str = "fixtures/gates/tier_n_tolerances.toml";

/// Reads the tolerance file under `root`.
pub fn read(root: &Path) -> Result<Table, String> {
    let path = root.join(FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Table::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn session() -> Result<(GpuHarness, String), String> {
    let gpu = GpuHarness::new().map_err(|e| e.to_string())?;
    let adapter = gpu.adapter_info().to_string();
    Ok((gpu, adapter))
}

/// The lines of one arm's checks on the session's adapter, printed; `Err` if any failed.
pub fn run_arm(root: &Path, arm: &str) -> Result<Vec<Line>, String> {
    let table = read(root)?;
    let (gpu, adapter) = session()?;
    let backend = backend_id(gpu.adapter_info());
    let parity = Parity::new(&gpu, root)?;
    let measured = measure(&parity, GATE_SEED)?;
    let lines = check(&table, &backend, &adapter, arm, &measured);
    println!("{adapter}");
    for l in &lines {
        println!("{l}");
    }
    let failed = lines.iter().filter(|l| l.verdict == Found::Fail).count();
    let unmeasured = lines
        .iter()
        .filter(|l| l.verdict == Found::NotMeasured)
        .count();
    if unmeasured > 0 {
        println!(
            "{unmeasured} of {} classes have no measured row for {backend}: reported, not checked",
            lines.len()
        );
    }
    if failed > 0 {
        return Err(format!(
            "{failed} classes beyond their row for {backend} on {adapter}; a row is re-measured larger, never moved"
        ));
    }
    Ok(lines)
}

/// Measures every class on the session's adapter and returns its rows, printing the file's text for them.
pub fn run_measure(root: &Path, write: bool) -> Result<Table, String> {
    let (gpu, adapter) = session()?;
    let backend = backend_id(gpu.adapter_info());
    if !crate::harness::tier_n::BACKENDS.contains(&backend.as_str()) {
        return Err(format!(
            "{backend} on {adapter} has no row in the tolerance file; rows are kept for {:?}",
            crate::harness::tier_n::BACKENDS
        ));
    }
    let parity = Parity::new(&gpu, root)?;
    let measured: Vec<Measured> = measure_seeds(&parity, &MEASURE_SEEDS)?;
    let table = read(root)
        .unwrap_or_default()
        .with_measured(&backend, &adapter, &measured);
    for m in &measured {
        println!(
            "{backend} {} {}: {} samples, {} left out as decisions, median {:.3e}, p99 {:.3e}, spread {:.3e}, tolerance {:.1e}",
            m.arm,
            m.class,
            m.samples,
            m.excluded,
            m.median,
            m.p99,
            m.max,
            tolerance_for(m.max)
        );
    }
    if write {
        let path = root.join(FILE);
        std::fs::write(&path, table.render()).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    } else {
        println!("{}", table.render());
    }
    Ok(table)
}

// ── The controls, which need no GPU ───────────────────────────────────────────────────────────────────────────

fn sample_table(arm: &str, spread: f64, tolerance: f64) -> Table {
    Table {
        rows: vec![Row {
            measured: true,
            spread,
            tolerance,
            ..Row::unmeasured("vulkan-lavapipe", arm, "decode_ic")
        }],
    }
}

fn measured(max: f64) -> Measured {
    Measured {
        arm: "f32",
        class: "decode_ic",
        samples: 1,
        excluded: 0,
        median: max,
        p99: max,
        max,
    }
}

fn control_of(case: &str, arm: &str) -> Result<(String, Verdict), String> {
    let found = |f: Found| {
        if f == Found::Pass {
            Verdict::Pass
        } else {
            Verdict::Fail
        }
    };
    let mut m = measured(1e-8);
    m.arm = ARMS
        .iter()
        .find(|a| **a == arm)
        .ok_or("an arm of f32 or f64")?;
    let judged =
        |table: &Table, m: &Measured| judge(table, "vulkan-lavapipe", "a control", m).verdict;
    Ok(match case {
        "within-row" => (
            "a value inside a measured row".to_owned(),
            found(judged(&sample_table(arm, 1e-8, 1e-7), &m)),
        ),
        "beyond-row" => (
            "a value beyond a measured row".to_owned(),
            found(judged(&sample_table(arm, 1e-8, 1e-7), &{
                let mut b = m.clone();
                b.max = 1e-3;
                b
            })),
        ),
        "no-measured-row" => (
            "a backend whose row is not measured is never passed".to_owned(),
            found(judged(&Table::default(), &m)),
        ),
        "tolerance-covers-spread" => {
            let t = tolerance_for(3.3e-6);
            (
                "a tolerance set from a measured spread".to_owned(),
                if t >= 3.3e-6 {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                },
            )
        }
        "nothing-compared" => (
            "a class with no sample compared is never passed".to_owned(),
            found(judged(
                &sample_table(arm, 1e-8, 1e-7),
                &Measured {
                    samples: 0,
                    excluded: 512,
                    ..m.clone()
                },
            )),
        ),
        "tolerance-below-spread" => (
            "a file with a tolerance below its spread is refused".to_owned(),
            if Table::parse(&sample_table(arm, 1e-7, 1e-8).render()).is_ok() {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
        ),
        other => return Err(format!("unknown control case `{other}`")),
    })
}

fn control(
    name: &str,
    arm: &str,
    fixture: &serde_json::Value,
) -> Result<MeasurementControl, String> {
    let case = fixture
        .get("case")
        .and_then(|c| c.as_str())
        .ok_or("no \"case\"")?;
    let (description, verdict) = control_of(case, arm)?;
    Ok(MeasurementControl {
        description: format!("{name}: {description}"),
        verdict,
        markdown: format!("# {name}, {case}\n\n{description}\n"),
    })
}

/// `tier-n-tolerances`.
pub struct TierNTolerancesGate;
/// `tier-n`.
pub struct TierNGate;
/// `gpu-vs-f64`.
pub struct GpuVsF64Gate;

impl MeasurementGate for TierNTolerancesGate {
    fn name(&self) -> &'static str {
        "tier-n-tolerances"
    }
    fn control(
        &self,
        _: &MeasurementConfig,
        _: &str,
        f: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        control(self.name(), "f32", f)
    }
    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--measure"] => run_measure(root, false).map(|_| ()),
            ["--measure", "--write"] => run_measure(root, true).map(|_| ()),
            _ => Err("usage: gate tier-n-tolerances --measure [--write]".to_owned()),
        }
    }
}

impl MeasurementGate for TierNGate {
    fn name(&self) -> &'static str {
        "tier-n"
    }
    fn control(
        &self,
        _: &MeasurementConfig,
        _: &str,
        f: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        control(self.name(), "f32", f)
    }
    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--run"] => run_arm(root, "f32").map(|_| ()),
            _ => Err("usage: gate tier-n --run".to_owned()),
        }
    }
}

impl MeasurementGate for GpuVsF64Gate {
    fn name(&self) -> &'static str {
        "gpu-vs-f64"
    }
    fn control(
        &self,
        _: &MeasurementConfig,
        _: &str,
        f: &serde_json::Value,
    ) -> Result<MeasurementControl, String> {
        control(self.name(), "f64", f)
    }
    fn flags(&self, root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--run"] => run_arm(root, "f64").map(|_| ()),
            _ => Err("usage: gate gpu-vs-f64 --run".to_owned()),
        }
    }
}
