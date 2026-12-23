//! `cargo xtask bench <bench>` and `cargo xtask bench --all` (TASK-M0-19): run a fixed benchmark headless (telemetry
//! §1.1), write its profiler schema v1 trace, the file `prin profile` writes, to `target/bench/<bench>.jsonl`, and
//! compare it with its baseline, `fixtures/bench/<bench>/baseline.json`, through `prin profile diff`.
//!
//! Benchmarks run on the human's own Mac, at milestone gates and on demand; no hosted workflow runs one (R-186). The
//! benches live in `validation` (`validation::bench`), which xtask reaches only as a dev-dependency (systems_architecture
//! §7.1; R-176, R-187), so xtask runs validation's `bench` binary, release-built, as a separate process, as it does
//! `gate`. The kernel is built first, since `trivial-kernel` dispatches the WGSL `cargo xtask build-kernel` writes.
//!
//! The diff runs at a threshold of 0%, so every rise in a scope's p95 is listed; a rise is reported, not failed, since
//! no requirement yet gates a bench (the first is M3's REQ-PERF-004). Decided per R-369 (RQ-201).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::deps::cargo;

/// The benches that live in `engine` as examples, by name, each with its example: CPU measurements that open no GPU
/// and write no profiler trace. The plan is unclear here: it asks for `cargo xtask bench hover-computeic`, while every
/// bench so far is validation's, run through its trace and baseline diff. Chose an engine example run on its own,
/// release-built, with no kernel build, trace or baseline, because the measurement is one CPU call timed against a
/// frame, which the engine reaches directly, and a p95 diff against a stored baseline would add nothing a printed
/// time against 16.7 ms does not say. It reports; it never gates.
pub const ENGINE_BENCHES: &[(&str, &str)] = &[
    ("dispatch-chunk", "dispatch_chunk"),
    ("path_cover", "path_cover"),
    ("contour_pass", "contour_pass"),
    ("hover-computeic", "hover_computeic"),
    ("telemetry-overhead", "telemetry_overhead"),
    ("time-column", "time_column"),
    ("memory-fit-margin", "memory_fit_margin"),
    ("process-memory", "process_memory"),
];

/// The engine benches that dispatch the survey kernel, so `run` builds the kernel first. The plan is unclear here: it
/// asks for `cargo xtask bench dispatch-chunk` to measure per-chunk durations "via `prin profile`"; chose an engine
/// example, as `hover-computeic` is, because the measurement is one chunked survey timed round by round, which needs
/// no trace or baseline to compare, and reports the durations against the bound.
pub const ENGINE_GPU_BENCHES: &[&str] = &["dispatch-chunk"];

/// The engine example that runs the bench `name`, if it is one of [`ENGINE_BENCHES`].
pub fn engine_example(name: &str) -> Option<&'static str> {
    ENGINE_BENCHES
        .iter()
        .find(|(bench, _)| *bench == name)
        .map(|(_, example)| *example)
}

/// Runs the engine bench `name` through its `example`, release-built, on the workspace of `manifest`: it prints its
/// own report; only a failure to run, or a run that fails, fails it.
fn run_engine(cargo: &OsStr, manifest: &Path, name: &str, example: &str) -> Result<(), String> {
    let status = Command::new(cargo)
        .args(["run", "--release", "--quiet", "--manifest-path"])
        .arg(manifest)
        .args(["-p", "engine", "--example", example])
        .status()
        .map_err(|e| format!("cannot run engine's {example} example: {e}"))?;
    if !status.success() {
        return Err(format!("bench {name} failed ({status})"));
    }
    println!("bench {name}: a CPU measurement, reported above; no trace or baseline");
    Ok(())
}

/// Which benches to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which<'a> {
    /// The bench so named.
    One(&'a str),
    /// Every registered bench.
    All,
}

/// The threshold `prin profile diff` is given: every rise is listed (RQ-201, decided per R-369).
pub const DIFF_THRESHOLD: &str = "0%";

/// Where a bench's trace is written, under the workspace root.
pub fn result_path(root: &Path, bench: &str) -> PathBuf {
    root.join("target/bench").join(format!("{bench}.jsonl"))
}

/// A bench's checked-in baseline, under the workspace root.
pub fn baseline_path(root: &Path, bench: &str) -> PathBuf {
    root.join("fixtures/bench")
        .join(bench)
        .join("baseline.json")
}

/// What `prin profile diff`'s exit code means for the bench: 0, no rise; 1, a rise, reported and not failed; anything
/// else (2, a usage or read error; none, killed) fails the bench.
pub fn diff_outcome(code: Option<i32>) -> Result<&'static str, String> {
    match code {
        Some(0) => Ok("no scope's p95 rose on the baseline"),
        Some(1) => Ok("a scope's p95 rose on the baseline (reported, not gated: no requirement gates this bench)"),
        Some(code) => Err(format!("prin profile diff failed (exit {code})")),
        None => Err("prin profile diff was killed".to_owned()),
    }
}

/// `<cargo> run --release --quiet` of `bin` in `package` on the workspace of `manifest`.
fn cargo_run(cargo: &OsStr, manifest: &Path, package: &str, bin: &str) -> Command {
    let mut command = Command::new(cargo);
    command
        .args(["run", "--release", "--quiet", "--manifest-path"])
        .arg(manifest)
        .args(["-p", package, "--bin", bin, "--"]);
    command
}

/// The registered benches, as validation's `bench --list` names them.
fn registered(cargo: &OsStr, manifest: &Path) -> Result<Vec<String>, String> {
    let out = cargo_run(cargo, manifest, "validation", "bench")
        .arg("--list")
        .output()
        .map_err(|e| format!("cannot run validation's bench binary: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "bench --list failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect())
}

/// Builds the kernel (`cargo xtask build-kernel`), then runs `which` on the workspace of `manifest` ([`run_built`]).
pub fn run(manifest: &Path, which: Which<'_>, bless: bool) -> Result<(), String> {
    if let Which::One(name) = which {
        if let Some(example) = engine_example(name) {
            // A CPU bench opens no GPU, so builds no kernel.
            if ENGINE_GPU_BENCHES.contains(&name) {
                crate::build_kernel::run(manifest)?;
            }
            return run_engine(OsStr::new(&cargo()), manifest, name, example);
        }
    }
    crate::build_kernel::run(manifest)?;
    run_built(OsStr::new(&cargo()), manifest, which, bless)
}

/// Runs `which` on the workspace of `manifest`, its kernel already built, through `cargo` (validation's `bench` binary
/// and `prin profile diff`, each `cargo run --release`); with `bless`, writes each trace as its bench's baseline first.
/// An engine bench ([`ENGINE_BENCHES`]) runs as its example, with no trace or baseline; `--all` runs them last.
pub fn run_built(
    cargo: &OsStr,
    manifest: &Path,
    which: Which<'_>,
    bless: bool,
) -> Result<(), String> {
    let root = manifest.parent().unwrap_or(Path::new("."));
    let names = match which {
        Which::One(name) => match engine_example(name) {
            Some(example) => return run_engine(cargo, manifest, name, example),
            None => vec![name.to_owned()],
        },
        Which::All => registered(cargo, manifest)?,
    };
    std::fs::create_dir_all(root.join("target/bench")).map_err(|e| e.to_string())?;
    for name in &names {
        let result = result_path(root, name);
        let status = cargo_run(cargo, manifest, "validation", "bench")
            .arg("--root")
            .arg(root)
            .arg(name)
            .arg("--out")
            .arg(&result)
            .status()
            .map_err(|e| format!("cannot run validation's bench binary: {e}"))?;
        if !status.success() {
            return Err(format!("bench {name} failed ({status})"));
        }
        println!("bench {name}: wrote {}", result.display());
        let baseline = baseline_path(root, name);
        if bless {
            std::fs::create_dir_all(baseline.parent().unwrap_or(root))
                .and_then(|()| std::fs::copy(&result, &baseline))
                .map_err(|e| format!("cannot write {}: {e}", baseline.display()))?;
            println!("bench {name}: baseline written to {}", baseline.display());
        }
        if !baseline.is_file() {
            return Err(format!(
                "bench {name}: no baseline at {}; `cargo xtask bench {name} --bless` writes it",
                baseline.display()
            ));
        }
        let status = cargo_run(cargo, manifest, "prin", "prin")
            .args(["profile", "diff"])
            .arg(&baseline)
            .arg(&result)
            .args(["--threshold", DIFF_THRESHOLD])
            .status()
            .map_err(|e| format!("cannot run prin profile diff: {e}"))?;
        println!("bench {name}: {}", diff_outcome(status.code())?);
    }
    if which == Which::All {
        for (name, example) in ENGINE_BENCHES {
            run_engine(cargo, manifest, name, example)?;
        }
    }
    Ok(())
}
