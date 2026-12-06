//! Writing a stand-in executable never overlaps a spawn (REQ-SYS-070, R-267): on Linux a child forked while another
//! thread has an executable open for writing inherits that descriptor until it execs, and an exec of that executable
//! in the meantime fails with ETXTBSY ("Text file busy"). `validation::spawn::write_executable` writes with no child
//! being spawned through `Spawn`, and no spawn starts until the write is done.

#![cfg(unix)]

#[path = "support/fixture_tree.rs"]
mod fixture_tree;

use std::process::Command;
use std::sync::{mpsc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use validation::spawn::{while_no_spawn, write_executable, Spawn, SPAWN_TIMEOUT};

#[path = "support/scratch.rs"]
mod scratch;
use scratch::Scratch;

/// How long a spawn started during a write is watched: it must not finish while the write lasts. A `true` spawned
/// with nothing held finishes far within it.
const WATCH: Duration = Duration::from_secs(2);

/// Spawns `true` on another thread from inside `hold`, which runs what it is given as a write would run, and checks
/// that the spawn does not finish until `hold` has returned, and then finishes.
fn check_spawn_waits(hold: fn(&mut dyn FnMut())) {
    // One check at a time: the test's write would otherwise hold back its control's spawn.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let (tx, rx) = mpsc::channel();
    let mut during = None;
    hold(&mut || {
        let tx = tx.clone();
        thread::spawn(move || {
            let ran = Command::new("true").timed_output();
            let _ = tx.send(
                ran.map(|output| output.status.success())
                    .map_err(|e| e.to_string()),
            );
        });
        during = Some(rx.recv_timeout(WATCH));
    });
    assert!(
        matches!(during, Some(Err(mpsc::RecvTimeoutError::Timeout))),
        "a child was spawned while a stand-in executable was being written: {during:?}"
    );
    let after = rx
        .recv_timeout(SPAWN_TIMEOUT)
        .expect("the spawn never finished");
    assert_eq!(after, Ok(true), "the spawn after the write failed");
}

#[test]
fn stand_in_spawn_waits_for_the_write() {
    check_spawn_waits(|write| while_no_spawn(write));
}

validation::negative_control!(
    stand_in_spawn_waits_for_the_write,
    "the same spawn with the write not held, required to wait",
    expected = "a child was spawned while a stand-in executable was being written",
    check_spawn_waits(|write| write())
);

/// A fresh file path under the target's tmp; one per call, as a test and its control may run at once. Deleted when the
/// test passes, kept when it fails (R-342).
fn scratch(name: &str) -> Scratch {
    Scratch::new(&format!("stand_in_{name}"))
}

/// `write` puts a script printing `ran` at a fresh path, and the script runs.
fn check_runs(name: &str, write: fn(&std::path::Path, &str) -> std::io::Result<()>) {
    let path = scratch(name);
    write(&path, "#!/bin/sh\necho ran\n").expect("the stand-in was written");
    let output = Command::new(&*path).timed_output();
    assert!(
        matches!(&output, Ok(o) if o.status.success() && o.stdout == b"ran\n"),
        "the stand-in did not run: {output:?}"
    );
}

#[test]
fn stand_in_written_executable_runs() {
    check_runs("runs", |path, script| write_executable(path, script));
}

validation::negative_control!(
    stand_in_written_executable_runs,
    "the same script written as a plain file, without its executable mode, required to run",
    expected = "the stand-in did not run",
    check_runs("runs_control", |path, script| std::fs::write(path, script))
);

/// A child past the timeout is killed, named and gone; output is complete when it is in time.
mod spawn_timeout {
    use crate::fixture_tree;
    use std::io::ErrorKind;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use validation::negative_control;
    use validation::spawn::{Spawn, SPAWN_TIMEOUT};

    /// A slack for process start-up and reaping on a loaded machine, on top of the timeout the helper is given.
    const SLACK: Duration = Duration::from_secs(5);

    /// The grace `run_sleeper` gives the helper in place of R-217's 5 s, so no test waits it (R-231).
    const SHORT_GRACE: Duration = Duration::from_secs(2);

    /// The workspace root, without Windows' verbatim prefix (REQ-TOOL-237).
    fn root() -> PathBuf {
        validation::paths::plain(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap(),
        )
    }

    /// A fresh scratch directory under the target's tmp dir.
    fn scratch(tag: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "qa_m0_26-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Whether `pid` names a live process (`kill -0`).
    fn alive(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .timed_output()
            .expect("kill ran")
            .status
            .success()
    }

    /// The pid a child wrote to `file`, waiting briefly for the write.
    fn read_pid(file: &Path) -> String {
        let started = Instant::now();
        loop {
            if let Ok(pid) = std::fs::read_to_string(file) {
                let pid = pid.trim().to_owned();
                if !pid.is_empty() {
                    return pid;
                }
            }
            assert!(
                started.elapsed() < SLACK,
                "the child never wrote its pid to {file:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // REQ-VAL-156: the helper's timeout is 600 s, confirmed at the M0 gate (R-376), in place of R-217's 300 s provisional.

    fn check_timeout_is(want: Duration) {
        assert_eq!(
            SPAWN_TIMEOUT, want,
            "the helper's timeout is not the confirmed REQ-VAL-156 value (600 s, R-376)"
        );
    }

    #[test]
    fn qa_m0_26_the_timeout_is_the_confirmed_600_s() {
        check_timeout_is(Duration::from_secs(600));
    }

    negative_control!(
        qa_m0_26_the_timeout_is_the_confirmed_600_s,
        "a timeout of 300 s, R-217's provisional value, required to be the helper's",
        expected = "the helper's timeout is not the confirmed REQ-VAL-156 value (600 s, R-376)",
        check_timeout_is(Duration::from_secs(300))
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // REQ-VAL-155: a child past the timeout is killed, the error names it, the child no longer exists.

    /// Runs `sh -c <script> qa_m0_26_sleeper` under `timeout`; the script writes its own pid (the `exec`'d process) to a
    /// file first. Returns the helper's result, the time it took, and the child's pid.
    fn run_sleeper(timeout: Duration, rest: &str) -> (std::io::Result<Output>, Duration, String) {
        let dir = scratch("sleeper");
        let pid_file = dir.join("pid");
        let script = format!("echo $$ > '{}'; exec {rest}", pid_file.display());
        let started = Instant::now();
        let result = Command::new("sh")
            .args(["-c", &script, "qa_m0_26_sleeper"])
            .output_within_grace(timeout, SHORT_GRACE);
        let took = started.elapsed();
        let pid = read_pid(&pid_file);
        let _ = std::fs::remove_dir_all(&dir);
        (result, took, pid)
    }

    /// The child running `rest` under `timeout` is killed: the error is a timeout that names the child, the helper
    /// returned within the timeout and the grace after SIGTERM (plus start-up slack), and the child's pid no longer
    /// names a process.
    fn check_killed_named_and_gone(timeout: Duration, rest: &str) {
        let (result, took, pid) = run_sleeper(timeout, rest);
        let err = result.expect_err("the child was not killed at the timeout");
        assert_eq!(err.kind(), ErrorKind::TimedOut, "not a timeout: {err}");
        let message = err.to_string();
        assert!(
            message.contains("qa_m0_26_sleeper"),
            "the error does not name the child: {message}"
        );
        assert!(
        took < timeout + SHORT_GRACE + SLACK,
        "the helper waited {took:?}, past the {timeout:?} timeout and the {SHORT_GRACE:?} grace"
    );
        assert!(!alive(&pid), "the timed-out child {pid} still exists");
    }

    #[test]
    fn qa_m0_26_a_child_past_the_timeout_is_killed_named_and_gone() {
        check_killed_named_and_gone(Duration::from_secs(1), "sleep 37");
    }

    negative_control!(
        qa_m0_26_a_child_past_the_timeout_is_killed_named_and_gone,
        "a child that exits well within the timeout, required to be killed",
        expected = "the child was not killed at the timeout",
        check_killed_named_and_gone(Duration::from_secs(10), "true")
    );

    /// A child that ignores SIGTERM is still gone after the timeout.
    #[test]
    fn qa_m0_26_a_child_ignoring_sigterm_is_still_killed() {
        check_killed_named_and_gone(
            Duration::from_secs(1),
            "sh -c 'trap \"\" TERM; sleep 37 & wait'",
        );
    }

    negative_control!(
        qa_m0_26_a_child_ignoring_sigterm_is_still_killed,
        "the same SIGTERM-ignoring child, exiting in time, required to be killed",
        expected = "the child was not killed at the timeout",
        check_killed_named_and_gone(Duration::from_secs(10), "sh -c 'trap \"\" TERM; true'")
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // REQ-VAL-155: a child that exits in time returns its output — all of it, from both streams, and its status.

    /// 1 MiB, more than a pipe buffer holds, on each stream: stderr written first, so a helper that read stdout to its
    /// end before stderr would deadlock with the child.
    const BIG: usize = 1 << 20;

    /// A child writing `err_bytes` to stderr, then `out_bytes` to stdout, then exiting 7, returns all of it within the
    /// timeout.
    fn check_returns_all_output(timeout: Duration, out_bytes: usize, err_bytes: usize) {
        let script =
            format!("yes e | head -c {err_bytes} >&2; yes o | head -c {out_bytes}; exit 7");
        let output = Command::new("sh")
            .args(["-c", &script])
            .output_within(timeout)
            .unwrap_or_else(|e| panic!("the child in time did not return its output: {e}"));
        assert_eq!(
            (output.stdout.len(), output.stderr.len()),
            (BIG, BIG),
            "the child's output was not returned whole"
        );
        assert!(
            output.stdout.chunks(2).all(|c| c[0] == b'o'),
            "stdout mixed"
        );
        assert!(
            output.stderr.chunks(2).all(|c| c[0] == b'e'),
            "stderr mixed"
        );
        assert_eq!(output.status.code(), Some(7), "the exit status was lost");
    }

    #[test]
    fn qa_m0_26_a_child_in_time_returns_all_its_output() {
        check_returns_all_output(Duration::from_secs(60), BIG, BIG);
    }

    negative_control!(
        qa_m0_26_a_child_in_time_returns_all_its_output,
        "a child that writes half the stdout, required to return 1 MiB of it",
        expected = "the child's output was not returned whole",
        check_returns_all_output(Duration::from_secs(60), BIG / 2, BIG)
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // REQ-VAL-155: "waits at most the timeout", also when the child exits but a grandchild keeps its output open.

    /// `sh` backgrounds a sleeping grandchild that inherits stdout, then exits at once. The helper, given `timeout`,
    /// returns within `bound`; the grandchild is killed afterwards.
    fn check_bounded_by_the_timeout(timeout: Duration, bound: Duration) {
        let dir = scratch("grandchild");
        let pid_file = dir.join("pid");
        let script = format!("sleep 37 & echo $! > '{}'; echo x", pid_file.display());
        let started = Instant::now();
        let result = Command::new("sh")
            .args(["-c", &script, "qa_m0_26_parent"])
            .output_within(timeout);
        let took = started.elapsed();
        let grandchild = read_pid(&pid_file);
        let _ = Command::new("kill").arg(&grandchild).timed_output();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
        took < bound,
        "the helper waited {took:?} on a grandchild holding the output, past the bound {bound:?} (timeout {timeout:?})"
    );
        if let Err(e) = result {
            assert!(
                e.to_string().contains("qa_m0_26_parent"),
                "the error does not name the child: {e}"
            );
        }
    }

    #[test]
    fn qa_m0_26_a_grandchild_holding_the_output_does_not_outlast_the_timeout() {
        check_bounded_by_the_timeout(
            Duration::from_millis(500),
            Duration::from_millis(500) + SLACK,
        );
    }

    negative_control!(
    qa_m0_26_a_grandchild_holding_the_output_does_not_outlast_the_timeout,
    "a 3 s timeout, which the helper waits out on the open output, required to return within 1 s",
    expected = "on a grandchild holding the output, past the bound",
    check_bounded_by_the_timeout(Duration::from_secs(3), Duration::from_secs(1))
);

    // ---------------------------------------------------------------------------------------------------------------------
    // REQ-VAL-154: the macro requires the expected message.

    /// `cargo` in the workspace root; the caller gives it its own target directory.
    fn cargo() -> Command {
        let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()));
        cmd.current_dir(root());
        cmd
    }

    /// Copies `fixtures/qa_m0_26/old_form` to a directory of the test's or the control's own, making its validation path
    /// absolute; `add_expected` adds R-212's `expected = …` to the control. Returns `cargo test --no-run --features
    /// controls` on the copy.
    fn build_old_form(add_expected: bool) -> Output {
        let fixture = root().join("fixtures/qa_m0_26/old_form");
        let own = if add_expected { "control" } else { "test" };
        let read = |file: &str| std::fs::read_to_string(fixture.join(file)).unwrap();
        let validation = root().join("crates/validation");
        let manifest = read("Cargo.toml").replace(
            "../../../crates/validation",
            &validation::paths::escaped(&validation),
        );
        let mut body = read("tests/double.rs");
        if add_expected {
            let description = "\"a doubling that adds one must fail the check\",";
            assert!(body.contains(description), "the fixture changed");
            body = body.replace(
                description,
                &format!("{description}\n    expected = \"not the double of 3\","),
            );
        }
        // The copy is kept across runs and written only where it changed, so a warm run rebuilds nothing (R-231).
        let copy =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("qa_m0_26-old_form-{own}-src"));
        fixture_tree::write_tree(
            &copy,
            &[
                ("src/lib.rs", read("src/lib.rs")),
                ("tests/double.rs", body),
                ("Cargo.toml", manifest),
                (
                    "Cargo.lock",
                    std::fs::read_to_string(root().join("Cargo.lock")).unwrap(),
                ),
            ],
        );
        // A target directory each of the test and its control has to itself, as R-208 gave `deps.rs`'s workspaces: neither
        // reuses the other's build (R-224). Each keeps its own across runs.
        let o = cargo()
            .env(
                "CARGO_TARGET_DIR",
                Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("qa_m0_26-old_form-{own}")),
            )
            .args([
                "test",
                "--no-run",
                "--features",
                "controls",
                "--manifest-path",
            ])
            .arg(copy.join("Cargo.toml"))
            .timed_output()
            .expect("run cargo test --no-run on the fixture");
        o
    }

    /// The build failed, at the `negative_control!` call: rustc's macro-matching error, in the fixture's test file.
    fn check_refused_by_the_macro(o: &Output) {
        let stderr = String::from_utf8_lossy(&o.stderr);
        assert!(
            !o.status.success(),
            "a control without an expected message compiled:\n{stderr}"
        );
        assert!(
            stderr.contains("no rules expected")
                && validation::paths::slashed(&stderr).contains("tests/double.rs"),
            "the build failed, but not at negative_control!:\n{stderr}"
        );
    }

    #[test]
    fn qa_m0_26_a_control_without_an_expected_message_does_not_compile() {
        check_refused_by_the_macro(&build_old_form(false));
    }

    negative_control!(
        qa_m0_26_a_control_without_an_expected_message_does_not_compile,
        "the same fixture with the expected message added, which compiles, required to be refused",
        expected = "a control without an expected message compiled",
        check_refused_by_the_macro(&build_old_form(true))
    );
}

/// Nothing of the child's group is alive when the spawn helper returns.
#[cfg(unix)]
mod spawn_gone_at_return {
    use std::io::{self, ErrorKind};
    use std::process::{Command, Output};
    use std::thread;
    use std::time::Duration;

    use rustix::io::Errno;
    use rustix::process::{kill_process_group, test_kill_process_group, Pid, Signal};
    use validation::negative_control;
    use validation::spawn::Spawn;

    /// How many helper calls each case runs at once.
    const RUNS: usize = 16;

    /// The timeout and grace the cases inject, in place of the calibrated ones (R-231).
    const SHORT_WAIT: Duration = Duration::from_millis(300);
    const SHORT_GRACE: Duration = Duration::from_millis(200);

    /// The child hangs, its grandchild ignoring SIGTERM, so SIGKILL is what ends the grandchild.
    const HANGS: &str = "echo $$; (trap '' TERM; sleep 37) & wait";
    /// The child and its grandchild both ignore SIGTERM, so SIGKILL ends both.
    const BOTH_DEAF: &str = "trap '' TERM; echo $$; sleep 37 & wait";
    /// The child exits at once; its grandchild, ignoring SIGTERM, keeps the child's output open past the timeout.
    const OUTPUT_HELD: &str = "echo $$; (trap '' TERM; sleep 37) &";
    /// The child exits at once, its grandchild in its group with the output closed, so the helper returns in time and the
    /// grandchild lives on: the group is not gone, whatever the helper does on a timeout.
    #[cfg(feature = "controls")]
    const LEFT_ALIVE: &str = "echo $$; (trap '' TERM; sleep 37) </dev/null >/dev/null 2>&1 &";

    /// The process group the run's child led: named in a timeout's error as its pid, or printed first by the child.
    fn group_of(result: &io::Result<Output>) -> Pid {
        let pid = match result {
            Err(err) => {
                let message = err.to_string();
                message
                    .split("(pid ")
                    .nth(1)
                    .and_then(|rest| rest.split(')').next())
                    .unwrap_or_else(|| panic!("the error names no pid: {message}"))
                    .to_owned()
            }
            Ok(output) => String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .expect("the child printed its pid")
                .trim()
                .to_owned(),
        };
        Pid::from_raw(pid.parse().expect("a pid")).expect("a nonzero pid")
    }

    /// Runs `script` [`RUNS`] times at once through the helper. Each run's result is checked the moment the helper returns:
    /// a timeout error of kind `TimedOut` that tells of no failure to end the group, and the child's group gone. Returns the
    /// number of runs whose group was still there, after ending any survivor so a failing run leaks nothing.
    fn runs_left(script: &str) -> usize {
        thread::scope(|scope| {
            let runs: Vec<_> = (0..RUNS)
                .map(|_| {
                    scope.spawn(move || {
                        let result = Command::new("sh")
                            .args(["-c", script])
                            .output_within_grace(SHORT_WAIT, SHORT_GRACE);
                        // Checked first, before anything else can give the group time.
                        let group = group_of(&result);
                        let left = !matches!(
                            test_kill_process_group(group),
                            Err(Errno::SRCH | Errno::PERM)
                        );
                        let _ = kill_process_group(group, Signal::KILL);
                        if let Err(err) = &result {
                            assert_eq!(err.kind(), ErrorKind::TimedOut, "{err}");
                            assert!(
                                !err.to_string().contains("failed"),
                                "the helper did not end the group: {err}"
                            );
                        }
                        left
                    })
                })
                .collect();
            runs.into_iter()
                .map(|run| run.join().expect("a run panicked"))
                .filter(|&left| left)
                .count()
        })
    }

    /// No run of `script` left anything of its child's group as the helper returned.
    fn check_gone_at_return(script: &str) {
        let left = runs_left(script);
        assert_eq!(
        left, 0,
        "a member of the child's process group could still be signalled as the helper returned, in {left} of {RUNS} runs"
    );
    }

    #[test]
    fn qa_m0_26_gone_at_return_when_the_child_hangs() {
        check_gone_at_return(HANGS);
    }

    negative_control!(
        qa_m0_26_gone_at_return_when_the_child_hangs,
        "a grandchild left alive in the group, required to be gone as the helper returns",
        expected =
            "a member of the child's process group could still be signalled as the helper returned",
        check_gone_at_return(LEFT_ALIVE)
    );

    #[test]
    fn qa_m0_26_gone_at_return_when_child_and_grandchild_ignore_sigterm() {
        check_gone_at_return(BOTH_DEAF);
    }

    negative_control!(
        qa_m0_26_gone_at_return_when_child_and_grandchild_ignore_sigterm,
        "a grandchild left alive in the group, required to be gone as the helper returns",
        expected =
            "a member of the child's process group could still be signalled as the helper returned",
        check_gone_at_return(LEFT_ALIVE)
    );

    #[test]
    fn qa_m0_26_gone_at_return_when_a_grandchild_holds_the_output() {
        check_gone_at_return(OUTPUT_HELD);
    }

    negative_control!(
        qa_m0_26_gone_at_return_when_a_grandchild_holds_the_output,
        "a grandchild left alive in the group, required to be gone as the helper returns",
        expected =
            "a member of the child's process group could still be signalled as the helper returned",
        check_gone_at_return(LEFT_ALIVE)
    );
}

/// A timed-out child's whole process group is terminated, after the grace.
#[cfg(unix)]
mod spawn_group_kill {
    use std::io::ErrorKind;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use validation::negative_control;
    use validation::spawn::{Spawn, GRACE};

    /// A slack for process start-up, signalling and reaping on a loaded machine.
    const SLACK: Duration = Duration::from_secs(5);

    /// The grace these tests give the helper in place of R-217's 5 s ([`GRACE`]), so none waits it (R-231).
    const SHORT_GRACE: Duration = Duration::from_secs(2);

    /// A fresh scratch directory under the target's tmp dir.
    fn scratch(tag: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "qa_r217-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The pid written to `file`, if any.
    fn pid_in(file: &Path) -> Option<String> {
        let pid = std::fs::read_to_string(file).ok()?.trim().to_owned();
        (!pid.is_empty()).then_some(pid)
    }

    /// `ps -A -o pid=,pgid=,stat=`: every process, as (pid, pgid, state).
    fn processes() -> Vec<(String, String, String)> {
        let o = Command::new("ps")
            .args(["-A", "-o", "pid=,pgid=,stat="])
            .timed_output()
            .expect("ps ran");
        assert!(o.status.success(), "ps failed");
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace();
                Some((
                    f.next()?.to_owned(),
                    f.next()?.to_owned(),
                    f.next()?.to_owned(),
                ))
            })
            .collect()
    }

    /// Whether `pid` is a live process (present and not a zombie).
    fn live(pid: &str) -> bool {
        processes()
            .iter()
            .any(|(p, _, stat)| p == pid && !stat.starts_with('Z'))
    }

    /// Whether `pid` names any process at all, a zombie included (`kill -0`).
    fn exists(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .timed_output()
            .expect("kill ran")
            .status
            .success()
    }

    /// The live processes of the process group `pgid`.
    fn live_in_group(pgid: &str) -> Vec<String> {
        processes()
            .into_iter()
            .filter(|(_, g, stat)| g == pgid && !stat.starts_with('Z'))
            .map(|(p, _, _)| p)
            .collect()
    }

    /// Waits up to `SLACK` for `pids` to stop being live (a killed process may take a moment to be torn down); returns the
    /// ones still live.
    fn still_live(pids: &[&str]) -> Vec<String> {
        let started = Instant::now();
        loop {
            let left: Vec<String> = pids
                .iter()
                .filter(|p| live(p))
                .map(|p| p.to_string())
                .collect();
            if left.is_empty() || started.elapsed() > SLACK {
                return left;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Kills whatever `pids` are left, so a failing run leaks nothing.
    fn reap_leftovers(pids: &[&str]) {
        for pid in pids {
            let _ = Command::new("kill").args(["-9", pid]).timed_output();
        }
    }

    /// Runs `sh -c <script> qa_r217_child <dir>` under `timeout`, with [`SHORT_GRACE`]. The script writes its own pid to
    /// `$1/child` and may write others to `$1`. Returns the helper's result, the time it took, and the scratch dir.
    fn run(script: &str, timeout: Duration) -> (std::io::Result<Output>, Duration, PathBuf) {
        let dir = scratch("run");
        let started = Instant::now();
        let result = Command::new("sh")
            .args([
                "-c",
                &format!("echo $$ > \"$1/child\"; {script}"),
                "qa_r217_child",
            ])
            .arg(&dir)
            .output_within_grace(timeout, SHORT_GRACE);
        (result, started.elapsed(), dir)
    }

    /// A grandchild started by `start` (which writes its pid to `$1/grandchild`), after which the child hangs.
    const IN_GROUP: &str = "sleep 37 & echo $! > \"$1/grandchild\"";
    /// The same grandchild, in a process group of its own from its spawn (`qa_child`'s `r217_out_of_group`, R-276), so it
    /// is out of the child's group before the timeout can fire. SIGTERM is ignored until it is spawned (an ignored signal
    /// stays ignored across exec), so a timeout that fires first cannot end the spawner before it.
    #[cfg(feature = "controls")]
    const OUT_OF_GROUP: &str = concat!(
        "trap '' TERM; \"",
        env!("CARGO_BIN_EXE_qa_child"),
        "\" r217_out_of_group \"$1/grandchild\" sleep 37; trap - TERM"
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // R-217: a child that starts a grandchild and then hangs. After the timeout, both are gone.

    fn check_child_and_grandchild_gone(start: &str) {
        let (result, _, dir) = run(&format!("{start}; sleep 37"), Duration::from_secs(1));
        let child = pid_in(&dir.join("child")).expect("the child's pid");
        let grandchild = pid_in(&dir.join("grandchild")).expect("the grandchild's pid");
        let _ = std::fs::remove_dir_all(&dir);
        let err = result.expect_err("the hanging child was not timed out");
        let left = still_live(&[&grandchild]);
        let child_exists = exists(&child);
        reap_leftovers(&[&grandchild]);
        assert_eq!(err.kind(), ErrorKind::TimedOut, "not a timeout: {err}");
        assert!(
            !child_exists,
            "the timed-out child {child} still exists (unreaped or alive)"
        );
        assert!(
            left.is_empty(),
            "the grandchild {grandchild} survived the timeout"
        );
    }

    #[test]
    fn qa_r217_a_hanging_child_and_its_grandchild_are_gone_after_the_timeout() {
        check_child_and_grandchild_gone(IN_GROUP);
    }

    negative_control!(
    qa_r217_a_hanging_child_and_its_grandchild_are_gone_after_the_timeout,
    "a grandchild that leaves the child's process group, beyond the helper's reach, required to be gone",
    expected = "survived the timeout",
    check_child_and_grandchild_gone(OUT_OF_GROUP)
);

    // ---------------------------------------------------------------------------------------------------------------------
    // R-217: "... and no process from the group remains."

    /// `left`, the live processes found in the group `pgid`, is empty.
    fn check_group_empty(pgid: &str, left: &[String]) {
        assert!(
            left.is_empty(),
            "processes {left:?} of the group {pgid} remain"
        );
    }

    /// Times out a child that starts a grandchild in its group and hangs; returns the child's group id (its pid, as the
    /// child leads its own group).
    fn timed_out_group() -> String {
        let (result, _, dir) = run(&format!("{IN_GROUP}; sleep 37"), Duration::from_secs(1));
        let child = pid_in(&dir.join("child")).expect("the child's pid");
        let grandchild = pid_in(&dir.join("grandchild")).expect("the grandchild's pid");
        let _ = std::fs::remove_dir_all(&dir);
        result.expect_err("the hanging child was not timed out");
        let _ = still_live(&[&grandchild]);
        child
    }

    #[test]
    fn qa_r217_no_process_of_the_group_remains_after_the_timeout() {
        let pgid = timed_out_group();
        let left = live_in_group(&pgid);
        // Survivors are killed before the check, so a failing run leaks nothing.
        reap_leftovers(&left.iter().map(String::as_str).collect::<Vec<_>>());
        check_group_empty(&pgid, &left);
    }

    /// The test process's own group, which is live.
    #[cfg(feature = "controls")]
    fn own_group() -> String {
        processes()
            .into_iter()
            .find(|(p, _, _)| *p == std::process::id().to_string())
            .map(|(_, g, _)| g)
            .expect("this process is listed")
    }

    negative_control!(
        qa_r217_no_process_of_the_group_remains_after_the_timeout,
        "this test process's own group, which has a live member, required to be empty",
        expected = "of the group",
        {
            let own = own_group();
            check_group_empty(&own, &live_in_group(&own))
        }
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // R-217: SIGTERM first; SIGKILL only after a 5 s grace.

    /// The grace is R-217's 5 s.
    fn check_grace_is(want: Duration) {
        assert_eq!(GRACE, want, "the helper's grace is not R-217's 5 s");
    }

    #[test]
    fn qa_r217_the_grace_is_5_s() {
        check_grace_is(Duration::from_secs(5));
    }

    negative_control!(
        qa_r217_the_grace_is_5_s,
        "a grace of 4 s, required to be the helper's",
        expected = "the helper's grace is not R-217's 5 s",
        check_grace_is(Duration::from_secs(4))
    );

    /// A timed-out child whose SIGTERM handler waits `cleanup` s, then records it ran and exits: the handler ran, so the
    /// group got SIGTERM and was let finish within the grace before any SIGKILL.
    fn check_sigterm_then_grace(cleanup: &str) {
        let script = format!(
            "trap 'sleep {cleanup}; echo term > \"$1/term\"; exit 0' TERM; sleep 37 & wait"
        );
        let (result, _, dir) = run(&script, Duration::from_millis(500));
        let ran = std::fs::read_to_string(dir.join("term")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            result.expect_err("the child was not timed out").kind(),
            ErrorKind::TimedOut
        );
        assert_eq!(
            ran, "term\n",
            "the child's SIGTERM handler did not run to its end before SIGKILL"
        );
    }

    #[test]
    fn qa_r217_a_timed_out_child_gets_sigterm_and_the_grace() {
        check_sigterm_then_grace("0.5");
    }

    negative_control!(
        qa_r217_a_timed_out_child_gets_sigterm_and_the_grace,
        "a SIGTERM handler taking 4 s, past the grace, required to run to its end",
        expected = "the child's SIGTERM handler did not run to its end before SIGKILL",
        check_sigterm_then_grace("4")
    );

    /// A child and grandchild running `script` under a 1 s timeout: the helper returns no sooner than the timeout plus the
    /// grace (no SIGKILL before the grace ran out) and no later than that plus slack, and both are gone.
    fn check_killed_after_the_grace(script: &str) {
        let timeout = Duration::from_secs(1);
        let (result, took, dir) = run(script, timeout);
        let child = pid_in(&dir.join("child")).expect("the child's pid");
        let grandchild = pid_in(&dir.join("grandchild")).expect("the grandchild's pid");
        let _ = std::fs::remove_dir_all(&dir);
        let left = still_live(&[&grandchild]);
        reap_leftovers(&[&grandchild]);
        assert_eq!(
            result.expect_err("the child was not timed out").kind(),
            ErrorKind::TimedOut
        );
        assert!(
        took >= timeout + SHORT_GRACE,
        "the group was ended after {took:?}, before the {timeout:?} timeout and the {SHORT_GRACE:?} grace ran out"
    );
        assert!(
            took < timeout + SHORT_GRACE + SLACK,
            "the helper waited {took:?}, past the timeout and the grace"
        );
        assert!(!exists(&child), "the timed-out child {child} still exists");
        assert!(
            left.is_empty(),
            "the grandchild {grandchild} survived SIGKILL"
        );
    }

    #[test]
    fn qa_r217_a_group_ignoring_sigterm_is_killed_when_the_grace_runs_out() {
        check_killed_after_the_grace(&format!("trap '' TERM; {IN_GROUP}; wait"));
    }

    negative_control!(
    qa_r217_a_group_ignoring_sigterm_is_killed_when_the_grace_runs_out,
    "the same group without the trap, which SIGTERM ends at once, required to last the whole grace",
    expected = "before the 1s timeout and the 2s grace ran out",
    check_killed_after_the_grace(&format!("{IN_GROUP}; wait"))
);

    // ---------------------------------------------------------------------------------------------------------------------
    // R-217 "Nothing a child started may survive its timeout", also when the child exits and what it started holds its
    // output open past the timeout.

    fn check_holder_gone(start: &str) {
        let (result, _, dir) = run(&format!("{start}; echo x"), Duration::from_millis(500));
        let grandchild = pid_in(&dir.join("grandchild")).expect("the grandchild's pid");
        let _ = std::fs::remove_dir_all(&dir);
        let left = still_live(&[&grandchild]);
        reap_leftovers(&[&grandchild]);
        assert_eq!(
            result
                .expect_err("the held output was not timed out")
                .kind(),
            ErrorKind::TimedOut
        );
        assert!(
            left.is_empty(),
            "the grandchild {grandchild} holding the output survived the timeout"
        );
    }

    #[test]
    fn qa_r217_a_grandchild_holding_the_output_is_gone_after_the_timeout() {
        check_holder_gone(IN_GROUP);
    }

    negative_control!(
    qa_r217_a_grandchild_holding_the_output_is_gone_after_the_timeout,
    "a holder that leaves the child's process group, beyond the helper's reach, required to be gone",
    expected = "holding the output survived the timeout",
    check_holder_gone(OUT_OF_GROUP)
);

    // ---------------------------------------------------------------------------------------------------------------------
    // R-214/R-217: on timeout the helper "fails naming it", whatever state the group's members are in. Here the only
    // member left in the child's group when it is signalled is a zombie: the holder of the output forks a process that
    // exits at once (and is never reaped), then leaves the group, keeping the output open past the timeout. (macOS refuses
    // a signal to a group of zombies with EPERM; Linux delivers it.)

    /// A holder that forks an unreaped zombie into the child's group, leaves the group and holds the output.
    const ZOMBIE_IN_GROUP: &str = "perl -e 'my $z = fork; exit 0 if $z == 0; setpgrp(0, 0); \
     open my $f, \">\", $ARGV[0] or die; print $f $$; close $f; sleep 37' \"$1/holder\" & echo x";
    /// A child that exits in time and closes its output.
    #[cfg(feature = "controls")]
    const IN_TIME: &str = "echo x";

    fn check_fails_naming_the_child(script: &str) {
        let (result, _, dir) = run(script, Duration::from_millis(500));
        if let Some(holder) = pid_in(&dir.join("holder")) {
            reap_leftovers(&[&holder]);
        }
        let _ = std::fs::remove_dir_all(&dir);
        let named = matches!(
            &result,
            Err(e) if e.kind() == ErrorKind::TimedOut && e.to_string().contains("qa_r217_child")
        );
        assert!(
            named,
            "the helper did not fail with a timeout naming the child: {:?}",
            result.map(|o| o.status)
        );
    }

    #[test]
    fn qa_r217_a_zombie_left_in_the_group_still_fails_naming_the_child() {
        check_fails_naming_the_child(ZOMBIE_IN_GROUP);
    }

    negative_control!(
        qa_r217_a_zombie_left_in_the_group_still_fails_naming_the_child,
        "a child that exits in time and closes its output, required to fail with a timeout",
        expected = "the helper did not fail with a timeout naming the child",
        check_fails_naming_the_child(IN_TIME)
    );
}

/// The spawn helper's grace and timeout are injectable; fixtures are written only when they change.
#[cfg(unix)]
mod spawn_injected_grace {
    use crate::fixture_tree;
    use std::io::{self, ErrorKind};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::time::{Duration, Instant, SystemTime};

    use validation::negative_control;
    use validation::spawn::{Spawn, GRACE, SPAWN_TIMEOUT};

    /// A slack for process start-up, signalling and reaping on a loaded machine; less than the calibrated grace, so a
    /// bound of `timeout + injected grace + SLACK` excludes having waited [`GRACE`].
    const SLACK: Duration = Duration::from_millis(2500);

    /// A directory of this file's own under the target's tmp dir, emptied.
    fn scratch(tag: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_33")
            .join(tag);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The pid the helper's timeout error names.
    fn pid_named(err: &io::Error) -> String {
        let message = err.to_string();
        message
            .split("(pid ")
            .nth(1)
            .and_then(|rest| rest.split(')').next())
            .unwrap_or_else(|| panic!("the error names no pid: {message}"))
            .to_owned()
    }

    /// Whether `kill -0 -- -<pgid>` finds a live member of the group.
    fn group_alive(pgid: &str) -> bool {
        Command::new("kill")
            .args(["-0", "--", &format!("-{pgid}")])
            .timed_output()
            .expect("kill ran")
            .status
            .success()
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // R-231 / REQ-VAL-156: a caller that injects nothing keeps a grace after SIGTERM.

    /// A child timed out after 500 ms by `run`, whose SIGTERM handler takes 0.5 s and then records that it ran: the
    /// handler ran to its end, so the group got SIGTERM and a grace before SIGKILL; and the helper returned once the group
    /// was gone, without waiting the whole calibrated grace.
    fn check_default_grace(tag: &str, run: impl FnOnce(&mut Command) -> io::Result<Output>) {
        let dir = scratch(tag);
        let timeout = Duration::from_millis(500);
        let started = Instant::now();
        let result = run(Command::new("sh")
            .args([
                "-c",
                "trap 'sleep 0.5; echo done > \"$1/done\"; exit 0' TERM; sleep 37 & wait",
                "qa_m0_33_term",
            ])
            .arg(&dir));
        let took = started.elapsed();
        let done = std::fs::read_to_string(dir.join("done")).unwrap_or_default();
        let err = result.expect_err("the child was not timed out");
        assert_eq!(err.kind(), ErrorKind::TimedOut, "{err}");
        assert!(
            !group_alive(&pid_named(&err)),
            "the timed-out child's group outlived the helper"
        );
        assert_eq!(
            done.trim(),
            "done",
            "the SIGTERM handler was not let finish: no grace after SIGTERM"
        );
        assert!(
            took < timeout + GRACE,
            "the helper waited {took:?}, the whole calibrated grace, for a group already gone"
        );
    }

    #[test]
    fn qa_m0_33_output_within_keeps_a_grace_after_sigterm() {
        check_default_grace("default-grace", |c| {
            c.output_within(Duration::from_millis(500))
        });
    }

    negative_control!(
        qa_m0_33_output_within_keeps_a_grace_after_sigterm,
        "a zero grace injected, which SIGKILLs the handler at once, required to let it finish",
        expected = "the SIGTERM handler was not let finish: no grace after SIGTERM",
        check_default_grace("default-grace-control", |c| c
            .output_within_grace(Duration::from_millis(500), Duration::ZERO))
    );

    /// The calibrated values stand (REQ-VAL-156, R-231): 600 s timeout, confirmed by R-376, and R-217's 5 s grace.
    fn check_calibrated(timeout: Duration, grace: Duration) {
        assert_eq!(
            (SPAWN_TIMEOUT, GRACE),
            (timeout, grace),
            "the calibrated timeout and grace changed"
        );
    }

    #[test]
    fn qa_m0_33_the_calibrated_values_are_unchanged() {
        check_calibrated(Duration::from_secs(600), Duration::from_secs(5));
    }

    negative_control!(
        qa_m0_33_the_calibrated_values_are_unchanged,
        "a 2 s grace, required to be the calibrated one",
        expected = "the calibrated timeout and grace changed",
        check_calibrated(Duration::from_secs(600), Duration::from_secs(2))
    );

    mod provisional_timeout {
        use super::*;
        negative_control!(
            qa_m0_33_the_calibrated_values_are_unchanged,
            "R-217's 300 s provisional timeout, required to be R-376's confirmed 600 s",
            expected = "the calibrated timeout and grace changed",
            check_calibrated(Duration::from_secs(300), Duration::from_secs(5))
        );
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // REQ-VAL-165: the grace is injectable, so a test need not wait the calibrated one.

    /// A group that ignores SIGTERM, timed out after 300 ms with `injected` grace: the helper ends it no sooner than the
    /// timeout plus `expected`, and well before the timeout plus the calibrated grace; nothing of the group is left.
    fn check_injected_grace(tag: &str, injected: Duration, expected: Duration) {
        let dir = scratch(tag);
        let timeout = Duration::from_millis(300);
        let started = Instant::now();
        let err = Command::new("sh")
            .args(["-c", "trap '' TERM; sleep 37 & wait", "qa_m0_33_deaf"])
            .arg(&dir)
            .output_within_grace(timeout, injected)
            .expect_err("the child was not timed out");
        let took = started.elapsed();
        assert_eq!(err.kind(), ErrorKind::TimedOut, "{err}");
        assert!(
            !group_alive(&pid_named(&err)),
            "the group ignoring SIGTERM outlived the helper"
        );
        assert!(
            took >= timeout + expected,
            "the group was ended after {took:?}, before the injected grace ran out"
        );
        assert!(
            took < timeout + expected + SLACK && took < timeout + GRACE,
            "the helper waited {took:?}, past the injected grace, towards the calibrated {GRACE:?}"
        );
    }

    #[test]
    fn qa_m0_33_an_injected_grace_is_the_one_waited() {
        check_injected_grace(
            "injected",
            Duration::from_millis(700),
            Duration::from_millis(700),
        );
    }

    negative_control!(
        qa_m0_33_an_injected_grace_is_the_one_waited,
        "a zero grace injected, required to last 700 ms",
        expected = "before the injected grace ran out",
        check_injected_grace(
            "injected-control",
            Duration::ZERO,
            Duration::from_millis(700)
        )
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // REQ-VAL-165: fixtures are written only when their content changes.

    /// Writes `files` under `root` unconditionally, as the fixture writers did before R-231.
    #[cfg(feature = "controls")]
    fn write_always(root: &Path, files: &[(&str, String)]) {
        for (rel, text) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    fn mtime(path: &Path) -> SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    /// A tree written by `write_tree`, with a build's `target/` and `Cargo.lock` beside it, then written again by `rewrite`
    /// with one file unchanged, one changed and one dropped: the unchanged file keeps its mtime, the changed one holds its
    /// new text, the dropped one is gone, and `target/` and `Cargo.lock` are kept.
    fn check_rewrite(tag: &str, rewrite: fn(&Path, &[(&str, String)])) {
        let root = scratch(tag);
        fixture_tree::write_tree(
            &root,
            &[
                ("same.rs", "same\n".to_owned()),
                ("sub/changed.rs", "before\n".to_owned()),
                ("dropped.rs", "dropped\n".to_owned()),
            ],
        );
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::write(root.join("target/debug/built"), "built\n").unwrap();
        std::fs::write(root.join("Cargo.lock"), "lock\n").unwrap();
        let before = mtime(&root.join("same.rs"));
        std::thread::sleep(Duration::from_millis(200));
        rewrite(
            &root,
            &[
                ("same.rs", "same\n".to_owned()),
                ("sub/changed.rs", "after\n".to_owned()),
            ],
        );
        assert_eq!(
            mtime(&root.join("same.rs")),
            before,
            "a fixture file whose content did not change was rewritten"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("sub/changed.rs")).unwrap(),
            "after\n",
            "a changed fixture file was not rewritten"
        );
        assert!(
            !root.join("dropped.rs").exists(),
            "a file no longer in the fixture was left in it"
        );
        assert!(
            root.join("target/debug/built").exists() && root.join("Cargo.lock").exists(),
            "the fixture's target directory or lockfile was not kept"
        );
    }

    #[test]
    fn qa_m0_33_a_fixture_file_is_written_only_when_it_changes() {
        check_rewrite("rewrite", |root, files| {
            fixture_tree::write_tree(root, files)
        });
    }

    negative_control!(
    qa_m0_33_a_fixture_file_is_written_only_when_it_changes,
    "the pre-R-231 writer, which writes every file on every run, required to leave unchanged files alone",
    expected = "a fixture file whose content did not change was rewritten",
    check_rewrite("rewrite-control", write_always)
);

    /// A one-file crate at a stable path under the tmp dir, written by `write_tree` and built into its own target
    /// directory, then written again by `rewrite` with the same content and built again: the warm build compiles nothing.
    fn check_warm_build(tag: &str, rewrite: fn(&Path, &[(&str, String)])) {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_33")
            .join(tag);
        let files = [
        (
            "Cargo.toml",
            "[package]\nname = \"qa_m0_33_fresh\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n"
                .to_owned(),
        ),
        ("src/lib.rs", "pub fn f() -> u32 { 33 }\n".to_owned()),
    ];
        let build = || {
            let output = Command::new(env!("CARGO"))
                // Plain text whatever the caller's `CARGO_TERM_COLOR` (CI sets `always`), so "Compiling <crate>" is
                // matched as written.
                .args(["build", "--color", "never", "--manifest-path"])
                .arg(root.join("Cargo.toml"))
                .env("CARGO_TARGET_DIR", root.join("target"))
                .timed_output()
                .expect("run cargo build on the fixture");
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(
                output.status.success(),
                "the fixture did not build:\n{stderr}"
            );
            stderr
        };
        fixture_tree::write_tree(&root, &files);
        build();
        std::thread::sleep(Duration::from_millis(200));
        rewrite(&root, &files);
        let warm = build();
        assert!(
            !warm.contains("Compiling qa_m0_33_fresh"),
            "a warm build of an unchanged fixture rebuilt it:\n{warm}"
        );
    }

    #[test]
    fn qa_m0_33_a_warm_build_of_an_unchanged_fixture_rebuilds_nothing() {
        check_warm_build("warm", |root, files| fixture_tree::write_tree(root, files));
    }

    negative_control!(
    qa_m0_33_a_warm_build_of_an_unchanged_fixture_rebuilds_nothing,
    "the pre-R-231 writer, which writes every file on every run, required to leave the build fresh",
    expected = "a warm build of an unchanged fixture rebuilt it",
    check_warm_build("warm-control", write_always)
);
}

/// No spawn starts while a stand-in is open for writing.
#[cfg(unix)]
mod no_spawn_during_write {
        use std::fs::File;
    use std::io::{self, Read};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::{mpsc, Mutex, PoisonError};
    use std::thread;
    use std::time::Duration;

    use validation::spawn::{write_executable, Spawn, SPAWN_TIMEOUT};

    use crate::scratch::Scratch;

    /// How long a spawn started during the write is watched for finishing. `true` spawned with nothing held back finishes
    /// far within it.
    const WATCH: Duration = Duration::from_secs(2);

    /// The stand-in's size: above any pipe's buffer (64 KiB on Linux and macOS), so its write blocks until drained.
    const SIZE: usize = 1 << 20;

    /// A fresh FIFO under the target's tmp, one per call, with the scratch folder holding it: deleted when the test
    /// passes, kept with its path printed when it fails (R-342).
    fn fifo() -> (Scratch, PathBuf) {
        let dir = Scratch::new("qa_m038_fifo");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stand-in");
        let made = Command::new("mkfifo")
            .arg(&path)
            .timed_output()
            .expect("mkfifo ran");
        assert!(made.status.success(), "mkfifo failed: {made:?}");
        (dir, path)
    }

    /// Writes a stand-in with `write` into a FIFO, and spawns `true` through `Spawn` while the writer holds it open for
    /// writing; checks that the spawn did not finish while the write lasted, and that it ran once the write was done.
    fn check_spawn_held_back(write: fn(&Path, Vec<u8>) -> io::Result<()>) {
        // One check at a time: a check's write would hold back the other's spawns.
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (_dir, path) = fifo();
        let writer = {
            let path = path.clone();
            thread::spawn(move || write(&path, vec![b'#'; SIZE]))
        };
        // Returns once the writer has opened the FIFO for writing: its write is under way from here until drained.
        let mut reader = File::open(&path).expect("the FIFO opened for reading");
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let ran = Command::new("true").timed_output();
            let _ = tx.send(
                ran.map(|output| output.status.success())
                    .map_err(|e| e.to_string()),
            );
        });
        let during = rx.recv_timeout(WATCH);
        // Drained whichever way the check goes, so the writer finishes.
        let mut read = Vec::new();
        reader.read_to_end(&mut read).expect("the FIFO drained");
        let written = writer.join().expect("the writer thread did not panic");
        assert!(written.is_ok(), "the stand-in was not written: {written:?}");
        assert_eq!(read.len(), SIZE, "the stand-in was not written whole");
        assert!(
            matches!(during, Err(mpsc::RecvTimeoutError::Timeout)),
            "a child was spawned while the stand-in executable was open for writing: {during:?}"
        );
        let after = rx.recv_timeout(SPAWN_TIMEOUT);
        assert_eq!(
            after,
            Ok(Ok(true)),
            "the spawn held back by the write did not run after it"
        );
    }

    #[test]
    fn qa_m038_no_spawn_while_a_stand_in_is_open_for_writing() {
        check_spawn_held_back(write_executable);
    }

    validation::negative_control!(
        qa_m038_no_spawn_while_a_stand_in_is_open_for_writing,
        "the same stand-in written by a plain `std::fs::write`, which holds no spawn back",
        expected = "a child was spawned while the stand-in executable was open for writing",
        check_spawn_held_back(|path, contents| std::fs::write(path, contents))
    );
}

/// The out-of-group grandchild is in its own process group at spawn.
#[cfg(unix)]
mod grandchild_own_group {
        use std::path::Path;
    use std::process::Command;

    use validation::negative_control;
    use validation::spawn::Spawn;

    use crate::scratch::Scratch;

    /// A fresh scratch directory under the target's tmp dir: deleted when the test passes, kept with its path printed when
    /// it fails (R-342).
    fn scratch() -> Scratch {
        let dir = Scratch::new("qa_m039");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The pid written to `file`.
    fn pid_in(file: &Path) -> String {
        let pid = std::fs::read_to_string(file)
            .unwrap_or_else(|e| panic!("no pid in {}: {e}", file.display()));
        let pid = pid.trim().to_owned();
        assert!(!pid.is_empty(), "an empty pid in {}", file.display());
        pid
    }

    /// The process group of the live process `pid` (`ps -o pgid= -p <pid>`).
    fn group_of(pid: &str) -> String {
        let o = Command::new("ps")
            .args(["-o", "pgid=", "-p", pid])
            .timed_output()
            .expect("ps ran");
        let group = String::from_utf8_lossy(&o.stdout).trim().to_owned();
        assert!(
            o.status.success() && !group.is_empty(),
            "the grandchild {pid} is not running"
        );
        group
    }

    /// Runs `sh -c <script> qa_m039_spawner <dir>` through the helper; the script writes its own pid to `$1/spawner` and the
    /// grandchild's to `$1/grandchild`, and sends the grandchild's output to /dev/null, so the helper returns as soon as the
    /// script ends. Returns the grandchild's and the spawner's pids, the grandchild's group read at once afterwards, and the
    /// scratch directory, for the caller to hold until its test ends.
    fn spawn_grandchild(script: &str) -> (String, String, String, Scratch) {
        let dir = scratch();
        let o = Command::new("sh")
            .args([
                "-c",
                &format!("echo $$ > \"$1/spawner\"; {script}"),
                "qa_m039_spawner",
            ])
            .arg(&*dir)
            .timed_output()
            .expect("the spawner ran");
        assert!(
            o.status.success(),
            "the spawner failed: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        let grandchild = pid_in(&dir.join("grandchild"));
        let spawner = pid_in(&dir.join("spawner"));
        let group = group_of(&grandchild);
        (grandchild, spawner, group, dir)
    }

    /// The grandchild `script` starts is in a process group of its own (it leads it) and not in its spawner's group, as
    /// soon as its pid is known. The grandchild is killed before the check, so a failing run leaks nothing.
    fn check_own_group_at_spawn(script: &str) {
        let (grandchild, spawner, group, _dir) = spawn_grandchild(script);
        let _ = Command::new("kill")
            .args(["-9", &grandchild])
            .timed_output();
        assert!(
        group == grandchild && group != spawner,
        "the grandchild {grandchild} was not in a process group of its own at spawn: its group is {group}, its \
         spawner's is {spawner}"
    );
    }

    /// qa_TASK-M0-26_r217's spawner (`qa_child`'s `r217_out_of_group`), starting the same `sleep 37`.
    const AT_SPAWN: &str = concat!(
        "\"",
        env!("CARGO_BIN_EXE_qa_child"),
        "\" r217_out_of_group \"$1/grandchild\" sleep 37 > /dev/null 2>&1"
    );

    /// The old grandchild, leaving the group by perl's `setpgrp`, here 2 s late: what CI load did to it (R-276).
    #[cfg(feature = "controls")]
    const BY_PERL_LATE: &str =
        "perl -e 'select(undef, undef, undef, 2); setpgrp(0, 0); exec @ARGV' sleep 37 \
     > /dev/null 2>&1 & echo $! > \"$1/grandchild\"";

    #[test]
    fn qa_m039_the_r217_grandchild_is_in_its_own_process_group_at_spawn() {
        check_own_group_at_spawn(AT_SPAWN);
    }

    negative_control!(
    qa_m039_the_r217_grandchild_is_in_its_own_process_group_at_spawn,
    "a grandchild that leaves its spawner's group by perl's setpgrp, 2 s late, required to be out of it at spawn",
    expected = "was not in a process group of its own at spawn",
    check_own_group_at_spawn(BY_PERL_LATE)
);
}
