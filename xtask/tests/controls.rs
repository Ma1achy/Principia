//! `cargo xtask controls` over the fixture crates in `tests/fixtures/controls/` (REQ-VAL-147): a test with a
//! discriminating control passes; a test with no control, and one whose control leaves it passing, fail naming the
//! test; a crate without the `controls` feature is skipped (R-176); a unit test in `src/` pairs by name with the
//! control in the crate's `tests/` (R-199, R-201). A test's registered control replaces the inline one it duplicated
//! (REQ-VAL-152, REQ-VAL-158; R-215). `--list` pairs and checks the listing without running a control (R-226).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{PoisonError, RwLock};
use validation::paths::escaped;
use validation::spawn::Spawn;

#[path = "../../crates/validation/tests/support/own_target.rs"]
mod own_target;
use own_target::{fixture_files, Lease, FIXTURES};

use xtask::controls::{
    control_of, findings, less_listed, name_wrong_panics, pairs, parse_list, parse_results,
    parse_wrong_panics, Finding,
};

/// The outcome of one `cargo xtask controls` run.
struct Verdict {
    ok: bool,
    stdout: String,
    stderr: String,
}

/// Held to write by `controls_on_this_workspace_skips_gui`, whose `xtask controls` runs cargo into the workspace's
/// target directory, and so replaces the `xtask` there (`CARGO_BIN_EXE_xtask`) each time; held to read by each run of
/// that `xtask` beside it, so none spawns it while it is being replaced (REQ-VAL-164). Under nextest each test is a
/// process of its own, and `.config/nextest.toml` runs that test alone instead (R-231).
static WORKSPACE_TARGET: RwLock<()> = RwLock::new(());

/// Runs `xtask controls` on a copy of the fixture `name`; see [`run_fixture_with`].
fn run_fixture(name: &str, remove: Option<&str>) -> Verdict {
    run_fixture_with(name, remove, &[])
}

/// Runs `xtask controls <args>` on a copy of the fixture `name`, outside this workspace, with the workspace's lockfile
/// and the `validation` path made absolute, building in the `controls` fixture type's directory, which it holds while it
/// runs (REQ-VAL-164, R-270). `remove` names a file left out of the copy. The copy is one per fixture and `remove`,
/// kept across runs (R-231).
fn run_fixture_with(name: &str, remove: Option<&str>, args: &[&str]) -> Verdict {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = xtask.parent().unwrap();
    let mut files: Vec<(PathBuf, Vec<u8>)> =
        fixture_files(&xtask.join("tests/fixtures/controls").join(name))
            .into_iter()
            .filter(|(path, _)| remove.is_none_or(|file| path != Path::new(file)))
            .collect();
    for (path, bytes) in &mut files {
        if path == Path::new("Cargo.toml") {
            *bytes = String::from_utf8_lossy(bytes)
                .replace(
                    "../../../../../crates/validation",
                    &escaped(&root.join("crates/validation")),
                )
                .into_bytes();
        }
    }
    files.push((
        PathBuf::from("Cargo.lock"),
        std::fs::read(root.join("Cargo.lock")).unwrap(),
    ));
    let removed = remove.map_or(String::new(), |file| {
        format!("-{}", file.replace(['/', '.'], "_"))
    });
    let spawning = WORKSPACE_TARGET
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    // Taken after the read lock, so no copy holds a directory while it waits for the workspace's run.
    let copy = format!("{name}{removed}");
    let target = Lease::take(FIXTURES, Some("controls"));
    let manifest = target.copy(&copy, &files).join("Cargo.toml");
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("controls")
        .args(args)
        .arg("--manifest-path")
        .arg(&manifest)
        .env("CARGO_TARGET_DIR", target.dir())
        .timed_output()
        .expect("run xtask");
    drop(spawning);
    Verdict {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Asserts that `text` contains `needle`.
fn has(text: &str, needle: &str) {
    assert!(text.contains(needle), "{needle:?} not in:\n{text}");
}

/// Asserts that `text` does not contain `needle`.
fn lacks(text: &str, needle: &str) {
    assert!(!text.contains(needle), "{needle:?} in:\n{text}");
}

#[test]
fn controls_discriminating_fixture_passes() {
    let v = run_fixture("discriminating", None);
    assert!(
        v.ok,
        "a discriminated test fails the command:\n{}",
        v.stderr
    );
    has(
        &v.stdout,
        "controls_discriminating: 1 test(s), each failed by its control",
    );
}

#[test]
fn controls_test_without_control_fails_naming_it() {
    let v = run_fixture("uncontrolled", None);
    assert!(!v.ok, "a test with no control passed the command");
    has(
        &v.stderr,
        "controls_uncontrolled: test `lacks_control` has no control",
    );
    has(
        &v.stderr,
        "xtask: 1 test(s) without a control that makes them fail",
    );
    // Control: the test beside it has a control named for it, and is not reported: the pairing is by name.
    lacks(&v.stderr, "`has_control`");
}

#[test]
fn controls_control_leaving_test_passing_fails_naming_it() {
    let v = run_fixture("leaky", None);
    assert!(
        !v.ok,
        "a control that leaves its test passing passed the command"
    );
    has(
        &v.stderr,
        "controls_leaky: test `round_trips`: its control did not make it fail",
    );
}

#[test]
fn controls_crate_without_feature_is_skipped() {
    let v = run_fixture("featureless", None);
    assert!(
        v.ok,
        "a crate without the feature failed the command:\n{}",
        v.stderr
    );
    has(
        &v.stdout,
        "controls_featureless: skipped: it declares no `controls` feature",
    );
}

/// A unit test in `src/` pairs with the root-level control of the same name in `tests/`, which no test owns by path.
#[test]
fn controls_unit_test_pairs_with_control_in_tests_dir() {
    let v = run_fixture("cross_target", None);
    assert!(
        v.ok,
        "the cross-target pair failed the command:\n{}",
        v.stderr
    );
    has(
        &v.stdout,
        "controls_cross_target: 1 test(s), each failed by its control",
    );
    lacks(&v.stderr, "has no control");
}

#[test]
fn controls_unit_test_without_its_control_fails_naming_it() {
    let v = run_fixture("cross_target", Some("tests/controls.rs"));
    assert!(!v.ok, "the unit test passed with its control removed");
    has(
        &v.stderr,
        "controls_cross_target: test `tests::triples` has no control",
    );
}

/// Through `--list`, which runs no control: the controls of this workspace run in `cargo xtask ci` (R-226).
#[test]
fn controls_on_this_workspace_skips_gui() {
    let replacing = WORKSPACE_TARGET
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["controls", "--list"])
        .timed_output()
        .expect("run xtask");
    drop(replacing);
    let stdout = String::from_utf8_lossy(&output.stdout);
    // gui has no route to validation (R-187), so it never declares the feature.
    has(&stdout, "xtask controls: gui: skipped");
    // Control: validation declares the feature, and is not reported skipped.
    lacks(&stdout, "validation: skipped");
}

/// `v`, a `--list` run on the leaky fixture, passes and pairs `round_trips` with its control: the leak shows only when
/// the control runs.
fn check_listed_and_not_run(v: &Verdict) {
    assert!(
        v.ok,
        "the leaky fixture failed, so its control was run:\n{}",
        v.stderr
    );
    has(
        &v.stdout,
        "controls_leaky: test `round_trips`: control `round_trips::negative_control`",
    );
}

/// R-226: `--list` pairs each test with its controls, and runs none.
#[test]
fn controls_list_pairs_each_test_and_runs_no_control() {
    check_listed_and_not_run(&run_fixture_with("leaky", None, &["--list"]));
}

/// `--list` still fails on what the listing shows: a test with no control.
#[test]
fn controls_list_fails_naming_a_test_without_control() {
    let v = run_fixture_with("uncontrolled", None, &["--list"]);
    assert!(!v.ok, "--list passed a test with no control");
    has(
        &v.stderr,
        "controls_uncontrolled: test `lacks_control` has no control",
    );
}

/// `xtask <command>` with a `CARGO` that does not exist, so the first cargo run it starts fails, and no control runs.
fn without_cargo(command: &str) -> Verdict {
    let spawning = WORKSPACE_TARGET
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg(command)
        .env("CARGO", validation::kept_path!("no-such-cargo"))
        .timed_output()
        .expect("run xtask");
    drop(spawning);
    Verdict {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// `v`, the run of `xtask <command>` by `without_cargo`, failed at the check's first cargo run.
fn check_reached_cargo(command: &str, v: &Verdict) {
    assert!(!v.ok, "xtask {command} passed with no cargo to run");
    has(
        &format!("{}{}", v.stdout, v.stderr),
        "cannot run cargo metadata",
    );
}

/// Bare `xtask controls`, and the `controls` runner of `xtask ci`, run the check on this workspace: with no cargo to
/// run, each fails at `cargo metadata`, not at its arguments or with a pass. Their passing runs are `cargo xtask ci`,
/// in CI (R-198, R-226).
#[test]
fn controls_runs_on_this_workspace_bare_and_in_ci() {
    for command in ["controls", "ci"] {
        check_reached_cargo(command, &without_cargo(command));
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn controls_control_of_reads_the_module_path() {
    assert_eq!(
        control_of("a::doubles::negative_control"),
        Some("a::doubles")
    );
    assert_eq!(control_of("doubles::negative_control"), Some("doubles"));
    assert_eq!(control_of("negative_control"), None);
    assert_eq!(control_of("doubles::xnegative_control"), None);
}

#[test]
fn controls_parse_list_and_results() {
    let list = "doubles: test\ndoubles::negative_control: test\n\n2 tests, 0 benchmarks\nbench_it: benchmark\n";
    assert_eq!(
        parse_list(list),
        names(&["doubles", "doubles::negative_control"])
    );
    let run = "running 2 tests\ntest a::negative_control - should panic ... ok\n\
               test b::negative_control - should panic ... FAILED\ntest c ... ok\n\ntest result: FAILED.";
    let results = parse_results(run);
    let expected: BTreeMap<String, Vec<bool>> = [
        ("a::negative_control".to_owned(), vec![true]),
        ("b::negative_control".to_owned(), vec![false]),
        ("c".to_owned(), vec![true]),
    ]
    .into();
    assert_eq!(results, expected);
    // Control: a FAILED line reads as failed, so `true` above is read from the outcome.
    assert_eq!(
        parse_results("test d ... FAILED").get("d"),
        Some(&vec![false])
    );
}

#[test]
fn controls_findings_pair_by_name() {
    let listed = names(&[
        "tests::doubles",
        "halves",
        "leaks",
        "other::negative_control",
        "tests::doubles::negative_control",
        "leaks::negative_control",
    ]);
    let results: BTreeMap<String, Vec<bool>> = [
        ("tests::doubles::negative_control".to_owned(), vec![true]),
        ("leaks::negative_control".to_owned(), vec![false]),
        ("other::negative_control".to_owned(), vec![true]),
    ]
    .into();
    assert_eq!(
        findings(&listed, &results),
        Ok(vec![
            Finding::NoControl("halves".to_owned()),
            Finding::ControlPasses("leaks".to_owned()),
            stray("other::negative_control", true),
        ])
    );
    // Control: a paired control with no result is an error, not a pass.
    let err = findings(&listed, &BTreeMap::new()).unwrap_err();
    has(
        &err,
        "`tests::doubles::negative_control` of test `tests::doubles` did not run",
    );
}

/// Two test targets each register a control named `doubles`, so libtest reports the same control name once per
/// target. Every run is judged on its own: a leaky one fails `doubles` whichever target reports last, and the test
/// listed in both targets is reported once.
#[test]
fn controls_same_name_in_two_targets_judged_each() {
    let listed = names(&[
        "doubles",
        "doubles::negative_control",
        "doubles",
        "doubles::negative_control",
    ]);
    for run in [
        "test doubles::negative_control - should panic ... FAILED\n\
         test doubles::negative_control - should panic ... ok\n",
        "test doubles::negative_control - should panic ... ok\n\
         test doubles::negative_control - should panic ... FAILED\n",
    ] {
        let results = parse_results(run);
        assert_eq!(
            results.get("doubles::negative_control").map(Vec::len),
            Some(2)
        );
        assert_eq!(
            findings(&listed, &results),
            Ok(vec![Finding::ControlPasses("doubles".to_owned())]),
            "a leaky control of `doubles` was masked by a sound one of the same name:\n{run}"
        );
    }
    // Control: with both runs discriminating, `doubles` has no finding, so the one above comes from the leak.
    let sound = parse_results(
        "test doubles::negative_control - should panic ... ok\n\
         test doubles::negative_control - should panic ... ok\n",
    );
    assert_eq!(findings(&listed, &sound), Ok(vec![]));
    // Control: a control listed in two targets but run in one is an error, not a pass.
    let once = parse_results("test doubles::negative_control - should panic ... ok\n");
    let err = findings(&listed, &once).unwrap_err();
    has(
        &err,
        "`doubles::negative_control` of test `doubles` did not run",
    );
}

/// Applied per R-204: within a controls crate a control covers exactly one test. `doubles` in `tests/a.rs` has a
/// control; `doubles` in `tests/b.rs` has none, and `a.rs`'s control does not stand for it.
#[test]
fn controls_same_named_tests_need_a_control_each() {
    let v = run_fixture("collision", None);
    assert!(!v.ok, "two tests `doubles` passed with one control");
    has(
        &v.stderr,
        "controls_collision: test `doubles` is listed 2 time(s), but its control is listed 1 time(s)",
    );
    has(
        &v.stderr,
        "xtask: 1 test(s) without a control that makes them fail",
    );
}

/// A unit test listed once per target needs a control listed once per target: with one listing of
/// `tests::round_trips::negative_control` for two listings of `tests::round_trips`, one is left without.
#[test]
fn controls_findings_test_listed_more_often_than_its_control_collides() {
    let listed = names(&[
        "tests::round_trips",
        "tests::round_trips",
        "tests::round_trips::negative_control",
    ]);
    let results: BTreeMap<String, Vec<bool>> = [(
        "tests::round_trips::negative_control".to_owned(),
        vec![true],
    )]
    .into();
    let found = findings(&listed, &results).unwrap();
    assert_eq!(
        found,
        vec![Finding::Collision {
            test: "tests::round_trips".to_owned(),
            listings: 2,
            controls: 1,
        }]
    );
    assert_eq!(found[0].tests(), 1);
    // Control: three listings with one control leave two without their own, and are counted as two.
    let three = Finding::Collision {
        test: "tests::round_trips".to_owned(),
        listings: 3,
        controls: 1,
    };
    assert_eq!(three.tests(), 2, "control: a collision counted as one test");
    // Control: a second control listing, from another target, gives each listing its own, and nothing is found.
    let mut both = listed.clone();
    both.push("tests::round_trips::negative_control".to_owned());
    let twice: BTreeMap<String, Vec<bool>> = [(
        "tests::round_trips::negative_control".to_owned(),
        vec![true, true],
    )]
    .into();
    assert_eq!(findings(&both, &twice), Ok(vec![]));
}

/// Tests of one name in two modules are two tests, each with the control in its own module: a control of `a::t`
/// does not stand for `b::t`, whether `b::t` has none or a leaky one, and a leaky control of `b::t` does not fail
/// `a::t`.
#[test]
fn controls_findings_pair_by_full_path_not_last_segment() {
    let listed = names(&[
        "a::t",
        "b::t",
        "a::t::negative_control",
        "c::t",
        "c::t::negative_control",
        "d::t",
    ]);
    let results: BTreeMap<String, Vec<bool>> = [
        ("a::t::negative_control".to_owned(), vec![true]),
        ("c::t::negative_control".to_owned(), vec![false]),
    ]
    .into();
    assert_eq!(
        findings(&listed, &results),
        Ok(vec![
            Finding::NoControl("b::t".to_owned()),
            Finding::ControlPasses("c::t".to_owned()),
            Finding::NoControl("d::t".to_owned()),
        ]),
        "a control of `a::t` stood for a test of the same last segment"
    );
    assert_eq!(
        pairs_of(&listed),
        vec![
            ("a::t", "a::t::negative_control"),
            ("c::t", "c::t::negative_control"),
        ]
    );
}

/// A control that no test owns pairs with a unit test of its name only when that test is the one candidate:
/// with two, it is neither's.
#[test]
fn controls_findings_root_control_pairs_with_one_candidate_only() {
    let one = names(&["a::tests::t", "t::negative_control"]);
    let results: BTreeMap<String, Vec<bool>> =
        [("t::negative_control".to_owned(), vec![true])].into();
    assert_eq!(findings(&one, &results), Ok(vec![]));
    let two = names(&["a::tests::t", "b::tests::t", "t::negative_control"]);
    assert_eq!(
        findings(&two, &results),
        Ok(vec![
            Finding::NoControl("a::tests::t".to_owned()),
            Finding::NoControl("b::tests::t".to_owned()),
            stray("t::negative_control", true),
        ]),
        "a root control stood for two tests of its name"
    );
    // Control: a root control of a name that a test owns by path is that test's, not a second test's.
    let owned = names(&["t", "a::tests::t", "t::negative_control"]);
    assert_eq!(
        findings(&owned, &results),
        Ok(vec![Finding::NoControl("a::tests::t".to_owned())]),
        "control: a root control was shared with a test it does not own"
    );
}

/// A control in a module nested in its test's own module pairs with that test; but where a test sits at the nested
/// path too, the control belongs to that deeper test and not to the shallower one of the same name.
#[test]
fn controls_findings_nested_control_pairs_with_the_deepest_test() {
    let nested = names(&["a::t", "a::sub::t::negative_control"]);
    let results: BTreeMap<String, Vec<bool>> =
        [("a::sub::t::negative_control".to_owned(), vec![true])].into();
    assert_eq!(findings(&nested, &results), Ok(vec![]));
    assert_eq!(
        pairs_of(&nested),
        vec![("a::t", "a::sub::t::negative_control")]
    );
    let both = names(&["a::t", "a::sub::t", "a::sub::t::negative_control"]);
    assert_eq!(
        findings(&both, &results),
        Ok(vec![Finding::NoControl("a::t".to_owned())]),
        "a control of `a::sub::t` stood for the shallower `a::t`"
    );
    // Control: a control in a sibling module that two tests of its name could claim is neither's.
    let sibling = names(&["a::t", "c::t", "b::sub::t::negative_control"]);
    assert_eq!(
        findings(
            &sibling,
            &[("b::sub::t::negative_control".to_owned(), vec![true])].into()
        ),
        Ok(vec![
            Finding::NoControl("a::t".to_owned()),
            Finding::NoControl("c::t".to_owned()),
            stray("b::sub::t::negative_control", true),
        ]),
        "control: a control in a sibling module paired"
    );
}

/// The finding of a control of no test.
fn stray(control: &str, fired: bool) -> Finding {
    Finding::NoTest {
        control: control.to_owned(),
        fired,
    }
}

/// `judge` on a test `t` with its own control and with `t_twin`, a control named for no test: the finding names the
/// second and says whether it fired. The same control in a module below `t`'s is `t`'s.
fn check_control_of_no_test(
    judge: impl Fn(&[String], &BTreeMap<String, Vec<bool>>) -> Result<Vec<Finding>, String>,
) {
    let own = "a::t::negative_control";
    let results = |other: &str, fires: bool| -> BTreeMap<String, Vec<bool>> {
        [
            (own.to_owned(), vec![true]),
            (other.to_owned(), vec![fires]),
        ]
        .into()
    };
    let twin = "a::t_twin::negative_control";
    let listed = names(&["a::t", own, twin]);
    for fires in [true, false] {
        assert_eq!(
            judge(&listed, &results(twin, fires)),
            Ok(vec![stray(twin, fires)]),
            "a control of no test is not reported"
        );
    }
    let only_own = [(own.to_owned(), vec![true])].into();
    assert!(
        judge(&listed, &only_own).is_err(),
        "a control of no test that did not run is let by"
    );
    let below = "a::twin::t::negative_control";
    let listed = names(&["a::t", own, below]);
    assert_eq!(judge(&listed, &results(below, true)), Ok(vec![]));
    assert_eq!(
        judge(&listed, &results(below, false)),
        Ok(vec![Finding::ControlPasses("a::t".to_owned())])
    );
}

/// A control whose name is no test's is a finding: skipped, one that never fires would go unseen.
#[test]
fn controls_findings_control_of_no_test_is_reported() {
    check_control_of_no_test(findings);
    let finding = stray("a::t_twin::negative_control", false);
    has(
        &finding.to_string(),
        "`a::t_twin::negative_control` belongs to no test, and did not fire",
    );
    assert_eq!(finding.tests(), 1, "the finding does not fail the command");
}

validation::negative_control!(
    controls_findings_control_of_no_test_is_reported,
    "a judgement that skips the controls of no test",
    expected = "a control of no test is not reported",
    check_control_of_no_test(|listed, results| {
        let mut found = findings(listed, results)?;
        found.retain(|f| !matches!(f, Finding::NoTest { .. }));
        Ok(found)
    })
);

/// `less` lets by a listed control of no test only while it fires, only in its own package, and reports an entry that
/// is no control of no test.
fn check_less_listed(less: fn(Vec<Finding>, &str, &str) -> Vec<Finding>) {
    let list = "p a::negative_control\nq b::negative_control\n";
    let (a, b) = ("a::negative_control", "b::negative_control");
    assert_eq!(less(vec![stray(a, true)], "p", list), vec![]);
    assert_eq!(
        less(vec![stray(a, false)], "p", list),
        vec![stray(a, false)],
        "a listed control that does not fire is let by"
    );
    assert_eq!(
        less(vec![stray(a, true), stray(b, true)], "p", list),
        vec![stray(b, true)],
        "another package's entry lets a control by"
    );
    assert_eq!(
        less(vec![], "p", list),
        vec![Finding::Unlisted(a.to_owned())],
        "an entry that is no control of no test is let by"
    );
}

#[test]
fn controls_listed_control_of_no_test_must_fire() {
    check_less_listed(less_listed);
}

validation::negative_control!(
    controls_listed_control_of_no_test_must_fire,
    "a list that lets its controls by whether they fire or not",
    expected = "a listed control that does not fire is let by",
    check_less_listed(|found, package, list| {
        let mut kept = less_listed(found, package, list);
        kept.retain(|f| !matches!(f, Finding::NoTest { fired: false, .. }));
        kept
    })
);

fn pairs_of(listed: &[String]) -> Vec<(&str, &str)> {
    pairs(listed).into_iter().collect()
}

/// Applied per R-204: a doctest in a controls crate counts as a test without a control. The `doctest` fixture is
/// the `discriminating` one with a doctest added.
#[test]
fn controls_doctest_fails_naming_it() {
    let v = run_fixture("doctest", None);
    assert!(!v.ok, "a doctest passed the command with no control");
    has(
        &v.stderr,
        "controls_doctest: doctest `src/lib.rs - double (line 6)` has no control",
    );
    has(
        &v.stderr,
        "xtask: 1 test(s) without a control that makes them fail",
    );
}

/// R-212: a control that panics in its own setup, before its test's check, does not count as failing the test; the
/// command names the test with libtest's note. The control beside it, which trips the check, is not reported.
#[test]
fn controls_control_panicking_without_its_message_fails_naming_it() {
    let v = run_fixture("wrong_message", None);
    assert!(
        !v.ok,
        "a control that panicked in its setup passed the command"
    );
    has(
        &v.stderr,
        "controls_wrong_message: test `doubles_again`: its control did not make it fail (philosophy §4.4): it \
         panicked without its expected message (R-212)",
    );
    has(&v.stderr, "the fixture's setup failed");
    lacks(&v.stderr, "test `doubles`:");
}

/// libtest's note for a control that panicked without its expected message, which it appends to the control's output.
const B_NOTE: &str = "note: panic did not contain expected string
      panic message: \"setup failed\"
 expected substring: \"the check\"";

/// `b`'s panic, as its output shows it before libtest's note.
const B_PANIC: &str = "thread 'b::negative_control' (7) panicked at tests/b.rs:6:36:
setup failed";

/// A child's libtest report, as a control that embeds a child's `cargo test` prints it: a header for the child's
/// test `x`, and the child's own list of failures.
const CHILD_REPORT: &str = "running 1 test
test x ... FAILED

failures:

---- x stdout ----
child output

failures:
    x

test result: FAILED. 0 passed; 1 failed
";

/// libtest's report of two failed controls: `a` did not panic, `b` printed `b_output` (its panic and libtest's note).
fn wrong_panic_run(b_output: &str) -> String {
    format!(
        "running 2 tests
test a::negative_control - should panic ... FAILED
test b::negative_control - should panic ... FAILED

failures:

---- a::negative_control stdout ----
note: test did not panic as expected at tests/a.rs:3:60
---- b::negative_control stdout ----
{b_output}

failures:
    a::negative_control
    b::negative_control

test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
"
    )
}

/// The run in which `b` printed only its panic and its note.
fn plain_wrong_panic_run() -> String {
    wrong_panic_run(&format!("\n{B_PANIC}\n{B_NOTE}"))
}

/// `stdout`'s one wrong panic is `b`'s, and it turns `b`'s `ControlPasses` into `WrongPanic`, leaving `a`'s alone.
fn check_wrong_panics(stdout: &str) {
    let wrong = parse_wrong_panics(stdout);
    let note = "panic message: \"setup failed\" expected substring: \"the check\"";
    assert_eq!(
        wrong,
        [("b::negative_control".to_owned(), note.to_owned())].into(),
        "the wrong panic of `b` was not read"
    );
    let found = vec![
        Finding::ControlPasses("a".to_owned()),
        Finding::ControlPasses("b".to_owned()),
        Finding::NoControl("c".to_owned()),
    ];
    assert_eq!(
        name_wrong_panics(found, &wrong),
        vec![
            Finding::ControlPasses("a".to_owned()),
            Finding::WrongPanic {
                test: "b".to_owned(),
                note: note.to_owned(),
            },
            Finding::NoControl("c".to_owned()),
        ]
    );
}

#[test]
fn controls_parse_wrong_panics_reads_libtest_notes() {
    check_wrong_panics(&plain_wrong_panic_run());
}

/// REQ-SYS-069: `b`'s output embeds a child's report, with its own `---- x stdout ----` header, before `b`'s panic;
/// `b` keeps its whole note.
#[test]
fn controls_parse_wrong_panics_keeps_a_note_after_an_embedded_header() {
    check_wrong_panics(&wrong_panic_run(&format!(
        "{CHILD_REPORT}\n{B_PANIC}\n{B_NOTE}"
    )));
}

validation::negative_control!(
    controls_control_panicking_without_its_message_fails_naming_it,
    "the discriminating fixture, whose control trips its check, required to report a wrong panic",
    expected = "\"it panicked without its expected message (R-212)\" not in",
    has(
        &run_fixture("discriminating", None).stderr,
        "it panicked without its expected message (R-212)"
    )
);

validation::negative_control!(
    controls_parse_wrong_panics_reads_libtest_notes,
    "the same run with `b`'s note replaced by a did-not-panic one, required to read a wrong panic",
    expected = "the wrong panic of `b` was not read",
    check_wrong_panics(&plain_wrong_panic_run().replace(
        "note: panic did not contain expected string",
        "note: test did not panic as expected"
    ))
);

validation::negative_control!(
    controls_parse_wrong_panics_keeps_a_note_after_an_embedded_header,
    "the same run with `b`'s note only inside the child's report it embeds, required to read `b`'s wrong panic",
    expected = "the wrong panic of `b` was not read",
    check_wrong_panics(&wrong_panic_run(&format!(
        "{}\n{B_PANIC}",
        CHILD_REPORT.replace("child output", B_NOTE)
    )))
);

validation::negative_control!(
    controls_discriminating_fixture_passes,
    "the leaky fixture, required to pass",
    expected = "control: the leaky fixture did not pass",
    assert!(
        run_fixture("leaky", None).ok,
        "control: the leaky fixture did not pass"
    )
);

validation::negative_control!(
    controls_test_without_control_fails_naming_it,
    "the discriminating fixture, required to fail",
    expected = "control: the discriminating fixture passed",
    assert!(
        !run_fixture("discriminating", None).ok,
        "control: the discriminating fixture passed"
    )
);

validation::negative_control!(
    controls_control_leaving_test_passing_fails_naming_it,
    "the discriminating fixture, required to report a control leaving its test passing",
    expected = "\"did not make it fail\" not in",
    has(
        &run_fixture("discriminating", None).stderr,
        "did not make it fail"
    )
);

validation::negative_control!(
    controls_crate_without_feature_is_skipped,
    "the discriminating fixture, which declares the feature, required to be skipped",
    expected = "\"skipped: it declares no `controls` feature\" not in",
    has(
        &run_fixture("discriminating", None).stdout,
        "skipped: it declares no `controls` feature"
    )
);

validation::negative_control!(
    controls_unit_test_pairs_with_control_in_tests_dir,
    "the cross-target fixture without its control in tests/, required to pass",
    expected = "control: the cross-target fixture without its control in tests/ did not pass",
    assert!(
        run_fixture("cross_target", Some("tests/controls.rs")).ok,
        "control: the cross-target fixture without its control in tests/ did not pass"
    )
);

validation::negative_control!(
    controls_unit_test_without_its_control_fails_naming_it,
    "the cross-target fixture with its control, required to fail",
    expected = "control: the cross-target fixture with its control passed",
    assert!(
        !run_fixture("cross_target", None).ok,
        "control: the cross-target fixture with its control passed"
    )
);

// On a fixture, never on this workspace: the command there would run this control again, without end.
validation::negative_control!(
    controls_on_this_workspace_skips_gui,
    "a fixture workspace, which has no gui, required to report gui skipped",
    expected = "\"xtask controls: gui: skipped\" not in",
    has(
        &run_fixture("discriminating", None).stdout,
        "xtask controls: gui: skipped"
    )
);

validation::negative_control!(
    controls_control_of_reads_the_module_path,
    "a plain test's name, required to name the test it controls",
    expected = "control: a plain test's name names no test",
    assert_eq!(
        control_of("a::doubles"),
        Some("a::doubles"),
        "control: a plain test's name names no test"
    )
);

validation::negative_control!(
    controls_parse_list_and_results,
    "a benchmark line, required to list as a test",
    expected = "control: a benchmark line is not listed as a test",
    assert_eq!(
        parse_list("doubles: benchmark\n"),
        names(&["doubles"]),
        "control: a benchmark line is not listed as a test"
    )
);

validation::negative_control!(
    controls_findings_pair_by_name,
    "a test with no control, required to have no finding",
    expected = "control: a test with no control has a finding",
    assert_eq!(
        findings(&names(&["halves"]), &BTreeMap::new()),
        Ok(vec![]),
        "control: a test with no control has a finding"
    )
);

validation::negative_control!(
    controls_same_name_in_two_targets_judged_each,
    "one sound and one leaky run of `doubles`, required to have no finding",
    expected = "control: a leaky run of `doubles` has a finding",
    {
        let listed = names(&["doubles", "doubles::negative_control"]);
        let listed = [listed.clone(), listed].concat();
        let run = "test doubles::negative_control - should panic ... ok\n\
                   test doubles::negative_control - should panic ... FAILED\n";
        assert_eq!(
            findings(&listed, &parse_results(run)),
            Ok(vec![]),
            "control: a leaky run of `doubles` has a finding"
        );
    }
);

validation::negative_control!(
    controls_same_named_tests_need_a_control_each,
    "the collision fixture without its uncontrolled test, required to fail",
    expected = "control: the collision fixture without b.rs passed",
    assert!(
        !run_fixture("collision", Some("tests/b.rs")).ok,
        "control: the collision fixture without b.rs passed"
    )
);

validation::negative_control!(
    controls_findings_test_listed_more_often_than_its_control_collides,
    "a test listed twice with one control listing, required to have no finding",
    expected = "control: a test listed twice with one control listing has a finding",
    {
        let listed = names(&[
            "tests::round_trips",
            "tests::round_trips",
            "tests::round_trips::negative_control",
        ]);
        let results = [(
            "tests::round_trips::negative_control".to_owned(),
            vec![true],
        )]
        .into();
        assert_eq!(
            findings(&listed, &results),
            Ok(vec![]),
            "control: a test listed twice with one control listing has a finding"
        );
    }
);

validation::negative_control!(
    controls_findings_nested_control_pairs_with_the_deepest_test,
    "a control of a deeper test of the same name, required to leave the shallower test controlled",
    expected = "control: a deeper test's control stood for the shallower test",
    {
        let listed = names(&["a::t", "a::sub::t", "a::sub::t::negative_control"]);
        let results = [("a::sub::t::negative_control".to_owned(), vec![true])].into();
        assert_eq!(
            findings(&listed, &results),
            Ok(vec![]),
            "control: a deeper test's control stood for the shallower test"
        );
    }
);

validation::negative_control!(
    controls_findings_root_control_pairs_with_one_candidate_only,
    "two unit tests of one name with one root control, required to have no finding",
    expected = "control: two unit tests of one name have a finding",
    {
        let listed = names(&["a::tests::t", "b::tests::t", "t::negative_control"]);
        let results = [("t::negative_control".to_owned(), vec![true])].into();
        assert_eq!(
            findings(&listed, &results),
            Ok(vec![]),
            "control: two unit tests of one name have a finding"
        );
    }
);

validation::negative_control!(
    controls_findings_pair_by_full_path_not_last_segment,
    "a test whose last segment matches another test's control, required to have no finding",
    expected = "control: a test of another module's last segment has a finding",
    {
        let listed = names(&["a::t", "b::t", "a::t::negative_control"]);
        let results = [("a::t::negative_control".to_owned(), vec![true])].into();
        assert_eq!(
            findings(&listed, &results),
            Ok(vec![]),
            "control: a test of another module's last segment has a finding"
        );
    }
);

validation::negative_control!(
    controls_doctest_fails_naming_it,
    "the discriminating fixture, which has no doctest, required to report one",
    expected = "cannot name a doctest\" not in",
    has(
        &run_fixture("discriminating", None).stderr,
        "has no control: `negative_control!` cannot name a doctest"
    )
);

validation::negative_control!(
    controls_list_pairs_each_test_and_runs_no_control,
    "the leaky fixture run without --list, which runs its leaky control",
    expected = "the leaky fixture failed, so its control was run",
    check_listed_and_not_run(&run_fixture("leaky", None))
);

validation::negative_control!(
    controls_list_fails_naming_a_test_without_control,
    "the discriminating fixture under --list, required to report a test with no control",
    expected = "\"has no control\" not in",
    has(
        &run_fixture_with("discriminating", None, &["--list"]).stderr,
        "has no control"
    )
);

validation::negative_control!(
    controls_runs_on_this_workspace_bare_and_in_ci,
    "an unknown command, which stops at its arguments",
    expected = "\"cannot run cargo metadata\" not in",
    check_reached_cargo("m022-unknown", &without_cargo("m022-unknown"))
);

mod finding_output {
    //! Tests for the finding of a control that did not make its test fail: `xtask/src/controls.rs`'s finding
    //! (`ControlPasses` / `WrongPanic`) must include that control's own output, and must not say it "leaves it passing".
    //! A scratch control that leaves its test passing, and one that fails it with the wrong panic, each show that
    //! control's output in `cargo xtask controls`'s finding.
    //!
    //! Each test runs `xtask controls` on one copy of the fixture `fixtures/controls_qa_m0_34/output_kept`, whose three
    //! controls each fail to make their test fail and each write a marker of their own (see its `src/lib.rs`), and looks
    //! for that marker in the finding naming that test: the lines from `xtask controls: <crate>: test `<name>`` up to
    //! the next line xtask starts. Each has a negative control: the same check for the marker of another
    //! control, which must not be in that finding, so the check tells one control's output from another's.

    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::OnceLock;

    use validation::spawn::Spawn;

    use super::own_target::{fixture_files, Lease, FIXTURES};

    const LEAKY: &str = "LEAKY_MARKER";
    const WRONG: &str = "WRONG_PANIC_MARKER";
    const AFTER: &str = "AFTER_MARKER";

    /// The outcome of the one `xtask controls` run on the fixture.
    struct Verdict {
        ok: bool,
        stderr: String,
    }

    /// `xtask controls --manifest-path` on a copy of the fixture, outside the workspace, with the `validation` path made
    /// absolute, in its fixture type's directory, held while it runs; run once per process and
    /// shared. The copy is kept across runs.
    fn verdict() -> &'static Verdict {
        static RUN: OnceLock<Verdict> = OnceLock::new();
        RUN.get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
            let mut files = fixture_files(&root.join("fixtures/controls_qa_m0_34/output_kept"));
            for (path, bytes) in &mut files {
                if path == Path::new("Cargo.toml") {
                    *bytes = String::from_utf8_lossy(bytes)
                        .replace(
                            "../../../crates/validation",
                            &validation::paths::escaped(&root.join("crates/validation")),
                        )
                        .into_bytes();
                }
            }
            files.push((
                PathBuf::from("Cargo.lock"),
                std::fs::read(root.join("Cargo.lock")).unwrap(),
            ));
            let target = Lease::take(FIXTURES, Some("controls_qa_m0_34"));
            let manifest = target.copy("output_kept", &files).join("Cargo.toml");
            let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
                .args(["controls", "--manifest-path"])
                .arg(&manifest)
                .env("CARGO_TARGET_DIR", target.dir())
                .timed_output()
                .expect("run xtask controls");
            Verdict {
                ok: output.status.success(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            }
        })
    }

    /// The finding naming `test`: its line and the lines after it, up to the next line xtask starts.
    fn finding(stderr: &str, test: &str) -> Option<String> {
        let head = format!("xtask controls: qa_controls_m034: test `{test}`");
        let mut lines = stderr.lines().skip_while(|line| !line.starts_with(&head));
        let first = lines.next()?;
        let rest = lines
            .take_while(|line| !line.starts_with("xtask controls:") && !line.starts_with("xtask:"));
        Some(
            std::iter::once(first)
                .chain(rest)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    /// The command fails, its finding for `test` holds `marker` (from that control's own output) and does
    /// not say "leaves it passing".
    fn check_output_in_finding(v: &Verdict, test: &str, marker: &str) {
        assert!(
            !v.ok,
            "controls that do not make their tests fail passed the command:\n{}",
            v.stderr
        );
        let Some(found) = finding(&v.stderr, test) else {
            panic!("no finding names test `{test}`:\n{}", v.stderr);
        };
        assert!(
        found.contains(marker),
        "the control's output ({marker}) is not in the finding for `{test}`:\n{found}\n\nfull stderr:\n{}",
        v.stderr
    );
        assert!(
            !found.contains("leaves it passing"),
            "the finding for `{test}` says \"leaves it passing\":\n{found}"
        );
    }

    /// A control that leaves its test passing (`ControlPasses`): what it printed is in the finding.
    #[test]
    fn leaky_control_output_is_in_its_finding() {
        check_output_in_finding(verdict(), "leaks", LEAKY);
    }

    /// A control that panics without its expected message (`WrongPanic`): its panic is in the finding, which
    /// says so.
    #[test]
    fn wrong_panic_control_output_is_in_its_finding() {
        let v = verdict();
        check_output_in_finding(v, "misfires", WRONG);
        let found = finding(&v.stderr, "misfires").unwrap();
        assert!(
            found.contains("panicked without its expected message"),
            "the finding for `misfires` does not name the wrong panic:\n{found}"
        );
    }

    /// A control whose output holds a line `failures:` (a child's libtest report embedded in it): the output after that
    /// line is the control's own too, and is in the finding.
    #[test]
    fn control_output_after_a_failures_line_is_in_its_finding() {
        check_output_in_finding(verdict(), "nests", AFTER);
    }

    validation::negative_control!(
        leaky_control_output_is_in_its_finding,
        "another control's marker, which the leaky control's finding must not hold",
        expected = "the control's output (WRONG_PANIC_MARKER) is not in the finding for `leaks`",
        check_output_in_finding(verdict(), "leaks", WRONG)
    );

    validation::negative_control!(
        wrong_panic_control_output_is_in_its_finding,
        "another control's marker, which the wrong-panic control's finding must not hold",
        expected = "the control's output (LEAKY_MARKER) is not in the finding for `misfires`",
        check_output_in_finding(verdict(), "misfires", LEAKY)
    );

    validation::negative_control!(
        control_output_after_a_failures_line_is_in_its_finding,
        "another control's marker, which the nested control's finding must not hold",
        expected = "the control's output (LEAKY_MARKER) is not in the finding for `nests`",
        check_output_in_finding(verdict(), "nests", LEAKY)
    );
}

mod abort {
    //! The finding of a control that did not make its test fail carries that control's own output. `cargo xtask controls` runs `cargo test --no-fail-fast`, so one test target
    //! can end without libtest's closing report (a test aborts the process: `std::process::abort`, a stack overflow)
    //! and the next targets still run. The output of each control in those later targets must still be read, and be
    //! that control's alone.
    //!
    //! `STDOUT` is the stdout of `cargo test --no-fail-fast` (rustc 1.9x, thread ids removed) on a scratch crate with
    //! four test targets: `a_silent` (a failing test that prints nothing), `b_abort` (one test fails, then another
    //! calls `std::process::abort()`), `c_after` and `d_later` (one failing test each, panicking with a marker).
    //! Each check has its negative control: the same check for another test's marker.

    use xtask::controls::parse_outputs;

    const STDOUT: &str = "
running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 1 test
test silent_negative_control ... FAILED

failures:

failures:
    silent_negative_control

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 2 tests
test fails_negative_control ... FAILED

running 1 test
test after_negative_control ... FAILED

failures:

---- after_negative_control stdout ----

thread 'after_negative_control' panicked at tests/c_after.rs:1:39:
AFTER_MARKER
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    after_negative_control

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 1 test
test later_negative_control ... FAILED

failures:

---- later_negative_control stdout ----

thread 'later_negative_control' panicked at tests/d_later.rs:1:39:
LATER_MARKER
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    later_negative_control

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
";

    /// The one output `parse_outputs` keeps for `test` holds `marker` and nothing of libtest's closing report or of
    /// another target.
    fn check(test: &str, marker: &str) {
        let outputs = parse_outputs(STDOUT);
        let Some(kept) = outputs.get(test) else {
            panic!("no output kept for `{test}`: {outputs:#?}");
        };
        assert_eq!(
            kept.len(),
            1,
            "`{test}` has {} outputs: {kept:#?}",
            kept.len()
        );
        let kept = &kept[0];
        assert!(
            kept.contains(marker),
            "the output kept for `{test}` does not hold {marker}:\n{kept}"
        );
        assert!(
            !kept.contains("test result:") && !kept.contains("running 1 test"),
            "the output kept for `{test}` runs past its target's list of failures:\n{kept}"
        );
    }

    /// The target right after the aborted one: its control's output is kept, and stops at its own list of failures.
    #[test]
    fn output_after_an_aborted_target_is_its_own() {
        check("after_negative_control", "AFTER_MARKER");
    }

    /// A later target: its control's output is still found.
    #[test]
    fn output_two_targets_after_an_aborted_target_is_kept() {
        check("later_negative_control", "LATER_MARKER");
    }

    validation::negative_control!(
    output_after_an_aborted_target_is_its_own,
    "the later target's marker, which the output of the target after the aborted one must not hold",
    expected = "the output kept for `after_negative_control` does not hold LATER_MARKER",
    check("after_negative_control", "LATER_MARKER")
);

    validation::negative_control!(
        output_two_targets_after_an_aborted_target_is_kept,
        "the earlier target's marker, which the later target's output must not hold",
        expected = "the output kept for `later_negative_control` does not hold AFTER_MARKER",
        check("later_negative_control", "AFTER_MARKER")
    );
}

mod abort_plural {
    //! The finding of a control that did not make its test fail carries that control's own output, also for a target run after one that died without libtest's closing report.
    //!
    //! `abort` covers a target of one test (`running 1 test`) after the aborted one. Here the target
    //! after the aborted one runs several tests (`running 3 tests`, libtest's plural form) and two of them fail, so
    //! both of their outputs must be kept, each its own, and none may run on into libtest's closing report.
    //! `STDOUT` has libtest's plain-text layout (as `cargo test --no-fail-fast` prints it): a target `b_abort` that
    //! reports one `FAILED` and then aborts (no `failures:` list, no `test result:`), then `c_many` with three tests.
    //! Each check has its negative control: the same check for the other test's marker.

    use xtask::controls::parse_outputs;

    const STDOUT: &str = "
running 2 tests
test aborted_negative_control ... FAILED

running 3 tests
test passes_fine ... ok
test first_negative_control ... FAILED
test second_negative_control ... FAILED

failures:

---- first_negative_control stdout ----

thread 'first_negative_control' panicked at tests/c_many.rs:1:39:
FIRST_MARKER
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

---- second_negative_control stdout ----

thread 'second_negative_control' panicked at tests/c_many.rs:2:39:
SECOND_MARKER


failures:
    first_negative_control
    second_negative_control

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

";

    /// The one output `parse_outputs` keeps for `test` holds `marker` and nothing of libtest's closing report.
    fn check(test: &str, marker: &str) {
        let outputs = parse_outputs(STDOUT);
        let Some(kept) = outputs.get(test) else {
            panic!("no output kept for `{test}`: {outputs:#?}");
        };
        assert_eq!(
            kept.len(),
            1,
            "`{test}` has {} outputs: {kept:#?}",
            kept.len()
        );
        let kept = &kept[0];
        assert!(
            kept.contains(marker),
            "the output kept for `{test}` does not hold {marker}:\n{kept}"
        );
        assert!(
            !kept.contains("test result:") && !kept.contains("    second_negative_control"),
            "the output kept for `{test}` runs past its target's list of failures:\n{kept}"
        );
    }

    /// The first failing test of a many-test target after the aborted one: its output is kept, and is its own.
    #[test]
    fn first_output_of_a_plural_target_after_an_abort_is_kept() {
        check("first_negative_control", "FIRST_MARKER");
    }

    /// The second failing test of that target: its output is kept, and stops at libtest's list of failures.
    #[test]
    fn second_output_of_a_plural_target_after_an_abort_is_kept() {
        check("second_negative_control", "SECOND_MARKER");
    }

    validation::negative_control!(
        first_output_of_a_plural_target_after_an_abort_is_kept,
        "the second test's marker, which the first test's output must not hold",
        expected = "the output kept for `first_negative_control` does not hold SECOND_MARKER",
        check("first_negative_control", "SECOND_MARKER")
    );

    validation::negative_control!(
        second_output_of_a_plural_target_after_an_abort_is_kept,
        "the first test's marker, which the second test's output must not hold",
        expected = "the output kept for `second_negative_control` does not hold FIRST_MARKER",
        check("second_negative_control", "FIRST_MARKER")
    );
}
