//! `cargo xtask controls` (REQ-VAL-147): every test in a crate that declares the `controls` feature has a negative
//! control, registered with `validation::negative_control!(test_name, "description", expected = "message", control)`,
//! and every control makes its test fail by panicking with its expected message (philosophy §4.4; pitfalls §9;
//! R-212). A crate without the feature is skipped and reported, not failed
//! (R-176). Tests and controls are paired by the name in the macro call (R-199), across all of a crate's test
//! targets, so a control in `tests/` pairs with a unit test in `src/` (R-201). It runs in `cargo xtask ci`, on every
//! push (R-177, R-198). With `--list` it lists each test's controls and runs none (R-226).
//!
//! Applied per R-204, pending a veto: within a crate, a control covers exactly one test, so tests sharing a name
//! need a control each; and a doctest, which `negative_control!` cannot name, counts as a test without a control.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::process::{Command, Output};

use serde::Deserialize;

use crate::deps::cargo;

/// The feature under which `negative_control!` compiles its controls (R-176).
pub const FEATURE: &str = "controls";

/// The last path segment of the test `negative_control!` generates, under a module named for its test. The name is
/// reserved in a crate that declares the feature: a listing carries no mark of the macro, so a hand-written test
/// whose path ends in `::negative_control` is read as a control of the test at its parent module's path.
pub const CONTROL_FN: &str = "negative_control";

/// A test the command fails on, by the test's full name as libtest lists it.
#[derive(Debug, PartialEq, Eq)]
pub enum Finding {
    /// No `negative_control!` names the test.
    NoControl(String),
    /// A control named for the test ran and did not make it fail.
    ControlPasses(String),
    /// A control named for the test panicked, but not with the message it expects (R-212), so it did not trip the
    /// test's check. `note` is libtest's: the panic message and the expected substring.
    WrongPanic {
        /// The test's full name.
        test: String,
        /// libtest's note on the panic.
        note: String,
    },
    /// A control that belongs to no test ([`owners`]).
    NoTest {
        /// The control's full name.
        control: String,
        /// Whether every run of it panicked with its expected message.
        fired: bool,
    },
    /// An entry of [`OF_NO_TEST`] that is no longer a control of no test.
    Unlisted(String),
    /// A doctest, which `negative_control!` cannot name, so it has no control (applied per R-204).
    Doctest(String),
    /// A test listed in more targets than its control is: each listing of a test needs a listing of its own control.
    Collision {
        /// The test's full name.
        test: String,
        /// How many times the test is listed, counting each target's listing.
        listings: usize,
        /// How many times its control is listed.
        controls: usize,
    },
}

impl Finding {
    /// How many tests, or controls of no test, the finding counts for in the command's closing line.
    pub fn tests(&self) -> usize {
        match self {
            Finding::Collision {
                listings, controls, ..
            } => listings - controls,
            _ => 1,
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Finding::NoControl(test) => write!(
                f,
                "test `{test}` has no control: no `negative_control!` names it (REQ-VAL-147, R-199)"
            ),
            Finding::ControlPasses(test) => write!(
                f,
                "test `{test}`: its control did not make it fail, so the test may not be able to (philosophy §4.4)"
            ),
            Finding::WrongPanic { test, note } => write!(
                f,
                "test `{test}`: its control did not make it fail (philosophy §4.4): it panicked without its \
                 expected message (R-212): {note}"
            ),
            Finding::NoTest { control, fired } => write!(
                f,
                "control `{control}` belongs to no test{}: name it for the test it breaks, in a module below the \
                 test's own when that test has another",
                if *fired { "" } else { ", and did not fire" }
            ),
            Finding::Unlisted(control) => write!(
                f,
                "`{control}` is in xtask/src/controls_of_no_test.txt, but it is gone or belongs to a test: remove it \
                 from the list"
            ),
            Finding::Doctest(test) => write!(
                f,
                "doctest `{test}` has no control: `negative_control!` cannot name a doctest (REQ-VAL-147)"
            ),
            Finding::Collision {
                test,
                listings,
                controls,
            } => write!(
                f,
                "test `{test}` is listed {listings} time(s), but its control is listed {controls} time(s), and each \
                 listing needs its own"
            ),
        }
    }
}

/// The module path a listed name is the control of, when it is one: `<path>::<test>::negative_control` gives
/// `<path>::<test>`. A test pairs with the control at its own path, or at a path below its module: a control may sit in
/// a module nested in the test's own, but never in another module.
pub fn control_of(name: &str) -> Option<&str> {
    name.strip_suffix(CONTROL_FN)?.strip_suffix("::")
}

/// The test's module path and its own name.
fn split_test(test: &str) -> (&str, &str) {
    test.rsplit_once("::").unwrap_or(("", test))
}

/// Whether the control at `control_path` (see [`control_of`]) can be `test`'s: it carries the test's name and sits in
/// the test's module or a module below it.
fn can_control(test: &str, control_path: &str) -> bool {
    let (module, name) = split_test(test);
    let (control_module, control_name) = split_test(control_path);
    control_name == name
        && (module.is_empty()
            || control_module == module
            || control_module
                .strip_prefix(module)
                .is_some_and(|rest| rest.starts_with("::")))
}

/// Whether the control at `control_path` may be the one a message about `test` should show: [`can_control`], or a
/// control of another target that carries the test's name.
fn names_control(test: &str, control_path: &str) -> bool {
    split_test(control_path).1 == split_test(test).1
}

/// The test each listed control belongs to: the deepest listed test it can be the control of. A control of `a::sub::t`
/// belongs to the test `a::sub::t` when there is one, and to `a::t` only when there is no test at `a::sub::t`; so two
/// tests that share a name never share a control.
///
/// A control that no test owns by path may belong to a unit test of another target (`tests::t` in `src/`, its control in
/// `tests/`), a listing that carries no target. It does so only when exactly one test of its name has no control yet:
/// with two candidates it belongs to neither.
///
/// Don't pair by the last path segment alone: tests in different modules that share a name would then share their
/// controls, and a test whose control was deleted would pass as long as another test of its name kept one.
fn owners(listed: &[String]) -> BTreeMap<&str, &str> {
    let mut by_name: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for test in listed.iter().filter(|name| control_of(name).is_none()) {
        by_name.entry(split_test(test).1).or_default().insert(test);
    }
    let mut found = BTreeMap::new();
    let mut unowned: Vec<&str> = Vec::new();
    for control in listed.iter().filter(|name| control_of(name).is_some()) {
        let path = control_of(control).unwrap_or_default();
        let owner = by_name
            .get(split_test(path).1)
            .into_iter()
            .flatten()
            .filter(|test| can_control(test, path))
            .max_by_key(|test| test.len());
        match owner {
            Some(owner) => {
                found.insert(control.as_str(), *owner);
            }
            None => unowned.push(control),
        }
    }
    let controlled: BTreeSet<&str> = found.values().copied().collect();
    for control in unowned {
        let path = control_of(control).unwrap_or_default();
        let bare: Vec<&str> = by_name
            .get(split_test(path).1)
            .into_iter()
            .flatten()
            .copied()
            .filter(|test| !controlled.contains(test))
            .collect();
        if let [only] = bare[..] {
            found.insert(control, only);
        }
    }
    found
}

/// The test names in the output of libtest's `--list`, across every target (`<name>: test` lines).
pub fn parse_list(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .map(str::to_owned)
        .collect()
}

/// Each test libtest reports in `stdout`, and whether it passed, once per run of it. A crate's test targets are
/// separate binaries, so one name can run in several of them (two targets each registering
/// `negative_control!(doubles, ...)`); each run keeps its own outcome, in the order reported. A control is
/// `#[should_panic]`, so it passes when it makes its test's check fail.
///
/// A line whose outcome is not one of libtest's (`ok`, `FAILED`, `ignored`) records nothing. libtest writes a
/// result line in separate `write` calls (`test <name> ... `, the outcome, the time, the newline), and a test's
/// child process that inherited stdout can write between them, so the line reads `test <name> ... <child's text>`
/// or `test <name> ... ok<child's text>`. Reading that as a failed outcome made a control that had fired look like
/// one that left its test passing; [`unreported`] finds the runs left without a result and the caller reruns them.
pub fn parse_results(stdout: &str) -> BTreeMap<String, Vec<bool>> {
    let mut results: BTreeMap<String, Vec<bool>> = BTreeMap::new();
    for line in stdout.lines() {
        let Some((name, outcome)) = line
            .strip_prefix("test ")
            .and_then(|rest| rest.rsplit_once(" ... "))
        else {
            continue;
        };
        if !matches!(outcome, "ok" | "FAILED" | "ignored") {
            continue;
        }
        let name = name.strip_suffix(" - should panic").unwrap_or(name);
        results
            .entry(name.to_owned())
            .or_default()
            .push(outcome == "ok");
    }
    results
}

/// The controls of `mine` that `results` holds fewer outcomes for than `listed` has targets registering them, with
/// how many runs are missing: the runs whose result line a child's output split ([`parse_results`]).
pub fn unreported<'a>(
    listed: &[String],
    mine: &BTreeSet<&'a String>,
    results: &BTreeMap<String, Vec<bool>>,
) -> Vec<(&'a str, usize)> {
    mine.iter()
        .filter_map(|control| {
            let registered = listed.iter().filter(|name| name == control).count();
            let reported = results.get(control.as_str()).map_or(0, Vec::len);
            (reported < registered).then_some((control.as_str(), registered - reported))
        })
        .collect()
}

/// The controls libtest reports in `stdout` as panicking without their expected message (R-212), each with libtest's
/// note: the panic message and the expected substring, on one line.
///
/// libtest appends that note to the end of the failing test's output, so a control's note is the last three lines of
/// its output as [`parse_outputs`] reads it: its section runs only to libtest's own next header, and a `---- x stdout
/// ----` line, or a note, inside the control's output (a child's report it embeds) stays in that control's section
/// (REQ-SYS-069).
pub fn parse_wrong_panics(stdout: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for (name, outputs) in parse_outputs(stdout) {
        for output in outputs {
            let lines: Vec<&str> = output.lines().collect();
            if let [.., note, message, expected] = lines[..] {
                if note == "note: panic did not contain expected string" {
                    found.insert(
                        name.clone(),
                        format!("{} {}", message.trim(), expected.trim()),
                    );
                }
            }
        }
    }
    found
}

/// `found` with each `ControlPasses` whose test has a control in `wrong` (by [`parse_wrong_panics`]) reported as
/// `WrongPanic` with that control's note.
pub fn name_wrong_panics(found: Vec<Finding>, wrong: &BTreeMap<String, String>) -> Vec<Finding> {
    found
        .into_iter()
        .map(|finding| {
            let Finding::ControlPasses(test) = finding else {
                return finding;
            };
            match wrong.iter().find(|(control, _)| {
                control_of(control).is_some_and(|path| names_control(&test, path))
            }) {
                Some((_, note)) => Finding::WrongPanic {
                    test,
                    note: note.clone(),
                },
                None => Finding::ControlPasses(test),
            }
        })
        .collect()
}

/// Each test libtest reports failing in `stdout`, with its own output: the lines under its `---- <name> stdout ----`
/// header, up to the next header or libtest's closing list of failures. A name failing in several targets keeps
/// each output.
///
/// A test's output can itself hold libtest's lines (a control that embeds a child's `cargo test` report), so a
/// boundary is taken only where it is libtest's own, for the target being read: a header names a test that target
/// reported `FAILED` and not yet given a header, and the closing list is a `failures:` line followed by exactly the
/// names that target reported `FAILED`, sorted, then a blank line and `test result:`. A target's `FAILED` names are
/// dropped at its `test result:` or, if it died before printing one, at the next target's `running <n> tests`.
pub fn parse_outputs(stdout: &str) -> BTreeMap<String, Vec<String>> {
    let lines: Vec<&str> = stdout.lines().collect();
    let mut blocks: Vec<(&str, String)> = Vec::new();
    // The tests the current target reported failing, and those of them still without a header.
    let mut failed: Vec<&str> = Vec::new();
    let mut pending: Vec<&str> = Vec::new();
    let mut in_outputs = false;
    let mut open = false;
    for (at, line) in lines.iter().enumerate() {
        if !in_outputs {
            if let Some((name, "FAILED")) = line
                .strip_prefix("test ")
                .and_then(|rest| rest.rsplit_once(" ... "))
            {
                failed.push(name.strip_suffix(" - should panic").unwrap_or(name));
            } else if *line == "failures:" && !failed.is_empty() {
                failed.sort_unstable();
                pending = failed.clone();
                in_outputs = true;
                open = false;
            } else if line.starts_with("test result:") || starts_target(line) {
                // A target that dies mid-run (abort, stack overflow, signal) prints no `test result:`, so its
                // `FAILED` names are dropped when the next target starts too.
                failed.clear();
            }
            continue;
        }
        if let Some(i) = line
            .strip_prefix("---- ")
            .and_then(|rest| rest.strip_suffix(" stdout ----"))
            .and_then(|name| pending.iter().position(|p| *p == name))
        {
            blocks.push((pending.remove(i), String::new()));
            open = true;
        } else if *line == "failures:" && closes(&lines[at + 1..], &failed) {
            in_outputs = false;
            open = false;
            failed.clear();
        } else if let (true, Some((_, output))) = (open, blocks.last_mut()) {
            output.push_str(line);
            output.push('\n');
        }
    }
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, output) in blocks {
        let output = output.trim().to_owned();
        found.entry(name.to_owned()).or_default().push(output);
    }
    found
}

/// Whether `line` is libtest's first line for a target: `running <n> test` or `running <n> tests`.
fn starts_target(line: &str) -> bool {
    line.strip_prefix("running ")
        .and_then(|rest| {
            rest.strip_suffix(" tests")
                .or_else(|| rest.strip_suffix(" test"))
        })
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `rest`, the lines after a `failures:` line, is libtest's closing list for a target whose failing tests are
/// `failed` (sorted): one `    <name>` line for each, then a blank line and the `test result:` line.
fn closes(rest: &[&str], failed: &[&str]) -> bool {
    let n = failed.len();
    rest.len() > n + 1
        && rest[..n]
            .iter()
            .zip(failed)
            .all(|(line, name)| line.strip_prefix("    ") == Some(*name))
        && rest[n].is_empty()
        && rest[n + 1].starts_with("test result:")
}

/// The message of `finding`; for a control that did not make its test fail (`ControlPasses`, `WrongPanic`), followed
/// by the output of each control named for the test that libtest reports failing, by [`parse_outputs`] (R-236,
/// R-244), so the cause is kept.
pub fn describe(finding: &Finding, outputs: &BTreeMap<String, Vec<String>>) -> String {
    let (Finding::ControlPasses(test) | Finding::WrongPanic { test, .. }) = finding else {
        return finding.to_string();
    };
    let mut message = finding.to_string();
    let mut shown = false;
    for (control, runs) in outputs
        .iter()
        .filter(|(c, _)| control_of(c).is_some_and(|path| names_control(test, path)))
    {
        for output in runs {
            message.push_str(&format!("\n--- output of control `{control}`:\n{output}"));
            shown = true;
        }
    }
    if !shown {
        message.push_str("\n--- libtest reported no output for its control");
    }
    message
}

/// Pairs each listed test with the controls registered for it ([`owners`]) and returns the tests with no control,
/// with a control that `results` shows passing, or listed in more targets than their controls are (each listing of a
/// test needs a listing of its own control). Every run of every paired control is judged on its own: one leaky control
/// fails its test, whatever a control of the same path in another target does. A test listed in several targets is
/// reported once. A control of no test is a finding too, fired or not: don't skip it, or a control whose name is
/// mistyped stops firing unseen. `Err` when a paired control has fewer results than it was listed.
pub fn findings(
    listed: &[String],
    results: &BTreeMap<String, Vec<bool>>,
) -> Result<Vec<Finding>, String> {
    let owner = owners(listed);
    // Each control's listings, grouped by its test.
    let mut controls: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    for name in listed {
        if let Some(test) = owner.get(name.as_str()) {
            *controls.entry(test).or_default().entry(name).or_default() += 1;
        }
    }
    // Each test's listings, in the order first listed.
    let mut tests: Vec<(&str, usize)> = Vec::new();
    for name in listed.iter().filter(|name| control_of(name).is_none()) {
        match tests.iter_mut().find(|(test, _)| test == name) {
            Some((_, listings)) => *listings += 1,
            None => tests.push((name, 1)),
        }
    }
    let mut found = Vec::new();
    for (test, listings) in tests {
        let Some(paired) = controls.get(test) else {
            found.push(Finding::NoControl(test.to_owned()));
            continue;
        };
        let registered: usize = paired.values().sum();
        if listings > registered {
            found.push(Finding::Collision {
                test: test.to_owned(),
                listings,
                controls: registered,
            });
        }
        let mut leaks = false;
        for (control, count) in paired {
            let runs = results.get(*control).map_or(&[][..], Vec::as_slice);
            if runs.len() < *count {
                return Err(format!(
                    "the control `{control}` of test `{test}` did not run"
                ));
            }
            leaks |= runs.iter().any(|passed| !passed);
        }
        if leaks {
            found.push(Finding::ControlPasses(test.to_owned()));
        }
    }
    let unowned: BTreeSet<&String> = listed
        .iter()
        .filter(|name| control_of(name).is_some() && !owner.contains_key(name.as_str()))
        .collect();
    for control in unowned {
        let runs = results
            .get(control)
            .ok_or_else(|| format!("the control `{control}` of no test did not run"))?;
        found.push(Finding::NoTest {
            control: control.clone(),
            fired: runs.iter().all(|passed| *passed),
        });
    }
    Ok(found)
}

/// The controls of no test that the command lets by while they fire: `<package> <control>` lines. Remove a line by
/// naming its control for the test it breaks; don't add one.
const OF_NO_TEST: &str = include_str!("controls_of_no_test.txt");

/// `found` in `package` without the controls of no test that `list` holds and that fired, and with each entry of `list`
/// for `package` that is no control of no test.
pub fn less_listed(found: Vec<Finding>, package: &str, list: &str) -> Vec<Finding> {
    let mut listed: BTreeSet<&str> = list
        .lines()
        .filter_map(|line| line.split_once(' '))
        .filter_map(|(name, control)| (name == package).then_some(control))
        .collect();
    let mut kept: Vec<Finding> = found
        .into_iter()
        .filter(|finding| match finding {
            Finding::NoTest { control, fired } => !(listed.remove(control.as_str()) && *fired),
            _ => true,
        })
        .collect();
    kept.extend(listed.into_iter().map(|c| Finding::Unlisted(c.to_owned())));
    kept
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    features: BTreeMap<String, Vec<String>>,
    targets: Vec<Target>,
}

#[derive(Deserialize)]
struct Target {
    doctest: bool,
}

/// What [`run`] does with each crate's controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Runs every control and judges its run.
    Run,
    /// Lists each test with the controls named for it, and fails only on what the listing shows (a test with no
    /// control, a test listed more often than its control, a doctest); runs no control (`--list`).
    List,
}

/// Each listed test with each control registered for it ([`owners`]), once per pair, sorted.
pub fn pairs(listed: &[String]) -> BTreeSet<(&str, &str)> {
    owners(listed)
        .into_iter()
        .map(|(control, test)| (test, control))
        .collect()
}

/// Results in which every listed control made its test fail on each listing, so that [`findings`] reports only what
/// the listing shows (`--list`).
pub fn as_tripped(listed: &[String]) -> BTreeMap<String, Vec<bool>> {
    let mut results: BTreeMap<String, Vec<bool>> = BTreeMap::new();
    for control in listed.iter().filter(|name| control_of(name).is_some()) {
        results.entry(control.clone()).or_default().push(true);
    }
    results
}

/// The controls no `--partition` shard runs: `ci.yml`'s `ci-workspace` job runs them, in a step of their own, under
/// `cargo nextest run --features controls`, as the test each one faults does. A control is `#[should_panic]`, so one
/// that does not make its test fail, or panics without its expected message (R-212), fails that step.
///
/// These are the controls in `xtask/tests/nextest.rs` that list the workspace in its default feature set, which is the
/// build `ci-workspace` has for their tests. A shard builds only `--features controls`, per package, so in `xtask-ci
/// (2)` and `(4)` these three cost a second whole build of the workspace's tests, 48 GB of the 92 GB in
/// `target/debug/deps` (run 41756812074). The unpartitioned run, which the gate and nightly workflows use, runs them
/// with every other control. `xtask/tests/nextest.rs` checks this list against `ci.yml`'s step. Applied per R-369.
pub const IN_CI_WORKSPACE: [&str; 3] = [
    "nextest_ci_steps_list_every_test_cargo_test_listed_without_features::negative_control",
    "nextest_ci_shards_together_list_every_test::negative_control",
    "nextest_ci_steps_list_every_test_under_their_profiles::negative_control",
];

/// The k-th of n slices of the controls, `--partition k/n` (R-360): a control is in the slice its name's
/// [`shard_of`] gives, so the n slices together hold every control exactly once. A shard runs its slice but for
/// [`IN_CI_WORKSPACE`] ([`Partition::runs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partition {
    /// The slice, 1 to `n`.
    pub k: u64,
    /// How many slices.
    pub n: u64,
}

impl Partition {
    /// Every control: the one slice of one.
    pub const ALL: Partition = Partition { k: 1, n: 1 };

    /// `k/n`, with 1 ≤ k ≤ n.
    pub fn parse(text: &str) -> Result<Partition, String> {
        let parsed = text
            .split_once('/')
            .and_then(|(k, n)| Some((k.parse().ok()?, n.parse().ok()?)));
        match parsed {
            Some((k, n)) if (1..=n).contains(&k) => Ok(Partition { k, n }),
            _ => Err(format!(
                "--partition takes k/n, with 1 <= k <= n, not `{text}`"
            )),
        }
    }

    /// Whether the control named `control`, as libtest lists it, is in this slice.
    pub fn holds(&self, control: &str) -> bool {
        shard_of(control, self.n) == self.k
    }

    /// Whether a run of this slice runs the control named `control`: it is in the slice, and either the run is the
    /// unpartitioned one or `ci-workspace` does not run the control ([`IN_CI_WORKSPACE`]).
    pub fn runs(&self, control: &str) -> bool {
        self.holds(control) && (*self == Partition::ALL || !IN_CI_WORKSPACE.contains(&control))
    }
}

impl fmt::Display for Partition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.k, self.n)
    }
}

/// The slice, 1 to `n`, of the control named `control`: 64-bit FNV-1a over the name's bytes, mod `n`, plus one. A
/// fixed function of the name, the same on every run, machine and Rust version (R-360); never by crate.
pub fn shard_of(control: &str, n: u64) -> u64 {
    let hash = control
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    hash % n + 1
}

/// Runs the check in `mode` on every member of the workspace of `manifest`; `Err` if any test fails it.
pub fn run(manifest: &Path, mode: Mode) -> Result<(), String> {
    run_partition(manifest, mode, Partition::ALL)
}

/// [`run`] on the controls in `partition` (R-360). Every shard lists every test, and runs, or in `--list` lists, only
/// its own slice's controls, less those `ci-workspace` runs ([`Partition::runs`]). Each finding is reported by one shard: a control's run by the shard that ran it, and what
/// the listing shows (a test with no control, a test listed more often than its control, a doctest) by shard 1, which also runs `cargo xtask ci`'s
/// other runners.
pub fn run_partition(manifest: &Path, mode: Mode, partition: Partition) -> Result<(), String> {
    run_packages(manifest, mode, partition, None)
}

/// The names of the packages of the workspace of `manifest` that declare [`FEATURE`], in cargo's order.
pub fn packages(manifest: &Path) -> Result<Vec<String>, String> {
    let packages = metadata(manifest)?.packages;
    Ok(packages
        .into_iter()
        .filter(|package| package.features.contains_key(FEATURE))
        .map(|package| package.name)
        .collect())
}

/// The packages of `--package`'s argument, names separated by commas: `Err`, before anything is built, for a name
/// given twice, or that no package declaring [`FEATURE`] has (an empty one among them).
fn select<'a>(packages: &[Package], only: &'a str) -> Result<Vec<&'a str>, String> {
    let mut names: Vec<&str> = Vec::new();
    for name in only.split(',') {
        if names.contains(&name) {
            return Err(format!("controls: --package names `{name}` twice"));
        }
        match packages.iter().find(|package| package.name == name) {
            None => {
                return Err(format!(
                    "controls: --package: no package `{name}` in the workspace"
                ))
            }
            Some(package) if !package.features.contains_key(FEATURE) => {
                return Err(format!(
                    "controls: --package: `{name}` declares no `{FEATURE}` feature"
                ))
            }
            Some(_) => names.push(name),
        }
    }
    Ok(names)
}

/// The workspace of `manifest`, as `cargo metadata` gives it.
fn metadata(manifest: &Path) -> Result<Metadata, String> {
    let output = Command::new(cargo())
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(manifest)
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    let stdout = succeeded("cargo metadata", output)?;
    serde_json::from_str(&stdout).map_err(|e| format!("cannot parse cargo metadata: {e}"))
}

/// [`run_partition`] on the packages `only` names, separated by commas, or on every one (`--package`).
pub fn run_packages(
    manifest: &Path,
    mode: Mode,
    partition: Partition,
    only: Option<&str>,
) -> Result<(), String> {
    let metadata = metadata(manifest)?;
    let only = only
        .map(|only| select(&metadata.packages, only))
        .transpose()?;
    let resolution = Resolution::of(mode, std::env::var_os(IN_RUN).is_some());
    let mut failed = 0;
    for package in &metadata.packages {
        let name = &package.name;
        if only
            .as_ref()
            .is_some_and(|only| !only.contains(&name.as_str()))
        {
            continue;
        }
        if !package.features.contains_key(FEATURE) {
            println!("xtask controls: {name}: skipped: it declares no `{FEATURE}` feature (R-176)");
            continue;
        }
        let listed = parse_list(&succeeded(
            "cargo test -- --list",
            cargo_test(manifest, mode, resolution, name, "--tests", &["--list"])?,
        )?);
        // Doctests are tests of the crate that no `negative_control!` can name (applied per R-204).
        let doctests = if package.targets.iter().any(|target| target.doctest) {
            parse_list(&succeeded(
                "cargo test --doc -- --list",
                cargo_test(manifest, mode, resolution, name, "--doc", &["--list"])?,
            )?)
        } else {
            Vec::new()
        };
        let tests = listed.iter().filter(|t| control_of(t).is_none()).count();
        let mut outputs = BTreeMap::new();
        // This shard's controls, once each, and every other's, which that shard, or `ci-workspace`, runs and judges.
        let (mine, others): (BTreeSet<&String>, BTreeSet<&String>) = listed
            .iter()
            .filter(|t| control_of(t).is_some())
            .partition(|t| partition.runs(t));
        if partition != Partition::ALL {
            println!(
                "xtask controls: {name}: shard {partition}: {} of {} control(s)",
                mine.len(),
                mine.len() + others.len()
            );
        }
        let elsewhere: Vec<String> = listed
            .iter()
            .filter(|t| others.contains(t))
            .cloned()
            .collect();
        let mut found = match mode {
            Mode::Run => {
                let mut results = as_tripped(&elsewhere);
                let stdout = if partition == Partition::ALL {
                    // Runs the tests whose names contain `negative_control`: every control, and none when there are
                    // none.
                    cargo_test_timed(manifest, mode, resolution, name, &[CONTROL_FN])?
                } else if mine.is_empty() {
                    String::new()
                } else {
                    // This shard's controls by exact name; with no name libtest would run every test.
                    let mut harness = vec!["--exact"];
                    harness.extend(mine.iter().map(|c| c.as_str()));
                    cargo_test_timed(manifest, mode, resolution, name, &harness)?
                };
                results.extend(parse_results(&stdout));
                // A run whose result line a child's output split is run again alone, judged by cargo's exit
                // status, which no output can garble: it succeeds exactly when every run of the control passed.
                for (control, missing) in unreported(&listed, &mine, &results) {
                    eprintln!(
                        "xtask controls: {name}: `{control}`: its result line was split by a child's output; \
                         running it again"
                    );
                    let passed = cargo_test(
                        manifest,
                        mode,
                        resolution,
                        name,
                        "--tests",
                        &["--exact", control],
                    )?
                    .status
                    .success();
                    results
                        .entry(control.to_owned())
                        .or_default()
                        .extend(std::iter::repeat_n(passed, missing));
                }
                let found = findings(&listed, &results).map_err(|e| format!("{name}: {e}"))?;
                outputs = parse_outputs(&stdout);
                name_wrong_panics(found, &parse_wrong_panics(&stdout))
            }
            Mode::List => {
                for (test, control) in pairs(&listed) {
                    if partition.runs(control) {
                        println!("xtask controls: {name}: test `{test}`: control `{control}`");
                    }
                }
                findings(&listed, &as_tripped(&listed)).map_err(|e| format!("{name}: {e}"))?
            }
        };
        found = less_listed(found, name, OF_NO_TEST);
        found.extend(doctests.into_iter().map(Finding::Doctest));
        if partition.k != 1 {
            found.retain(|f| {
                matches!(
                    f,
                    Finding::ControlPasses(_)
                        | Finding::WrongPanic { .. }
                        | Finding::NoTest { fired: false, .. }
                )
            });
        }
        for finding in &found {
            eprintln!("xtask controls: {name}: {}", describe(finding, &outputs));
        }
        if found.is_empty() {
            match mode {
                Mode::Run if partition != Partition::ALL => println!(
                    "xtask controls: {name}: shard {partition}'s {} control(s) each failed its test{}",
                    mine.len(),
                    if partition.k == 1 {
                        format!("; {tests} test(s), each with a control")
                    } else {
                        String::new()
                    }
                ),
                Mode::Run => {
                    println!("xtask controls: {name}: {tests} test(s), each failed by its control")
                }
                Mode::List => println!(
                    "xtask controls: {name}: {tests} test(s), each with a control; none run (--list)"
                ),
            }
        }
        failed += found.iter().map(Finding::tests).sum::<usize>();
    }
    if failed == 0 {
        return Ok(());
    }
    Err(format!(
        "{failed} test(s) without a control that makes them fail, or control(s) of no test"
    ))
}

/// The cargo arguments that resolve the build of whichever package is selected with the features of the whole
/// workspace: cargo's `workspace` feature unification, an unstable option of the pinned nightly
/// (`rust-toolchain.toml`, R-169). Without them each package's `cargo test -p <package>` resolves its dependencies'
/// features over its own graph alone, so the workspace's crates (`engine`, `render`, `validation`, `kernel`, `xtask`)
/// are built once per package; on a cold target, as in a CI shard run from an archive, that build made
/// `xtask ci --list` outlast the 600 s timer on its child (R-214, REQ-VAL-156). Applied per R-369.
pub const WORKSPACE_FEATURES: [&str; 3] = [
    "-Zfeature-unification",
    "--config",
    "resolver.feature-unification=\"workspace\"",
];

/// The variable [`Mode::Run`] sets on every `cargo test` it runs, so that every `cargo xtask controls --list` its tests
/// spawn inherits it and resolves as the run does ([`Resolution::of`]).
pub const IN_RUN: &str = "PRIN_XTASK_CONTROLS_RUN";

/// How the builds of the `cargo test`s [`run_partition`] runs resolve their features.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// Each package's dependencies' features over its own graph, cargo's own resolution, as every other cargo run on
    /// the workspace resolves them.
    Package,
    /// The features of the whole workspace ([`WORKSPACE_FEATURES`]): one build of the workspace's crates for every
    /// package.
    Workspace,
}

impl Resolution {
    /// The resolution of `mode`'s builds; `in_run` is whether [`IN_RUN`] is set, that is whether a listing runs inside
    /// a [`Mode::Run`], from one of its tests.
    ///
    /// A listing on its own resolves over the workspace: it builds and runs nothing else, so it shares its build with
    /// nothing, and one build of the workspace's crates is the fast way to it. A run resolves each package as cargo
    /// does, so its builds are the ones its tests' own cargo runs make (`cargo test -p validation --features controls`
    /// in validation's `qa_TASK-M0-24`). A listing inside a run resolves as the run, so it reuses the run's builds: one
    /// resolved apart is a second build of every controls crate's tests, and in `xtask-ci (2)`, which then ran the
    /// control of `qa_m0_24_every_registered_control_makes_its_test_fail` (`cargo xtask controls --list` on the
    /// workspace; the test is retired, R-909), that second build ran the runner out of disk (at 04055100); a run resolved over the workspace did the same
    /// against its tests' per-package builds (at 29111816).
    pub fn of(mode: Mode, in_run: bool) -> Resolution {
        match mode {
            Mode::List if !in_run => Resolution::Workspace,
            Mode::List | Mode::Run => Resolution::Package,
        }
    }
}

/// `cargo test --features controls <targets> --no-fail-fast` on `package`, with `harness` passed to libtest, resolved
/// by `resolution`; in [`Mode::Run`], with [`IN_RUN`] set for the tests it runs.
fn cargo_test(
    manifest: &Path,
    mode: Mode,
    resolution: Resolution,
    package: &str,
    targets: &str,
    harness: &[&str],
) -> Result<Output, String> {
    cargo_test_command(manifest, mode, resolution, package, targets, harness)
        .output()
        .map_err(|e| format!("cannot run cargo test: {e}"))
}

/// libtest's report-time flags: each finished test's line ends `<seconds>s`. They are nightly's, which the workspace
/// pins.
const REPORT_TIME: [&str; 2] = ["-Zunstable-options", "--report-time"];

/// `line` without the ` <1.234s>` libtest's report-time ends a finished test's line with, and that time.
pub fn split_report_time(line: &str) -> (&str, Option<f64>) {
    if !line.starts_with("test ") {
        return (line, None);
    }
    let Some((rest, tail)) = line.rsplit_once(" <") else {
        return (line, None);
    };
    match tail.strip_suffix("s>").and_then(|t| t.parse::<f64>().ok()) {
        Some(seconds) => (rest, Some(seconds)),
        None => (line, None),
    }
}

/// [`cargo_test`] on `--tests` with libtest's per-test times, echoed line by line as each control finishes, so a CI log
/// shows which controls are slow and a stuck one is the last line. Returns libtest's stdout without the times, which
/// [`parse_results`] and [`parse_outputs`] read. Ends with the slowest controls.
fn cargo_test_timed(
    manifest: &Path,
    mode: Mode,
    resolution: Resolution,
    package: &str,
    harness: &[&str],
) -> Result<String, String> {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    let mut args: Vec<&str> = REPORT_TIME.to_vec();
    args.extend_from_slice(harness);
    let mut child = cargo_test_command(manifest, mode, resolution, package, "--tests", &args)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run cargo test: {e}"))?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let mut kept = String::new();
    let mut timed: Vec<(f64, String)> = Vec::new();
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|e| format!("cannot read cargo test: {e}"))?;
        let (bare, seconds) = split_report_time(&line);
        if let Some(seconds) = seconds {
            println!("xtask controls: {package}: {seconds:8.2}s  {}", &bare[5..]);
            if let Some((name, _)) = bare[5..].rsplit_once(" ... ") {
                timed.push((seconds, name.to_owned()));
            }
        }
        kept.push_str(bare);
        kept.push('\n');
    }
    child
        .wait()
        .map_err(|e| format!("cannot run cargo test: {e}"))?;
    timed.sort_by(|a, b| b.0.total_cmp(&a.0));
    let total: f64 = timed.iter().map(|(t, _)| t).sum();
    println!(
        "xtask controls: {package}: {} control(s) took {total:.1}s of test time; slowest:",
        timed.len()
    );
    for (seconds, name) in timed.iter().take(15) {
        println!("xtask controls: {package}: {seconds:8.2}s  {name}");
    }
    Ok(kept)
}

/// The command [`cargo_test`] runs.
fn cargo_test_command(
    manifest: &Path,
    mode: Mode,
    resolution: Resolution,
    package: &str,
    targets: &str,
    harness: &[&str],
) -> Command {
    let mut command = Command::new(cargo());
    command.arg("test");
    if resolution == Resolution::Workspace {
        command.args(WORKSPACE_FEATURES);
    }
    if mode == Mode::Run {
        command.env(IN_RUN, "1");
    }
    command
        .arg("--manifest-path")
        .arg(manifest)
        .args([
            "-p",
            package,
            "--features",
            FEATURE,
            targets,
            "--no-fail-fast",
            "--",
        ])
        .args(harness);
    command
}

/// The stdout of a command that must succeed, or `Err` with its stderr.
fn succeeded(what: &str, output: Output) -> Result<String, String> {
    if !output.status.success() {
        return Err(format!(
            "{what} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The output of the control of `tests::t`: a child's libtest report, with its own list of failures (as a control
    /// embedding a child's `cargo test` report prints), then its panic without its expected message.
    const OUTPUT: &str = "running 1 test\ntest c::negative_control ... FAILED\n\nfailures:\n\n\
                          ---- c::negative_control stdout ----\nchild output\n\nfailures:\n    \
                          c::negative_control\n\ntest result: FAILED. 0 passed; 1 failed\n\n\
                          thread 't::negative_control' panicked at tests/t.rs:6:36:\nsetup failed\n\
                          note: panic did not contain expected string\n      panic message: \"setup failed\"\n \
                          expected substring: \"the check\"";

    /// libtest's report of a run in which the control of `tests::t` printed [`OUTPUT`].
    fn run() -> String {
        format!(
            "running 2 tests\ntest tests::t ... ok\ntest t::negative_control - should panic ... FAILED\n\n\
             failures:\n\n---- t::negative_control stdout ----\n{OUTPUT}\n\nfailures:\n    \
             t::negative_control\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered \
             out; finished in 0.01s\n"
        )
    }

    /// R-236, R-244: each finding of a control that did not make its test fail carries that control's output, all of
    /// it up to libtest's own list of failures, and no longer says it "leaves it passing".
    fn check_output_kept(stdout: &str) {
        let output = format!("--- output of control `t::negative_control`:\n{OUTPUT}");
        let test = "tests::t".to_owned();
        let note = "the note".to_owned();
        for finding in [
            Finding::ControlPasses(test.clone()),
            Finding::WrongPanic { test, note },
        ] {
            let message = describe(&finding, &parse_outputs(stdout));
            assert!(
                message.ends_with(&output),
                "the control's output is not in the message:\n{message}"
            );
            assert!(!message.contains("leaves it passing"), "{message}");
        }
    }

    /// R-360: the slice is a fixed function of the name, so it cannot move between runs, machines or Rust versions:
    /// FNV-1a's published 64-bit values, and the slices `k/n` they give.
    fn check_shard_is_fnv1a(shard: fn(&str, u64) -> u64) {
        // FNV-1a 64 of "" is 0xcbf29ce484222325, of "a" 0xaf63dc4c8601ec8c, of "foobar" 0x85944171f73967e8.
        for (name, hash) in [
            ("", 0xcbf2_9ce4_8422_2325_u64),
            ("a", 0xaf63_dc4c_8601_ec8c),
            ("foobar", 0x8594_4171_f739_67e8),
        ] {
            for n in [1, 2, 3, 4, 7] {
                assert_eq!(
                    shard(name, n),
                    hash % n + 1,
                    "the slice of `{name}` of {n} is not FNV-1a's"
                );
            }
        }
    }

    /// The time libtest's report-time puts on a finished test's line is split off it, and nothing else is.
    fn check_report_time(split: fn(&str) -> (&str, Option<f64>)) {
        assert_eq!(
            split("test a::negative_control - should panic ... ok <12.345s>"),
            (
                "test a::negative_control - should panic ... ok",
                Some(12.345)
            ),
            "the time is not split off"
        );
        assert_eq!(
            split("test a ... FAILED <0.001s>"),
            ("test a ... FAILED", Some(0.001)),
            "the time is not split off"
        );
        for plain in [
            "running 2 tests",
            "panicked at x <1.0s>",
            "test b ... ok",
            "test c <x>",
        ] {
            assert_eq!(split(plain), (plain, None), "`{plain}` was read as timed");
        }
    }

    #[test]
    fn controls_report_time_is_split_off_a_finished_test() {
        check_report_time(split_report_time);
    }

    validation::negative_control!(
        controls_report_time_is_split_off_a_finished_test,
        "a split that leaves the time on the line, which parse_results would read as an outcome other than ok",
        expected = "the time is not split off",
        check_report_time(|line| (line, None))
    );

    #[test]
    fn controls_partition_is_fnv1a_of_the_name() {
        check_shard_is_fnv1a(shard_of);
    }

    validation::negative_control!(
        controls_partition_is_fnv1a_of_the_name,
        "a slice by the name's length, not its hash",
        expected = "is not FNV-1a's",
        check_shard_is_fnv1a(|name, n| name.len() as u64 % n + 1)
    );

    /// `--partition`'s argument: `k/n` with 1 ≤ k ≤ n, and nothing else.
    fn check_partition_parse(parse: fn(&str) -> Result<Partition, String>) {
        assert_eq!(parse("2/4"), Ok(Partition { k: 2, n: 4 }));
        for bad in ["0/4", "5/4", "1/0", "4", "a/4", "1/4/2", ""] {
            assert!(parse(bad).is_err(), "--partition accepted `{bad}`");
        }
    }

    #[test]
    fn controls_partition_parses_k_of_n() {
        check_partition_parse(Partition::parse);
    }

    validation::negative_control!(
        controls_partition_parses_k_of_n,
        "a parse that takes any two numbers, a slice 0 among them",
        expected = "--partition accepted `0/4`",
        check_partition_parse(|text| {
            let (k, n) = text.split_once('/').ok_or("no slash")?;
            let k = k.parse().map_err(|_| "k")?;
            let n = n.parse().map_err(|_| "n")?;
            if n == 0 {
                return Err("n".to_owned());
            }
            Ok(Partition { k, n })
        })
    );

    /// The arguments of `command`, as text.
    fn args_of(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    /// The `cargo test` of a [`Mode::List`] on its own resolves its features over the whole workspace, so the packages'
    /// builds share one build of their dependencies: the arguments carry [`WORKSPACE_FEATURES`] as cargo's own, before
    /// the `--` that starts libtest's.
    fn check_workspace_features(args: &[String]) {
        let cargo_args = &args[..args.iter().position(|a| a == "--").unwrap_or(args.len())];
        assert!(
            cargo_args
                .windows(WORKSPACE_FEATURES.len())
                .any(|w| w == WORKSPACE_FEATURES),
            "cargo test resolves each package's features over its own graph: {args:?}"
        );
    }

    /// The `cargo test` of [`Mode::Run`] resolves each package's features as the rest of the shard's builds do: none of
    /// [`WORKSPACE_FEATURES`] is among its arguments, so it builds no second, differently featured workspace.
    fn check_own_features(args: &[String]) {
        assert!(
            !args.iter().any(|a| WORKSPACE_FEATURES.contains(&a.as_str())),
            "the run's cargo test resolves features over the workspace, a second build beside the shard's: {args:?}"
        );
    }

    /// The command of `mode` on a package `p`'s tests, with `harness`, run on its own, outside any run.
    fn command_args(mode: Mode, harness: &[&str]) -> Vec<String> {
        args_of(&command_of(mode, Resolution::of(mode, false), harness))
    }

    /// The command of `mode` resolved by `resolution` on a package `p`'s tests, with `harness`.
    fn command_of(mode: Mode, resolution: Resolution, harness: &[&str]) -> Command {
        cargo_test_command(
            Path::new("Cargo.toml"),
            mode,
            resolution,
            "p",
            "--tests",
            harness,
        )
    }

    #[test]
    fn controls_list_unifies_features_over_the_workspace() {
        check_workspace_features(&command_args(Mode::List, &["--list"]));
    }

    validation::negative_control!(
        controls_list_unifies_features_over_the_workspace,
        "the same command with the workspace arguments passed to libtest, after `--`, where cargo never reads them",
        expected = "cargo test resolves each package's features over its own graph",
        {
            let mut args: Vec<String> = command_args(Mode::List, &["--list"])
                .into_iter()
                .filter(|a| !WORKSPACE_FEATURES.contains(&a.as_str()))
                .collect();
            args.extend(WORKSPACE_FEATURES.map(str::to_owned));
            check_workspace_features(&args)
        }
    );

    #[test]
    fn controls_run_resolves_each_package_s_own_features() {
        check_own_features(&command_args(Mode::Run, &["--list"]));
        check_own_features(&command_args(Mode::Run, &[CONTROL_FN]));
    }

    validation::negative_control!(
        controls_run_resolves_each_package_s_own_features,
        "the run's command with the list's workspace arguments, as at 29111816",
        expected = "the run's cargo test resolves features over the workspace",
        {
            let mut args = command_args(Mode::Run, &[CONTROL_FN]);
            args.splice(1..1, WORKSPACE_FEATURES.map(str::to_owned));
            check_own_features(&args)
        }
    );

    /// Whether the environment `command` sets holds [`IN_RUN`].
    fn sets_in_run(command: &Command) -> bool {
        command
            .get_envs()
            .any(|(key, value)| key == IN_RUN && value.is_some())
    }

    /// A listing spawned by a test of the run `run` (a control running `cargo xtask controls --list`), whose
    /// environment holds every variable the run's command sets, resolves as the run: its cargo arguments, up to
    /// libtest's `--`, are the run's, so it builds nothing the run has not.
    fn check_listing_in_run_resolves_as_run(run: &Command, listing: fn(bool) -> Resolution) {
        let cargo_args = |args: Vec<String>| -> Vec<String> {
            args.into_iter().take_while(|a| a != "--").collect()
        };
        let resolution = listing(sets_in_run(run));
        let listed = cargo_args(args_of(&command_of(Mode::List, resolution, &["--list"])));
        let ran = cargo_args(args_of(run));
        assert!(
            listed == ran,
            "a listing inside the run resolves apart from it, a second build of the workspace beside the run's: \
             {listed:?} against {ran:?}"
        );
    }

    #[test]
    fn controls_listing_in_a_run_resolves_as_the_run() {
        for harness in [&[CONTROL_FN][..], &["--exact", "t::negative_control"]] {
            let run = command_of(Mode::Run, Resolution::of(Mode::Run, false), harness);
            check_listing_in_run_resolves_as_run(&run, |in_run| Resolution::of(Mode::List, in_run));
        }
    }

    validation::negative_control!(
        controls_listing_in_a_run_resolves_as_the_run,
        "a listing that resolves over the workspace wherever it runs, as at 04055100",
        expected = "a listing inside the run resolves apart from it",
        check_listing_in_run_resolves_as_run(
            &command_of(Mode::Run, Resolution::Package, &[CONTROL_FN]),
            |_| Resolution::Workspace
        )
    );

    #[test]
    fn controls_finding_keeps_the_control_output() {
        check_output_kept(&run());
    }

    validation::negative_control!(
        controls_finding_keeps_the_control_output,
        "the same run with the control's header renamed, so no output is the control's",
        expected = "the control's output is not in the message",
        check_output_kept(&run().replace("---- t::", "---- u::"))
    );

    /// libtest's report of a run in which a test's child process wrote to the shared stdout between the pieces of
    /// two result lines: after the name (`a`), and after the outcome (`b`). `c` is whole.
    const SPLIT: &str =
        "running 3 tests\ntest a::negative_control - should panic ... gate x: threshold 1\n\
                         ok\ntest b::negative_control - should panic ... okgate y: threshold 2\n\n\
                         test c::negative_control - should panic ... ok\n";

    type Missing = fn(&[String], &BTreeSet<&String>, &BTreeMap<String, Vec<bool>>) -> Vec<String>;

    /// A result line split by a child's output is not read as an outcome, and the run it leaves without one is
    /// reported for a rerun, so a control that fired is never read as one that left its test passing.
    fn check_split_result(parse: fn(&str) -> BTreeMap<String, Vec<bool>>, missing: Missing) {
        let results = parse(SPLIT);
        assert_eq!(
            results.get("c::negative_control"),
            Some(&vec![true]),
            "a whole line was not read"
        );
        for split in ["a::negative_control", "b::negative_control"] {
            assert_eq!(
                results.get(split),
                None,
                "a split result line of `{split}` was read as an outcome"
            );
        }
        let listed: Vec<String> = ["a", "b", "c"]
            .iter()
            .map(|t| format!("{t}::negative_control"))
            .collect();
        let mine: BTreeSet<&String> = listed.iter().collect();
        assert_eq!(
            missing(&listed, &mine, &results),
            ["a::negative_control", "b::negative_control"],
            "the controls without a result are not the split ones"
        );
    }

    #[test]
    fn controls_split_result_line_is_rerun_not_read_as_a_leak() {
        check_split_result(parse_results, |l, m, r| {
            let rerun = unreported(l, m, r);
            rerun.into_iter().map(|(c, _)| c.to_owned()).collect()
        });
    }

    validation::negative_control!(
        controls_split_result_line_is_rerun_not_read_as_a_leak,
        "a parser that reads any outcome other than ok as a failure, as a child's text in a result line is",
        expected = "a split result line of",
        check_split_result(
            |stdout| {
                let mut results: BTreeMap<String, Vec<bool>> = BTreeMap::new();
                for line in stdout.lines() {
                    if let Some((name, outcome)) = line
                        .strip_prefix("test ")
                        .and_then(|rest| rest.rsplit_once(" ... "))
                    {
                        let name = name.strip_suffix(" - should panic").unwrap_or(name);
                        results
                            .entry(name.to_owned())
                            .or_default()
                            .push(outcome == "ok");
                    }
                }
                results
            },
            |_, _, _| Vec::new()
        )
    );
}
