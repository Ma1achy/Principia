//! `cargo xtask ci` — the single per-push entry point (R-177). Every later per-commit runner
//! (build-kernel, controls, gate, golden, codegen, lint constants, lint vocab, lint wgsl, lint compute-pipelines,
//! lint no-alloc) registers in [`RUNNERS`]; `ci` runs them in registration order. build-kernel runs before controls, whose `toolchain_trivial_kernel` control
//! dispatches the WGSL it writes.
//! `cargo xtask ci --list` runs each runner's listing-only form instead, which runs no control (R-235).
//! `cargo xtask ci --partition k/n` runs shard k of n, which CI runs as parallel jobs (R-360): see [`run_partition`].

/// A runner's check, or its listing-only form; `Err` carries the failure message.
pub type Check = fn() -> Result<(), String>;

/// One per-push runner.
pub struct Runner {
    /// The name printed in the CI log.
    pub name: &'static str,
    /// Runs the check.
    pub run: Check,
    /// Runs the check's listing-only form, which runs no control (`--list`, R-235).
    pub list: Check,
}

/// The registered runners, in the order `cargo xtask ci` runs them.
pub const RUNNERS: &[Runner] = &[
    Runner {
        name: "build-kernel",
        run: build_kernel,
        list: build_kernel_list,
    },
    Runner {
        name: "controls",
        run: controls,
        list: controls_list,
    },
    Runner {
        name: "lint constants",
        run: lint_constants,
        list: lint_constants,
    },
    Runner {
        name: "lint vocab",
        run: lint_vocab,
        list: lint_vocab,
    },
    Runner {
        name: "lint wgsl",
        run: lint_wgsl,
        list: lint_wgsl,
    },
    Runner {
        name: "lint compute-pipelines",
        run: lint_compute,
        list: lint_compute,
    },
    Runner {
        name: "lint no-alloc",
        run: lint_no_alloc,
        list: lint_no_alloc,
    },
    Runner {
        name: "gate",
        run: gate,
        list: gate_list,
    },
    Runner {
        name: "golden",
        run: golden,
        list: golden_list,
    },
];

/// [`RUNNERS`] as bare `cargo xtask ci` and `--partition` run them: each runner that does its work in this process (the
/// lints and golden) runs instead as its own `cargo run -p xtask -- <command>`, as build-kernel already does, so every
/// step goes through the cargo that runs xtask. The tests' stand-in cargo then answers each step, and a test of which
/// steps `ci` runs, and with what status, runs no real lint or render.
/// Don't put these spawns in [`RUNNERS`]: tests call its runners in their own process, where a `cargo run -p xtask`
/// would rebuild `target/debug/xtask` under the other tests that spawn it.
pub const PROCESSES: &[Runner] = &[
    Runner {
        name: "build-kernel",
        run: build_kernel,
        list: build_kernel_list,
    },
    Runner {
        name: "controls",
        run: controls,
        list: controls_list,
    },
    Runner {
        name: "lint constants",
        run: || xtask(&["lint", "constants"]),
        list: lint_constants,
    },
    Runner {
        name: "lint vocab",
        run: || xtask(&["lint", "vocab"]),
        list: lint_vocab,
    },
    Runner {
        name: "lint wgsl",
        run: || xtask(&["lint", "wgsl"]),
        list: lint_wgsl,
    },
    Runner {
        name: "lint compute-pipelines",
        run: || xtask(&["lint", "compute-pipelines"]),
        list: lint_compute,
    },
    Runner {
        name: "lint no-alloc",
        run: || xtask(&["lint", "no-alloc"]),
        list: lint_no_alloc,
    },
    Runner {
        name: "gate",
        run: gate,
        list: gate_list,
    },
    Runner {
        name: "golden",
        run: || xtask(&["golden", "--all"]),
        list: golden_list,
    },
];

/// `cargo run -p xtask -- <words>` on this workspace, through the cargo that runs xtask; `Err` when it fails.
fn xtask(words: &[&str]) -> Result<(), String> {
    let what = words.join(" ");
    let status = std::process::Command::new(crate::deps::cargo())
        .args(["run", "--quiet", "--manifest-path"])
        .arg(crate::workspace_manifest())
        .args(["-p", "xtask", "--"])
        .args(words)
        .status()
        .map_err(|e| format!("cannot run cargo run -p xtask -- {what}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what} failed ({status})"))
    }
}

/// `cargo xtask gate --all` on this workspace: every registered numerical gate (TASK-M0-05).
fn gate() -> Result<(), String> {
    crate::gate::run(&crate::workspace_manifest(), crate::gate::Which::All)
}

/// `cargo xtask gate --list` on this workspace: the gates listed, none run (R-235).
fn gate_list() -> Result<(), String> {
    crate::gate::run(&crate::workspace_manifest(), crate::gate::Which::List)
}

/// `cargo xtask build-kernel` on this workspace, as a process of its own: `crates/kernel` to SPIR-V and WGSL
/// (canonical_spec §1 item 2).
fn build_kernel() -> Result<(), String> {
    crate::build_kernel::run_in_ci(&crate::workspace_manifest())
}

/// build-kernel's listing-only form: the five files it writes, built by none.
fn build_kernel_list() -> Result<(), String> {
    println!(
        "build-kernel: would write {} and {}, {}, {} and {}",
        crate::build_kernel::SPV,
        crate::build_kernel::WGSL,
        crate::build_kernel::READ_WGSL,
        crate::build_kernel::PARITY_WGSL,
        crate::build_kernel::SURVEY_WGSL
    );
    Ok(())
}

/// `cargo xtask lint constants` on this workspace; it runs no control, so it is its own listing-only form (R-235).
fn lint_constants() -> Result<(), String> {
    crate::lint_constants::run(&crate::workspace_manifest())
}

/// `cargo xtask lint vocab` on this workspace; it runs no control, so it is its own listing-only form (R-235).
fn lint_vocab() -> Result<(), String> {
    crate::lint_vocab::run(&crate::workspace_manifest())
}

/// `cargo xtask lint wgsl` on this workspace; it runs no control, so it is its own listing-only form (R-235).
fn lint_wgsl() -> Result<(), String> {
    crate::lint_wgsl::run(&crate::workspace_manifest())
}

/// `cargo xtask lint compute-pipelines` on this workspace; it runs no control, so it is its own listing-only form
/// (R-235).
fn lint_compute() -> Result<(), String> {
    crate::lint_compute::run(&crate::workspace_manifest())
}

/// `cargo xtask lint no-alloc` on this workspace; it runs no control, so it is its own listing-only form (R-235).
fn lint_no_alloc() -> Result<(), String> {
    crate::lint_no_alloc::run(&crate::workspace_manifest())
}

/// `cargo xtask golden --all` on this workspace (R-110: native golden suites on every commit).
fn golden() -> Result<(), String> {
    let root = crate::workspace_manifest()
        .parent()
        .expect("the workspace root")
        .to_path_buf();
    crate::golden::cli(&root, &["--all"])
}

/// `cargo xtask golden --list` on this workspace: every case loaded and checked, none rendered, no device opened
/// (R-235).
fn golden_list() -> Result<(), String> {
    let root = crate::workspace_manifest()
        .parent()
        .expect("the workspace root")
        .to_path_buf();
    crate::golden::cli(&root, &["--list"])
}

/// `cargo xtask controls` on this workspace: every control run, failing on any finding (R-198, R-226).
fn controls() -> Result<(), String> {
    crate::controls::run(&crate::workspace_manifest(), crate::controls::Mode::Run)
}

/// `cargo xtask controls --list` on this workspace: each test's controls listed, none run (R-226, R-235).
fn controls_list() -> Result<(), String> {
    crate::controls::run(&crate::workspace_manifest(), crate::controls::Mode::List)
}

/// Runs every runner in `runners`, in order, printing each to stdout. Every runner runs even after a
/// failure; the result is `Err` naming each runner that failed.
pub fn run(runners: &[Runner]) -> Result<(), String> {
    each(runners, |runner| Some((runner.run)()), "")
}

/// Runs the listing-only form of every runner in `runners`, as [`run`] runs the runners (`--list`, R-235).
pub fn list(runners: &[Runner]) -> Result<(), String> {
    each(runners, |runner| Some((runner.list)()), " (--list)")
}

/// Shard `partition` of [`run`] (`--partition k/n`, R-360): `controls` runs its own slice of the controls, by
/// [`crate::controls::Partition`], less the few CI's `ci-workspace` job runs ([`crate::controls::IN_CI_WORKSPACE`]);
/// `build-kernel` runs in every shard, since controls in any slice read the kernel it
/// writes; every other runner runs in shard 1 only, so the n shards together run each runner's check once.
pub fn run_partition(
    runners: &[Runner],
    partition: crate::controls::Partition,
) -> Result<(), String> {
    each(
        runners,
        |runner| match runner.name {
            "controls" => Some(crate::controls::run_partition(
                &crate::workspace_manifest(),
                crate::controls::Mode::Run,
                partition,
            )),
            "build-kernel" => Some((runner.run)()),
            _ if partition.k == 1 => Some((runner.run)()),
            _ => None,
        },
        &format!(" (--partition {partition})"),
    )
}

/// Runs, through `pick`, each runner of `runners`, in order, printing each with `form` after its name; a runner
/// `pick` gives `None` is skipped, as it runs in another shard.
fn each(
    runners: &[Runner],
    pick: impl Fn(&Runner) -> Option<Result<(), String>>,
    form: &str,
) -> Result<(), String> {
    let total = runners.len();
    println!("xtask ci: {total} registered runner(s){form}");
    let mut failed = Vec::new();
    for (i, runner) in runners.iter().enumerate() {
        println!("xtask ci: [{}/{total}] {}{form}", i + 1, runner.name);
        match pick(runner) {
            None => println!(
                "xtask ci: [{}/{total}] {} skipped: it runs in shard 1",
                i + 1,
                runner.name
            ),
            Some(Ok(())) => println!("xtask ci: [{}/{total}] {} ok", i + 1, runner.name),
            Some(Err(message)) => {
                println!(
                    "xtask ci: [{}/{total}] {} FAILED: {message}",
                    i + 1,
                    runner.name
                );
                failed.push(runner.name);
            }
        }
    }
    if failed.is_empty() {
        println!("xtask ci: all {total} runner(s) passed{form}");
        Ok(())
    } else {
        Err(format!("runner(s) failed: {}", failed.join(", ")))
    }
}
