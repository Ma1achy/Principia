//! No code path reconciles the GPU with the CPU (parity contract § "Tier N"; § 3): none copies or snaps GPU state to CPU
//! state, none feeds a CPU arm's result to the GPU step, and no tolerance is written below the spread it covers.
//!
//! The test reads the sources of the Tier machinery (`harness/`, the Tier N gates, the Tier tests) as text, so it checks
//! a structure, not a behaviour: a reconciliation written under another name would pass it, which is why the physics
//! review reads the diff as well.
//!
//! **Criteria.**
//! - `no_reconcile_sources`: no line of those sources assigns a GPU-named value to a CPU-named place or the reverse, none
//!   calls a function named for reconciling or snapping, and every line that sets a `tolerance` takes it from
//!   `tolerance_for` or the file's parse. The chain's GPU step reads its own chain's state.
//! - `no_reconcile_tolerance_file`: every measured row of the committed tolerance file has exactly the tolerance
//!   `tolerance_for` gives its spread: a row edited down, or up, after its measurement is found.

use std::path::{Path, PathBuf};

use validation::harness::tier_n::{tolerance_for, Table};
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut walk = vec![root().join("crates/validation/src/harness")];
    while let Some(dir) = walk.pop() {
        for e in std::fs::read_dir(&dir).expect("a source directory") {
            let p = e.expect("an entry").path();
            if p.is_dir() {
                walk.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    out.push(root().join("crates/validation/src/gate/tier_n.rs"));
    for t in [
        "gpu_scenes/tier_b.rs",
        "cross_backend_cpu/tier_n.rs",
        "gpu_kernel/tier_n_gpu.rs",
    ] {
        out.push(root().join("crates/validation/tests").join(t));
    }
    out
}

/// The violations in `source`, each as `line: text`.
fn violations(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (n, line) in source.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("").trim();
        if code.is_empty() {
            continue;
        }
        let lower = code.to_lowercase();
        let tag = |what: &str| format!("{}: {what}: {code}", n + 1);
        if let Some((left, right)) = lower.split_once(" = ") {
            let plain = !left.ends_with(['=', '!', '<', '>']);
            let (l_cpu, l_gpu) = (left.contains("cpu"), left.contains("gpu"));
            let (r_cpu, r_gpu) = (right.contains("cpu"), right.contains("gpu"));
            if plain
                && ((l_cpu && !l_gpu && r_gpu && !r_cpu) || (l_gpu && !l_cpu && r_cpu && !r_gpu))
            {
                found.push(tag("one arm assigned from the other"));
            }
        }
        for banned in [
            "reconcile(",
            "snap_to_cpu",
            "snap_to_gpu",
            "overwrite_with_cpu",
            "force_agree",
        ] {
            if lower.contains(banned) {
                found.push(tag("a reconciling call"));
            }
        }
        let sets_tolerance = lower.contains(".tolerance = ")
            || lower.contains(".tolerance *=")
            || lower.contains(".tolerance /=")
            || lower.contains("tolerance:");
        if sets_tolerance
            && !lower.contains("tolerance_for(")
            && !lower.contains("tolerance: number(")
            && !lower.contains("tolerance: option<f64>")
            && !lower.contains("tolerance: f64")
            && !lower.contains("tolerance: 0.0")
            && !lower.contains("tolerance: t")
            && !lower.contains("tolerance: row.map")
            && !lower.contains("tolerance,")
            && !lower.contains("tolerance: tolerance")
        {
            found.push(tag("a tolerance not from the measured spread"));
        }
    }
    found
}

fn sources(extra: Option<&str>) {
    let mut found = Vec::new();
    for f in files() {
        if f.ends_with("no_reconcile.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).expect("a source");
        // The tests' own controls tighten a row on purpose, to show the judge fails; they are read for the rest.
        let text = if f.to_string_lossy().contains("/tests/") {
            text.lines()
                .filter(|l| !l.contains(".tolerance"))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            text
        };
        found.extend(
            violations(&text)
                .into_iter()
                .map(|v| format!("{}: {v}", f.display())),
        );
    }
    if let Some(x) = extra {
        found.extend(violations(x));
    }
    assert!(
        found.is_empty(),
        "reconciliation found:\n{}",
        found.join("\n")
    );
    let chain = std::fs::read_to_string(root().join("crates/validation/src/harness/tier_n.rs"))
        .expect("tier_n.rs");
    assert!(
        chain.contains("plain_inputs(&gpu[gpu.len() - 1]"),
        "the chain's GPU step does not read the GPU chain's own state"
    );
}

#[test]
fn no_reconcile_sources() {
    sources(None);
}

negative_control!(
    no_reconcile_sources,
    "a line that sets the CPU's state from the GPU's is found",
    expected = "reconciliation found",
    sources(Some("let mut state = 1;\ncpu_state = gpu_state.clone();"))
);

fn tolerance_file(tighten: bool) {
    tolerance_file_with(tighten, 1.5e-7);
}

fn tolerance_file_with(tighten: bool, tolerance: f64) {
    let text = std::fs::read_to_string(root().join("fixtures/gates/tier_n_tolerances.toml"))
        .expect("the tolerance file");
    let mut table = Table::parse(&text).unwrap_or_else(|e| panic!("{e}"));
    if tighten {
        // A tolerance of 1.5 times its spread: above the spread, below what the rule gives.
        let at = table.rows.iter().position(|r| r.measured).unwrap_or(0);
        table.rows[at].measured = true;
        table.rows[at].spread = 1e-7;
        table.rows[at].tolerance = tolerance;
    }
    for r in table.rows.iter().filter(|r| r.measured) {
        assert!(
            (r.tolerance / tolerance_for(r.spread) - 1.0).abs() < 1e-9,
            "{} {} {}: tolerance {:e} is not what its spread {:e} gives, {:e}",
            r.backend,
            r.arm,
            r.class,
            r.tolerance,
            r.spread,
            tolerance_for(r.spread)
        );
    }
}

#[test]
fn no_reconcile_tolerance_file() {
    tolerance_file(false);
}

negative_control!(
    no_reconcile_tolerance_file,
    "a row whose tolerance was tightened to 1.5 times its spread is found",
    expected = "is not what its spread",
    tolerance_file(true)
);

#[test]
fn no_reconcile_tolerance_not_raised() {
    tolerance_file_with(false, 0.0);
}

negative_control!(
    no_reconcile_tolerance_not_raised,
    "a row whose tolerance was raised by hand is found",
    expected = "is not what its spread",
    tolerance_file_with(true, 1.0e-3)
);
