//! `cargo xtask bench` (TASK-M0-19; telemetry §1.1, R-186) through a stand-in `cargo`: `--all` runs each bench
//! validation's `bench --list` names, writing its trace under `target/bench/`; `--bless` writes each trace as its
//! baseline; the run fails when the list, a bench or the baseline is missing or failed; and `run` builds the kernel
//! before any bench. Each test registers the control that must make it fail (R-176).

#![cfg(unix)]

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use validation::negative_control;
use xtask::bench::{baseline_path, result_path, run, run_built, Which};

/// How the stand-in `cargo` answers: what `bench --list` prints and exits with, and the exit of a bench run and of
/// `prin profile diff`.
#[derive(Clone, Copy)]
struct Answers {
    list: &'static str,
    list_exit: u8,
    bench_exit: u8,
    diff_exit: u8,
}

const OK: Answers = Answers {
    list: "a\nb\n",
    list_exit: 0,
    bench_exit: 0,
    diff_exit: 0,
};

/// A scratch workspace `case` with a stand-in `cargo` answering as `answers` says, logging each call's arguments. A
/// bench run writes a profiler schema v1 header line to the file after `--out`. Returns (workspace root, stand-in).
fn stand_in(case: &str, answers: Answers) -> (PathBuf, PathBuf) {
    let root = validation::kept_path!(format!("bench_{case}"));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("scratch workspace made");
    let cargo = root.join("cargo");
    validation::spawn::write_executable(
        &cargo,
        format!(
            r#"#!/bin/sh
echo "$*" >> '{root}/calls.log'
prev=
for a in "$@"; do
  case "$a" in
    --list) printf '{list}'; exit {list_exit} ;;
    diff) exit {diff_exit} ;;
  esac
  if [ "$prev" = --out ]; then printf '{{"schema":"principia-profile-v1"}}\n' > "$a"; fi
  prev=$a
done
exit {bench_exit}
"#,
            root = root.display(),
            list = answers.list.replace('\n', "\\n"),
            list_exit = answers.list_exit,
            diff_exit = answers.diff_exit,
            bench_exit = answers.bench_exit,
        ),
    )
    .expect("stand-in cargo written");
    (root, cargo)
}

/// Runs `spawn`, which spawns the stand-in from xtask's own code and so not through `validation::spawn::Spawn`, while
/// no other test writes a stand-in: a child forked as another thread holds an executable open for writing inherits
/// that descriptor until it execs, and an exec of that executable meanwhile fails with ETXTBSY (REQ-SYS-070).
fn no_write<T>(spawn: impl FnOnce() -> T) -> T {
    validation::spawn::while_no_spawn(spawn)
}

/// `run_built` on the scratch workspace `case`: its result, and the benches the stand-in was asked to run.
fn bench(
    case: &str,
    answers: Answers,
    which: Which<'_>,
    bless: bool,
) -> (Result<(), String>, PathBuf, Vec<String>) {
    let (root, cargo) = stand_in(case, answers);
    let result = no_write(|| run_built(cargo.as_os_str(), &root.join("Cargo.toml"), which, bless));
    let ran = fs::read_to_string(root.join("calls.log"))
        .unwrap_or_default()
        .lines()
        .filter_map(|call| {
            let (_, rest) = call.split_once(&format!("--root {} ", root.display()))?;
            Some(
                rest.split_once(" --out")
                    .map_or(rest, |(name, _)| name)
                    .to_owned(),
            )
        })
        .collect();
    (result, root, ran)
}

/// `--all --bless` runs each listed bench, writing its trace and its baseline.
fn check_all(case: &str, answers: Answers) {
    let (result, root, ran) = bench(case, answers, Which::All, true);
    assert_eq!(ran, ["a", "b"], "bench --all did not run each listed bench");
    assert!(result.is_ok(), "bench --all failed: {result:?}");
    for name in ["a", "b"] {
        assert_eq!(
            fs::read(result_path(&root, name)).ok(),
            fs::read(baseline_path(&root, name)).ok(),
            "bench {name}'s baseline is not its trace"
        );
    }
}

#[test]
fn bench_all_runs_each_listed_bench() {
    check_all("all", OK);
}

negative_control!(
    bench_all_runs_each_listed_bench,
    "a list naming no bench runs none",
    expected = "bench --all did not run each listed bench",
    check_all("all_control", Answers { list: "", ..OK })
);

/// The run fails, saying `why`.
fn check_fails(case: &str, answers: Answers, which: Which<'_>, bless: bool, why: &str) {
    let (result, _, _) = bench(case, answers, which, bless);
    assert!(
        result.as_ref().is_err_and(|e| e.contains(why)),
        "bench did not fail saying `{why}`: {result:?}"
    );
}

#[test]
fn bench_fails_when_the_list_fails() {
    check_fails(
        "list_fails",
        Answers { list_exit: 1, ..OK },
        Which::All,
        true,
        "bench --list failed",
    );
}

negative_control!(
    bench_fails_when_the_list_fails,
    "a list that succeeds",
    expected = "bench did not fail saying",
    check_fails(
        "list_fails_control",
        OK,
        Which::All,
        true,
        "bench --list failed"
    )
);

#[test]
fn bench_fails_when_a_bench_fails() {
    check_fails(
        "bench_fails",
        Answers {
            bench_exit: 1,
            ..OK
        },
        Which::One("a"),
        true,
        "bench a failed",
    );
}

negative_control!(
    bench_fails_when_a_bench_fails,
    "a bench that succeeds",
    expected = "bench did not fail saying",
    check_fails(
        "bench_fails_control",
        OK,
        Which::One("a"),
        true,
        "bench a failed"
    )
);

#[test]
fn bench_fails_without_a_baseline() {
    check_fails(
        "no_baseline",
        OK,
        Which::One("a"),
        false,
        "bench a: no baseline at",
    );
}

negative_control!(
    bench_fails_without_a_baseline,
    "--bless writes the baseline",
    expected = "bench did not fail saying",
    check_fails(
        "no_baseline_control",
        OK,
        Which::One("a"),
        true,
        "bench a: no baseline at"
    )
);

#[test]
fn bench_fails_when_the_diff_fails() {
    check_fails(
        "diff_fails",
        Answers { diff_exit: 2, ..OK },
        Which::One("a"),
        true,
        "prin profile diff failed (exit 2)",
    );
}

negative_control!(
    bench_fails_when_the_diff_fails,
    "a diff that reports a rise passes",
    expected = "bench did not fail saying",
    check_fails(
        "diff_fails_control",
        Answers { diff_exit: 1, ..OK },
        Which::One("a"),
        true,
        "prin profile diff failed"
    )
);

/// `bench` builds the kernel first: on a workspace with no `rust-toolchain.toml`, that build fails, and so the run.
fn check_builds_kernel(case: &str, bench: impl Fn(&OsStr, &Path) -> Result<(), String>) {
    let (root, cargo) = stand_in(case, OK);
    let result = no_write(|| bench(cargo.as_os_str(), &root.join("Cargo.toml")));
    assert!(
        result
            .as_ref()
            .is_err_and(|e| e.contains("rust-toolchain.toml")),
        "bench ran without building the kernel: {result:?}"
    );
}

#[test]
fn bench_builds_the_kernel_first() {
    check_builds_kernel("kernel", |_, manifest| run(manifest, Which::One("a"), true));
}

negative_control!(
    bench_builds_the_kernel_first,
    "the run that skips the kernel build passes",
    expected = "bench ran without building the kernel",
    check_builds_kernel("kernel_control", |cargo, manifest| run_built(
        cargo,
        manifest,
        Which::One("a"),
        true
    ))
);

/// The calls the stand-in logged on the scratch workspace `root`.
fn calls(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join("calls.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// `bench hover-computeic` (TASK-M3-20) runs engine's example, release-built, and nothing else: no validation bench,
/// no diff, and no baseline needed, so it passes with none.
fn check_engine_bench(case: &str, which: Which<'_>) {
    let (root, cargo) = stand_in(case, OK);
    let result = no_write(|| run_built(cargo.as_os_str(), &root.join("Cargo.toml"), which, false));
    let calls = calls(&root);
    assert!(
        result.is_ok()
            && calls.len() == 1
            && calls[0].contains("--release")
            && calls[0].ends_with("-p engine --example hover_computeic"),
        "bench hover-computeic did not run engine's example alone: {result:?}, calls {calls:?}"
    );
}

#[test]
fn bench_hover_computeic_runs_the_engine_example() {
    check_engine_bench("hover", Which::One("hover-computeic"));
}

negative_control!(
    bench_hover_computeic_runs_the_engine_example,
    "a validation bench, which needs its baseline",
    expected = "did not run engine's example alone",
    check_engine_bench("hover_control", Which::One("a"))
);

/// Every engine bench names an example engine has, and `telemetry-overhead` is one of them.
fn check_examples_exist(benches: &[(&str, &str)]) {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/engine/examples");
    for (bench, example) in benches {
        assert!(
            examples.join(format!("{example}.rs")).is_file(),
            "bench {bench} names no example of engine's: {example}"
        );
    }
    assert!(benches.contains(&("telemetry-overhead", "telemetry_overhead")));
}

#[test]
fn bench_engine_examples_exist() {
    check_examples_exist(xtask::bench::ENGINE_BENCHES);
}

negative_control!(
    bench_engine_examples_exist,
    "a bench whose example is not there",
    expected = "names no example of engine's",
    check_examples_exist(&[("telemetry-overhead", "no_such_example")])
);

/// `bench path_cover` runs engine's example alone, release-built, with no kernel build, trace or baseline.
fn check_path_cover(case: &str, which: Which<'_>) {
    let (root, cargo) = stand_in(case, OK);
    let result = no_write(|| run_built(cargo.as_os_str(), &root.join("Cargo.toml"), which, false));
    let calls = calls(&root);
    assert!(
        result.is_ok()
            && calls.len() == 1
            && calls[0].contains("--release")
            && calls[0].ends_with("-p engine --example path_cover"),
        "bench path_cover did not run engine's example alone: {result:?}, calls {calls:?}"
    );
}

#[test]
fn bench_path_cover_runs_the_engine_example() {
    check_path_cover("cover", Which::One("path_cover"));
}

negative_control!(
    bench_path_cover_runs_the_engine_example,
    "a validation bench, which needs its baseline",
    expected = "did not run engine's example alone",
    check_path_cover("cover_control", Which::One("a"))
);

/// `--all` runs the engine benches too, after validation's.
fn check_all_runs_engine(case: &str, answers: Answers) {
    let (root, cargo) = stand_in(case, answers);
    let result = no_write(|| {
        run_built(
            cargo.as_os_str(),
            &root.join("Cargo.toml"),
            Which::All,
            true,
        )
    });
    let calls = calls(&root);
    assert!(
        result.is_ok()
            && [
                "hover_computeic",
                "time_column",
                "memory_fit_margin",
                "process_memory",
            ]
            .iter()
            .all(|example| {
                calls
                    .iter()
                    .any(|c| c.ends_with(&format!("-p engine --example {example}")))
            })
            && calls
                .last()
                .is_some_and(|c| c.ends_with("-p engine --example process_memory")),
        "bench --all did not run the engine bench last: {result:?}, calls {calls:?}"
    );
}

#[test]
fn bench_all_runs_the_engine_bench() {
    check_all_runs_engine("all_engine", OK);
}

negative_control!(
    bench_all_runs_the_engine_bench,
    "a run that fails on validation's list stops before it",
    expected = "bench --all did not run the engine bench last",
    check_all_runs_engine("all_engine_control", Answers { list_exit: 1, ..OK })
);

/// `bench hover-computeic` through `run` builds no kernel: on a workspace with no `rust-toolchain.toml`, where the
/// kernel build fails, it reaches the example (the real `cargo` then fails on the scratch workspace's missing
/// manifest, saying the bench failed, not the toolchain).
fn check_no_kernel(case: &str, which: Which<'_>) {
    let root = validation::kept_path!(format!("bench_{case}"));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("scratch workspace made");
    let result = run(&root.join("Cargo.toml"), which, false);
    assert!(
        result
            .as_ref()
            .is_err_and(|e| !e.contains("rust-toolchain.toml")),
        "bench hover-computeic tried to build the kernel: {result:?}"
    );
}

#[test]
fn bench_hover_computeic_builds_no_kernel() {
    check_no_kernel("hover_no_kernel", Which::One("hover-computeic"));
}

negative_control!(
    bench_hover_computeic_builds_no_kernel,
    "a GPU bench builds the kernel first",
    expected = "tried to build the kernel",
    check_no_kernel("hover_no_kernel_control", Which::One("a"))
);

/// `bench dispatch-chunk` through `run` builds the kernel first, which it dispatches: on a workspace with no
/// `rust-toolchain.toml` the kernel build fails and says so.
fn check_chunk_builds_kernel(case: &str, which: Which<'_>) {
    let root = validation::kept_path!(format!("bench_{case}"));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("scratch workspace made");
    let result = run(&root.join("Cargo.toml"), which, false);
    assert!(
        result
            .as_ref()
            .is_err_and(|e| e.contains("rust-toolchain.toml")),
        "bench dispatch-chunk did not build the kernel first: {result:?}"
    );
}

#[test]
fn bench_dispatch_chunk_builds_the_kernel_first() {
    check_chunk_builds_kernel("chunk_kernel", Which::One("dispatch-chunk"));
}

negative_control!(
    bench_dispatch_chunk_builds_the_kernel_first,
    "a CPU bench builds no kernel",
    expected = "did not build the kernel first",
    check_chunk_builds_kernel("chunk_kernel_control", Which::One("hover-computeic"))
);
