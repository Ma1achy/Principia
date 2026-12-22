//! CI's test shards (`cargo xtask shards`): every listed test in one shard, whatever the times say; the shards level by
//! them; the same plan from every shard; and `ci.yml`'s shards running what it prints.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use validation::negative_control;
use xtask::shards::{check_once, check_ran, filters, listed, plan, times, Test};
use yaml_rust2::{Yaml, YamlLoader};

const CI: &str = include_str!("../../.github/workflows/ci.yml");
const TIMES: &str = include_str!("../../.config/ci-test-times.txt");
const SHARDS: usize = 9;

fn test(binary: &str, name: &str) -> Test {
    (binary.to_owned(), name.to_owned())
}

/// Each test the times file names, and 5000 it doesn't.
fn tests() -> BTreeSet<Test> {
    let timed = times(TIMES).expect("the times file").into_keys();
    timed
        .chain((0..5000).map(|i| test(["gui", "xtask::cpu"][i % 2], &format!("m::untimed_{i}"))))
        .collect()
}

/// The shards' filters for [`tests`], `edit`ed, hold every test once.
fn check_every_test_once(edit: fn(&mut Vec<Vec<Test>>)) {
    let tests = tests();
    let mut shards = plan(&tests, &times(TIMES).expect("the times file"), SHARDS);
    edit(&mut shards);
    let filters: Vec<Vec<String>> = shards.iter().map(|s| filters(s)).collect();
    assert!(
        filters.iter().flatten().all(|f| f.len() < 128 * 1024 - 2),
        "a filter is longer than one argument may be"
    );
    check_once(&tests, &filters).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn every_test_is_in_one_shard() {
    check_every_test_once(|_| {});
}

negative_control!(
    every_test_is_in_one_shard,
    "a test left out of its shard",
    expected = "is in no shard",
    check_every_test_once(|shards| {
        shards[2].pop();
    })
);

#[cfg(feature = "controls")]
mod in_two {
    use super::*;
    negative_control!(
        every_test_is_in_one_shard,
        "a test in two shards",
        expected = "is in 2 shards",
        check_every_test_once(|shards| {
            let twice = shards[0][0].clone();
            shards[5].push(twice);
        })
    );
}

/// Planned by `planned_by`, no shard's measured time is over the mean by more than 5%.
fn check_level(planned_by: &BTreeMap<Test, f64>) {
    let real = times(TIMES).expect("the times file");
    let sums: Vec<f64> = plan(&tests(), planned_by, SHARDS)
        .iter()
        .map(|s| s.iter().filter_map(|t| real.get(t)).sum())
        .collect();
    let mean = sums.iter().sum::<f64>() / SHARDS as f64;
    let longest = sums.iter().copied().fold(0.0, f64::max);
    assert!(
        longest <= 1.05 * mean,
        "the shards aren't level: {sums:.0?} s"
    );
}

#[test]
fn the_shards_are_level() {
    check_level(&times(TIMES).expect("the times file"));
}

negative_control!(
    the_shards_are_level,
    "a plan made without the times",
    expected = "the shards aren't level",
    check_level(&BTreeMap::new())
);

fn listing(cases: &[(&str, &str, &str)]) -> String {
    let mut suites = serde_json::Map::new();
    for (binary, name, status) in cases {
        suites
            .entry((*binary).to_owned())
            .or_insert_with(|| json!({"testcases": {}}))["testcases"][*name] =
            json!({"ignored": false, "filter-match": {"status": status}});
    }
    json!({ "rust-suites": suites }).to_string()
}

/// Only the tests the profile selects are planned: what `ci` leaves to another job isn't run twice.
fn check_listing(status: &str) {
    let json = listing(&[
        ("a", "x", "matches"),
        ("a", "y", status),
        ("b", "x", "matches"),
    ]);
    assert_eq!(
        listed(&json).expect("the listing"),
        [test("a", "x"), test("b", "x")].into(),
        "the tests planned"
    );
}

#[test]
fn only_selected_tests_are_planned() {
    check_listing("mismatch");
}

negative_control!(
    only_selected_tests_are_planned,
    "a third test selected",
    expected = "the tests planned",
    check_listing("matches")
);

/// A shard of three planned tests, one of which prints a line like nextest's own, passes a run of `ran`.
fn check_run_is_the_plan(ran: usize) {
    let planned = filters(&[test("a", "x"), test("a", "y"), test("b", "x")]).join("\n");
    let log = format!(
        "\u{1b}[32;1m    Starting\u{1b}[0m \u{1b}[1m{ran}\u{1b}[0m tests across \u{1b}[1m2\u{1b}[0m binaries\n\
         a x says Starting 9 tests across 9 binaries\n"
    );
    check_ran(&planned, &log).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_shard_runs_as_many_tests_as_planned() {
    check_run_is_the_plan(3);
    assert!(check_ran("", "").is_err(), "a log with no run passes");
}

negative_control!(
    a_shard_runs_as_many_tests_as_planned,
    "a run one test short",
    expected = "3 tests planned, 2 run",
    check_run_is_the_plan(2)
);

/// `ci.yml`'s shards plan by the matrix's count and run the filters printed, and nothing picks tests beside them.
fn check_wired(ci: &str) {
    let ci: Yaml = YamlLoader::load_from_str(ci)
        .expect("ci.yml parses")
        .remove(0);
    let job = &ci["jobs"]["test-shard"];
    let shards = job["strategy"]["matrix"]["shard"].as_vec().expect("shards");
    assert_eq!(shards.len(), SHARDS, "the matrix");
    let runs: Vec<&str> = job["steps"]
        .as_vec()
        .expect("steps")
        .iter()
        .filter_map(|s| s["run"].as_str())
        .collect();
    let one = |what: &str| -> &str {
        let found: Vec<&&str> = runs.iter().filter(|r| r.contains(what)).collect();
        assert_eq!(found.len(), 1, "the steps with `{what}`");
        found[0]
    };
    assert!(
        one("xtask shards --list").contains(&format!("--shard ${{{{ matrix.shard }}}}/{SHARDS}")),
        "the shards aren't planned by the matrix's count"
    );
    let run = one("cargo nextest run");
    assert!(
        run.contains(r#""${filters[@]/#/-E}""#) && !run.contains("--partition"),
        "the shard runs other tests than its plan's"
    );
    let at = |what: &str| run.find(what).unwrap_or(usize::MAX);
    assert!(
        at("set -o pipefail") < at("cargo nextest run")
            && at("| tee \"$RUNNER_TEMP/run.log\"") < at("--ran \"$RUNNER_TEMP/run.log\"")
            && at("--ran") != usize::MAX,
        "a failed run, or one of fewer tests than planned, passes"
    );
}

#[test]
fn the_shards_run_their_plan() {
    check_wired(CI);
}

/// `text` with `from` replaced by `to`; the edit must apply.
#[cfg(feature = "controls")]
fn edited(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the control's edit doesn't apply");
    text.replacen(from, to, 1)
}

negative_control!(
    the_shards_run_their_plan,
    "a plan of five shards for nine jobs",
    expected = "the shards aren't planned by the matrix's count",
    check_wired(&edited(
        CI,
        "--shard ${{ matrix.shard }}/9",
        "--shard ${{ matrix.shard }}/5"
    ))
);

#[cfg(feature = "controls")]
mod other_tests {
    use super::*;
    negative_control!(
        the_shards_run_their_plan,
        "a run without the plan's filters",
        expected = "the shard runs other tests than its plan's",
        check_wired(&edited(CI, r#" "${filters[@]/#/-E}""#, ""))
    );
}

#[cfg(feature = "controls")]
mod no_pipefail {
    use super::*;
    negative_control!(
        the_shards_run_their_plan,
        "a run whose failure the pipe swallows",
        expected = "a failed run, or one of fewer tests than planned, passes",
        check_wired(&edited(
            CI,
            "          set -o pipefail\n          cargo nextest run --archive-file",
            "          cargo nextest run --archive-file"
        ))
    );
}

#[cfg(feature = "controls")]
mod uncounted {
    use super::*;
    negative_control!(
        the_shards_run_their_plan,
        "a shard whose tests aren't counted",
        expected = "a failed run, or one of fewer tests than planned, passes",
        check_wired(&edited(CI, "--ran \"$RUNNER_TEMP/run.log\"", ""))
    );
}
