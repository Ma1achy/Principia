//! `.github/scripts/win_retry.py` and `.github/workflows/win-retry.yml`: a job on the Windows PC that stops on a
//! runner-level fault is re-run once, automatically, by a hosted job; a hang, a run cancelled by a newer one, a job no
//! runner took and a failure of the job's own are logged and never re-run (the owner's goal of 12 Nov 2026, item 5:
//! "Unclear stop: one automatic re-run; hang: cancelled by time limit; both logged"; the classifier is a script with
//! tests against saved logs).
//!
//! The runs are real, trimmed, under `fixtures/win_retry/` (`fixtures/README.md`): a test failure on `main`
//! (43316207795), a job ended by its own time limit (43146846084), steps ended by theirs (43225140437), a job a newer run
//! cancelled before any runner took it (42751477363), and a nightly whose three jobs failed on their own, one cancelled
//! by hand (43023140554). No run on the PC has yet lost its runner or been shut down mid-job, so those cases edit the
//! saved test failure in the one respect they turn on: its annotation, GitHub's text for a runner gone, and no log.
//!
//! - `ci_win_retry_reruns_*`: a runner lost and a runner shut down are re-run once, that job alone;
//! - `ci_win_retry_keeps_*`: a test failure (one the runner's going follows in a later step too), a hang (the job's
//!   limit and a step's, and a step's in a job that passed on from it, which is logged too), a run cancelled by a newer one, a job no runner took, a second attempt, a fault once a newer
//!   run of it has started, and a run of a pull request or of a push to another branch are not;
//! - `ci_win_retry_a_limit_*`: a step's limit the job passed on from is a row of its own beside the job's verdict (a
//!   runner lost after it re-run once, a failure of its own after it `own`), and a limit that stopped the job a hang;
//! - `ci_win_retry_logs_every_time_limit_once`: every distinct limit in a job, stopping or passed on from, is a row of
//!   its own, once, in a hung job and a passing one;
//! - `ci_win_retry_mixed_runs`: one fault beside failures of their own is re-run alone; two faults alone are re-run
//!   together; two beside a failure of its own are not;
//! - `ci_win_retry_decide_*`: `decide`, under a stand-in `gh`, asks for the one re-run and writes every unclear stop and
//!   hang to the step summary, with the run, the job, the step, the signature and the re-run's id, and a re-run says it
//!   is one; a passing run's step that reached its limit is logged and not re-run; a page of newer runs (100) that
//!   stops short of the run counts as unread, and nothing is re-run;
//! - `ci_win_retry_workflow_*`: `win-retry.yml`, parsed: `workflow_run` on `win-gpu` and `runner-proof` alone, hosted,
//!   the least permissions, the repository guard, a passing run read, and `main`'s checkout.
//!
//! Each test has its negative control. Unix only: `decide`'s stand-in `gh` is a shell script.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use validation::negative_control;
use validation::spawn::{write_executable, Spawn};
use yaml_rust2::{Yaml, YamlLoader};

use crate::scratch;
use scratch::Scratch;

const SCRIPT: &str = ".github/scripts/win_retry.py";
const WORKFLOW: &str = ".github/workflows/win-retry.yml";
/// `main`, a push: `win-vulkan` failed its own tests.
const TEST_RUN: &str = "43316207795";
const TEST_JOB: &str = "131524774857";
/// A dispatch: `wsl-register` ended by its own limit of an hour.
const JOB_LIMIT_RUN: &str = "43146846084";
/// A dispatch's second attempt: `wsl-register`'s two downloads each ended by its own limit.
const STEP_LIMIT_RUN: &str = "43225140437";
const STEP_LIMIT_JOB: &str = "131274911991";
/// That run's first download's limit, GitHub's annotation for it: a step that `continue-on-error` lets the job pass on
/// from.
const FIRST_DOWNLOAD_LIMIT: &str = "The action 'This run's image' has timed out after 25 minutes.";
/// That run's second download.
const SECOND_DOWNLOAD: &str = "This run's image, again if the first download didn't finish whole";
/// The verdict for a step's time limit in a job that passed on from it.
const RECOVERED: &str = "hang, a step ended by its time limit, the job passing on: not re-run";
/// `main`, a push: `win-vulkan` cancelled, waiting, by a newer run.
const NEWER_RUN: &str = "42751477363";
const NEWER_JOB: &str = "129615866444";
/// The schedule: `win-vulkan` and `win-self-check` failed their own steps; `win-tests` was cancelled by hand.
const NIGHTLY_RUN: &str = "43023140554";
const NIGHTLY_VULKAN: &str = "130531059475";
const NIGHTLY_CHECK: &str = "130531059678";
/// GitHub's annotation for a self-hosted runner gone mid-job; no run on the PC has shown it yet.
const LOST: &str = "The self-hosted runner: malachys-pc-rtx2080s lost communication with the server. Verify the \
                    machine is running and has a healthy network connection. Anything in your workflow that \
                    terminates the runner process, starves it for CPU/Memory, or blocks its network access can cause \
                    this error.";
/// The runner's own text when its service stops mid-job (`actions/runner`, `src/Runner.Worker/JobRunner.cs`).
const SHUTDOWN: &str = "The runner has received a shutdown signal. This can happen when the runner service is stopped, \
                        or a manually started runner is canceled.";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the workspace root")
        .to_path_buf()
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path))
        .unwrap_or_else(|e| panic!("ci_win_retry: {path}: {e}"))
}

fn script() -> String {
    read(SCRIPT)
}

/// `text` with `from` replaced by `to`, which must be in it: a control's one edit.
#[cfg(feature = "controls")]
fn edit(text: &str, from: &str, to: &str) -> String {
    assert!(
        text.contains(from),
        "ci_win_retry: a control's edit is gone"
    );
    text.replacen(from, to, 1)
}

/// A run as the classifier reads it.
#[derive(Clone)]
struct Run {
    run: Value,
    jobs: Vec<Value>,
    annotations: Vec<(String, String)>,
    logs: Vec<(String, String)>,
    /// The newer runs of the workflow, each `{"id", "jobs"}`; `None` when they could not be read.
    newer: Option<Value>,
}

impl Run {
    /// The saved run `id`, read whole, no newer run of it known to have started.
    fn saved(id: &str) -> Run {
        let dir = root().join("fixtures/win_retry").join(id);
        let json = |p: &Path| -> Value {
            let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{p:?}: {e}"));
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{p:?}: {e}"))
        };
        let folder = |name: &str| -> Vec<(String, String)> {
            let Ok(entries) = std::fs::read_dir(dir.join(name)) else {
                return Vec::new();
            };
            let mut out: Vec<(String, String)> = entries
                .map(|e| e.expect("entry").path())
                .map(|p| {
                    let id = p.file_stem().expect("stem").to_string_lossy().into_owned();
                    (id, std::fs::read_to_string(&p).expect("a saved file"))
                })
                .collect();
            out.sort();
            out
        };
        Run {
            run: json(&dir.join("run.json")),
            jobs: json(&dir.join("jobs.json"))
                .as_array()
                .expect("jobs")
                .clone(),
            annotations: folder("annotations"),
            logs: folder("logs"),
            newer: Some(json!([])),
        }
    }

    fn job(&mut self, id: &str) -> &mut Value {
        self.jobs
            .iter_mut()
            .find(|j| j["id"].as_u64() == id.parse().ok())
            .unwrap_or_else(|| panic!("ci_win_retry: no job {id}"))
    }

    /// The job `id`'s only annotation, a failure saying `message`, and no log, as a runner that went leaves it.
    fn gone(self, id: &str, message: &str) -> Run {
        self.annotated(id, &[message])
    }

    /// The job `id`'s annotations, failures saying `messages`, and no log.
    fn annotated(mut self, id: &str, messages: &[&str]) -> Run {
        let listed: Vec<Value> = messages
            .iter()
            .map(|m| json!({"annotation_level": "failure", "message": m}))
            .collect();
        self.annotations.retain(|(k, _)| k != id);
        self.annotations
            .push((id.to_owned(), Value::from(listed).to_string()));
        self.logs.retain(|(k, _)| k != id);
        self
    }

    /// The job `id`'s saved annotations and log kept, and one more failure annotation saying `message` after them.
    fn appended(mut self, id: &str, message: &str) -> Run {
        let at = self.annotations.iter().position(|(k, _)| k == id);
        let mut listed: Vec<Value> = at
            .map(|i| serde_json::from_str(&self.annotations[i].1).expect("saved annotations"))
            .unwrap_or_default();
        listed.push(json!({"annotation_level": "failure", "message": message}));
        let text = Value::from(listed).to_string();
        match at {
            Some(i) => self.annotations[i].1 = text,
            None => self.annotations.push((id.to_owned(), text)),
        }
        self
    }

    /// The job `id` with no annotation and no log.
    fn bare(mut self, id: &str) -> Run {
        self.annotations.retain(|(k, _)| k != id);
        self.logs.retain(|(k, _)| k != id);
        self
    }

    /// The job `id`'s steps named `name` concluding `conclusion`.
    fn step(mut self, id: &str, name: &str, conclusion: &str) -> Run {
        let steps = self.job(id)["steps"].as_array_mut().expect("steps");
        let mut found = false;
        for step in steps.iter_mut().filter(|s| s["name"] == name) {
            step["conclusion"] = json!(conclusion);
            found = true;
        }
        assert!(found, "ci_win_retry: no step {name}");
        self
    }

    fn attempt(mut self, n: u32) -> Run {
        self.run["run_attempt"] = json!(n);
        self
    }

    fn on(mut self, event: &str, branch: &str) -> Run {
        self.run["event"] = json!(event);
        self.run["head_branch"] = json!(branch);
        self
    }

    /// A newer run of the workflow, `id`, whose job `name` ended `conclusion` (`null` while it waits or runs).
    fn newer_run(mut self, id: u64, name: &str, conclusion: Value) -> Run {
        let mut runs = self.newer.take().unwrap_or_else(|| json!([]));
        runs.as_array_mut()
            .expect("runs")
            .push(json!({"id": id, "jobs": [{"name": name, "conclusion": conclusion}]}));
        self.newer = Some(runs);
        self
    }

    fn newer_unread(mut self) -> Run {
        self.newer = None;
        self
    }

    fn write(&self, dir: &Path) {
        std::fs::create_dir_all(dir.join("annotations")).expect("annotations");
        std::fs::create_dir_all(dir.join("logs")).expect("logs");
        std::fs::write(dir.join("run.json"), self.run.to_string()).expect("run");
        std::fs::write(
            dir.join("jobs.json"),
            Value::from(self.jobs.clone()).to_string(),
        )
        .expect("jobs");
        for (id, text) in &self.annotations {
            std::fs::write(dir.join("annotations").join(format!("{id}.json")), text)
                .expect("annotations");
        }
        for (id, text) in &self.logs {
            std::fs::write(dir.join("logs").join(format!("{id}.log")), text).expect("log");
        }
        if let Some(newer) = &self.newer {
            std::fs::write(dir.join("newer.json"), newer.to_string()).expect("newer");
        }
    }
}

/// The saved test failure, its runner lost mid-job.
fn lost() -> Run {
    Run::saved(TEST_RUN).gone(TEST_JOB, LOST)
}

/// The saved step limits' run as it would read had the second download finished: the first download ended by its limit,
/// its annotation kept, every step, the job and the run passing, at the first attempt.
fn recovered() -> Run {
    let mut run = Run::saved(STEP_LIMIT_RUN)
        .attempt(1)
        .annotated(STEP_LIMIT_JOB, &[FIRST_DOWNLOAD_LIMIT]);
    let job = run.job(STEP_LIMIT_JOB);
    job["conclusion"] = json!("success");
    for step in job["steps"].as_array_mut().expect("steps") {
        if step["conclusion"] == "failure" {
            step["conclusion"] = json!("success");
        }
    }
    run.run["conclusion"] = json!("success");
    run
}

/// `run`, classified by `script`: what it printed.
fn classified(script: &str, run: &Run) -> String {
    let dir = Scratch::new("ci_win_retry_classify");
    std::fs::create_dir_all(&*dir).expect("scratch folder");
    let file = dir.join("win_retry.py");
    std::fs::write(&file, script).expect("script written");
    let data = dir.join("run");
    run.write(&data);
    let out = Command::new("python3")
        .arg("-I")
        .arg(&file)
        .arg("classify")
        .arg(&data)
        .timed_output()
        .expect("ci_win_retry: python3 ran");
    assert!(out.status.success(), "ci_win_retry: the classifier failed");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// What `script` asks of `run`: its first line, `rerun=…`.
fn rerun(script: &str, run: &Run) -> String {
    classified(script, run)
        .lines()
        .next()
        .expect("ci_win_retry: a verdict")
        .to_owned()
}

/// Asserts `script` re-runs nothing of `run`, and that its line for `job` gives `kind`.
fn check_kept(script: &str, case: &str, run: &Run, job: &str, kind: &str) {
    let text = classified(script, run);
    assert!(text.starts_with("rerun=none\n"), "{case}: re-run");
    assert!(
        text.lines()
            .any(|l| l.starts_with(&format!("job={job}: {kind}"))),
        "{case}: not logged as {kind}"
    );
}

// ---- A runner-level fault is re-run once ------------------------------------------------------------------------------

fn check_lost(script: &str) {
    assert_eq!(
        rerun(script, &lost()),
        format!("rerun=job {TEST_JOB}"),
        "a runner lost mid-job: not re-run"
    );
    assert_eq!(
        rerun(script, &lost().on("schedule", "main")),
        format!("rerun=job {TEST_JOB}"),
        "a runner lost mid-job on a nightly: not re-run"
    );
    assert_eq!(
        rerun(script, &lost().on("workflow_dispatch", "task/x")),
        format!("rerun=job {TEST_JOB}"),
        "a runner lost mid-job on a dispatch: not re-run"
    );
    let text = classified(script, &lost());
    assert!(
        text.lines()
            .any(|l| l == format!("evidence=win-vulkan: {LOST}")),
        "a runner lost mid-job: the line it rests on is not logged"
    );
}

#[test]
fn ci_win_retry_reruns_a_runner_lost_mid_job() {
    check_lost(&script());
    #[cfg(unix)]
    retry::reruns_a_runner_lost_or_shut_down_once();
}

negative_control!(
    ci_win_retry_reruns_a_runner_lost_mid_job,
    "a classifier without the lost runner's signature",
    expected = "a runner lost mid-job: not re-run",
    check_lost(&edit(
        &script(),
        "lost communication with the server\")",
        "lost touch with the server\")"
    ))
);

fn check_shutdown(script: &str) {
    assert_eq!(
        rerun(script, &Run::saved(TEST_RUN).gone(TEST_JOB, SHUTDOWN)),
        format!("rerun=job {TEST_JOB}"),
        "a runner shut down mid-job: not re-run"
    );
}

#[test]
fn ci_win_retry_reruns_a_runner_shut_down_mid_job() {
    check_shutdown(&script());
}

negative_control!(
    ci_win_retry_reruns_a_runner_shut_down_mid_job,
    "a classifier without the shutdown signal",
    expected = "a runner shut down mid-job: not re-run",
    check_shutdown(&edit(
        &script(),
        "re.compile(r\"The runner has received a shutdown signal\")",
        "re.compile(r\"The runner has received a stop signal\")"
    ))
);

// ---- What is never re-run -------------------------------------------------------------------------------------------

fn check_test_failure(script: &str) {
    check_kept(
        script,
        "a test failure",
        &Run::saved(TEST_RUN),
        "win-vulkan",
        "own",
    );
}

#[test]
fn ci_win_retry_keeps_a_test_failure() {
    check_test_failure(&script());
}

negative_control!(
    ci_win_retry_keeps_a_test_failure,
    "a classifier that reads a step's exit as a runner fault",
    expected = "a test failure: re-run",
    check_test_failure(&edit(
        &script(),
        "    (\"the runner received a shutdown signal\"",
        "    (\"a step's exit\", re.compile(r\"Process completed with exit code\")),\n    \
         (\"the runner received a shutdown signal\""
    ))
);

fn check_failure_then_fault(script: &str) {
    // The saved test failure (four steps failed on their own output, the job running on past each), then the runner
    // shut down or lost in a later step: its failures stand, and it is not re-run.
    check_kept(
        script,
        "a test failure, then a shutdown",
        &Run::saved(TEST_RUN).appended(TEST_JOB, SHUTDOWN),
        "win-vulkan",
        "own at step 'cargo nextest run -p validation -p xtask -p engine'",
    );
    check_kept(
        script,
        "a test failure, then a lost runner",
        &Run::saved(TEST_RUN).appended(TEST_JOB, LOST),
        "win-vulkan",
        "own",
    );
    // The failure in the log alone, the annotations the runner's only.
    let mut logged = Run::saved(TEST_RUN);
    logged.annotations.retain(|(k, _)| k != TEST_JOB);
    let logged = logged.appended(TEST_JOB, SHUTDOWN);
    check_kept(
        script,
        "a test failure in the log, then a shutdown",
        &logged,
        "win-vulkan",
        "own",
    );
    // A cancel's line or an empty one beside the runner's going is no failure of the job's own: still re-run.
    let cut = Run::saved(TEST_RUN).annotated(TEST_JOB, &["The operation was canceled.", SHUTDOWN]);
    assert_eq!(
        rerun(script, &cut),
        format!("rerun=job {TEST_JOB}"),
        "a shutdown beside a cancel's line: not re-run"
    );
    let blank = Run::saved(TEST_RUN).annotated(TEST_JOB, &["", LOST]);
    assert_eq!(
        rerun(script, &blank),
        format!("rerun=job {TEST_JOB}"),
        "a lost runner beside an empty line: not re-run"
    );
}

#[test]
fn ci_win_retry_keeps_a_test_failure_before_a_runner_fault() {
    check_failure_then_fault(&script());
}

negative_control!(
    ci_win_retry_keeps_a_test_failure_before_a_runner_fault,
    "a classifier that lets the runner's going outrank a failure before it",
    expected = "a test failure, then a shutdown: re-run",
    check_failure_then_fault(&edit(
        &script(),
        "            if own:\n",
        "            if False:\n"
    ))
);

mod failure_then_fault_cancel {
    use super::*;
    negative_control!(
        ci_win_retry_keeps_a_test_failure_before_a_runner_fault,
        "a classifier that reads a cancel's line as a failure of the job's own",
        expected = "a shutdown beside a cancel's line: not re-run",
        check_failure_then_fault(&edit(&script(), " and t.strip() != CANCELED]", "]"))
    );
}

mod failure_then_fault_blank {
    use super::*;
    negative_control!(
        ci_win_retry_keeps_a_test_failure_before_a_runner_fault,
        "a classifier that reads an empty line as a failure of the job's own",
        expected = "a lost runner beside an empty line: not re-run",
        check_failure_then_fault(&edit(
            &script(),
            "own = [t for t in texts if t.strip() and not signed(t)",
            "own = [t for t in texts if not signed(t)"
        ))
    );
}

fn check_hangs(script: &str) {
    check_kept(
        script,
        "a job at its limit",
        &Run::saved(JOB_LIMIT_RUN),
        "wsl-register",
        "hang at step 'This run's image'",
    );
    // The saved step limits' run, its second download stopping the job at its limit rather than passing on.
    check_kept(
        script,
        "steps at their limits",
        &Run::saved(STEP_LIMIT_RUN)
            .attempt(1)
            .step(STEP_LIMIT_JOB, SECOND_DOWNLOAD, "cancelled"),
        "wsl-register",
        &format!("hang at step '{SECOND_DOWNLOAD}': hang, ended by its time limit"),
    );
    // A hang beside a runner's signature is still a hang.
    let both = Run::saved(TEST_RUN).annotated(
        TEST_JOB,
        &[
            "The job has exceeded the maximum execution time of 2h36m0s",
            LOST,
        ],
    );
    check_kept(
        script,
        "a hang beside a lost runner",
        &both,
        "win-vulkan",
        "hang",
    );
    // A job whose state says it timed out.
    let mut timed = Run::saved(TEST_RUN).bare(TEST_JOB);
    timed.job(TEST_JOB)["conclusion"] = json!("timed_out");
    check_kept(script, "a job that timed out", &timed, "win-vulkan", "hang");
}

#[test]
fn ci_win_retry_keeps_a_hang() {
    check_hangs(&script());
}

negative_control!(
    ci_win_retry_keeps_a_hang,
    "a classifier that reads a lost runner before a time limit",
    expected = "a hang beside a lost runner: re-run",
    check_hangs(&edit(
        &script(),
        "    for text in texts:\n        m = TIME_LIMIT.search(text)",
        "    for text in texts:\n        if any(p.search(text) for _, p in SIGNATURES):\n            \
         return \"fault\", None, text\n    for text in texts:\n        m = TIME_LIMIT.search(text)"
    ))
);

mod hang_by_quote {
    use super::*;
    negative_control!(
        ci_win_retry_keeps_a_hang,
        "a step's limit unread when its name holds a quote",
        expected = "steps at their limits: not logged as hang",
        check_hangs(&edit(
            &script(),
            "TIME_LIMIT = re.compile(r\"The action '(.*)' has timed out",
            "TIME_LIMIT = re.compile(r\"The action '([^']*)' has timed out"
        ))
    );
}

fn check_recovered(script: &str) {
    let text = classified(script, &recovered());
    assert!(
        text.starts_with("rerun=none\n"),
        "a recovered step limit: re-run"
    );
    assert!(
        text.lines().any(|l| l
            == format!("job=wsl-register: hang at step 'This run's image': {RECOVERED}")),
        "a recovered step limit: not logged as a hang"
    );
    assert!(
        text.lines()
            .any(|l| l == format!("evidence=wsl-register: {FIRST_DOWNLOAD_LIMIT}")),
        "a recovered step limit: the line it rests on is not logged"
    );
    // A passing job with no limit reached logs nothing.
    let clean = classified(script, &recovered().bare(STEP_LIMIT_JOB));
    assert!(
        !clean.lines().any(|l| l.starts_with("job=")),
        "a passing job with no limit reached: logged"
    );
    // A recovered limit beside a fault leaves the fault to re-run alone, and is logged beside it.
    let mut beside = lost();
    beside.jobs.push(json!({
        "id": 1, "name": "wsl-proofs", "status": "completed", "conclusion": "success",
        "runner_name": "malachys-pc-rtx2080s", "labels": ["self-hosted", "windows", "nvidia"], "steps": []
    }));
    let beside = beside.appended("1", FIRST_DOWNLOAD_LIMIT);
    let text = classified(script, &beside);
    assert!(
        text.starts_with(&format!("rerun=job {TEST_JOB}\n")),
        "a fault beside a recovered step limit: not re-run alone"
    );
    assert!(
        text.lines()
            .any(|l| l.starts_with("job=wsl-proofs: hang at step 'This run's image'")),
        "a recovered step limit beside a fault: not logged"
    );
}

#[test]
fn ci_win_retry_keeps_a_step_limit_the_job_passed_on_from() {
    check_recovered(&script());
    #[cfg(unix)]
    recovered_limit::logs_a_step_limit_a_passing_job_went_on_from();
}

negative_control!(
    ci_win_retry_keeps_a_step_limit_the_job_passed_on_from,
    "a passing job's step limit unread",
    expected = "a recovered step limit: not logged as a hang",
    check_recovered(&edit(
        &script(),
        "        for step, evidence in recovered:\n",
        "        for step, evidence in []:\n"
    ))
);

mod recovered_as_fault {
    use super::*;
    negative_control!(
        ci_win_retry_keeps_a_step_limit_the_job_passed_on_from,
        "a passing job's step limit read as a fault",
        expected = "a recovered step limit: re-run",
        check_recovered(&edit(
            &script(),
            "rows.append([job[\"name\"], jid, \"hang\", step, evidence, RECOVERED])",
            "rows.append([job[\"name\"], jid, \"fault\", step, evidence, RECOVERED])"
        ))
    );
}

// ---- A step's limit the job passed on from is never the job's verdict -------------------------------------------------

/// The `job=wsl-register: …` lines of `text`.
fn register_rows(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| l.starts_with("job=wsl-register: "))
        .collect()
}

/// The saved step limits' run at its first attempt, its job's lines `messages` alone, no log.
fn limits_then(messages: &[&str]) -> Run {
    Run::saved(STEP_LIMIT_RUN)
        .attempt(1)
        .annotated(STEP_LIMIT_JOB, messages)
}

fn check_passed_on(script: &str) {
    let first_row = format!("job=wsl-register: hang at step 'This run's image': {RECOVERED}");
    // The saved run as it was: both downloads at their limits, passed on from, then the job failing its own check of
    // the image. Its verdict is its own failure, and each limit is a row of its own, once, though both the annotations
    // and the log carry it.
    let text = classified(script, &Run::saved(STEP_LIMIT_RUN).attempt(1));
    assert!(
        text.starts_with("rerun=none\n"),
        "a failure of its own after recovered limits: re-run"
    );
    let rows = register_rows(&text);
    assert_eq!(
        rows.first().copied(),
        Some(
            "job=wsl-register: own at step 'This run's image, never downloaded whole': a failure of the job's own: \
             not re-run"
        ),
        "a failure of its own after recovered limits: not its verdict"
    );
    assert_eq!(
        rows.len(),
        3,
        "a failure of its own after recovered limits: a limit logged more than once, or not at all"
    );
    assert!(
        rows.contains(&first_row.as_str())
            && rows.contains(
                &format!("job=wsl-register: hang at step '{SECOND_DOWNLOAD}': {RECOVERED}")
                    .as_str()
            ),
        "a failure of its own after recovered limits: a recovered limit not logged"
    );
    assert!(
        text.lines()
            .any(|l| l == "evidence=wsl-register: Process completed with exit code 1."),
        "a failure of its own after recovered limits: its own line not its evidence"
    );
    // A recovered limit, then the runner lost: a fault, re-run once, the limit logged beside it.
    let text = classified(script, &limits_then(&[FIRST_DOWNLOAD_LIMIT, LOST]));
    assert!(
        text.starts_with(&format!("rerun=job {STEP_LIMIT_JOB}\n")),
        "a lost runner after a recovered limit: not re-run"
    );
    let rows = register_rows(&text);
    assert_eq!(
        rows.first().copied(),
        Some(
            "job=wsl-register: fault at step 'This run's image, never downloaded whole': unclear stop, a \
             runner-level fault: re-run once"
        ),
        "a lost runner after a recovered limit: not its verdict"
    );
    assert_eq!(
        rows.get(1..),
        Some(&[first_row.as_str()][..]),
        "a lost runner after a recovered limit: the limit not logged beside it"
    );
    // A shutdown alike.
    assert_eq!(
        rerun(script, &limits_then(&[FIRST_DOWNLOAD_LIMIT, SHUTDOWN])),
        format!("rerun=job {STEP_LIMIT_JOB}"),
        "a shutdown after a recovered limit: not re-run"
    );
}

#[test]
fn ci_win_retry_a_limit_passed_on_from_is_never_the_verdict() {
    check_passed_on(&script());
}

negative_control!(
    ci_win_retry_a_limit_passed_on_from_is_never_the_verdict,
    "a failing job's every step limit read as its stop",
    expected = "a failure of its own after recovered limits: not its verdict",
    check_passed_on(&edit(
        &script(),
        "if m and (passed or passed_on(job, m.group(1))):",
        "if m and passed:"
    ))
);

mod passed_on_unlogged {
    use super::*;
    negative_control!(
        ci_win_retry_a_limit_passed_on_from_is_never_the_verdict,
        "a failing job's recovered limits left out of the log",
        expected = "a failure of its own after recovered limits: a limit logged more than once, or not at all",
        check_passed_on(&edit(
            &script(),
            "        for step, evidence in recovered:\n",
            "        for step, evidence in (recovered if job.get(\"conclusion\") in PASSED else []):\n"
        ))
    );
}

mod passed_on_twice {
    use super::*;
    negative_control!(
        ci_win_retry_a_limit_passed_on_from_is_never_the_verdict,
        "a limit logged once per line that carries it",
        expected = "a failure of its own after recovered limits: a limit logged more than once, or not at all",
        check_passed_on(&edit(
            &script(),
            "            if limit not in found:\n",
            "            if True:\n"
        ))
    );
}

mod passed_on_in_the_verdict {
    use super::*;
    negative_control!(
        ci_win_retry_a_limit_passed_on_from_is_never_the_verdict,
        "a failing job's verdict read from every line, recovered limits among them",
        expected = "a failure of its own after recovered limits: not its verdict",
        check_passed_on(&edit(
            &script(),
            "kind, step, evidence = kind_of(job, texts)",
            "kind, step, evidence = kind_of(job, lines(annotations.get(jid, []), logs.get(jid)))"
        ))
    );
}

fn check_stopping_limit(script: &str) {
    // The first download stopping the job at its limit, then the runner lost: a hang, never re-run.
    let stopped = limits_then(&[FIRST_DOWNLOAD_LIMIT, LOST]).step(
        STEP_LIMIT_JOB,
        "This run's image",
        "cancelled",
    );
    check_kept(
        script,
        "a stopping step limit",
        &stopped,
        "wsl-register",
        "hang at step 'This run's image': hang, ended by its time limit: not re-run",
    );
    assert_eq!(
        register_rows(&classified(script, &stopped)).len(),
        1,
        "a stopping step limit: logged as passed on from too"
    );
    // A limit naming no step of the job is read as its stop.
    let unnamed = limits_then(&[
        "The action 'A step this job lacks' has timed out after 25 minutes.",
        LOST,
    ]);
    check_kept(
        script,
        "a limit on a step the job doesn't name",
        &unnamed,
        "wsl-register",
        "hang at step 'A step this job lacks'",
    );
    // Two steps of the name, one passed on from and one stopped: a stop.
    let mut twice = limits_then(&[FIRST_DOWNLOAD_LIMIT, LOST]);
    let steps = twice.job(STEP_LIMIT_JOB)["steps"]
        .as_array_mut()
        .expect("steps");
    steps.push(json!({"number": 99, "name": "This run's image", "status": "completed", "conclusion": "cancelled"}));
    check_kept(
        script,
        "a limit on a step of a repeated name, one stopped",
        &twice,
        "wsl-register",
        "hang at step 'This run's image'",
    );
    // A recovered limit, then the job ended at its own: a hang.
    let mut timed = limits_then(&[FIRST_DOWNLOAD_LIMIT, LOST]);
    timed.job(STEP_LIMIT_JOB)["conclusion"] = json!("timed_out");
    check_kept(
        script,
        "a job that timed out after a recovered limit",
        &timed,
        "wsl-register",
        "hang",
    );
}

#[test]
fn ci_win_retry_a_limit_that_stops_the_job_is_a_hang() {
    check_stopping_limit(&script());
}

negative_control!(
    ci_win_retry_a_limit_that_stops_the_job_is_a_hang,
    "a limit read as passed on from whatever its step's conclusion",
    expected = "a stopping step limit: re-run",
    check_stopping_limit(&edit(
        &script(),
        "all(s.get(\"conclusion\") == \"success\" for s in named)",
        "True"
    ))
);

mod stopping_unnamed {
    use super::*;
    negative_control!(
        ci_win_retry_a_limit_that_stops_the_job_is_a_hang,
        "a limit on no step of the job read as passed on from",
        expected = "a limit on a step the job doesn't name: re-run",
        check_stopping_limit(&edit(
            &script(),
            "return bool(named) and all(",
            "return all("
        ))
    );
}

mod stopping_repeated {
    use super::*;
    negative_control!(
        ci_win_retry_a_limit_that_stops_the_job_is_a_hang,
        "one passing step of the name enough to pass on",
        expected = "a limit on a step of a repeated name, one stopped: re-run",
        check_stopping_limit(&edit(
            &script(),
            "all(s.get(\"conclusion\") == \"success\" for s in named)",
            "any(s.get(\"conclusion\") == \"success\" for s in named)"
        ))
    );
}

mod stopping_timed_out {
    use super::*;
    negative_control!(
        ci_win_retry_a_limit_that_stops_the_job_is_a_hang,
        "a job's timed_out conclusion unread",
        expected = "a job that timed out after a recovered limit: re-run",
        check_stopping_limit(&edit(
            &script(),
            "    if job.get(\"conclusion\") == \"timed_out\":",
            "    if False:"
        ))
    );
}

/// The verdict for a time limit that stopped the job.
const STOPPED: &str = "hang, ended by its time limit: not re-run";

fn check_every_limit(script: &str) {
    let second_limit = format!("The action '{SECOND_DOWNLOAD}' has timed out after 25 minutes.");
    let first_hang = format!("job=wsl-register: hang at step 'This run's image': {STOPPED}");
    let second_hang = format!("job=wsl-register: hang at step '{SECOND_DOWNLOAD}': {STOPPED}");
    // The saved run, both downloads stopping the job at their limits, each carried by an annotation and a log line:
    // a hang, never re-run, each limit a row of its own, once.
    let both = Run::saved(STEP_LIMIT_RUN)
        .attempt(1)
        .step(STEP_LIMIT_JOB, "This run's image", "cancelled")
        .step(STEP_LIMIT_JOB, SECOND_DOWNLOAD, "cancelled");
    let text = classified(script, &both);
    assert!(
        text.starts_with("rerun=none\n"),
        "two stopping step limits: re-run"
    );
    let rows = register_rows(&text);
    assert!(
        rows.contains(&first_hang.as_str()) && rows.contains(&second_hang.as_str()),
        "two stopping step limits: a limit not logged"
    );
    assert_eq!(
        rows.len(),
        2,
        "two stopping step limits: a limit logged more than once"
    );
    assert!(
        text.lines()
            .any(|l| l == format!("evidence=wsl-register: {FIRST_DOWNLOAD_LIMIT}"))
            && text
                .lines()
                .any(|l| l == format!("evidence=wsl-register: {second_limit}")),
        "two stopping step limits: a line it rests on not logged"
    );
    // The saved run, the first download passed on from and the second stopping the job: the stop the verdict, the
    // recovered limit a row beside it.
    let text = classified(
        script,
        &Run::saved(STEP_LIMIT_RUN)
            .attempt(1)
            .step(STEP_LIMIT_JOB, SECOND_DOWNLOAD, "cancelled"),
    );
    assert_eq!(
        register_rows(&text),
        vec![
            second_hang.as_str(),
            format!("job=wsl-register: hang at step 'This run's image': {RECOVERED}").as_str(),
        ],
        "a stopping limit after a recovered one: a limit not logged, or logged twice"
    );
    // A step's limit stopping the job, then the job's own: two hangs.
    let job_limit = "The job has exceeded the maximum execution time of 1h0m0s";
    let text = classified(
        script,
        &limits_then(&[FIRST_DOWNLOAD_LIMIT, job_limit]).step(
            STEP_LIMIT_JOB,
            "This run's image",
            "cancelled",
        ),
    );
    assert!(
        text.starts_with("rerun=none\n"),
        "a step's limit, then the job's: re-run"
    );
    let rows = register_rows(&text);
    assert_eq!(
        rows.len(),
        2,
        "a step's limit, then the job's: the job's limit not logged"
    );
    assert!(
        text.lines()
            .any(|l| l == format!("evidence=wsl-register: {job_limit}")),
        "a step's limit, then the job's: the job's line not logged"
    );
    // A passing job with two limits it passed on from: each a row, once.
    let text = classified(
        script,
        &recovered().annotated(STEP_LIMIT_JOB, &[FIRST_DOWNLOAD_LIMIT, &second_limit]),
    );
    assert!(
        text.starts_with("rerun=none\n"),
        "two recovered limits in a passing job: re-run"
    );
    assert_eq!(
        register_rows(&text),
        vec![
            format!("job=wsl-register: hang at step 'This run's image': {RECOVERED}").as_str(),
            format!("job=wsl-register: hang at step '{SECOND_DOWNLOAD}': {RECOVERED}").as_str(),
        ],
        "two recovered limits in a passing job: a limit not logged"
    );
}

#[test]
fn ci_win_retry_logs_every_time_limit_once() {
    check_every_limit(&script());
    #[cfg(unix)]
    every_hang::logs_each_hang_of_a_job_once();
}

negative_control!(
    ci_win_retry_logs_every_time_limit_once,
    "a hung job's first limit logged alone",
    expected = "two stopping step limits: a limit not logged",
    check_every_limit(&edit(
        &script(),
        "for other in limits(job, texts):",
        "for other in []:"
    ))
);

mod every_limit_twice {
    use super::*;
    negative_control!(
        ci_win_retry_logs_every_time_limit_once,
        "a stopping limit logged once per line that carries it",
        expected = "two stopping step limits: a limit logged more than once",
        check_every_limit(&edit(
            &script(),
            "            if limit not in seen:\n",
            "            if True:\n"
        ))
    );
}

mod every_limit_verdict_twice {
    use super::*;
    negative_control!(
        ci_win_retry_logs_every_time_limit_once,
        "the verdict's own limit logged again beside it",
        expected = "two stopping step limits: a limit logged more than once",
        check_every_limit(&edit(
            &script(),
            "if other != (step, evidence):",
            "if True:"
        ))
    );
}

mod every_limit_recovered_beside_a_hang {
    use super::*;
    negative_control!(
        ci_win_retry_logs_every_time_limit_once,
        "a recovered limit unlogged beside a hung job's stop",
        expected = "a stopping limit after a recovered one: a limit not logged, or logged twice",
        check_every_limit(&edit(
            &script(),
            "        for step, evidence in recovered:\n",
            "        for step, evidence in (recovered if job.get(\"conclusion\") in PASSED else []):\n"
        ))
    );
}

mod every_limit_job_own {
    use super::*;
    negative_control!(
        ci_win_retry_logs_every_time_limit_once,
        "the job's own limit unread",
        expected = "a step's limit, then the job's: the job's limit not logged",
        check_every_limit(&edit(
            &script(),
            "|has exceeded the maximum execution time\")",
            "\")"
        ))
    );
}

mod every_limit_recovered_first_alone {
    use super::*;
    negative_control!(
        ci_win_retry_logs_every_time_limit_once,
        "a passing job's first recovered limit logged alone",
        expected = "two recovered limits in a passing job: a limit not logged",
        check_every_limit(&edit(
            &script(),
            "            if limit not in found:\n",
            "            if not found:\n"
        ))
    );
}

fn check_newer(script: &str) {
    check_kept(
        script,
        "a waiting run cancelled by a newer one",
        &Run::saved(NEWER_RUN),
        "win-vulkan",
        "newer",
    );
    // A running one, on the runner, cancelled by a newer one, with the runner's own line beside it.
    let mut running = Run::saved(TEST_RUN).annotated(
        TEST_JOB,
        &[
            "Canceling since a higher priority waiting request for win-vulkan exists",
            "The operation was canceled.",
            LOST,
        ],
    );
    running.job(TEST_JOB)["conclusion"] = json!("cancelled");
    check_kept(
        script,
        "a running job cancelled by a newer one",
        &running,
        "win-vulkan",
        "newer",
    );
}

#[test]
fn ci_win_retry_keeps_a_run_cancelled_by_a_newer_one() {
    check_newer(&script());
}

negative_control!(
    ci_win_retry_keeps_a_run_cancelled_by_a_newer_one,
    "a classifier that reads the runner's signature before a newer run's cancel",
    expected = "a running job cancelled by a newer one: re-run",
    check_newer(&edit(
        &script(),
        "    for text in texts:\n        if NEWER.search(text):",
        "    for text in texts:\n        if any(p.search(text) for _, p in SIGNATURES):\n            \
         return \"fault\", None, text\n    for text in texts:\n        if NEWER.search(text):"
    ))
);

fn check_untaken(script: &str) {
    check_kept(
        script,
        "a job no runner took",
        &Run::saved(NEWER_RUN).bare(NEWER_JOB),
        "win-vulkan",
        "untaken",
    );
}

#[test]
fn ci_win_retry_keeps_a_job_no_runner_took() {
    check_untaken(&script());
}

negative_control!(
    ci_win_retry_keeps_a_job_no_runner_took,
    "a classifier reading a job no runner took as a fault",
    expected = "a job no runner took: re-run",
    check_untaken(&edit(
        &script(),
        "return \"untaken\", None, \"no runner took the job\"",
        "return \"fault\", None, \"no runner took the job\""
    ))
);

fn check_second_attempt(script: &str) {
    let text = classified(script, &lost().attempt(2));
    assert!(text.starts_with("rerun=none\n"), "a second attempt: re-run");
    assert!(
        text.contains("attempt 2 is a re-run: nothing re-runs it again"),
        "a second attempt: the reason is not given"
    );
}

#[test]
fn ci_win_retry_keeps_a_second_attempt() {
    check_second_attempt(&script());
}

negative_control!(
    ci_win_retry_keeps_a_second_attempt,
    "re-runs up to the third attempt",
    expected = "a second attempt: re-run",
    check_second_attempt(&edit(
        &script(),
        "    if attempt != FIRST:",
        "    if attempt > 2:"
    ))
);

fn check_newer_started(script: &str) {
    for (case, run) in [
        (
            "a newer run waiting",
            lost().newer_run(43316207796, "win-vulkan", Value::Null),
        ),
        (
            "a newer run done",
            lost().newer_run(43316207796, "win-vulkan", json!("failure")),
        ),
        ("newer runs unread", lost().newer_unread()),
    ] {
        assert_eq!(rerun(script, &run), "rerun=none", "{case}: re-run");
    }
    // A newer run that skips the job, or holds only other jobs, leaves it to re-run.
    for (case, run) in [
        (
            "a newer run skipping it",
            lost().newer_run(43316207796, "win-vulkan", json!("skipped")),
        ),
        (
            "a newer run of another job",
            lost().newer_run(43316207796, "win-tests", json!("failure")),
        ),
    ] {
        assert_eq!(
            rerun(script, &run),
            format!("rerun=job {TEST_JOB}"),
            "{case}: not re-run"
        );
    }
}

#[test]
fn ci_win_retry_keeps_a_fault_once_a_newer_run_started() {
    check_newer_started(&script());
}

negative_control!(
    ci_win_retry_keeps_a_fault_once_a_newer_run_started,
    "a re-run while a newer run of the job waits",
    expected = "a newer run waiting: re-run",
    check_newer_started(&edit(
        &script(),
        "if job.get(\"name\") == name and job.get(\"conclusion\") != \"skipped\":",
        "if job.get(\"name\") == name and job.get(\"conclusion\") not in (\"skipped\", None):"
    ))
);

fn check_events(script: &str) {
    for (case, run) in [
        ("a pull request's run", lost().on("pull_request", "task/x")),
        ("a push to a branch", lost().on("push", "task/x")),
        ("a workflow_run", lost().on("workflow_run", "main")),
    ] {
        assert_eq!(rerun(script, &run), "rerun=none", "{case}: re-run");
    }
}

#[test]
fn ci_win_retry_keeps_other_events() {
    check_events(&script());
}

negative_control!(
    ci_win_retry_keeps_other_events,
    "a push to any branch re-run",
    expected = "a push to a branch: re-run",
    check_events(&edit(
        &script(),
        "    elif event == \"push\" and branch != BRANCH:",
        "    elif False:"
    ))
);

// ---- Several jobs -----------------------------------------------------------------------------------------------------

fn check_mixed(script: &str) {
    let one = Run::saved(NIGHTLY_RUN).gone(NIGHTLY_VULKAN, LOST);
    assert_eq!(
        rerun(script, &one),
        format!("rerun=job {NIGHTLY_VULKAN}"),
        "one fault beside failures of their own: not re-run alone"
    );
    let two = one.clone().gone(NIGHTLY_CHECK, SHUTDOWN);
    assert_eq!(
        rerun(script, &two),
        "rerun=none",
        "two faults beside a failure of its own: re-run"
    );
    let mut alone = two;
    alone.jobs.retain(|j| j["name"] != "win-tests");
    assert_eq!(
        rerun(script, &alone),
        "rerun=failed-jobs",
        "two faults alone: not re-run together"
    );
}

#[test]
fn ci_win_retry_mixed_runs() {
    check_mixed(&script());
}

negative_control!(
    ci_win_retry_mixed_runs,
    "every failed job re-run beside a failure of its own",
    expected = "two faults beside a failure of its own: re-run",
    check_mixed(&edit(
        &script(),
        "elif len(ready) > 1 and len(ready) == len(faults) and not others:",
        "elif len(ready) > 1 and len(ready) == len(faults):"
    ))
);

// ---- decide -----------------------------------------------------------------------------------------------------------

/// What `decide` did.
struct Decided {
    ok: bool,
    calls: Vec<String>,
    summary: String,
}

impl Decided {
    fn posts(&self) -> Vec<&String> {
        self.calls
            .iter()
            .filter(|c| c.contains("--method POST"))
            .collect()
    }
}

/// `decide` under `script`, on `run`, with a stand-in `gh` serving it as GitHub does: the attempt's jobs, each job's
/// annotations and log (a 404 for none), the workflow's runs (the newer ones first, then this one, one page of 100) and
/// each newer run's jobs, and refusing a re-run when `STUB_POST_ERR` is set.
fn decide(script: &str, run: &Run, env: &[(&str, &str)]) -> Decided {
    let dir = Scratch::new("ci_win_retry_decide");
    let data = dir.join("run");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    run.write(&data);
    std::fs::write(
        data.join("jobs-page"),
        json!({"jobs": run.jobs}).to_string(),
    )
    .expect("jobs page");
    let newer = run.newer.clone().unwrap_or_else(|| json!([]));
    let mut listed: Vec<Value> = newer
        .as_array()
        .expect("runs")
        .iter()
        .map(|r| json!({"id": r["id"]}))
        .collect();
    listed.push(json!({"id": 42}));
    // One page, as `per_page=100` gives it.
    listed.truncate(100);
    std::fs::write(
        data.join("runs"),
        json!({"workflow_runs": listed}).to_string(),
    )
    .expect("runs");
    for r in newer.as_array().expect("runs") {
        std::fs::write(
            data.join(format!("jobs-of-{}", r["id"])),
            json!({"jobs": r["jobs"]}).to_string(),
        )
        .expect("a newer run's jobs");
    }
    let file = dir.join("win_retry.py");
    std::fs::write(&file, script).expect("script written");
    let calls = dir.join("calls");
    std::fs::write(&calls, "").expect("calls");
    let summary = dir.join("summary");
    write_executable(
        &bin.join("gh"),
        "#!/bin/sh\n\
         printf '%s\\n' \"gh $*\" >> \"$STUB_CALLS\"\n\
         args=\"$*\"\n\
         case \"$args\" in\n\
           *'--method POST'*)\n\
             if [ -n \"$STUB_POST_ERR\" ]; then echo \"$STUB_POST_ERR\" >&2; exit 1; fi ;;\n\
           *'/attempts/'*'/jobs'*) cat \"$STUB_DATA/jobs-page\" ;;\n\
           *'/annotations'*)\n\
             id=${args##*check-runs/}; id=${id%%/*}\n\
             cat \"$STUB_DATA/annotations/$id.json\" 2> /dev/null || echo '[]' ;;\n\
           *'/logs')\n\
             id=${args##*jobs/}; id=${id%/logs}\n\
             cat \"$STUB_DATA/logs/$id.log\" 2> /dev/null || { echo 'gh: HTTP 404' >&2; exit 1; } ;;\n\
           *'/workflows/'*'/runs'*)\n\
             if [ -n \"$STUB_RUNS_ERR\" ]; then echo \"$STUB_RUNS_ERR\" >&2; exit 1; fi\n\
             cat \"$STUB_DATA/runs\" ;;\n\
           *'/runs/'*'/jobs'*)\n\
             id=${args##*runs/}; id=${id%%/*}\n\
             cat \"$STUB_DATA/jobs-of-$id\" ;;\n\
         esac\n\
         exit 0\n",
    )
    .expect("gh stand-in");
    let mut cmd = Command::new("python3");
    cmd.arg("-I")
        .arg(&file)
        .arg("decide")
        .current_dir(&*dir)
        .env(
            "PATH",
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env("STUB_CALLS", &calls)
        .env("STUB_DATA", &data)
        .env("GH_REPO", "o/r")
        .env("RUN_ID", "42")
        .env(
            "RUN_ATTEMPT",
            run.run["run_attempt"]
                .as_u64()
                .expect("attempt")
                .to_string(),
        )
        .env("RUN_EVENT", run.run["event"].as_str().expect("event"))
        .env(
            "HEAD_BRANCH",
            run.run["head_branch"].as_str().expect("branch"),
        )
        .env(
            "RUN_CONCLUSION",
            run.run["conclusion"].as_str().expect("conclusion"),
        )
        .env("WORKFLOW_ID", "7")
        .env("GITHUB_STEP_SUMMARY", &summary);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.timed_output().expect("ci_win_retry: decide ran");
    Decided {
        ok: out.status.success(),
        calls: std::fs::read_to_string(&calls)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect(),
        summary: std::fs::read_to_string(&summary).unwrap_or_default(),
    }
}

fn check_decide_rerun(script: &str) {
    let done = decide(script, &lost(), &[]);
    assert!(done.ok, "decide failed");
    assert_eq!(
        done.posts(),
        [&format!(
            "gh api --method POST repos/o/r/actions/jobs/{TEST_JOB}/rerun"
        )],
        "decide asked for something other than the one job's re-run"
    );
    assert!(
        done.summary
            .contains(&format!("**Decision: re-run job {TEST_JOB} once.**")),
        "the summary gives no decision"
    );
    let row = done
        .summary
        .lines()
        .find(|l| l.starts_with("| win-vulkan |"))
        .expect("the summary has no row for the job");
    for part in [
        "| cargo nextest run -p validation -p xtask -p engine |",
        "unclear stop, a runner-level fault: re-run once",
        "lost communication with the server",
        "| run 42, attempt 2 |",
    ] {
        assert!(
            row.contains(part),
            "the summary's row lacks the run, step, signature or re-run"
        );
    }
    // Asked of the newer runs only for a fault, and read before the re-run.
    let listed = done
        .calls
        .iter()
        .position(|c| c.contains("/workflows/7/runs"));
    let posted = done.calls.iter().position(|c| c.contains("--method POST"));
    assert!(
        listed.is_some_and(|l| posted.is_some_and(|p| l < p)),
        "the newer runs were not read before the re-run"
    );
}

#[test]
fn ci_win_retry_decide_reruns_the_one_job_and_logs_it() {
    check_decide_rerun(&script());
}

negative_control!(
    ci_win_retry_decide_reruns_the_one_job_and_logs_it,
    "the whole run re-run for one job",
    expected = "decide asked for something other than the one job's re-run",
    check_decide_rerun(&edit(
        &script(),
        "f\"repos/{repo}/actions/jobs/{rerun[1]}/rerun\" if rerun[0] == \"job\"",
        "f\"repos/{repo}/actions/runs/{run_id}/rerun\" if rerun[0] == \"job\""
    ))
);

mod no_signature_logged {
    use super::*;
    negative_control!(
        ci_win_retry_decide_reruns_the_one_job_and_logs_it,
        "a summary without the line the decision rests on",
        expected = "the summary's row lacks the run, step, signature or re-run",
        check_decide_rerun(&edit(
            &script(),
            "            cell = evidence.replace(",
            "            cell = \"\".replace("
        ))
    );
}

fn check_decide_logs(script: &str) {
    // A hang: logged, no re-run, and the newer runs not asked for.
    let done = decide(script, &Run::saved(JOB_LIMIT_RUN), &[]);
    assert!(done.ok, "decide failed on a hang");
    assert!(done.posts().is_empty(), "a hang: re-run");
    assert!(
        done.summary.contains(
            "| wsl-register | This run's image | hang, ended by its time limit: not re-run | \
             `The job has exceeded the maximum execution time of 1h0m0s` | — |"
        ),
        "a hang: not logged with its step and signature"
    );
    assert!(
        !done.calls.iter().any(|c| c.contains("/workflows/")),
        "a hang: the newer runs read"
    );
    // A re-run says it is one, whatever its result.
    let mut passed = Run::saved(TEST_RUN).attempt(2);
    passed.job(TEST_JOB)["conclusion"] = json!("success");
    passed.run["conclusion"] = json!("success");
    let done = decide(script, &passed, &[]);
    assert!(done.ok, "decide failed on a re-run");
    assert!(
        done.summary
            .contains("This is a re-run, attempt 2; the first attempt's record stays in run 42."),
        "a re-run doesn't say it is one"
    );
    // A refused re-run fails the job and says so.
    let done = decide(script, &lost(), &[("STUB_POST_ERR", "HTTP 403")]);
    assert!(!done.ok, "a refused re-run passed");
    assert!(
        done.summary.contains("the re-run request failed")
            && done.summary.contains("| requested, refused |"),
        "a refused re-run: not logged"
    );
    // Newer runs that can't be read re-run nothing.
    let done = decide(script, &lost(), &[("STUB_RUNS_ERR", "HTTP 502")]);
    assert!(done.posts().is_empty(), "newer runs unread: re-run");
}

#[test]
fn ci_win_retry_decide_logs_every_unclear_stop_and_hang() {
    check_decide_logs(&script());
    #[cfg(unix)]
    retry::logs_every_unclear_stop_and_hang();
}

negative_control!(
    ci_win_retry_decide_logs_every_unclear_stop_and_hang,
    "a re-run whose summary doesn't say it is one",
    expected = "a re-run doesn't say it is one",
    check_decide_logs(&edit(
        &script(),
        "    if attempt > FIRST:\n",
        "    if attempt > 9:\n"
    ))
);

fn check_decide_recovered(script: &str) {
    let done = decide(script, &recovered(), &[]);
    assert!(done.ok, "decide failed on a passing run");
    assert!(done.posts().is_empty(), "a recovered step limit: re-run");
    assert!(
        done.summary.contains(&format!(
            "| wsl-register | This run's image | {RECOVERED} | `{FIRST_DOWNLOAD_LIMIT}` | — |"
        )),
        "a recovered step limit: not logged with its step and signature"
    );
    assert!(
        !done.calls.iter().any(|c| c.contains("/workflows/")),
        "a recovered step limit: the newer runs read"
    );
}

#[test]
fn ci_win_retry_decide_logs_a_step_limit_the_job_passed_on_from() {
    check_decide_recovered(&script());
    #[cfg(unix)]
    recovered_limit::decide_logs_a_step_limit_of_a_passing_run();
}

negative_control!(
    ci_win_retry_decide_logs_a_step_limit_the_job_passed_on_from,
    "a passing job's annotations unread",
    expected = "a recovered step limit: not logged with its step and signature",
    check_decide_recovered(&edit(
        &script(),
        "        if not on_runner(j) or j.get(\"conclusion\") == \"skipped\":",
        "        if not on_runner(j) or j.get(\"conclusion\") in PASSED:"
    ))
);

/// The saved runner lost, then a newer run that started `win-vulkan` (43), then `pushes` newer runs that skipped it,
/// listed newest first.
fn behind_pushes(pushes: u64) -> Run {
    let mut run = lost();
    for id in (44..44 + pushes).rev() {
        run = run.newer_run(id, "win-vulkan", json!("skipped"));
    }
    run.newer_run(43, "win-vulkan", Value::Null)
}

fn check_decide_newer_page(script: &str) {
    // 98 skipping runs and the one that started the job fill 99 places: the page reaches run 42, every newer run read.
    let read = decide(script, &behind_pushes(98), &[]);
    assert!(read.ok, "decide failed");
    assert!(
        read.posts().is_empty(),
        "a fault re-run though a newer run of it, on the page, started"
    );
    // 100 skipping runs fill the page alone (Codex, PR #514), 43, which started the job, and 42 on the next.
    let page = decide(script, &behind_pushes(100), &[]);
    assert!(page.ok, "decide failed");
    assert!(
        page.posts().is_empty(),
        "a fault re-run though the page of newer runs was full and stopped short of it"
    );
    assert!(
        page.summary
            .contains("the newer runs of the workflow could not be read"),
        "a full page of newer runs: no reason given"
    );
    // 99 skipping runs alone: the page's last place is run 42 and no newer run started the job, so it is re-run.
    let mut alone = lost();
    for id in (43..43 + 99).rev() {
        alone = alone.newer_run(id, "win-vulkan", json!("skipped"));
    }
    let rerun = decide(script, &alone, &[]);
    assert_eq!(
        rerun.posts(),
        [&format!(
            "gh api --method POST repos/o/r/actions/jobs/{TEST_JOB}/rerun"
        )],
        "a fault not re-run though the page reached its run and no newer run started it"
    );
    // A short page is the last: read whole, though every run on it is newer (run 41's, listing only 42).
    let short = decide(script, &lost(), &[("RUN_ID", "41")]);
    assert_eq!(
        short.posts().len(),
        1,
        "a short page of newer runs taken as unread"
    );
}

#[test]
fn ci_win_retry_decide_refuses_a_full_page_of_newer_runs() {
    check_decide_newer_page(&script());
}

negative_control!(
    ci_win_retry_decide_refuses_a_full_page_of_newer_runs,
    "a full page of newer runs taken as every newer run",
    expected = "a fault re-run though the page of newer runs was full and stopped short of it",
    check_decide_newer_page(&edit(
        &script(),
        "    if len(page) >= PER_PAGE and len(runs) == len(page):\n        return None\n",
        ""
    ))
);

mod newer_page_off_by_one {
    use super::*;
    negative_control!(
        ci_win_retry_decide_refuses_a_full_page_of_newer_runs,
        "a page one short of its run taken as full",
        expected = "a fault not re-run though the page reached its run and no newer run started it",
        check_decide_newer_page(&edit(
            &script(),
            "and len(runs) == len(page):",
            "and len(runs) >= len(page) - 1:"
        ))
    );
}

mod newer_page_short {
    use super::*;
    negative_control!(
        ci_win_retry_decide_refuses_a_full_page_of_newer_runs,
        "a short page of newer runs taken as unread",
        expected = "a short page of newer runs taken as unread",
        check_decide_newer_page(&edit(
            &script(),
            "    if len(page) >= PER_PAGE and len(runs) == len(page):",
            "    if len(runs) == len(page):"
        ))
    );
}

// ---- The workflow -----------------------------------------------------------------------------------------------------

fn parse(text: &str) -> Yaml {
    YamlLoader::load_from_str(text)
        .expect("ci_win_retry: win-retry.yml parses")
        .remove(0)
}

fn names(value: &Yaml) -> Vec<&str> {
    match value {
        Yaml::String(s) => vec![s.as_str()],
        Yaml::Array(a) => a.iter().filter_map(Yaml::as_str).collect(),
        Yaml::Hash(h) => h.keys().filter_map(Yaml::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Every string of the document, keys among them.
fn strings(value: &Yaml, out: &mut Vec<String>) {
    match value {
        Yaml::String(s) => out.push(s.clone()),
        Yaml::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Yaml::Hash(h) => h.iter().for_each(|(k, v)| {
            strings(k, out);
            strings(v, out);
        }),
        _ => {}
    }
}

fn check_workflow(text: &str) {
    let doc = parse(text);
    assert_eq!(
        names(&doc["on"]),
        ["workflow_run"],
        "win-retry.yml's triggers aren't workflow_run alone"
    );
    assert_eq!(
        names(&doc["on"]["workflow_run"]["workflows"]),
        ["win-gpu", "runner-proof"],
        "win-retry.yml doesn't follow the runner's two workflows alone"
    );
    assert_eq!(
        names(&doc["on"]["workflow_run"]["types"]),
        ["completed"],
        "win-retry.yml runs on other than a completed run"
    );
    let mut all = Vec::new();
    strings(&doc, &mut all);
    assert!(
        !all.iter().any(|s| s.contains("pull_request")),
        "win-retry.yml names a pull_request trigger"
    );
    assert!(
        !all.iter()
            .any(|s| s.contains("head_sha") || s.contains("secrets.")),
        "win-retry.yml reaches the run's code or a secret"
    );
    let permissions: Vec<(String, String)> = doc["permissions"]
        .as_hash()
        .expect("win-retry.yml's permissions")
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().unwrap_or("").to_owned(),
                v.as_str().unwrap_or("").to_owned(),
            )
        })
        .collect();
    assert_eq!(
        permissions,
        [
            ("actions".to_owned(), "write".to_owned()),
            ("checks".to_owned(), "read".to_owned()),
            ("contents".to_owned(), "read".to_owned())
        ],
        "win-retry.yml's permissions aren't the least it needs"
    );
    let jobs = doc["jobs"].as_hash().expect("win-retry.yml's jobs");
    assert_eq!(jobs.len(), 1, "win-retry.yml holds more than its one job");
    let job = &doc["jobs"]["win-retry"];
    assert!(
        job["runs-on"]
            .as_str()
            .is_some_and(|r| r.starts_with("ubuntu-")),
        "win-retry isn't on a hosted runner"
    );
    assert!(
        job["permissions"].is_badvalue(),
        "win-retry widens its permissions"
    );
    assert!(
        job["if"]
            .as_str()
            .is_some_and(|c| c.starts_with("github.repository == 'Ma1achy/Principia' && (")),
        "win-retry lacks the repository guard"
    );
    // Past the repository guard, the one test: a re-run, or any conclusion but `skipped`, `success` among them.
    assert_eq!(
        job["if"]
            .as_str()
            .and_then(|c| c.strip_prefix("github.repository == 'Ma1achy/Principia' && ")),
        Some(
            "(github.event.workflow_run.run_attempt > 1 || github.event.workflow_run.conclusion != 'skipped')"
        ),
        "win-retry passes over a passing run, its recovered step limits unlogged"
    );
    let steps = job["steps"].as_vec().expect("win-retry's steps");
    let checkout = &steps[0];
    assert!(
        checkout["uses"]
            .as_str()
            .is_some_and(|u| u.starts_with("actions/checkout@"))
            && checkout["with"]["ref"].as_str() == Some("main")
            && checkout["with"]["persist-credentials"].as_bool() == Some(false),
        "win-retry doesn't check out main alone, without credentials"
    );
    assert_eq!(
        steps.last().and_then(|s| s["run"].as_str()),
        Some("python3 -I .github/scripts/win_retry.py decide"),
        "win-retry doesn't run the classifier"
    );
}

#[test]
fn ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone() {
    check_workflow(&read(WORKFLOW));
}

negative_control!(
    ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
    "a pull_request trigger added",
    expected = "win-retry.yml's triggers aren't workflow_run alone",
    check_workflow(&edit(
        &read(WORKFLOW),
        "on:\n  workflow_run:\n",
        "on:\n  pull_request:\n  workflow_run:\n"
    ))
);

mod third_workflow {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "a third workflow followed",
        expected = "win-retry.yml doesn't follow the runner's two workflows alone",
        check_workflow(&edit(
            &read(WORKFLOW),
            "[win-gpu, runner-proof]",
            "[win-gpu, runner-proof, ci]"
        ))
    );
}

mod on_the_pc {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "the job on the PC",
        expected = "win-retry isn't on a hosted runner",
        check_workflow(&edit(
            &read(WORKFLOW),
            "runs-on: ubuntu-24.04",
            "runs-on: [self-hosted, windows, nvidia]"
        ))
    );
}

mod contents_write {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "write access to the repository's contents",
        expected = "win-retry.yml's permissions aren't the least it needs",
        check_workflow(&edit(
            &read(WORKFLOW),
            "  contents: read\n",
            "  contents: write\n"
        ))
    );
}

mod run_code {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "the checkout of the run's own head",
        expected = "win-retry.yml reaches the run's code or a secret",
        check_workflow(&edit(
            &read(WORKFLOW),
            "          ref: main\n",
            "          ref: ${{ github.event.workflow_run.head_sha }}\n"
        ))
    );
}

mod unguarded {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "the repository guard gone",
        expected = "win-retry lacks the repository guard",
        check_workflow(&edit(
            &read(WORKFLOW),
            "github.repository == 'Ma1achy/Principia' && ",
            ""
        ))
    );
}

mod passing_passed_over {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "a passing run passed over",
        expected = "win-retry passes over a passing run, its recovered step limits unlogged",
        check_workflow(&edit(
            &read(WORKFLOW),
            "github.event.workflow_run.conclusion != 'skipped'",
            "(github.event.workflow_run.conclusion != 'success' && \
             github.event.workflow_run.conclusion != 'skipped')"
        ))
    );
}

mod failures_alone {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "a guard narrowed to failed runs",
        expected = "win-retry passes over a passing run, its recovered step limits unlogged",
        check_workflow(&edit(
            &read(WORKFLOW),
            "github.event.workflow_run.conclusion != 'skipped'",
            "github.event.workflow_run.conclusion == 'failure'"
        ))
    );
}

mod first_attempts_alone {
    use super::*;
    negative_control!(
        ci_win_retry_workflow_is_hosted_and_follows_the_runner_alone,
        "a guard that drops a re-run",
        expected = "win-retry passes over a passing run, its recovered step limits unlogged",
        check_workflow(&edit(
            &read(WORKFLOW),
            "github.event.workflow_run.run_attempt > 1 || ",
            ""
        ))
    );
}

mod retry {
    //! Written from the requirements, not from how the change is built:
    //!
    //! - Cancelling: `win-vulkan` cancels an older run in progress, its group its own; every other job on the runner
    //!   keeps `cancel-in-progress: false`; the runner's workflows start only on a push to `main`, the schedule or a
    //!   dispatch.
    //! - Re-running: `win-retry.yml` starts only by `workflow_run` on the two workflows of the runner, named as those
    //!   workflows name themselves, never under a pull request, on a hosted runner, with `actions: write`; no other
    //!   workflow follows the runner's; its classifier, fed runs built here from GitHub's own texts, re-runs a runner lost
    //!   or shut down mid-job once, and nothing else (a test failure, a step's or the job's time limit, a newer run's
    //!   cancel, a job no runner took, a second attempt, a fault once a newer run of the job has started, a pull request's
    //!   run, a push to another branch); and its run summary logs each unclear stop and hang, with the run, the job, the
    //!   step, the signature and the re-run, a re-run marked as one.
    //! - Limits: every job on the runner, and every step of one run through `win_measure.ps1 run`, carries the limit
    //!   `.github/win-times.md` gives it, which is the ceiling of 1.5 times the slowest of at most five listed runs.
    //!
    //! Each test has its negative control: an edited workflow, an edited table, or the check pointed at a run that
    //! must decide the other way. The classifier's tests are Unix only, as `decide`'s stand-in `gh` is a shell script.

    #[cfg(unix)]
    use super::scratch;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use validation::negative_control;
    use yaml_rust2::{Yaml, YamlLoader};

    const WIN_GPU: &str = ".github/workflows/win-gpu.yml";
    const RUNNER_PROOF: &str = ".github/workflows/runner-proof.yml";
    const WIN_RETRY: &str = ".github/workflows/win-retry.yml";
    const TIMES: &str = ".github/win-times.md";

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits in the workspace")
            .to_path_buf()
    }

    fn read(rel: &str) -> String {
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    }

    // Used by the negative controls alone, which compile under `controls`.
    #[cfg(feature = "controls")]
    fn edited(text: &str, from: &str, to: &str) -> String {
        assert!(
            text.contains(from),
            "qa control: {from:?} is not in the text"
        );
        text.replacen(from, to, 1)
    }

    fn parse(text: &str) -> Yaml {
        YamlLoader::load_from_str(text)
            .expect("the workflow parses")
            .remove(0)
    }

    /// The workflow's `on:` map (yaml-rust2 keeps a bare `on` as the string key).
    fn triggers(doc: &Yaml) -> &Yaml {
        &doc["on"]
    }

    fn keys(map: &Yaml) -> Vec<String> {
        match map {
            Yaml::Hash(h) => h
                .keys()
                .filter_map(|k| k.as_str().map(str::to_owned))
                .collect(),
            Yaml::String(s) => vec![s.clone()],
            Yaml::Array(a) => a
                .iter()
                .filter_map(|k| k.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn strings(value: &Yaml) -> Vec<String> {
        match value {
            Yaml::String(s) => vec![s.clone()],
            Yaml::Array(a) => a
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether the job runs on a self-hosted runner.
    fn self_hosted(job: &Yaml) -> bool {
        strings(&job["runs-on"])
            .iter()
            .any(|l| l.eq_ignore_ascii_case("self-hosted"))
    }

    /// Each job on the runner, by name, of a workflow's text.
    fn runner_jobs(text: &str) -> Vec<(String, Yaml)> {
        let doc = parse(text);
        let Yaml::Hash(jobs) = &doc["jobs"] else {
            panic!("a workflow without jobs")
        };
        jobs.iter()
            .filter(|(_, j)| self_hosted(j))
            .map(|(k, j)| (k.as_str().expect("job name").to_owned(), j.clone()))
            .collect()
    }

    // ---- win-vulkan cancels; nothing else on the runner does ----------------------------------------------

    fn check_cancels(win_gpu: &str, runner_proof: &str) {
        let mut seen_vulkan = false;
        for text in [win_gpu, runner_proof] {
            let doc = parse(text);
            let top = &doc["concurrency"];
            assert!(
                top.is_badvalue() || top["cancel-in-progress"].as_bool() != Some(true),
                "a workflow-wide concurrency cancels every job on the runner"
            );
            for (name, job) in runner_jobs(text) {
                let cancel = job["concurrency"]["cancel-in-progress"].as_bool();
                if name == "win-vulkan" {
                    seen_vulkan = true;
                    // The nightly's run is in a group of its own and cancels nothing; the rest share one and cancel.
                    assert_eq!(
                    job["concurrency"]["group"].as_str(),
                    Some("${{ github.event_name == 'schedule' && 'win-vulkan-nightly' || 'win-vulkan' }}"),
                    "win-vulkan's concurrency group is not its own"
                );
                    assert_eq!(
                        job["concurrency"]["cancel-in-progress"].as_str(),
                        Some("${{ github.event_name != 'schedule' }}"),
                        "win-vulkan does not cancel an older run in progress"
                    );
                } else {
                    assert_eq!(
                        cancel,
                        Some(false),
                        "{name} on the runner does not keep cancel-in-progress false"
                    );
                }
            }
        }
        assert!(seen_vulkan, "no win-vulkan on the runner");
    }

    #[test]
    fn win_vulkan_alone_cancels_an_older_run() {
        check_cancels(&read(WIN_GPU), &read(RUNNER_PROOF));
    }

    negative_control!(
        win_vulkan_alone_cancels_an_older_run,
        "a win-vulkan that finishes an older run must fail",
        expected = "win-vulkan does not cancel an older run in progress",
        check_cancels(
            &edited(
                &read(WIN_GPU),
                "      cancel-in-progress: ${{ github.event_name != 'schedule' }}\n",
                "      cancel-in-progress: false\n"
            ),
            &read(RUNNER_PROOF)
        )
    );

    #[cfg(feature = "controls")]
    mod other_job_cancels {
        use super::*;
        negative_control!(
            win_vulkan_alone_cancels_an_older_run,
            "another job on the runner that cancels must fail",
            expected = "win-self-check on the runner does not keep cancel-in-progress false",
            check_cancels(
                &edited(
                    &read(WIN_GPU),
                    "      group: win-self-check\n      cancel-in-progress: false\n",
                    "      group: win-self-check\n      cancel-in-progress: true\n"
                ),
                &read(RUNNER_PROOF)
            )
        );
    }

    #[cfg(feature = "controls")]
    mod runner_proof_cancels {
        use super::*;
        negative_control!(
            win_vulkan_alone_cancels_an_older_run,
            "runner-proof cancelling must fail",
            expected = "runner-proof on the runner does not keep cancel-in-progress false",
            check_cancels(
                &read(WIN_GPU),
                &edited(
                    &read(RUNNER_PROOF),
                    "      group: runner-proof\n      cancel-in-progress: false\n",
                    "      group: runner-proof\n      cancel-in-progress: true\n"
                )
            )
        );
    }

    fn check_triggers(text: &str) {
        let doc = parse(text);
        let on = triggers(&doc);
        for key in keys(on) {
            assert!(
                ["push", "schedule", "workflow_dispatch"].contains(&key.as_str()),
                "the runner's workflow starts on {key}"
            );
        }
        let push = &on["push"];
        if !push.is_badvalue() {
            assert_eq!(
                strings(&push["branches"]),
                vec!["main".to_owned()],
                "the runner's push trigger is not main's alone"
            );
            for k in ["branches-ignore", "tags", "tags-ignore"] {
                assert!(
                    push[k].is_badvalue(),
                    "the runner's push trigger carries {k}"
                );
            }
        }
    }

    #[test]
    fn runner_starts_on_main_nightly_and_dispatch_only() {
        check_triggers(&read(WIN_GPU));
        check_triggers(&read(RUNNER_PROOF));
    }

    negative_control!(
        runner_starts_on_main_nightly_and_dispatch_only,
        "a push to another branch must fail",
        expected = "the runner's push trigger is not main's alone",
        check_triggers(&edited(
            &read(WIN_GPU),
            "    branches: [main]\n",
            "    branches: [main, dev]\n"
        ))
    );

    #[cfg(feature = "controls")]
    mod pull_request_trigger {
        use super::*;
        negative_control!(
            runner_starts_on_main_nightly_and_dispatch_only,
            "a pull_request trigger on the runner must fail",
            expected = "the runner's workflow starts on pull_request",
            check_triggers(&edited(
                &read(RUNNER_PROOF),
                "  workflow_dispatch:",
                "  pull_request:\n  workflow_dispatch:"
            ))
        );
    }

    // ---- win-retry.yml, and the one reader of the runner's workflows ----------------------------------------

    fn check_win_retry(text: &str, win_gpu: &str, runner_proof: &str) {
        let doc = parse(text);
        let on = triggers(&doc);
        assert_eq!(
            keys(on),
            vec!["workflow_run".to_owned()],
            "win-retry starts on something besides workflow_run"
        );
        // workflow_run names a workflow by its `name:`.
        let mut followed = strings(&on["workflow_run"]["workflows"]);
        followed.sort();
        let mut runner = vec![
            parse(win_gpu)["name"]
                .as_str()
                .expect("win-gpu.yml has a name")
                .to_owned(),
            parse(runner_proof)["name"]
                .as_str()
                .expect("runner-proof.yml has a name")
                .to_owned(),
        ];
        runner.sort();
        assert_eq!(
            followed, runner,
            "win-retry does not follow exactly the runner's two workflows"
        );
        assert!(
            strings(&on["workflow_run"]["types"]).contains(&"completed".to_owned()),
            "win-retry does not run on a completed run"
        );
        let Yaml::Hash(jobs) = &doc["jobs"] else {
            panic!("win-retry has no jobs")
        };
        assert!(!jobs.is_empty(), "win-retry has no jobs");
        for (name, job) in jobs {
            let name = name.as_str().unwrap_or("?");
            assert!(
                !self_hosted(job),
                "win-retry's job {name} runs on the self-hosted runner"
            );
            let runs_on = strings(&job["runs-on"]);
            assert!(
                !runs_on.is_empty() && runs_on.iter().all(|l| !l.contains("${{")),
                "win-retry's job {name} has no fixed hosted runner"
            );
            let perm = |key: &str| {
                let j = &job["permissions"][key];
                if j.is_badvalue() {
                    doc["permissions"][key].as_str().map(str::to_owned)
                } else {
                    j.as_str().map(str::to_owned)
                }
            };
            assert_eq!(
                perm("actions").as_deref(),
                Some("write"),
                "win-retry's job {name} cannot ask for a re-run"
            );
        }
    }

    #[test]
    fn win_retry_follows_the_runner_alone_from_a_hosted_job() {
        check_win_retry(&read(WIN_RETRY), &read(WIN_GPU), &read(RUNNER_PROOF));
    }

    negative_control!(
        win_retry_follows_the_runner_alone_from_a_hosted_job,
        "a pull_request trigger on win-retry must fail",
        expected = "win-retry starts on something besides workflow_run",
        check_win_retry(
            &edited(
                &read(WIN_RETRY),
                "on:\n  workflow_run:",
                "on:\n  pull_request_target:\n  workflow_run:"
            ),
            &read(WIN_GPU),
            &read(RUNNER_PROOF)
        )
    );

    #[cfg(feature = "controls")]
    mod win_retry_controls {
        use super::*;

        // The runner's workflow renamed: win-retry's `workflows:` then names nothing that runs.
        mod c1 {
            use super::*;
            negative_control!(
                win_retry_follows_the_runner_alone_from_a_hosted_job,
                "a follow list that misses the runner's workflow by name must fail",
                expected = "win-retry does not follow exactly the runner's two workflows",
                check_win_retry(
                    &read(WIN_RETRY),
                    &edited(&read(WIN_GPU), "name: win-gpu\n", "name: win-gpu-vulkan\n"),
                    &read(RUNNER_PROOF)
                )
            );
        }

        mod c2 {
            use super::*;
            negative_control!(
                win_retry_follows_the_runner_alone_from_a_hosted_job,
                "win-retry on the self-hosted runner must fail",
                expected = "win-retry's job win-retry runs on the self-hosted runner",
                check_win_retry(
                    &edited(
                        &read(WIN_RETRY),
                        "    runs-on: ubuntu-24.04\n",
                        "    runs-on: [self-hosted, windows, nvidia]\n"
                    ),
                    &read(WIN_GPU),
                    &read(RUNNER_PROOF)
                )
            );
        }

        mod c3 {
            use super::*;
            negative_control!(
                win_retry_follows_the_runner_alone_from_a_hosted_job,
                "win-retry without actions: write must fail",
                expected = "win-retry's job win-retry cannot ask for a re-run",
                check_win_retry(
                    &edited(&read(WIN_RETRY), "  actions: write\n", "  actions: read\n"),
                    &read(WIN_GPU),
                    &read(RUNNER_PROOF)
                )
            );
        }
    }

    /// Every workflow file that follows a workflow of the runner, by `workflow_run`, apart from win-retry's.
    fn check_one_reader(files: &BTreeMap<String, String>) {
        let runner: Vec<String> = [WIN_GPU, RUNNER_PROOF]
            .iter()
            .map(|f| {
                parse(&files[*f])["name"]
                    .as_str()
                    .expect("named")
                    .to_owned()
            })
            .collect();
        for (file, text) in files {
            let Ok(mut docs) = YamlLoader::load_from_str(text) else {
                continue;
            };
            if docs.is_empty() {
                continue;
            }
            let doc = docs.remove(0);
            let followed = strings(&triggers(&doc)["workflow_run"]["workflows"]);
            if followed.iter().any(|w| runner.contains(w)) {
                assert_eq!(
                    file, WIN_RETRY,
                    "{file} follows the runner's workflows besides win-retry"
                );
            }
        }
    }

    fn workflows() -> BTreeMap<String, String> {
        let dir = root().join(".github/workflows");
        let mut out = BTreeMap::new();
        for entry in std::fs::read_dir(&dir).expect("workflows folder") {
            let path = entry.expect("entry").path();
            let ext = path.extension().and_then(|e| e.to_str());
            if matches!(ext, Some("yml") | Some("yaml")) {
                let rel = format!(
                    ".github/workflows/{}",
                    path.file_name().unwrap().to_string_lossy()
                );
                out.insert(rel, std::fs::read_to_string(&path).expect("read"));
            }
        }
        out
    }

    #[test]
    fn win_retry_is_the_one_reader_of_the_runner() {
        let files = workflows();
        assert!(files.contains_key(WIN_RETRY), "win-retry.yml is missing");
        check_one_reader(&files);
    }

    negative_control!(
        win_retry_is_the_one_reader_of_the_runner,
        "progress.yml following win-gpu must fail",
        expected =
            ".github/workflows/progress.yml follows the runner's workflows besides win-retry",
        {
            let mut files = workflows();
            let follower = edited(
            &files[".github/workflows/progress.yml"],
            "\non:\n  push:\n",
            "\non:\n  workflow_run:\n    workflows: [win-gpu]\n    types: [completed]\n  push:\n",
        );
            files.insert(".github/workflows/progress.yml".to_owned(), follower);
            check_one_reader(&files);
        }
    );

    // ---- the classifier and its log, on runs built from GitHub's texts ---------------------------------------

    #[cfg(unix)]
    mod classifier {
        use super::*;
        use serde_json::{json, Value};
        use std::path::Path;
        use std::process::Command;
        use validation::spawn::{write_executable, Spawn};

        use super::scratch::Scratch;

        const SCRIPT: &str = ".github/scripts/win_retry.py";
        const PC: &str = "malachys-pc-rtx2080s";
        const STEP: &str = "cargo nextest run -p engine --features controls decode_";
        // GitHub's own texts (a self-hosted runner gone; the runner service's shutdown; a step's and a job's limit; a
        // newer run's cancel in a concurrency group; a test step's exit).
        const LOST: &str = "The self-hosted runner: malachys-pc-rtx2080s lost communication with the server. Verify the \
                        machine is running and has a healthy network connection. Anything in your workflow that \
                        terminates the runner process, starves it for CPU/Memory, or blocks its network access can \
                        cause this error.";
        const SHUTDOWN: &str =
        "The runner has received a shutdown signal. This can happen when the runner service is \
                            stopped, or a manually started runner is canceled.";
        const STEP_LIMIT: &str =
        "The action 'cargo nextest run -p engine --features controls decode_' has timed out after 22 minutes.";
        const JOB_LIMIT: &str = "The job has exceeded the maximum execution time of 2h36m0s";
        const NEWER: &str =
            "Canceling since a higher priority waiting request for win-vulkan exists";
        const TEST_FAILED: &str = "Process completed with exit code 100.";

        /// A run of win-gpu with one job on the runner, `win-vulkan`, and a hosted one that passed.
        #[derive(Clone)]
        pub struct Case {
            run: Value,
            jobs: Vec<Value>,
            annotations: BTreeMap<u64, Vec<String>>,
            logs: BTreeMap<u64, String>,
            newer: Option<Vec<Value>>,
        }

        pub const JOB: u64 = 9_000_001;
        const RUN: u64 = 77_000_001;

        impl Case {
            fn new(conclusion: &str) -> Case {
                let steps = json!([
                    {"number": 1, "name": "Set up job", "status": "completed", "conclusion": "success"},
                    {"number": 2, "name": "cargo xtask build-kernel", "status": "completed", "conclusion": "success"},
                    {"number": 3, "name": STEP, "status": "completed", "conclusion": conclusion},
                    {"number": 4, "name": "Keep the full output", "status": "completed", "conclusion": "success"}
                ]);
                Case {
                    run: json!({"id": RUN, "name": "win-gpu", "event": "push", "head_branch": "main",
                            "run_attempt": 1, "status": "completed", "conclusion": "failure"}),
                    jobs: vec![
                        json!({"id": JOB, "name": "win-vulkan", "status": "completed", "conclusion": conclusion,
                           "runner_name": PC, "labels": ["self-hosted", "windows", "nvidia"], "steps": steps}),
                        json!({"id": JOB + 1, "name": "wsl-image", "status": "completed", "conclusion": "success",
                           "runner_name": "GitHub Actions 7", "labels": ["ubuntu-24.04"], "steps": []}),
                    ],
                    annotations: BTreeMap::new(),
                    logs: BTreeMap::new(),
                    newer: Some(Vec::new()),
                }
            }
            pub fn annotated(mut self, message: &str) -> Case {
                self.annotations
                    .entry(JOB)
                    .or_default()
                    .push(message.to_owned());
                self
            }
            pub fn log_error(mut self, message: &str) -> Case {
                self.logs.insert(
                    JOB,
                    format!(
                        "\u{feff}2026-11-13T01:00:00.0000000Z ##[group]Run cargo\n\
                     2026-11-13T01:10:00.0000000Z test result: FAILED\n\
                     2026-11-13T01:10:01.0000000Z ##[error]{message}\n"
                    ),
                );
                self
            }
            pub fn attempt(mut self, n: u64) -> Case {
                self.run["run_attempt"] = json!(n);
                self
            }
            pub fn on(mut self, event: &str, branch: &str) -> Case {
                self.run["event"] = json!(event);
                self.run["head_branch"] = json!(branch);
                self
            }
            pub fn untaken(mut self) -> Case {
                self.jobs[0]["runner_name"] = Value::Null;
                self.jobs[0]["steps"] = json!([]);
                self
            }
            pub fn newer_started(mut self) -> Case {
                self.newer = Some(vec![json!({"id": RUN + 5, "jobs": [
                {"id": JOB + 50, "name": "win-vulkan", "status": "queued", "conclusion": null,
                 "labels": ["self-hosted", "windows", "nvidia"]}]})]);
                self
            }

            fn annotations_json(&self, id: u64) -> Value {
                Value::Array(
                self.annotations
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(|(i, m)| {
                        json!({"path": ".github", "start_line": i + 1, "end_line": i + 1,
                               "annotation_level": "failure", "title": "", "message": m, "raw_details": ""})
                    })
                    .collect(),
            )
            }

            fn write(&self, dir: &Path) {
                std::fs::create_dir_all(dir.join("annotations")).unwrap();
                std::fs::create_dir_all(dir.join("logs")).unwrap();
                std::fs::write(dir.join("run.json"), self.run.to_string()).unwrap();
                std::fs::write(
                    dir.join("jobs.json"),
                    Value::Array(self.jobs.clone()).to_string(),
                )
                .unwrap();
                for job in &self.jobs {
                    let id = job["id"].as_u64().unwrap();
                    std::fs::write(
                        dir.join(format!("annotations/{id}.json")),
                        self.annotations_json(id).to_string(),
                    )
                    .unwrap();
                    if let Some(log) = self.logs.get(&id) {
                        std::fs::write(dir.join(format!("logs/{id}.log")), log).unwrap();
                    }
                }
                if let Some(newer) = &self.newer {
                    std::fs::write(
                        dir.join("newer.json"),
                        Value::Array(newer.clone()).to_string(),
                    )
                    .unwrap();
                }
            }
        }

        fn verdict(case: &Case) -> String {
            let dir = Scratch::new("win_retry_classify");
            std::fs::create_dir_all(&*dir).unwrap();
            let data = dir.join("run");
            case.write(&data);
            let out = Command::new("python3")
                .arg("-I")
                .arg(root().join(SCRIPT))
                .arg("classify")
                .arg(&data)
                .timed_output()
                .expect("python3 ran");
            assert!(
                out.status.success(),
                "the classifier failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        }

        pub fn lost() -> Case {
            Case::new("failure").annotated(LOST)
        }
        pub fn shutdown() -> Case {
            Case::new("failure").annotated(SHUTDOWN)
        }
        pub fn test_failure() -> Case {
            Case::new("failure")
                .annotated(TEST_FAILED)
                .log_error(TEST_FAILED)
        }
        pub fn step_limit() -> Case {
            Case::new("cancelled")
                .annotated(STEP_LIMIT)
                .log_error(STEP_LIMIT)
        }
        pub fn job_limit() -> Case {
            Case::new("cancelled")
                .annotated(JOB_LIMIT)
                .annotated("The operation was canceled.")
        }
        pub fn newer_cancel() -> Case {
            Case::new("cancelled").annotated(NEWER).untaken()
        }
        pub fn untaken() -> Case {
            Case::new("cancelled").untaken()
        }

        /// The run is re-run once, the faulted job alone, and the decision names the job.
        pub fn check_reruns(case: &Case) {
            let text = verdict(case);
            let first = text.lines().next().unwrap_or("");
            assert_eq!(
                first,
                format!("rerun=job {JOB}"),
                "a runner-level fault is not re-run once, alone: {text}"
            );
            assert!(
                text.lines()
                    .any(|l| l.contains("win-vulkan") && !l.starts_with("rerun=")),
                "the fault is not logged with its job: {text}"
            );
        }

        /// Nothing is re-run, and the decision still names the job it saw.
        pub fn check_kept(case: &Case) {
            let text = verdict(case);
            assert!(
                text.starts_with("rerun=none\n"),
                "a stop that must not re-run is re-run: {text}"
            );
            assert!(
                text.lines()
                    .any(|l| l.contains("win-vulkan") && !l.starts_with("rerun=")),
                "the stop is not logged with its job: {text}"
            );
        }

        // ---- the decide step's run summary, under a stand-in `gh` ----

        pub struct Decided {
            pub summary: String,
            pub posts: String,
        }

        const FAKE_GH: &str = r#"#!/bin/sh
d="$QA_GH_DIR"
args="$*"
case "$args" in
  *"--method POST"*) echo "$args" >> "$d/posts"; echo '{}'; exit 0 ;;
  *"/attempts/"*"/jobs"*) printf '{"total_count":1,"jobs":%s}' "$(cat "$d/run/jobs.json")"; exit 0 ;;
  *"/check-runs/"*"/annotations"*)
    id=$(echo "$args" | sed 's#.*check-runs/\([0-9]*\)/annotations.*#\1#')
    if [ -f "$d/run/annotations/$id.json" ]; then cat "$d/run/annotations/$id.json"; else echo '[]'; fi; exit 0 ;;
  *"/jobs/"*"/logs"*)
    id=$(echo "$args" | sed 's#.*jobs/\([0-9]*\)/logs.*#\1#')
    if [ -f "$d/run/logs/$id.log" ]; then cat "$d/run/logs/$id.log"; exit 0; fi; echo 'not found' >&2; exit 1 ;;
  *"/workflows/"*"/runs"*) echo '{"total_count":0,"workflow_runs":[]}'; exit 0 ;;
  *"/runs/"*"/jobs"*) echo '{"total_count":0,"jobs":[]}'; exit 0 ;;
esac
echo "qa stand-in gh: unexpected $args" >&2
exit 1
"#;

        pub fn decide(case: &Case) -> Decided {
            let dir = Scratch::new("win_retry_decide");
            std::fs::create_dir_all(dir.join("bin")).unwrap();
            case.write(&dir.join("run"));
            write_executable(&dir.join("bin/gh"), FAKE_GH).unwrap();
            let summary = dir.join("summary.md");
            let path = format!(
                "{}:{}",
                dir.join("bin").display(),
                std::env::var("PATH").unwrap_or_default()
            );
            let run = &case.run;
            let out = Command::new("python3")
                .arg("-I")
                .arg(root().join(SCRIPT))
                .arg("decide")
                .env("PATH", path)
                .env("QA_GH_DIR", &*dir)
                .env("GH_REPO", "Ma1achy/Principia")
                .env("RUN_ID", run["id"].to_string())
                .env("RUN_ATTEMPT", run["run_attempt"].to_string())
                .env("RUN_EVENT", run["event"].as_str().unwrap())
                .env("HEAD_BRANCH", run["head_branch"].as_str().unwrap())
                .env("RUN_CONCLUSION", run["conclusion"].as_str().unwrap())
                .env("WORKFLOW_ID", "4242")
                .env("GITHUB_STEP_SUMMARY", &summary)
                .timed_output()
                .expect("python3 ran");
            assert!(
                out.status.success(),
                "decide failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            Decided {
                summary: std::fs::read_to_string(&summary).unwrap_or_default(),
                posts: std::fs::read_to_string(dir.join("posts")).unwrap_or_default(),
            }
        }

        /// A fault: one re-run asked for, of that job; the summary names the run, the job, the step, the signature and
        /// the re-run.
        pub fn check_logged_rerun(case: &Case) {
            let d = decide(case);
            assert!(
                d.posts.contains(&format!("actions/jobs/{JOB}/rerun"))
                    && d.posts.lines().count() == 1,
                "decide did not ask for exactly the one job's re-run: {:?}",
                d.posts
            );
            for (what, needle) in [
                ("the run", RUN.to_string()),
                ("the job", "win-vulkan".to_owned()),
                ("the step", STEP.to_owned()),
                (
                    "the signature",
                    "lost communication with the server".to_owned(),
                ),
                ("the re-run", "attempt 2".to_owned()),
            ] {
                assert!(
                    d.summary.contains(&needle),
                    "the summary does not log {what}: {}",
                    d.summary
                );
            }
        }

        /// A hang: no re-run asked for; the summary names the run, the job, the step and the time limit's line.
        pub fn check_logged_hang(case: &Case) {
            let d = decide(case);
            assert!(d.posts.is_empty(), "decide re-ran a hang: {:?}", d.posts);
            for (what, needle) in [
                ("the run", RUN.to_string()),
                ("the job", "win-vulkan".to_owned()),
                ("the step", STEP.to_owned()),
                ("the signature", "has timed out after 22 minutes".to_owned()),
            ] {
                assert!(
                    d.summary.contains(&needle),
                    "the summary does not log the hang's {what}: {}",
                    d.summary
                );
            }
        }

        /// A second attempt: the summary says it is a re-run; nothing is asked for.
        pub fn check_marked_rerun(case: &Case) {
            let d = decide(case);
            assert!(d.posts.is_empty(), "decide re-ran a re-run: {:?}", d.posts);
            let lower = d.summary.to_lowercase();
            assert!(
                lower.contains("re-run")
                    && lower.contains("attempt 2")
                    && d.summary.contains(&RUN.to_string()),
                "a re-run's summary does not say it is one: {}",
                d.summary
            );
        }
    }

    #[cfg(unix)]
    use classifier::*;

    #[cfg(unix)]
    pub(super) fn reruns_a_runner_lost_or_shut_down_once() {
        check_reruns(&lost());
        check_reruns(&shutdown());
        check_reruns(&lost().on("schedule", "main"));
        check_reruns(&lost().on("workflow_dispatch", "task/win-retry"));
    }

    #[cfg(unix)]
    negative_control!(
        ci_win_retry_reruns_a_runner_lost_mid_job,
        "the re-run check pointed at a test failure must fail",
        expected = "a runner-level fault is not re-run once, alone",
        check_reruns(&test_failure())
    );

    #[cfg(unix)]
    #[test]
    fn win_retry_never_reruns_anything_else() {
        check_kept(&test_failure());
        check_kept(&step_limit());
        check_kept(&job_limit());
        check_kept(&newer_cancel());
        check_kept(&untaken());
        check_kept(&lost().attempt(2));
        check_kept(&lost().newer_started());
        check_kept(&lost().on("pull_request", "task/x"));
        check_kept(&lost().on("push", "task/x"));
        // A hang beside the runner's going is still a hang.
        check_kept(&step_limit().annotated(LOST_TAIL));
    }

    /// The runner's text appearing beside a time limit (a job cut while its runner also went).
    #[cfg(unix)]
    const LOST_TAIL: &str =
        "The self-hosted runner: malachys-pc-rtx2080s lost communication with the server.";

    #[cfg(all(unix, feature = "controls"))]
    mod kept_controls {
        use super::*;
        // Each must-not-re-run check, pointed at a run that must re-run, fails.
        negative_control!(
            win_retry_never_reruns_anything_else,
            "the kept check pointed at a runner lost must fail",
            expected = "a stop that must not re-run is re-run",
            check_kept(&lost())
        );
    }

    #[cfg(unix)]
    pub(super) fn logs_every_unclear_stop_and_hang() {
        check_logged_rerun(&lost());
        check_logged_hang(&step_limit());
        check_marked_rerun(&test_failure().attempt(2));
    }

    #[cfg(unix)]
    negative_control!(
        ci_win_retry_decide_logs_every_unclear_stop_and_hang,
        "the logged re-run check pointed at a hang must fail",
        expected = "decide did not ask for exactly the one job's re-run",
        check_logged_rerun(&step_limit())
    );

    #[cfg(all(unix, feature = "controls"))]
    mod logged_controls {
        use super::*;
        mod c4 {
            use super::*;
            negative_control!(
                ci_win_retry_decide_logs_every_unclear_stop_and_hang,
                "the hang check pointed at a test failure must fail",
                expected = "the summary does not log the hang's the signature",
                check_logged_hang(&test_failure())
            );
        }
        mod c5 {
            use super::*;
            negative_control!(
                ci_win_retry_decide_logs_every_unclear_stop_and_hang,
                "the re-run mark checked on a first attempt must fail",
                expected = "a re-run's summary does not say it is one",
                check_marked_rerun(&test_failure())
            );
        }
    }

    // ---- every limit is 1.5 times its measured time ---------------------------------------------------------

    /// One row of the table: (workflow file, job, step or None for the job, listed seconds, measured, limit).
    struct Row {
        workflow: String,
        job: String,
        step: Option<String>,
        seconds: Vec<u64>,
        /// Listed times that are hand measurements outside the runner: they count towards the slowest, not towards the
        /// five runs.
        by_hand: usize,
        measured: Option<u64>,
        limit: Option<u64>,
    }

    fn table(text: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        for line in text.lines() {
            let cells: Vec<&str> = line
                .trim()
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect();
            if cells.len() != 6 || !cells[0].ends_with(".yml") {
                continue;
            }
            let seconds: Vec<u64> = cells[3]
                .split(';')
                .filter_map(|run| {
                    run.trim()
                        .rsplit(',')
                        .next()
                        .and_then(|s| s.trim().strip_suffix(" s"))
                        .and_then(|s| s.parse().ok())
                })
                .collect();
            rows.push(Row {
                workflow: cells[0].to_owned(),
                job: cells[1].to_owned(),
                step: (cells[2] != "(job)").then(|| cells[2].to_owned()),
                seconds,
                by_hand: cells[3].matches("hand-measured").count(),
                measured: cells[4].parse().ok(),
                limit: cells[5].parse().ok(),
            });
        }
        rows
    }

    /// Whether a step builds or runs tests: it starts its command through `win_measure.ps1 run`, the runner's recorded work,
    /// or calls cargo itself.
    fn builds_or_tests(step: &Yaml) -> bool {
        let run = step["run"].as_str().unwrap_or("");
        run.contains("win_measure.ps1 run")
            || run
                .lines()
                .any(|l| l.trim_start().starts_with("cargo ") && !l.contains("Add-Content"))
    }

    /// The least minutes a step of `win-gpu.yml` gets where 1.5 times its time comes to one or two: the times were taken
    /// with the crates already built, and a run that builds them first spends most of a minute there.
    const SHORT_STEP_LIMIT: u64 = 5;

    fn check_limits(times: &str, files: &[(&str, String)]) {
        let rows = table(times);
        assert!(!rows.is_empty(), "the measured-times table has no rows");
        for row in &rows {
            let short_step = row.step.is_some() && WIN_GPU.ends_with(&row.workflow);
            assert!(
                !(short_step && row.limit.is_some_and(|l| l <= 2)),
                "{} {:?}'s limit is one or two minutes, not {SHORT_STEP_LIMIT}",
                row.job,
                row.step
            );
            if let Some(measured) = row.measured {
                assert!(
                    !row.seconds.is_empty() && row.seconds.len() - row.by_hand <= 5,
                    "{} {:?} lists {} runs, not one to five",
                    row.job,
                    row.step,
                    row.seconds.len() - row.by_hand
                );
                assert_eq!(
                    Some(&measured),
                    row.seconds.iter().max(),
                    "{} {:?}'s measured time is not the slowest of its runs",
                    row.job,
                    row.step
                );
                let want = match (measured * 3).div_ceil(2 * 60) {
                    1 | 2 if short_step => SHORT_STEP_LIMIT,
                    minutes => minutes,
                };
                assert_eq!(
                    row.limit,
                    Some(want),
                    "{} {:?}'s limit is not the ceiling of 1.5 times {measured} s",
                    row.job,
                    row.step
                );
            }
        }
        for (file, text) in files {
            let wf = file.rsplit('/').next().unwrap();
            for (job, body) in runner_jobs(text) {
                let row = rows
                    .iter()
                    .find(|r| r.workflow == wf && r.job == job && r.step.is_none())
                    .unwrap_or_else(|| panic!("the job {job} of {wf} is not in the table"));
                assert_eq!(
                    body["timeout-minutes"].as_i64().map(|v| v as u64),
                    row.limit,
                    "the job {job}'s limit is not the table's"
                );
                for step in body["steps"].as_vec().into_iter().flatten() {
                    if !builds_or_tests(step) {
                        continue;
                    }
                    let name = step["name"].as_str().unwrap_or("?");
                    let row = rows
                        .iter()
                        .find(|r| {
                            r.workflow == wf && r.job == job && r.step.as_deref() == Some(name)
                        })
                        .unwrap_or_else(|| {
                            panic!("the step '{name}' of {job} is not in the table")
                        });
                    let limit = step["timeout-minutes"].as_i64().map(|v| v as u64);
                    assert_eq!(
                        limit, row.limit,
                        "the step '{name}' of {job} has not the table's limit"
                    );
                    if row.measured.is_some() {
                        assert!(limit.is_some(), "the step '{name}' of {job} has no limit");
                    }
                }
            }
        }
    }

    fn runner_files() -> Vec<(&'static str, String)> {
        vec![(WIN_GPU, read(WIN_GPU)), (RUNNER_PROOF, read(RUNNER_PROOF))]
    }

    #[test]
    fn every_limit_is_one_and_a_half_times_its_measured_time() {
        check_limits(&read(TIMES), &runner_files());
    }

    negative_control!(
        every_limit_is_one_and_a_half_times_its_measured_time,
        "a job's limit above 1.5 times its measured time must fail",
        expected = "the job win-vulkan's limit is not the table's",
        check_limits(
            &read(TIMES),
            &[
                (
                    WIN_GPU,
                    edited(
                        &read(WIN_GPU),
                        "    timeout-minutes: 156\n",
                        "    timeout-minutes: 157\n"
                    )
                ),
                (RUNNER_PROOF, read(RUNNER_PROOF))
            ]
        )
    );

    #[cfg(feature = "controls")]
    mod limit_controls {
        use super::*;

        mod short_measured {
            use super::*;
            negative_control!(
                every_limit_is_one_and_a_half_times_its_measured_time,
                "a short step's limit of three minutes must fail",
                expected = "'s limit is not the ceiling of 1.5 times 14 s",
                check_limits(
                    &edited(&read(TIMES), "| 14 | 5 |", "| 14 | 3 |"),
                    &runner_files()
                )
            );
        }

        mod short_unmeasured {
            use super::*;
            negative_control!(
                every_limit_is_one_and_a_half_times_its_measured_time,
                "a two-minute limit on a step with no measured run must fail",
                expected = "'s limit is one or two minutes, not 5",
                check_limits(
                    &edited(
                        &read(TIMES),
                        "cargo xtask golden m1-coords | none | — | 5 |",
                        "cargo xtask golden m1-coords | none | — | 2 |"
                    ),
                    &runner_files()
                )
            );
        }

        mod c6 {
            use super::*;
            negative_control!(
            every_limit_is_one_and_a_half_times_its_measured_time,
            "a step's limit below 1.5 times its measured time must fail",
            expected = "the step 'cargo xtask gate decode-agreement' of win-vulkan has not the table's limit",
            check_limits(
                &read(TIMES),
                &[
                    (
                        WIN_GPU,
                        edited(
                            &read(WIN_GPU),
                            "        timeout-minutes: 26\n",
                            "        timeout-minutes: 25\n"
                        )
                    ),
                    (RUNNER_PROOF, read(RUNNER_PROOF))
                ]
            )
        );
        }

        mod c7 {
            use super::*;
            negative_control!(
                every_limit_is_one_and_a_half_times_its_measured_time,
                "a build or test step with no limit must fail",
                expected =
                    "the step 'cargo xtask build-kernel' of win-vulkan has not the table's limit",
                check_limits(
                    &read(TIMES),
                    &[
                        (
                            WIN_GPU,
                            edited(&read(WIN_GPU), "        timeout-minutes: 18\n", "")
                        ),
                        (RUNNER_PROOF, read(RUNNER_PROOF))
                    ]
                )
            );
        }

        mod c8 {
            use super::*;
            negative_control!(
                every_limit_is_one_and_a_half_times_its_measured_time,
                "a job missing from the table must fail",
                expected = "the job runner-proof of runner-proof.yml is not in the table",
                check_limits(
                    &edited(
                        &read(TIMES),
                        "| runner-proof.yml | runner-proof | (job) |",
                        "| runner-proof.yml | runner-proofx | (job) |"
                    ),
                    &runner_files()
                )
            );
        }

        mod c9 {
            use super::*;
            negative_control!(
            every_limit_is_one_and_a_half_times_its_measured_time,
            "a table limit that is not 1.5 times its measured time must fail",
            expected = "win-vulkan Some(\"cargo xtask build-kernel\")'s limit is not the ceiling of 1.5 times 691 s",
            check_limits(
                &edited(&read(TIMES), "| 691 | 18 |", "| 691 | 19 |"),
                &runner_files()
            )
        );
        }

        mod c10 {
            use super::*;
            negative_control!(
                every_limit_is_one_and_a_half_times_its_measured_time,
                "a measured time below the slowest listed run must fail",
                expected = "'s measured time is not the slowest of its runs",
                check_limits(
                    &edited(&read(TIMES), "| 6203 | 156 |", "| 4144 | 104 |"),
                    &runner_files()
                )
            );
        }

        mod c11 {
            use super::*;
            negative_control!(
                every_limit_is_one_and_a_half_times_its_measured_time,
                "a sixth runner run listed beside a hand measurement must fail",
                expected =
                    "win-vulkan Some(\"cargo xtask build-kernel\") lists 6 runs, not one to five",
                check_limits(
                    &edited(
                        &read(TIMES),
                        "run 43224843606, job 131205264773, 70 s; hand",
                        "run 43224843606, job 131205264773, 70 s; run 1, job 2, 1 s; hand"
                    ),
                    &runner_files()
                )
            );
        }
    }
}

mod every_hang {
    //! The run summary must log every unclear stop and every hang it sees, with the run, the job, the step where it
    //! applies, the signature and the re-run's id, and a job or step reaching its limit is cancelled, logged by `win-retry`
    //! and not re-run. A job on the runner may reach more than one limit: a build step's, then a
    //! test step run `if: always()`, then the job's own. Each is a hang it sees, so each is logged, at its own step, once
    //! though both its annotation and its log line carry it, and none is re-run. A runner-level fault in another job of the
    //! same run is still re-run once, alone: the extra hangs change no decision.
    //!
    //! The run is built here from GitHub's own texts and fed to `win_retry.py decide` under a stand-in `gh`, which serves
    //! each job's annotations and log and records every re-run request; nothing is read from how the classifier is
    //! written. Each test has its negative control: the check pointed at a run that must log otherwise. Unix only,
    //! as the classifier runs under `python3` and the stand-in `gh` is a shell script.

    #![cfg(unix)]

    use std::path::{Path, PathBuf};
    use std::process::Command;

    use serde_json::{json, Value};
    use validation::negative_control;
    use validation::spawn::{write_executable, Spawn};

    use super::scratch::Scratch;

    const SCRIPT: &str = ".github/scripts/win_retry.py";
    const PC: &str = "malachys-pc-rtx2080s";
    const RUN: u64 = 77_500_001;
    const HUNG: u64 = 9_500_001;
    const FAULTED: u64 = 9_500_002;
    const BUILD: &str = "Build the GPU tests";
    const TESTS: &str = "Run the GPU tests";

    // GitHub's texts: two steps' limits, the job's own limit, and a self-hosted runner gone.
    const BUILD_LIMIT: &str = "The action 'Build the GPU tests' has timed out after 40 minutes.";
    const TESTS_LIMIT: &str = "The action 'Run the GPU tests' has timed out after 30 minutes.";
    const JOB_LIMIT: &str =
    "The job running on runner malachys-pc-rtx2080s has exceeded the maximum execution time of 90 minutes.";
    const LOST: &str = "The self-hosted runner: malachys-pc-rtx2080s lost communication with the server. Verify the \
                    machine is running and has a healthy network connection. Anything in your workflow that \
                    terminates the runner process, starves it for CPU/Memory, or blocks its network access can cause \
                    this error.";

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits in the workspace")
            .to_path_buf()
    }

    fn annotated(messages: &[&str]) -> String {
        let all: Vec<Value> = messages
        .iter()
        .map(|m| {
            json!({"path": ".github", "start_line": 1, "end_line": 1, "annotation_level": "failure",
                   "title": "", "message": m, "raw_details": ""})
        })
        .collect();
        Value::from(all).to_string()
    }

    /// A first-attempt scheduled run of win-gpu, no newer run started. `win-vulkan` on the runner reached each of `hung`'s
    /// limits, carried by its annotations and again by its log's `##[error]` lines; `win-metal` on it lost its runner.
    fn write(dir: &Path, hung: &[&str]) {
        std::fs::create_dir_all(dir.join("annotations")).unwrap();
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        let jobs = json!([
            {"id": HUNG, "name": "win-vulkan", "status": "completed", "conclusion": "cancelled", "runner_name": PC,
             "labels": ["self-hosted", "windows", "nvidia"], "steps": [
                {"number": 1, "name": "Set up job", "status": "completed", "conclusion": "success"},
                {"number": 2, "name": BUILD, "status": "completed", "conclusion": "cancelled"},
                {"number": 3, "name": TESTS, "status": "completed", "conclusion": "cancelled"}]},
            {"id": FAULTED, "name": "win-metal", "status": "completed", "conclusion": "failure", "runner_name": PC,
             "labels": ["self-hosted", "windows", "nvidia"], "steps": [
                {"number": 1, "name": "Set up job", "status": "completed", "conclusion": "success"},
                {"number": 2, "name": TESTS, "status": "completed", "conclusion": "failure"}]},
            {"id": HUNG + 10, "name": "wsl-image", "status": "completed", "conclusion": "success",
             "runner_name": "GitHub Actions 3", "labels": ["ubuntu-24.04"], "steps": []}
        ]);
        std::fs::write(dir.join("jobs.json"), jobs.to_string()).unwrap();
        std::fs::write(
            dir.join(format!("annotations/{HUNG}.json")),
            annotated(hung),
        )
        .unwrap();
        std::fs::write(
            dir.join(format!("annotations/{FAULTED}.json")),
            annotated(&[LOST]),
        )
        .unwrap();
        let log: String = hung
            .iter()
            .enumerate()
            .map(|(i, m)| format!("2026-11-13T02:{:02}:00.0000000Z ##[error]{m}\n", 10 + i))
            .collect();
        std::fs::write(dir.join(format!("logs/{HUNG}.log")), log).unwrap();
    }

    const FAKE_GH: &str = r#"#!/bin/sh
d="$QA_GH_DIR"
args="$*"
case "$args" in
  *"--method POST"*) echo "$args" >> "$d/posts"; echo '{}'; exit 0 ;;
  *"/attempts/"*"/jobs"*) printf '{"total_count":3,"jobs":%s}' "$(cat "$d/run/jobs.json")"; exit 0 ;;
  *"/check-runs/"*"/annotations"*)
    id=$(echo "$args" | sed 's#.*check-runs/\([0-9]*\)/annotations.*#\1#')
    if [ -f "$d/run/annotations/$id.json" ]; then cat "$d/run/annotations/$id.json"; else echo '[]'; fi; exit 0 ;;
  *"/jobs/"*"/logs"*)
    id=$(echo "$args" | sed 's#.*jobs/\([0-9]*\)/logs.*#\1#')
    if [ -f "$d/run/logs/$id.log" ]; then cat "$d/run/logs/$id.log"; exit 0; fi
    echo 'not found' >&2; exit 1 ;;
  *"/workflows/"*"/runs"*) echo '{"total_count":0,"workflow_runs":[]}'; exit 0 ;;
  *"/runs/"*"/jobs"*) echo '{"total_count":0,"jobs":[]}'; exit 0 ;;
esac
echo "qa stand-in gh: unexpected $args" >&2
exit 1
"#;

    struct Decided {
        summary: String,
        posts: String,
    }

    fn decide(hung: &[&str]) -> Decided {
        let dir = Scratch::new("win_retry_every_hang");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        write(&dir.join("run"), hung);
        write_executable(&dir.join("bin/gh"), FAKE_GH).unwrap();
        let summary = dir.join("summary.md");
        let path = format!(
            "{}:{}",
            dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = Command::new("python3")
            .arg("-I")
            .arg(root().join(SCRIPT))
            .arg("decide")
            .env("PATH", path)
            .env("QA_GH_DIR", &*dir)
            .env("GH_REPO", "Ma1achy/Principia")
            .env("RUN_ID", RUN.to_string())
            .env("RUN_ATTEMPT", "1")
            .env("RUN_EVENT", "schedule")
            .env("HEAD_BRANCH", "main")
            .env("RUN_CONCLUSION", "failure")
            .env("WORKFLOW_ID", "4245")
            .env("GITHUB_STEP_SUMMARY", &summary)
            .timed_output()
            .expect("python3 ran");
        assert!(
            out.status.success(),
            "decide failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Decided {
            summary: std::fs::read_to_string(&summary).unwrap_or_default(),
            posts: std::fs::read_to_string(dir.join("posts")).unwrap_or_default(),
        }
    }

    /// Each of `win-vulkan`'s three limits is a hang row of the summary, once, at its step (the job's own at the step it
    /// stopped in), never re-run; `win-metal` is re-run once, alone, its row naming the re-run.
    fn check_every_hang(hung: &[&str], what: &str) {
        let d = decide(hung);
        let posts: Vec<&str> = d.posts.lines().collect();
        assert!(
            posts.len() == 1 && posts[0].contains(&format!("actions/jobs/{FAULTED}/rerun")),
            "{what}: the lost runner's job is not re-run once, alone: {:?}",
            d.posts
        );
        let rows: Vec<&str> = d
            .summary
            .lines()
            .filter(|l| l.starts_with("| win-vulkan |"))
            .collect();
        for (step, line) in [
            (BUILD, BUILD_LIMIT),
            (TESTS, TESTS_LIMIT),
            (BUILD, JOB_LIMIT),
        ] {
            let found = rows
                .iter()
                .filter(|r| r.contains(line) && r.contains(&format!("| {step} |")))
                .collect::<Vec<_>>();
            assert!(
                found.len() == 1,
                "{what}: the limit `{line}` is not logged once at step '{step}': {}",
                d.summary
            );
            assert!(
                found[0].contains("hang") && found[0].ends_with("| — |"),
                "{what}: the limit `{line}` is not logged as a hang, never re-run: {}",
                found[0]
            );
        }
        assert_eq!(
            rows.len(),
            3,
            "{what}: a hung job's limits logged other than once each: {}",
            d.summary
        );
        assert!(
            d.summary.lines().any(|l| l.starts_with("| win-metal |")
                && l.contains("runner-level fault")
                && l.contains(&format!("run {RUN}, attempt 2"))),
            "{what}: the fault is not logged with its re-run: {}",
            d.summary
        );
    }

    pub(super) fn logs_each_hang_of_a_job_once() {
        check_every_hang(&[BUILD_LIMIT, TESTS_LIMIT, JOB_LIMIT], "build, tests, job");
        // The order GitHub gives them in changes nothing.
        check_every_hang(&[JOB_LIMIT, TESTS_LIMIT, BUILD_LIMIT], "job, tests, build");
    }

    negative_control!(
    ci_win_retry_logs_every_time_limit_once,
    "the check pointed at a job that reached only its build step's limit must fail",
    expected = "build alone: the limit `The action 'Run the GPU tests' has timed out after 30 minutes.` is not \
                logged once at step 'Run the GPU tests'",
    check_every_hang(&[BUILD_LIMIT], "build alone")
);
}

mod fault_after_failure {
    //! `win-retry` "must never re-run a job that failed a test or a step on its own output", and must re-run once a job that "stopped on a runner-level
    //! fault". A job on the runner can do both: `win-vulkan` runs its suites on past a failure, so the runner may go in a
    //! later step after an earlier step failed on its own output. Its own failure stands, and it is not re-run; a job whose
    //! only lines are the runner's going and the cancel that going leaves is still re-run once.
    //!
    //! The runs are built here from GitHub's own texts and fed to `win_retry.py classify`; nothing is read from how the
    //! classifier is written. Each test has its negative control: the check pointed at a run that must decide the
    //! other way. Unix only, as the classifier runs under `python3`.

    #![cfg(unix)]

    use std::path::{Path, PathBuf};
    use std::process::Command;

    use serde_json::{json, Value};
    use validation::negative_control;
    use validation::spawn::Spawn;

    use super::scratch::Scratch;

    const SCRIPT: &str = ".github/scripts/win_retry.py";
    const PC: &str = "malachys-pc-rtx2080s";
    const RUN: u64 = 77_100_001;
    const A: u64 = 9_100_001;
    const B: u64 = 9_100_002;

    // GitHub's texts: a self-hosted runner gone; the runner service's shutdown; the cancel a step cut short leaves; a test
    // step's exit.
    const LOST: &str = "The self-hosted runner: malachys-pc-rtx2080s lost communication with the server. Verify the \
                    machine is running and has a healthy network connection. Anything in your workflow that \
                    terminates the runner process, starves it for CPU/Memory, or blocks its network access can cause \
                    this error.";
    const SHUTDOWN: &str =
        "The runner has received a shutdown signal. This can happen when the runner service is \
                        stopped, or a manually started runner is canceled.";
    const CANCELED: &str = "The operation was canceled.";
    const TEST_FAILED: &str = "Process completed with exit code 100.";

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits in the workspace")
            .to_path_buf()
    }

    /// One job on the runner: its name, its failure annotations and its `##[error]` log lines.
    struct Job {
        id: u64,
        name: &'static str,
        annotations: Vec<&'static str>,
        errors: Vec<&'static str>,
    }

    fn job(
        id: u64,
        name: &'static str,
        annotations: &[&'static str],
        errors: &[&'static str],
    ) -> Job {
        Job {
            id,
            name,
            annotations: annotations.to_vec(),
            errors: errors.to_vec(),
        }
    }

    /// A first-attempt push to `main` of win-gpu, these jobs on the runner failed, no newer run started; the verdict.
    fn verdict(jobs: &[Job]) -> String {
        let dir = Scratch::new("win_retry_fault_after_failure");
        let data = dir.join("run");
        write(&data, jobs);
        let out = Command::new("python3")
            .arg("-I")
            .arg(root().join(SCRIPT))
            .arg("classify")
            .arg(&data)
            .timed_output()
            .expect("python3 ran");
        assert!(
            out.status.success(),
            "the classifier failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn write(dir: &Path, jobs: &[Job]) {
        std::fs::create_dir_all(dir.join("annotations")).unwrap();
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        let run = json!({"id": RUN, "name": "win-gpu", "event": "push", "head_branch": "main", "run_attempt": 1,
                     "status": "completed", "conclusion": "failure"});
        std::fs::write(dir.join("run.json"), run.to_string()).unwrap();
        let listed: Vec<Value> = jobs
        .iter()
        .map(|j| {
            // Its suites run on past a failure: an early test step failed on its output, the last one cut short.
            let early = if j.errors.contains(&TEST_FAILED) {
                "failure"
            } else {
                "success"
            };
            json!({"id": j.id, "name": j.name, "status": "completed", "conclusion": "failure", "runner_name": PC,
                   "labels": ["self-hosted", "windows", "nvidia"], "steps": [
                {"number": 1, "name": "Set up job", "status": "completed", "conclusion": "success"},
                {"number": 2, "name": "cargo nextest run -p engine", "status": "completed",
                 "conclusion": early},
                {"number": 3, "name": "cargo nextest run -p validation", "status": "completed",
                 "conclusion": "cancelled"}]})
        })
        .collect();
        std::fs::write(dir.join("jobs.json"), Value::from(listed).to_string()).unwrap();
        for j in jobs {
            let annotations: Vec<Value> = j
            .annotations
            .iter()
            .enumerate()
            .map(|(i, m)| {
                json!({"path": ".github", "start_line": i + 1, "end_line": i + 1, "annotation_level": "failure",
                       "title": "", "message": m, "raw_details": ""})
            })
            .collect();
            std::fs::write(
                dir.join(format!("annotations/{}.json", j.id)),
                Value::from(annotations).to_string(),
            )
            .unwrap();
            let mut log = String::from("\u{feff}2026-11-13T01:00:00.0000000Z ##[group]Run cargo\n");
            for (i, e) in j.errors.iter().enumerate() {
                log.push_str(&format!(
                "2026-11-13T01:{:02}:00.0000000Z test result: FAILED\n2026-11-13T01:{:02}:01.0000000Z ##[error]{e}\n",
                10 + i,
                10 + i
            ));
            }
            std::fs::write(dir.join(format!("logs/{}.log", j.id)), log).unwrap();
        }
        std::fs::write(dir.join("newer.json"), "[]").unwrap();
    }

    fn check_kept(what: &str, jobs: &[Job]) {
        let text = verdict(jobs);
        assert!(
            text.starts_with("rerun=none\n"),
            "{what}: re-run, though the job failed on its own output first: {text}"
        );
        for j in jobs {
            assert!(
                text.lines()
                    .any(|l| !l.starts_with("rerun=") && l.contains(j.name)),
                "{what}: the stop of {} is not logged: {text}",
                j.name
            );
        }
    }

    fn check_rerun(what: &str, jobs: &[Job], id: u64) {
        let text = verdict(jobs);
        assert_eq!(
            text.lines().next().unwrap_or(""),
            format!("rerun=job {id}"),
            "{what}: the runner-level fault is not re-run once, alone: {text}"
        );
    }

    /// A test failure, then the runner's going in a later step, in each of the places GitHub may put either.
    fn failed_then_gone() -> Vec<(&'static str, Job)> {
        vec![
            (
                "a test failure, then a shutdown",
                job(
                    A,
                    "win-vulkan",
                    &[TEST_FAILED, SHUTDOWN, CANCELED],
                    &[TEST_FAILED, CANCELED],
                ),
            ),
            (
                "a test failure in the log alone, then a lost runner",
                job(A, "win-vulkan", &[LOST], &[TEST_FAILED]),
            ),
            (
                "a test failure, then a shutdown in the log",
                job(A, "win-vulkan", &[TEST_FAILED], &[TEST_FAILED, SHUTDOWN]),
            ),
        ]
    }

    /// The runner's going alone, with the cancel line a step cut short leaves, in the annotations and the log.
    fn gone_alone() -> Vec<(&'static str, Job)> {
        vec![
            (
                "a shutdown and its cancel",
                job(A, "win-vulkan", &[SHUTDOWN, CANCELED], &[CANCELED]),
            ),
            (
                "a lost runner and its cancel",
                job(A, "win-vulkan", &[LOST, CANCELED], &[CANCELED]),
            ),
        ]
    }

    fn check_failure_wins() {
        for (what, j) in failed_then_gone() {
            check_kept(what, &[j]);
        }
    }

    fn check_fault_alone_reruns() {
        for (what, j) in gone_alone() {
            check_rerun(what, &[j], A);
        }
        // Beside it, a job that failed on its own and then lost its runner is not re-run with it.
        check_rerun(
            "a fault beside a failure-then-fault",
            &[
                job(
                    A,
                    "win-vulkan",
                    &[TEST_FAILED, SHUTDOWN],
                    &[TEST_FAILED, CANCELED],
                ),
                job(B, "win-gpu-idle", &[SHUTDOWN, CANCELED], &[CANCELED]),
            ],
            B,
        );
    }

    #[test]
    fn win_retry_keeps_a_failure_the_runner_going_follows() {
        check_failure_wins();
    }

    negative_control!(
        win_retry_keeps_a_failure_the_runner_going_follows,
        "the kept check pointed at a shutdown alone must fail",
        expected =
            "a shutdown and its cancel: re-run, though the job failed on its own output first",
        check_kept(
            "a shutdown and its cancel",
            &[job(A, "win-vulkan", &[SHUTDOWN, CANCELED], &[CANCELED])]
        )
    );

    #[test]
    fn win_retry_reruns_the_runner_going_and_its_cancel_alone() {
        check_fault_alone_reruns();
    }

    negative_control!(
        win_retry_reruns_the_runner_going_and_its_cancel_alone,
        "the re-run check pointed at a test failure then a shutdown must fail",
        expected =
            "a test failure, then a shutdown: the runner-level fault is not re-run once, alone",
        check_rerun(
            "a test failure, then a shutdown",
            &[job(
                A,
                "win-vulkan",
                &[TEST_FAILED, SHUTDOWN, CANCELED],
                &[TEST_FAILED, CANCELED]
            )],
            A
        )
    );
}

mod fault_after_recovered {
    //! A job on the runner may pass on from a step that reached its time limit (a `continue-on-error` download, then a second try that
    //! passes) and then stop later on a runner-level fault. A job that "stopped on a runner-level
    //! fault" is re-run once, the summary logs every unclear stop and every hang it sees, and a job or step reaching its
    //! limit is cancelled, logged by `win-retry` and not re-run. The step's limit is a hang the
    //! job went past, not what stopped it: the job is still re-run once, and the summary logs both the fault and the hang.
    //! Where the limit did stop the step (the step not passing), the job is a hang and nothing is re-run.
    //!
    //! The run is built here from GitHub's own texts and fed to `win_retry.py decide` under a stand-in `gh`, which records
    //! every re-run request; nothing is read from how the classifier is written. Each test has its negative control:
    //! the check pointed at a run that must decide the other way. Unix only, as the classifier runs under
    //! `python3` and the stand-in `gh` is a shell script.

    #![cfg(unix)]

    use std::path::{Path, PathBuf};
    use std::process::Command;

    use serde_json::{json, Value};
    use validation::negative_control;
    use validation::spawn::{write_executable, Spawn};

    use super::scratch::Scratch;

    const SCRIPT: &str = ".github/scripts/win_retry.py";
    const PC: &str = "malachys-pc-rtx2080s";
    const RUN: u64 = 77_300_001;
    const JOB: u64 = 9_300_001;
    const FIRST: &str = "Fetch the image (first try)";
    const SECOND: &str = "Fetch the image (second try)";
    const PROOFS: &str = "cargo xtask wsl-proofs";

    // GitHub's texts: a step's own time limit; a self-hosted runner gone; the runner service's shutdown.
    const STEP_LIMIT: &str =
        "The action 'Fetch the image (first try)' has timed out after 7 minutes.";
    const LOST: &str = "The self-hosted runner: malachys-pc-rtx2080s lost communication with the server. Verify the \
                    machine is running and has a healthy network connection. Anything in your workflow that \
                    terminates the runner process, starves it for CPU/Memory, or blocks its network access can cause \
                    this error.";
    const SHUTDOWN: &str =
        "The runner has received a shutdown signal. This can happen when the runner service is \
                        stopped, or a manually started runner is canceled.";

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits in the workspace")
            .to_path_buf()
    }

    /// A first-attempt push to `main` of runner-proof, no newer run started. `wsl-proofs` on the runner failed: its first
    /// fetch reached its limit and concluded `first`, its second passed, its proofs step concluded `failure`; its failure
    /// annotations are `stop` after the step's limit.
    struct Case {
        first: &'static str,
        stop: &'static str,
    }

    const fn case(first: &'static str, stop: &'static str) -> Case {
        Case { first, stop }
    }

    fn write(dir: &Path, c: &Case) {
        std::fs::create_dir_all(dir.join("annotations")).unwrap();
        let jobs = json!([
            {"id": JOB, "name": "wsl-proofs", "status": "completed", "conclusion": "failure", "runner_name": PC,
             "labels": ["self-hosted", "windows", "nvidia"], "steps": [
                {"number": 1, "name": "Set up job", "status": "completed", "conclusion": "success"},
                {"number": 2, "name": FIRST, "status": "completed", "conclusion": c.first},
                {"number": 3, "name": SECOND, "status": "completed", "conclusion": "success"},
                {"number": 4, "name": PROOFS, "status": "completed", "conclusion": "failure"}]},
            {"id": JOB + 1, "name": "wsl-image", "status": "completed", "conclusion": "success",
             "runner_name": "GitHub Actions 3", "labels": ["ubuntu-24.04"], "steps": []}
        ]);
        std::fs::write(dir.join("jobs.json"), jobs.to_string()).unwrap();
        let annotations: Vec<Value> = [STEP_LIMIT, c.stop]
        .iter()
        .map(|m| {
            json!({"path": ".github", "start_line": 1, "end_line": 1, "annotation_level": "failure",
                   "title": "", "message": m, "raw_details": ""})
        })
        .collect();
        std::fs::write(
            dir.join(format!("annotations/{JOB}.json")),
            Value::from(annotations).to_string(),
        )
        .unwrap();
    }

    const FAKE_GH: &str = r#"#!/bin/sh
d="$QA_GH_DIR"
args="$*"
case "$args" in
  *"--method POST"*) echo "$args" >> "$d/posts"; echo '{}'; exit 0 ;;
  *"/attempts/"*"/jobs"*) printf '{"total_count":2,"jobs":%s}' "$(cat "$d/run/jobs.json")"; exit 0 ;;
  *"/check-runs/"*"/annotations"*)
    id=$(echo "$args" | sed 's#.*check-runs/\([0-9]*\)/annotations.*#\1#')
    if [ -f "$d/run/annotations/$id.json" ]; then cat "$d/run/annotations/$id.json"; else echo '[]'; fi; exit 0 ;;
  *"/jobs/"*"/logs"*) echo 'not found' >&2; exit 1 ;;
  *"/workflows/"*"/runs"*) echo '{"total_count":0,"workflow_runs":[]}'; exit 0 ;;
  *"/runs/"*"/jobs"*) echo '{"total_count":0,"jobs":[]}'; exit 0 ;;
esac
echo "qa stand-in gh: unexpected $args" >&2
exit 1
"#;

    struct Decided {
        stdout: String,
        summary: String,
        posts: String,
    }

    fn decide(c: &Case) -> Decided {
        let dir = Scratch::new("win_retry_fault_after_recovered");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        write(&dir.join("run"), c);
        write_executable(&dir.join("bin/gh"), FAKE_GH).unwrap();
        let summary = dir.join("summary.md");
        let path = format!(
            "{}:{}",
            dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = Command::new("python3")
            .arg("-I")
            .arg(root().join(SCRIPT))
            .arg("decide")
            .env("PATH", path)
            .env("QA_GH_DIR", &*dir)
            .env("GH_REPO", "Ma1achy/Principia")
            .env("RUN_ID", RUN.to_string())
            .env("RUN_ATTEMPT", "1")
            .env("RUN_EVENT", "push")
            .env("HEAD_BRANCH", "main")
            .env("RUN_CONCLUSION", "failure")
            .env("WORKFLOW_ID", "4244")
            .env("GITHUB_STEP_SUMMARY", &summary)
            .timed_output()
            .expect("python3 ran");
        assert!(
            out.status.success(),
            "decide failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Decided {
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            summary: std::fs::read_to_string(&summary).unwrap_or_default(),
            posts: std::fs::read_to_string(dir.join("posts")).unwrap_or_default(),
        }
    }

    /// The job is re-run once, alone, and the summary logs both the fault (with the re-run) and the step's hang.
    fn check_rerun_once(c: &Case, what: &str) {
        let d = decide(c);
        let posts: Vec<&str> = d.posts.lines().collect();
        assert_eq!(
        posts.len(),
        1,
        "{what}: a fault after a step limit passed on from is not re-run exactly once: {:?}\n{}",
        d.posts,
        d.stdout
    );
        assert!(
            posts[0].contains(&format!("actions/jobs/{JOB}/rerun")),
            "{what}: the re-run is not of the faulted job alone: {}",
            posts[0]
        );
        let rows: Vec<&str> = d
            .summary
            .lines()
            .filter(|l| l.starts_with("| wsl-proofs |"))
            .collect();
        assert!(
            rows.iter().any(|r| r.contains("runner-level fault")
                && r.contains(&format!("run {RUN}, attempt 2"))),
            "{what}: the summary does not log the fault with its re-run: {}",
            d.summary
        );
        assert!(
            rows.iter().any(|r| r.contains(FIRST)
                && r.contains("hang")
                && r.contains("has timed out after 7 minutes")
                && !r.contains("attempt 2")),
            "{what}: the summary does not log the step's limit as a hang, not re-run: {}",
            d.summary
        );
    }

    #[test]
    fn win_retry_reruns_a_fault_after_a_step_limit_passed_on_from() {
        check_rerun_once(&case("success", LOST), "a lost runner");
        check_rerun_once(&case("success", SHUTDOWN), "a shutdown");
    }

    negative_control!(
        win_retry_reruns_a_fault_after_a_step_limit_passed_on_from,
        "the re-run check pointed at a job its step's limit stopped must fail",
        expected =
            "a stopped step: a fault after a step limit passed on from is not re-run exactly once",
        check_rerun_once(&case("cancelled", LOST), "a stopped step")
    );

    #[cfg(feature = "controls")]
    mod own_failure_control {
        use super::*;
        // GitHub's text for a step's exit.
        const OWN_FAILURE: &str = "Process completed with exit code 1.";
        negative_control!(
            win_retry_reruns_a_fault_after_a_step_limit_passed_on_from,
            "the re-run check pointed at a failure of the job's own after the limit must fail",
            expected =
                "own failure: a fault after a step limit passed on from is not re-run exactly once",
            check_rerun_once(&case("success", OWN_FAILURE), "own failure")
        );
    }

    /// A step's limit that stopped the step (it did not pass) stopped the job: a hang, never re-run, though the runner's
    /// going follows it.
    fn check_hang_kept(c: &Case, what: &str) {
        let d = decide(c);
        assert!(
            d.posts.is_empty(),
            "{what}: a job its step's limit stopped is re-run: {:?}",
            d.posts
        );
        assert!(
            d.summary.lines().any(|l| l.starts_with("| wsl-proofs |")
                && l.contains(FIRST)
                && l.contains("hang")),
            "{what}: the stopping limit is not logged as a hang: {}",
            d.summary
        );
    }

    #[test]
    fn win_retry_keeps_a_job_its_step_limit_stopped() {
        check_hang_kept(&case("cancelled", LOST), "a cancelled step");
        check_hang_kept(&case("failure", LOST), "a failed step");
    }

    negative_control!(
        win_retry_keeps_a_job_its_step_limit_stopped,
        "the hang check pointed at a step passed on from, the runner lost after it, must fail",
        expected = "a passed-on step: a job its step's limit stopped is re-run",
        check_hang_kept(&case("success", LOST), "a passed-on step")
    );
}

mod recovered_limit {
    //! The run summary must log every unclear stop and every hang it sees, and a job or step reaching its limit is
    //! cancelled, logged by `win-retry` and not re-run. A step on the runner may reach its limit inside a job that goes on from it (a `continue-on-error`
    //! step, then a second try that passes), so the job and the run read `success` while GitHub keeps the step's limit as a
    //! failure annotation. That hang is still one `win-retry` sees: its workflow must read a passing run, its classifier
    //! must log the hang with its job, step and signature whatever the run's event or attempt, and nothing re-runs it.
    //!
    //! The runs are built here from GitHub's own texts and fed to `win_retry.py` (`classify`, and `decide` under a stand-in
    //! `gh`); the workflow's guard is evaluated for a passing run. Each test has its negative control: the check
    //! pointed at a passing job with no limit reached, or at the guard as it stood before. Unix only, as the classifier
    //! runs under `python3` and the stand-in `gh` is a shell script.

    #![cfg(unix)]

    use std::path::{Path, PathBuf};
    use std::process::Command;

    use serde_json::{json, Value};
    use validation::negative_control;
    use validation::spawn::{write_executable, Spawn};
    use yaml_rust2::YamlLoader;

    use super::scratch::Scratch;

    const SCRIPT: &str = ".github/scripts/win_retry.py";
    const WIN_RETRY: &str = ".github/workflows/win-retry.yml";
    const PC: &str = "malachys-pc-rtx2080s";
    const RUN: u64 = 77_200_001;
    const JOB: u64 = 9_200_001;
    const STEP: &str = "Download the image (first try)";
    // GitHub's texts: a step's own time limit; a step failing on its own output.
    const STEP_LIMIT: &str =
        "The action 'Download the image (first try)' has timed out after 5 minutes.";
    const OWN_FAILURE: &str = "Process completed with exit code 1.";

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits in the workspace")
            .to_path_buf()
    }

    /// A completed run of runner-proof, every job passing: `wsl-proofs` on the runner, its first download carrying
    /// `annotation` (a failure annotation, or none), its second passing; a hosted job beside it.
    struct Case {
        event: &'static str,
        branch: &'static str,
        attempt: u64,
        annotation: Option<&'static str>,
    }

    fn case(annotation: Option<&'static str>) -> Case {
        Case {
            event: "push",
            branch: "main",
            attempt: 1,
            annotation,
        }
    }

    fn write(dir: &Path, c: &Case) {
        std::fs::create_dir_all(dir.join("annotations")).unwrap();
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        let run = json!({"id": RUN, "name": "runner-proof", "event": c.event, "head_branch": c.branch,
                     "run_attempt": c.attempt, "status": "completed", "conclusion": "success"});
        std::fs::write(dir.join("run.json"), run.to_string()).unwrap();
        let jobs = json!([
            {"id": JOB, "name": "wsl-proofs", "status": "completed", "conclusion": "success", "runner_name": PC,
             "labels": ["self-hosted", "windows", "nvidia"], "steps": [
                {"number": 1, "name": "Set up job", "status": "completed", "conclusion": "success"},
                {"number": 2, "name": STEP, "status": "completed", "conclusion": "success"},
                {"number": 3, "name": "Download the image (second try)", "status": "completed", "conclusion": "success"},
                {"number": 4, "name": "cargo xtask wsl-proofs", "status": "completed", "conclusion": "success"}]},
            {"id": JOB + 1, "name": "wsl-image", "status": "completed", "conclusion": "success",
             "runner_name": "GitHub Actions 9", "labels": ["ubuntu-24.04"], "steps": []}
        ]);
        std::fs::write(dir.join("jobs.json"), jobs.to_string()).unwrap();
        let annotations: Vec<Value> = c
        .annotation
        .iter()
        .map(|m| {
            json!({"path": ".github", "start_line": 1, "end_line": 1, "annotation_level": "failure",
                   "title": "", "message": m, "raw_details": ""})
        })
        .collect();
        std::fs::write(
            dir.join(format!("annotations/{JOB}.json")),
            Value::from(annotations).to_string(),
        )
        .unwrap();
        std::fs::write(dir.join(format!("annotations/{}.json", JOB + 1)), "[]").unwrap();
        std::fs::write(dir.join("newer.json"), "[]").unwrap();
    }

    fn classified(c: &Case) -> String {
        let dir = Scratch::new("win_retry_recovered_classify");
        let data = dir.join("run");
        write(&data, c);
        let out = Command::new("python3")
            .arg("-I")
            .arg(root().join(SCRIPT))
            .arg("classify")
            .arg(&data)
            .timed_output()
            .expect("python3 ran");
        assert!(
            out.status.success(),
            "the classifier failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The step's limit in a passing job is logged as a hang, with its job, step and signature, and not re-run, on every
    /// event and attempt.
    fn check_logged(c: &Case) {
        let what = format!("a {} run, attempt {}", c.event, c.attempt);
        let text = classified(c);
        assert!(
            text.starts_with("rerun=none\n"),
            "{what}: a step's limit in a passing job is re-run: {text}"
        );
        let row = text.lines().find(|l| {
            !l.starts_with("rerun=") && !l.starts_with("evidence=") && l.contains("wsl-proofs")
        });
        assert!(
            row.is_some_and(|l| l.contains("hang") && l.contains(STEP)),
            "{what}: a step's limit in a passing job is not logged as a hang with its step: {text}"
        );
        assert!(
            text.contains("has timed out after 5 minutes"),
            "{what}: the limit's signature is not logged: {text}"
        );
    }

    fn check_every_event() {
        check_logged(&case(Some(STEP_LIMIT)));
        check_logged(&Case {
            event: "pull_request",
            branch: "task/x",
            ..case(Some(STEP_LIMIT))
        });
        check_logged(&Case {
            event: "workflow_dispatch",
            branch: "main",
            attempt: 2,
            ..case(Some(STEP_LIMIT))
        });
    }

    /// A passing job whose step failed on its own output, the job going on, is no hang.
    fn check_no_false_hang() {
        let text = classified(&case(Some(OWN_FAILURE)));
        assert!(
            text.starts_with("rerun=none\n") && !text.lines().any(|l| l.contains("hang")),
            "a passing job's own step failure is logged as a hang or re-run: {text}"
        );
    }

    pub(super) fn logs_a_step_limit_a_passing_job_went_on_from() {
        check_every_event();
        check_no_false_hang();
    }

    negative_control!(
    ci_win_retry_keeps_a_step_limit_the_job_passed_on_from,
    "the logged check pointed at a passing job with no limit reached must fail",
    expected = "a push run, attempt 1: a step's limit in a passing job is not logged as a hang with its step",
    check_logged(&case(None))
);

    #[cfg(feature = "controls")]
    mod false_hang_control {
        use super::*;
        negative_control!(
            ci_win_retry_keeps_a_step_limit_the_job_passed_on_from,
            "the no-false-hang check pointed at a step's limit must fail",
            expected = "a passing job's own step failure is logged as a hang or re-run",
            {
                let text = classified(&case(Some(STEP_LIMIT)));
                assert!(
                    text.starts_with("rerun=none\n") && !text.lines().any(|l| l.contains("hang")),
                    "a passing job's own step failure is logged as a hang or re-run: {text}"
                );
            }
        );
    }

    // ---- decide: the run summary, under a stand-in `gh` -------------------------------------------------------------------

    const FAKE_GH: &str = r#"#!/bin/sh
d="$QA_GH_DIR"
args="$*"
echo "$args" >> "$d/calls"
case "$args" in
  *"--method POST"*) echo "$args" >> "$d/posts"; echo '{}'; exit 0 ;;
  *"/attempts/"*"/jobs"*) printf '{"total_count":2,"jobs":%s}' "$(cat "$d/run/jobs.json")"; exit 0 ;;
  *"/check-runs/"*"/annotations"*)
    id=$(echo "$args" | sed 's#.*check-runs/\([0-9]*\)/annotations.*#\1#')
    if [ -f "$d/run/annotations/$id.json" ]; then cat "$d/run/annotations/$id.json"; else echo '[]'; fi; exit 0 ;;
  *"/jobs/"*"/logs"*) echo 'not found' >&2; exit 1 ;;
  *"/workflows/"*"/runs"*) echo '{"total_count":0,"workflow_runs":[]}'; exit 0 ;;
  *"/runs/"*"/jobs"*) echo '{"total_count":0,"jobs":[]}'; exit 0 ;;
esac
echo "qa stand-in gh: unexpected $args" >&2
exit 1
"#;

    struct Decided {
        summary: String,
        posts: String,
    }

    fn decide(c: &Case) -> Decided {
        let dir = Scratch::new("win_retry_recovered_decide");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        write(&dir.join("run"), c);
        write_executable(&dir.join("bin/gh"), FAKE_GH).unwrap();
        let summary = dir.join("summary.md");
        let path = format!(
            "{}:{}",
            dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = Command::new("python3")
            .arg("-I")
            .arg(root().join(SCRIPT))
            .arg("decide")
            .env("PATH", path)
            .env("QA_GH_DIR", &*dir)
            .env("GH_REPO", "Ma1achy/Principia")
            .env("RUN_ID", RUN.to_string())
            .env("RUN_ATTEMPT", c.attempt.to_string())
            .env("RUN_EVENT", c.event)
            .env("HEAD_BRANCH", c.branch)
            .env("RUN_CONCLUSION", "success")
            .env("WORKFLOW_ID", "4243")
            .env("GITHUB_STEP_SUMMARY", &summary)
            .timed_output()
            .expect("python3 ran");
        assert!(
            out.status.success(),
            "decide failed on a passing run: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Decided {
            summary: std::fs::read_to_string(&summary).unwrap_or_default(),
            posts: std::fs::read_to_string(dir.join("posts")).unwrap_or_default(),
        }
    }

    /// Nothing re-run; the summary names the run, the job, the step and the limit's line.
    fn check_decide_logged(c: &Case) {
        let d = decide(c);
        assert!(
            d.posts.is_empty(),
            "decide re-ran a step's limit in a passing job: {:?}",
            d.posts
        );
        for (what, needle) in [
            ("the run", RUN.to_string()),
            ("the job", "wsl-proofs".to_owned()),
            ("the step", STEP.to_owned()),
            ("the signature", "has timed out after 5 minutes".to_owned()),
        ] {
            assert!(
                d.summary.contains(&needle),
                "the summary does not log the passing job's hang's {what}: {}",
                d.summary
            );
        }
    }

    pub(super) fn decide_logs_a_step_limit_of_a_passing_run() {
        check_decide_logged(&case(Some(STEP_LIMIT)));
        check_decide_logged(&Case {
            event: "schedule",
            attempt: 2,
            ..case(Some(STEP_LIMIT))
        });
    }

    negative_control!(
        ci_win_retry_decide_logs_a_step_limit_the_job_passed_on_from,
        "the summary check pointed at a passing job with no limit reached must fail",
        expected = "the summary does not log the passing job's hang's the job",
        check_decide_logged(&case(None))
    );

    // ---- the workflow's guard: a passing run is read --------------------------------------------------------------------

    /// The `win-retry` job's `if:`, evaluated by Python for this repository, a completed run of the given attempt and
    /// conclusion (the expression's `&&`, `||`, `==`, `!=`, `>`, quoted strings and the four contexts it may name).
    fn guard_admits(workflow: &str, attempt: u64, conclusion: &str) -> bool {
        let doc = YamlLoader::load_from_str(workflow)
            .expect("win-retry.yml parses")
            .remove(0);
        let cond = doc["jobs"]["win-retry"]["if"]
            .as_str()
            .expect("win-retry has a guard")
            .replace("${{", "")
            .replace("}}", "")
            .replace("&&", " and ")
            .replace("||", " or ")
            .replace("github.event.workflow_run.run_attempt", "attempt")
            .replace("github.event.workflow_run.conclusion", "conclusion")
            .replace("github.repository", "repo");
        let out = Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg("import sys; print(eval(sys.argv[1], {}, {'repo': 'Ma1achy/Principia', 'attempt': int(sys.argv[2]), 'conclusion': sys.argv[3]}))")
        .arg(&cond)
        .arg(attempt.to_string())
        .arg(conclusion)
        .timed_output()
        .expect("python3 ran");
        assert!(
            out.status.success(),
            "win-retry's guard does not evaluate ({cond}): {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim() == "True"
    }

    fn check_guard(workflow: &str) {
        assert!(
            guard_admits(workflow, 1, "failure"),
            "win-retry passes over a failed first attempt"
        );
        assert!(
            guard_admits(workflow, 1, "success"),
            "win-retry passes over a passing first attempt, its step limits unlogged"
        );
        assert!(
            guard_admits(workflow, 2, "success"),
            "win-retry passes over a passing re-run, its step limits unlogged"
        );
    }

    #[test]
    fn win_retry_reads_a_passing_run() {
        check_guard(&std::fs::read_to_string(root().join(WIN_RETRY)).expect("read win-retry.yml"));
    }

    negative_control!(
        win_retry_reads_a_passing_run,
        "the guard that read failed first attempts alone must fail",
        expected = "win-retry passes over a passing first attempt, its step limits unlogged",
        {
            let text = std::fs::read_to_string(root().join(WIN_RETRY)).expect("read win-retry.yml");
            let from = "github.event.workflow_run.conclusion != 'skipped'";
            assert!(
                text.contains(from),
                "qa control: {from:?} is not in win-retry.yml"
            );
            check_guard(&text.replacen(
            from,
            "(github.event.workflow_run.conclusion != 'success' && github.event.workflow_run.conclusion != 'skipped')",
            1,
        ));
        }
    );
}
