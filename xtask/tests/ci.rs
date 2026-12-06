//! `cargo xtask ci` runs its registered runners in order and fails when any runner fails (R-177); its registry holds
//! `build-kernel` (TASK-M0-14), `controls`, `lint constants` (TASK-M0-08), `gate`
//! (TASK-M0-05) and `golden` (TASK-M0-06). `cargo xtask ci --list` runs each runner's listing-only form alone, which
//! for `controls` runs no control (R-235).

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use serde_json::json;
use validation::spawn::Spawn;
use xtask::ci::{list, run, Runner, PROCESSES, RUNNERS};

#[path = "support/stand_in.rs"]
mod stand_in;

static ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn first() -> Result<(), String> {
    ORDER.lock().unwrap().push("first");
    Ok(())
}

fn second() -> Result<(), String> {
    ORDER.lock().unwrap().push("second");
    Err("boom".to_owned())
}

fn third() -> Result<(), String> {
    ORDER.lock().unwrap().push("third");
    Ok(())
}

#[test]
fn ci_runs_runners_in_order_and_reports_failures() {
    let runners = [
        Runner {
            name: "first",
            run: first,
            list: first,
        },
        Runner {
            name: "second",
            run: second,
            list: second,
        },
        Runner {
            name: "third",
            run: third,
            list: third,
        },
    ];
    let result = run(&runners);
    assert_eq!(*ORDER.lock().unwrap(), ["first", "second", "third"]);
    let message = result.unwrap_err();
    assert!(message.contains("second") && !message.contains("first") && !message.contains("third"));
}

#[test]
fn ci_with_no_runners_passes() {
    assert_eq!(run(&[]), Ok(()));
}

/// The registry's names: `build-kernel` (TASK-M0-14), `controls` (TASK-M0-22, R-198),
/// `lint constants` (TASK-M0-08), `lint wgsl` (TASK-M0-13), `lint compute-pipelines`
/// (TASK-M0-44), `lint no-alloc` (TASK-M3-01), then `gate` (TASK-M0-05), then `golden` (TASK-M0-06, R-110).
fn check_the_registry(runners: &[Runner]) {
    let names: Vec<&str> = runners.iter().map(|runner| runner.name).collect();
    assert_eq!(
        names,
        [
            "build-kernel",
            "controls",
            "lint constants",
            "lint wgsl",
            "lint compute-pipelines",
            "lint no-alloc",
            "gate",
            "golden"
        ],
        "the ci registry is not `build-kernel`, `controls`, `lint constants`, `lint wgsl`, \
         `lint compute-pipelines`, `lint no-alloc`, `gate`, then `golden`"
    );
}

#[test]
fn ci_registry_runs_controls() {
    check_the_registry(RUNNERS);
}

/// A runner for the controls that fails without touching `ORDER`, which the tests read.
#[cfg(feature = "controls")]
fn failing() -> Result<(), String> {
    Err("boom".to_owned())
}

validation::negative_control!(
    ci_runs_runners_in_order_and_reports_failures,
    "a run whose one runner passes, required to report it failed",
    expected = "control: the passing runner was not reported failed",
    {
        let passing = Runner {
            name: "second",
            run: || Ok(()),
            list: || Ok(()),
        };
        assert!(run(&[passing])
            .expect_err("control: the passing runner was not reported failed")
            .contains("second"));
    }
);

validation::negative_control!(
    ci_with_no_runners_passes,
    "a run with a failing runner, required to pass",
    expected = "control: the run with a failing runner did not pass",
    assert_eq!(
        run(&[Runner {
            name: "failing",
            run: failing,
            list: failing,
        }]),
        Ok(()),
        "control: the run with a failing runner did not pass"
    )
);

validation::negative_control!(
    ci_registry_runs_controls,
    "a registry holding a runner other than `build-kernel`, `controls`, `lint constants`, \
     `lint wgsl`, `lint compute-pipelines`, `lint no-alloc`, `gate` and `golden`",
    expected = "the ci registry is not `build-kernel`, `controls`, `lint constants`, \
                `lint wgsl`, `lint compute-pipelines`, `lint no-alloc`, `gate`, then `golden`",
    check_the_registry(&[Runner {
        name: "failing",
        run: failing,
        list: failing,
    }])
);

thread_local! {
    /// The forms of `alpha` and `beta` run on this test's thread, in order.
    static FORMS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn form(name: &'static str) {
    FORMS.with(|forms| forms.borrow_mut().push(name));
}

/// Two runners, `alpha` and `beta`, each recording which of its forms ran; `beta`'s listing form fails.
fn alpha_and_beta() -> [Runner; 2] {
    [
        Runner {
            name: "alpha",
            run: || {
                form("alpha run");
                Ok(())
            },
            list: || {
                form("alpha list");
                Ok(())
            },
        },
        Runner {
            name: "beta",
            run: || {
                form("beta run");
                Ok(())
            },
            list: || {
                form("beta list");
                Err("boom".to_owned())
            },
        },
    ]
}

/// `result`, from a run of [`alpha_and_beta`] on this thread, ran each runner's listing form alone, in order, and
/// failed naming `beta` alone.
fn check_the_listing(result: Result<(), String>) {
    let forms = FORMS.with(|forms| forms.take());
    assert_eq!(
        forms,
        ["alpha list", "beta list"],
        "xtask ci --list did not run each runner's listing form alone, in order"
    );
    let message = result.expect_err("xtask ci --list passed with a failing listing");
    assert!(message.contains("beta") && !message.contains("alpha"));
}

#[test]
fn ci_list_runs_each_runners_listing_form() {
    check_the_listing(list(&alpha_and_beta()));
}

validation::negative_control!(
    ci_list_runs_each_runners_listing_form,
    "the runners' full forms run in place of their listing forms",
    expected = "xtask ci --list did not run each runner's listing form alone",
    check_the_listing(run(&alpha_and_beta()))
);

/// Runs `xtask <args>` with `CARGO` set to a stand-in, in a directory of its own named `case`, and returns whether it
/// passed with each argument list the stand-in was called with. The stand-in reports one crate declaring `controls`,
/// lists one test with its control, and answers any other call, each of bare `ci`'s steps among them, as a run of that
/// control which made its test fail, exiting 0.
fn run_with_stand_in_cargo(case: &str, args: &[&str]) -> (bool, Vec<String>) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ci_{case}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let cargo = stand_in::stand_in_cargo(
        &dir,
        json!({
            "log": dir.join("calls.log"),
            "metadata": stand_in::metadata("stand_in"),
            "listed": "pairs: test\npairs::negative_control: test\n",
            "output": "test pairs::negative_control - should panic ... ok\n",
        }),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .env("CARGO", &cargo)
        .timed_output()
        .expect("run xtask");
    let calls = fs::read_to_string(dir.join("calls.log"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    (output.status.success(), calls)
}

/// `run`, from [`run_with_stand_in_cargo`], passed, and called cargo only for `metadata` and listings: no control ran.
fn check_no_control_ran((passed, calls): (bool, Vec<String>)) {
    assert!(passed, "xtask ci --list failed: {calls:?}");
    assert!(
        calls
            .iter()
            .any(|call| call.split(' ').any(|a| a == "--list")),
        "xtask ci --list listed no test: {calls:?}"
    );
    let runs: Vec<&String> = calls
        .iter()
        .filter(|call| !call.starts_with("metadata") && !call.split(' ').any(|a| a == "--list"))
        .collect();
    assert!(
        runs.is_empty(),
        "xtask ci --list ran cargo beyond metadata and the listings: {runs:?}"
    );
}

#[test]
fn ci_list_runs_no_control() {
    check_no_control_ran(run_with_stand_in_cargo("list", &["ci", "--list"]));
}

validation::negative_control!(
    ci_list_runs_no_control,
    "bare `xtask ci`, which runs the controls, given to the no-run check",
    expected = "xtask ci --list ran cargo beyond metadata and the listings",
    check_no_control_ran(run_with_stand_in_cargo("ctl_list", &["ci"]))
);

/// Every scratch-folder name `source` passes to `run_with_stand_in_cargo` or `run_with_fake_cargo`, in order.
fn scratch_case_names(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for helper in ["run_with_stand_in_cargo(", "run_with_fake_cargo("] {
        for part in source.split(helper).skip(1) {
            let arg = part.trim_start();
            if let Some(rest) = arg.strip_prefix('"') {
                if let Some((name, _)) = rest.split_once('"') {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names
}

/// Each name in `names` is used once: tests run in parallel, and two that share a name share a scratch folder,
/// each deleting the other's stand-in and call log mid-run. Don't reuse a name across the tests and their controls.
fn check_scratch_names_are_unique(names: &[String]) {
    let mut seen = std::collections::HashSet::new();
    for name in names {
        assert!(
            seen.insert(name),
            "two xtask ci tests share the scratch folder ci_{name}"
        );
    }
}

#[test]
fn ci_tests_do_not_share_scratch_folders() {
    let source = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ci.rs")).unwrap();
    let names = scratch_case_names(&source);
    assert!(names.len() >= 8, "found only {} scratch names", names.len());
    check_scratch_names_are_unique(&names);
}

validation::negative_control!(
    ci_tests_do_not_share_scratch_folders,
    "the same scratch name given to two tests",
    expected = "two xtask ci tests share the scratch folder ci_ctl_list",
    check_scratch_names_are_unique(&scratch_case_names(
        "run_with_stand_in_cargo(\"ctl_list\", &[]); run_with_fake_cargo(\n \"ctl_list\", &[])"
    ))
);

/// `processes`, the table bare `xtask ci` runs, holds the registry's runners by name, in its order.
fn check_processes_are_the_registry(processes: &[Runner]) {
    let names = |runners: &[Runner]| runners.iter().map(|r| r.name).collect::<Vec<_>>();
    assert_eq!(
        names(processes),
        names(RUNNERS),
        "xtask ci's processes are not the registry's runners, in its order"
    );
}

#[test]
fn ci_processes_are_the_registry() {
    check_processes_are_the_registry(PROCESSES);
}

validation::negative_control!(
    ci_processes_are_the_registry,
    "the processes without their last runner",
    expected = "xtask ci's processes are not the registry's runners, in its order",
    check_processes_are_the_registry(&PROCESSES[..PROCESSES.len() - 1])
);

/// Each step of bare `xtask ci`, by its runner's name: words its one call to cargo holds, and words it ends with.
const STEPS: [(&str, &str, &str); 8] = [
    ("build-kernel", "-p xtask --", "-- build-kernel"),
    ("controls", "--features controls", "negative_control"),
    ("lint constants", "-p xtask --", "lint constants"),
    ("lint wgsl", "-p xtask --", "lint wgsl"),
    (
        "lint compute-pipelines",
        "-p xtask --",
        "lint compute-pipelines",
    ),
    ("lint no-alloc", "-p xtask --", "lint no-alloc"),
    ("gate", "-p validation --bin gate --", "--all"),
    ("golden", "-p xtask --", "golden --all"),
];

/// `run`, from [`run_with_stand_in_cargo`], passed, and every step reached the stand-in cargo, so none did its work in
/// xtask's own process: no golden harness was built, as a golden run in that process builds it.
fn check_every_step_through_cargo((passed, calls): (bool, Vec<String>)) {
    for (name, holds, ends) in STEPS {
        assert!(
            calls
                .iter()
                .filter(|c| c.contains(holds) && c.ends_with(ends))
                .count()
                == 1,
            "xtask ci did not run {name} through its cargo once: {calls:?}"
        );
    }
    assert!(
        !calls.iter().any(|c| c.contains("golden_harness")),
        "xtask ci built the golden harness in its own process: {calls:?}"
    );
    assert!(passed, "xtask ci failed with every step passing: {calls:?}");
}

#[test]
fn ci_runs_every_step_through_its_cargo() {
    check_every_step_through_cargo(run_with_stand_in_cargo("steps", &["ci"]));
}

validation::negative_control!(
    ci_runs_every_step_through_its_cargo,
    "bare `xtask controls`, which runs one step of ci's, given to the check",
    expected = "xtask ci did not run build-kernel through its cargo once",
    check_every_step_through_cargo(run_with_stand_in_cargo("ctl_steps", &["controls"]))
);

mod controls_step {
    //! Tests for the `cargo xtask controls` CI step:
    //!
    //! - The step fails on a missing or non-tripping control: `xtask ci`, the CI step, is run against a stand-in `cargo`
    //!   (`CARGO`, which xtask spawns) that reports one crate with the `controls` feature, and fails when a listed test has no control, or when its control's run passes (leaves the
    //!   test passing); it passes when every control trips.
    //! - Neither test runs the workspace's controls: the listing-only mode, `xtask controls --list`, which both tests
    //!   now go through, starts no `cargo test` other than listings, even when a control would leak.
    //!
    //! The stand-in cargo answers `metadata`, `test ... -- --list` and the controls' run from canned text and logs each
    //! call, so nothing is built and these tests stay cheap. Each case has its own directory under the target's tmp.

    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    use validation::spawn::Spawn;

    /// One crate, `controls_fake`, declaring the `controls` feature, with no doctest target.
    const METADATA: &str = r#"{"packages":[{"name":"fake","features":{"controls":[]},"targets":[{"doctest":false}]}]}"#;

    /// A libtest listing of one test and its control.
    const LISTED: &str = "controls_t::pairs: test\ncontrols_t::pairs::negative_control: test\n";

    /// A libtest listing of one test with a control and one without.
    const LISTED_MISSING: &str =
    "controls_t::pairs: test\ncontrols_t::pairs::negative_control: test\ncontrols_t::alone: test\n";

    /// The control's run: it panicked with its expected message, so libtest reports the `should_panic` test ok.
    const TRIPPED: &str =
        "running 1 test\ntest controls_t::pairs::negative_control - should panic ... ok\n";

    /// The control's run: it did not panic, so it leaves its test passing.
    const LEAKED: &str =
        "running 1 test\ntest controls_t::pairs::negative_control - should panic ... FAILED\n";

    struct Outcome {
        ok: bool,
        out: String,
        /// Every argument list the stand-in cargo was called with, one per line.
        calls: Vec<String>,
    }

    /// Runs `xtask <args>` with `CARGO` set to a stand-in that prints `listed` for `--list` and `run` for any other
    /// cargo call, each of bare `ci`'s other steps among them, in a directory of its own named `case`.
    fn run_with_fake_cargo(case: &str, args: &[&str], listed: &str, run: &str) -> Outcome {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ci_{case}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("calls.log");
        let cargo = super::stand_in::stand_in_cargo(
            &dir,
            serde_json::json!({
                "log": log,
                "metadata": METADATA,
                "listed": listed,
                "output": run,
                "status": if run.contains("FAILED") { 101 } else { 0 },
            }),
        );
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(args)
            .env("CARGO", &cargo)
            .timed_output()
            .expect("run xtask");
        let calls = fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        Outcome {
            ok: output.status.success(),
            out: format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
            calls,
        }
    }

    /// The CI step failed, naming the controls runner and `what` of the test `test`.
    fn check_ci_fails_naming(o: &Outcome, test: &str, what: &str) {
        assert!(!o.ok, "xtask ci passed with {test} {what}:\n{}", o.out);
        assert!(
            o.out.contains("controls FAILED"),
            "xtask ci failed, but not in its controls runner:\n{}",
            o.out
        );
        assert!(
            o.out.contains(&format!("test `{test}`")) && o.out.contains(what),
            "xtask ci does not name `{test}` as `{what}`:\n{}",
            o.out
        );
    }

    /// The CI step passed, having run the controls (a cargo call filtered on `negative_control`).
    fn check_ci_passes_running_controls(o: &Outcome) {
        assert!(
            o.ok,
            "xtask ci failed with every control tripping:\n{}",
            o.out
        );
        assert!(
            o.calls
                .iter()
                .any(|call| call.split(' ').any(|a| a == "negative_control")),
            "xtask ci passed without running the controls: {:?}",
            o.calls
        );
    }

    /// No call of the stand-in cargo other than `metadata` and listings: no control was run.
    fn check_no_control_run(o: &Outcome) {
        assert!(
            !o.calls.is_empty(),
            "the stand-in cargo was never called, so the check shows nothing:\n{}",
            o.out
        );
        let runs: Vec<&String> = o
            .calls
            .iter()
            .filter(|call| !call.starts_with("metadata") && !call.split(' ').any(|a| a == "--list"))
            .collect();
        assert!(
            runs.is_empty(),
            "xtask controls --list ran cargo test beyond the listings: {runs:?}"
        );
    }

    #[test]
    fn ci_fails_on_a_control_that_leaves_its_test_passing() {
        let o = run_with_fake_cargo("ci_leaked", &["ci"], LISTED, LEAKED);
        check_ci_fails_naming(&o, "controls_t::pairs", "its control did not make it fail");
    }

    #[test]
    fn ci_fails_on_a_test_without_control() {
        let o = run_with_fake_cargo("ci_missing", &["ci"], LISTED_MISSING, TRIPPED);
        check_ci_fails_naming(&o, "controls_t::alone", "has no control");
    }

    #[test]
    fn ci_passes_when_every_control_trips() {
        check_ci_passes_running_controls(&run_with_fake_cargo(
            "ci_tripped",
            &["ci"],
            LISTED,
            TRIPPED,
        ));
    }

    #[test]
    fn list_runs_no_control() {
        let o = run_with_fake_cargo("list_leaked", &["controls", "--list"], LISTED, LEAKED);
        assert!(
            o.ok,
            "xtask controls --list failed on a leak it cannot see:\n{}",
            o.out
        );
        check_no_control_run(&o);
    }

    validation::negative_control!(
        ci_fails_on_a_control_that_leaves_its_test_passing,
        "every control tripping, where the check requires ci to fail",
        expected = "xtask ci passed with",
        check_ci_fails_naming(
            &run_with_fake_cargo("ctl_ci_leaked", &["ci"], LISTED, TRIPPED),
            "controls_t::pairs",
            "its control did not make it fail"
        )
    );

    validation::negative_control!(
        ci_fails_on_a_test_without_control,
        "every listed test with its control, where the check requires ci to fail",
        expected = "xtask ci passed with",
        check_ci_fails_naming(
            &run_with_fake_cargo("ctl_ci_missing", &["ci"], LISTED, TRIPPED),
            "controls_t::alone",
            "has no control"
        )
    );

    validation::negative_control!(
        ci_passes_when_every_control_trips,
        "a leaking control, where the check requires ci to pass",
        expected = "xtask ci failed with every control tripping",
        check_ci_passes_running_controls(&run_with_fake_cargo(
            "ctl_ci_tripped",
            &["ci"],
            LISTED,
            LEAKED
        ))
    );

    validation::negative_control!(
        list_runs_no_control,
        "bare `xtask controls`, which runs the controls, given to the no-run check",
        expected = "xtask controls --list ran cargo test beyond the listings",
        check_no_control_run(&run_with_fake_cargo(
            "ctl_controls_list",
            &["controls"],
            LISTED,
            TRIPPED
        ))
    );
}

mod git_guard_split {
    //! Tests for win-self-check's re-proof of the kept-checkout guard: it plants a whole allowed config as
    //! actions/checkout leaves it, the three sparse-checkout keys in .git/config.worktree and the other keys in
    //! .git/config, so the guard passes its own list and still refuses every planted case, the guard script unchanged.
    //!
    //! Off Windows there is no PowerShell, so the guard can't run here. These tests instead check two
    //! premises with real git and a model of the guard's key rule, as `.github/scripts/git_guard.ps1` states it: every key
    //! of `.git/config` and `.git/config.worktree`, read by `git config --no-includes --file … --list --null`, must be on
    //! `$allowed` with its value, and no key may be held twice across the two files.
    //!
    //! 1. A checkout made by actions/checkout's own commands holds exactly the three sparse-checkout keys in
    //!    `.git/config.worktree`, and none of them in `.git/config`.
    //! 2. The whole of `$allowed` planted that way over such a checkout, both files replaced, passes the rule; each wrong
    //!    value planted the same way is refused for its value alone, never for a repeated key.
    //!
    //! Each has its negative control: the planting the PC's nightly failed on, the whole list in `.git/config` over
    //! the checkout's own `config.worktree`, is refused for a repeated key; and a checkout made without
    //! `sparse-checkout disable` fails premise 1.

    use std::path::{Path, PathBuf};

    use validation::negative_control;

    const GUARD: &str = ".github/scripts/git_guard.ps1";
    /// The requirement's three sparse-checkout keys, as git prints them.
    const SPARSE: [&str; 3] = [
        "core.sparsecheckout",
        "core.sparsecheckoutcone",
        "index.sparse",
    ];

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    /// `$allowed`'s quoted `key=value` pairs, read from the script.
    fn allowed() -> Vec<String> {
        let text = std::fs::read_to_string(root().join(GUARD)).expect("the guard script");
        let start = text
            .find("\n$allowed = @(")
            .expect("the guard has $allowed");
        let body = &text[start..];
        let end = body.find("\n)").expect("$allowed ends");
        let pairs: Vec<String> = body[..end]
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with('\''))
            .map(|line| line.trim_matches('\'').to_owned())
            .collect();
        assert!(pairs.len() >= 10, "$allowed read short: {pairs:?}");
        pairs
    }

    fn key(pair: &str) -> &str {
        pair.split_once('=').expect("a key=value pair").0
    }

    fn scratch(name: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "qa_git_guard_split_{name}_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    fn git(dir: &Path, args: &[&str]) -> std::process::Output {
        std::process::Command::new("git")
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", dir.join("no_such_config"))
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(args)
            .output()
            .expect("git ran")
    }

    fn git_ok(dir: &Path, args: &[&str]) -> String {
        let out = git(dir, args);
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// A checkout made as actions/checkout makes one on a first run (`init`, `remote add`, `fetch --depth=1`,
    /// `sparse-checkout disable`, `config --unset-all extensions.worktreeConfig`, `checkout --force -B main`), the
    /// `sparse-checkout disable` step left out when `disable` is false.
    fn checkout(base: &Path, disable: bool) -> PathBuf {
        let origin = base.join("origin");
        std::fs::create_dir_all(&origin).expect("a folder");
        git_ok(&origin, &["init", "-q"]);
        std::fs::write(origin.join("a.txt"), "a").expect("a file");
        git_ok(&origin, &["add", "."]);
        git_ok(
            &origin,
            &[
                "-c",
                "user.name=qa",
                "-c",
                "user.email=qa@localhost",
                "commit",
                "-q",
                "-m",
                "a",
            ],
        );
        let sha = git_ok(&origin, &["rev-parse", "HEAD"]);
        let url = origin.to_string_lossy().replace('\\', "/");
        let url = format!("file:///{}", url.trim_start_matches('/'));
        let dir = base.join("kept");
        std::fs::create_dir_all(&dir).expect("a folder");
        git_ok(&dir, &["init", "-q"]);
        git_ok(&dir, &["remote", "add", "origin", &url]);
        git_ok(&dir, &["config", "--local", "gc.auto", "0"]);
        git_ok(
            &dir,
            &[
                "fetch",
                "-q",
                "--no-tags",
                "--depth=1",
                "origin",
                &format!("+{sha}:refs/remotes/origin/main"),
            ],
        );
        if disable {
            git_ok(&dir, &["sparse-checkout", "disable"]);
        }
        let _ = git(
            &dir,
            &[
                "config",
                "--local",
                "--unset-all",
                "extensions.worktreeConfig",
            ],
        );
        git_ok(
            &dir,
            &[
                "checkout",
                "-q",
                "--force",
                "-B",
                "main",
                "refs/remotes/origin/main",
            ],
        );
        dir
    }

    /// `file`'s `key=value` pairs as the guard reads them; nothing if it isn't there.
    fn pairs(file: &Path) -> Vec<String> {
        if !file.exists() {
            return Vec::new();
        }
        let parent = file.parent().expect("a parent");
        let out = git(
            parent,
            &[
                "config",
                "--no-includes",
                "--file",
                file.to_str().expect("a path"),
                "--list",
                "--null",
            ],
        );
        assert!(out.status.success(), "git reads {file:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout)
            .split('\0')
            .filter(|entry| !entry.is_empty())
            .map(|entry| entry.replacen('\n', "=", 1))
            .collect()
    }

    /// `pairs` as a config file's text, written in git's own sections.
    fn text(pairs: &[String]) -> String {
        let mut out = String::new();
        for pair in pairs {
            let (key, value) = pair.split_once('=').expect("a pair");
            let (section, rest) = key.split_once('.').expect("a section");
            let header = match rest.rsplit_once('.') {
                Some((sub, _)) => format!("[{section} \"{sub}\"]"),
                None => format!("[{section}]"),
            };
            let name = rest.rsplit('.').next().expect("a name");
            out.push_str(&format!("{header}\n\t{name} = {value}\n"));
        }
        out
    }

    /// The guard's rule on a checkout's two config files: each key on `$allowed` with its value, and none held twice. What
    /// it finds, in the guard's own words.
    fn guard_findings(dir: &Path, allowed: &[String]) -> Vec<String> {
        let mut held: Vec<String> = Vec::new();
        let mut found = Vec::new();
        for file in ["config", "config.worktree"] {
            for pair in pairs(&dir.join(".git").join(file)) {
                let k = key(&pair).to_owned();
                if !allowed.iter().any(|a| key(a) == k) {
                    found.push(format!("config key off the allowlist: {k}"));
                } else if !allowed.contains(&pair) {
                    found.push(format!("config value off the allowlist: {pair}"));
                }
                held.push(k);
            }
        }
        let mut sorted = held.clone();
        sorted.sort();
        sorted.dedup();
        for k in sorted {
            if held.iter().filter(|h| h.eq_ignore_ascii_case(&k)).count() > 1 {
                found.push(format!("repeated config key: {k}"));
            }
        }
        found
    }

    /// The whole list, with `wrong` in place of its key's value, as the requirement says to plant it: the sparse keys in
    /// `.git/config.worktree`, the rest in `.git/config`, both written over the checkout's own.
    fn plant_split(dir: &Path, allowed: &[String], wrong: Option<&str>) {
        let pairs: Vec<String> = allowed
            .iter()
            .map(|pair| match wrong {
                Some(w) if key(w) == key(pair) => w.to_owned(),
                _ => pair.clone(),
            })
            .collect();
        let (worktree, config): (Vec<String>, Vec<String>) =
            pairs.into_iter().partition(|p| SPARSE.contains(&key(p)));
        std::fs::write(dir.join(".git/config"), text(&config)).expect("a planted config");
        std::fs::write(dir.join(".git/config.worktree"), text(&worktree))
            .expect("a planted config");
    }

    /// The planting the PC's nightly failed on: the whole list in `.git/config`, the checkout's `config.worktree` kept.
    fn plant_whole_in_config(dir: &Path, allowed: &[String]) {
        std::fs::write(dir.join(".git/config"), text(allowed)).expect("a planted config");
    }

    fn check_clean_checkout_split(disable: bool) {
        let allowed = allowed();
        for k in SPARSE {
            assert!(
                allowed.iter().any(|pair| key(pair) == k),
                "{k} isn't on $allowed"
            );
        }
        let dir = checkout(&scratch("clean"), disable);
        let mut worktree: Vec<String> = pairs(&dir.join(".git/config.worktree"))
            .iter()
            .map(|p| key(p).to_owned())
            .collect();
        worktree.sort();
        assert_eq!(
            worktree, SPARSE,
            "a clean checkout's config.worktree doesn't hold exactly the sparse keys"
        );
        for pair in pairs(&dir.join(".git/config")) {
            assert!(
                !SPARSE.contains(&key(&pair)),
                "a clean checkout's .git/config holds {pair}"
            );
        }
        // What's there is on the list, each value as the list has it.
        for pair in pairs(&dir.join(".git/config.worktree")) {
            assert!(
                allowed.contains(&pair),
                "config.worktree's {pair} isn't on $allowed"
            );
        }
    }

    #[test]
    fn clean_checkout_holds_the_sparse_keys_in_config_worktree() {
        check_clean_checkout_split(true);
    }

    negative_control!(
        clean_checkout_holds_the_sparse_keys_in_config_worktree,
        "a checkout made without sparse-checkout disable",
        expected = "a clean checkout's config.worktree doesn't hold exactly the sparse keys",
        check_clean_checkout_split(false)
    );

    /// The whole list planted per the requirement passes the guard's key rule; each wrong value planted the same way is
    /// refused for its value, and nothing is held twice.
    fn check_split_planting(split: bool) {
        let allowed = allowed();
        let dir = checkout(&scratch("plant"), true);
        if split {
            plant_split(&dir, &allowed, None);
        } else {
            plant_whole_in_config(&dir, &allowed);
        }
        let found = guard_findings(&dir, &allowed);
        assert!(
            found.is_empty(),
            "the guard's rule refuses its own list: {found:?}"
        );
        let mut all = pairs(&dir.join(".git/config"));
        all.extend(pairs(&dir.join(".git/config.worktree")));
        all.sort();
        let mut want = allowed.clone();
        want.sort();
        assert_eq!(
            all, want,
            "the planted files aren't the list, each pair once"
        );
        for k in SPARSE {
            let wrong = format!("{k}=true");
            assert!(!allowed.contains(&wrong), "{wrong} is on $allowed");
            let dir = checkout(&scratch("wrong"), true);
            plant_split(&dir, &allowed, Some(&wrong));
            assert_eq!(
                guard_findings(&dir, &allowed),
                vec![format!("config value off the allowlist: {wrong}")],
                "a wrong sparse value isn't refused for its value alone"
            );
        }
        let wrong = "gc.auto=1";
        let dir = checkout(&scratch("wrong"), true);
        plant_split(&dir, &allowed, Some(wrong));
        assert_eq!(
            guard_findings(&dir, &allowed),
            vec![format!("config value off the allowlist: {wrong}")],
            "a wrong value in .git/config isn't refused for its value alone"
        );
    }

    #[test]
    fn whole_list_planted_split_passes_the_guards_rule() {
        check_split_planting(true);
    }

    negative_control!(
        whole_list_planted_split_passes_the_guards_rule,
        "the whole list in .git/config over the checkout's own config.worktree",
        expected = "the guard's rule refuses its own list",
        check_split_planting(false)
    );
}

mod golden_in_ci {
    //! The golden runner is reachable from CI. `cargo xtask golden <suite>` renders each case of the suite and writes a
    //! summary under `target/golden/`; `cargo xtask golden --all` is registered in `cargo xtask ci`, run on every commit,
    //! and its listing form renders nothing. Each test has a registered negative control.

    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::Mutex;
    use std::time::SystemTime;

    use validation::negative_control;
    use xtask::golden;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    // --- `cargo xtask golden <suite>`, through the binary ---------------------------------------------------------------

    /// Runs the xtask binary with `args` and `CARGO_TARGET_DIR` set to a scratch directory: it must pass, and the self-test
    /// gradient's summary must be written under `<target>/golden/selftest/gradient/`.
    fn check_binary_renders_selftest(name: &str, args: &[&str]) {
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("golden_bin_{name}"));
        let _ = fs::remove_dir_all(&target);
        fs::create_dir_all(&target).expect("scratch created");
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(args)
            .current_dir(repo_root())
            .env("CARGO_TARGET_DIR", &target)
            .output()
            .expect("xtask ran");
        assert!(
            output.status.success()
                && target
                    .join("golden/selftest/gradient/summary.txt")
                    .is_file(),
            "xtask {} did not render the self-test suite: {}{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn binary_golden_selftest_runs() {
        check_binary_renders_selftest("selftest", &["golden", "selftest"]);
    }

    negative_control!(
        binary_golden_selftest_runs,
        "a suite that does not exist",
        expected = "did not render the self-test suite",
        check_binary_renders_selftest("ctl", &["golden", "no_such_suite"])
    );

    // --- `cargo xtask ci` holds a golden runner that renders every suite ------------------------------------------------

    /// Serialises the checks that watch the golden output directory.
    static SERIAL: Mutex<()> = Mutex::new(());

    /// Runs `run` and checks that it passed and (re)wrote the self-test gradient's summary under the golden output
    /// directory after it started: the runner rendered the suites, rather than passing without rendering. Checks are
    /// serialised, so a test and its control, run side by side, never see each other's summary.
    fn check_runner_renders(run: fn() -> Result<(), String>) {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let summary = golden::output_dir(&repo_root()).join("selftest/gradient/summary.txt");
        let start = SystemTime::now();
        run().unwrap_or_else(|e| panic!("the golden runner failed: {e}"));
        let written = fs::metadata(&summary)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= start);
        assert!(
            written,
            "the ci golden runner did not render the suites: {} not written",
            summary.display()
        );
    }

    /// The registry's runner named `golden`: its full form and its listing form.
    fn golden_runner() -> &'static xtask::ci::Runner {
        xtask::ci::RUNNERS
            .iter()
            .find(|runner| runner.name == "golden")
            .expect("the ci registry holds no `golden` runner")
    }

    #[test]
    fn ci_golden_runner_renders() {
        check_runner_renders(golden_runner().run);
    }

    negative_control!(
        ci_golden_runner_renders,
        "a runner that passes without rendering",
        expected = "the ci golden runner did not render the suites",
        check_runner_renders(|| Ok(()))
    );

    // --- Its listing form renders nothing ------------------------------------------------------------------------------

    /// Runs `list` and checks that it passed and wrote no self-test summary after it started: the listing form of the
    /// runner (`cargo xtask ci --list`) loads and checks the cases but opens no device and renders nothing.
    fn check_runner_lists_without_rendering(list: fn() -> Result<(), String>) {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let summary = golden::output_dir(&repo_root()).join("selftest/gradient/summary.txt");
        let start = SystemTime::now();
        list().unwrap_or_else(|e| panic!("the golden listing failed: {e}"));
        let written = fs::metadata(&summary)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t >= start);
        assert!(
            !written,
            "the ci golden listing rendered the suites: {} written",
            summary.display()
        );
    }

    #[test]
    fn ci_golden_listing_renders_nothing() {
        check_runner_lists_without_rendering(golden_runner().list);
    }

    negative_control!(
        ci_golden_listing_renders_nothing,
        "the runner's full form in place of its listing form",
        expected = "the ci golden listing rendered the suites",
        check_runner_lists_without_rendering(golden_runner().run)
    );
}
