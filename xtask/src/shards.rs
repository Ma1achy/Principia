//! `cargo xtask shards`: CI's test shards, balanced by each test's measured time.
//!
//! Every shard works the whole plan out for itself, from the same archive's listing and the same times, and runs its own
//! part. So the plan depends on those two alone, never on the listing's order or the machine: two shards that planned
//! differently could drop a test between them. The times only balance. A test they don't name, a new or renamed one, is
//! given [`UNTIMED`] seconds and still runs, in one shard.

use std::collections::{BTreeMap, BTreeSet};

use crate::controls::Partition;

/// A test: its binary's id and its name, as nextest gives them.
pub type Test = (String, String);

/// The seconds a test the times don't name is taken to last: about the mean of those too short to be listed.
pub const UNTIMED: f64 = 0.3;

/// The longest filter written, in bytes: Linux takes no single argument over 128 KiB.
const FILTER_BYTES: usize = 60_000;

/// The tests a `cargo nextest list --message-format json` selects.
pub fn listed(json: &str) -> Result<BTreeSet<Test>, String> {
    let list: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("the listing: {e}"))?;
    let suites = list["rust-suites"]
        .as_object()
        .ok_or("the listing has no rust-suites")?;
    let mut tests = BTreeSet::new();
    for (binary, suite) in suites {
        // A binary the profile's filter leaves out whole is listed with no tests.
        for (name, case) in suite["testcases"].as_object().into_iter().flatten() {
            match case["filter-match"]["status"].as_str() {
                Some("matches") => {
                    tests.insert((binary.clone(), name.clone()));
                }
                Some("mismatch") => {}
                other => return Err(format!("{binary} {name}: a match status of {other:?}")),
            }
        }
    }
    if tests.is_empty() {
        return Err("the listing selects no test".to_owned());
    }
    Ok(tests)
}

/// The times file: `<seconds> <binary id> <test>` a line, `#` a comment.
pub fn times(text: &str) -> Result<BTreeMap<Test, f64>, String> {
    let mut times = BTreeMap::new();
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let bad = || format!("the times: `{line}`");
        let [seconds, binary, name] = line.split(' ').collect::<Vec<_>>()[..] else {
            return Err(bad());
        };
        let seconds: f64 = seconds.parse().map_err(|_| bad())?;
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(bad());
        }
        times.insert((binary.to_owned(), name.to_owned()), seconds);
    }
    Ok(times)
}

/// `tests` in `n` shards: the longest first, each to the shard with the least so far.
pub fn plan(tests: &BTreeSet<Test>, times: &BTreeMap<Test, f64>, n: usize) -> Vec<Vec<Test>> {
    let time = |t: &Test| times.get(t).copied().unwrap_or(UNTIMED);
    let mut order: Vec<&Test> = tests.iter().collect();
    // Stable, so equal times stay in the set's own order.
    order.sort_by(|a, b| time(b).total_cmp(&time(a)));
    let mut shards = vec![(0.0_f64, Vec::new()); n];
    for test in order {
        let least = shards
            .iter_mut()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .expect("a shard");
        least.0 += time(test);
        least.1.push(test.clone());
    }
    shards.into_iter().map(|(_, tests)| tests).collect()
}

/// `tests` as nextest filters, a line each, which together select exactly them.
pub fn filters(tests: &[Test]) -> Vec<String> {
    let mut by_binary: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (binary, name) in tests {
        by_binary.entry(binary).or_default().push(name);
    }
    let mut out = Vec::new();
    for (binary, names) in by_binary {
        let mut some = String::new();
        for name in names {
            if some.len() + name.len() > FILTER_BYTES {
                out.push(format!("binary_id(={binary}) & ({some})"));
                some.clear();
            }
            if !some.is_empty() {
                some.push_str(" | ");
            }
            some.push_str(&format!("test(={name})"));
        }
        out.push(format!("binary_id(={binary}) & ({some})"));
    }
    out
}

/// The tests a line of [`filters`] selects.
fn selected(filter: &str) -> Option<Vec<Test>> {
    let (binary, names) = filter
        .strip_prefix("binary_id(=")?
        .strip_suffix(')')?
        .split_once(") & (")?;
    names
        .split(" | ")
        .map(|t| {
            let name = t.strip_prefix("test(=")?.strip_suffix(')')?;
            Some((binary.to_owned(), name.to_owned()))
        })
        .collect()
}

/// Whether `shards`, each the filters it runs, together run each of `tests` once and nothing else.
pub fn check_once(tests: &BTreeSet<Test>, shards: &[Vec<String>]) -> Result<(), String> {
    let mut runs: BTreeMap<Test, usize> = tests.iter().map(|t| (t.clone(), 0)).collect();
    for filter in shards.iter().flatten() {
        for test in selected(filter).ok_or_else(|| format!("not a shard's filter: {filter}"))? {
            *runs
                .get_mut(&test)
                .ok_or_else(|| format!("{} {} is no listed test", test.0, test.1))? += 1;
        }
    }
    match runs.iter().find(|(_, &n)| n != 1) {
        None => Ok(()),
        Some(((binary, name), 0)) => Err(format!("{binary} {name} is in no shard")),
        Some(((binary, name), n)) => Err(format!("{binary} {name} is in {n} shards")),
    }
}

/// Whether the nextest run whose output is `log` ran as many tests as `filters`, a line each, name. The plan and
/// nextest read a filter by two parsers, and only this holds them to one answer.
pub fn check_ran(filters: &str, log: &str) -> Result<(), String> {
    let mut planned = 0;
    for filter in filters.lines() {
        planned += selected(filter)
            .ok_or_else(|| format!("not a shard's filter: {filter}"))?
            .len();
    }
    // `Starting 1118 tests across 35 binaries (...)`, with colour codes between the words in CI.
    let ran: Vec<usize> = log
        .lines()
        .filter_map(|line| {
            let mut words = String::new();
            let mut coloured = false;
            for c in line.chars() {
                match (coloured, c) {
                    (false, '\u{1b}') => coloured = true,
                    (false, _) => words.push(c),
                    (true, 'm') => coloured = false,
                    (true, _) => {}
                }
            }
            match words.split_whitespace().collect::<Vec<_>>()[..] {
                ["Starting", n, "test" | "tests", "across", ..] => n.parse().ok(),
                _ => None,
            }
        })
        .collect();
    match ran[..] {
        [ran] if ran == planned => Ok(()),
        [ran] => Err(format!("{planned} tests planned, {ran} run")),
        _ => Err(format!("{} nextest runs in the log, not one", ran.len())),
    }
}

/// [`check_ran`] on the files at `filters` and `log`.
pub fn ran(filters: &str, log: &str) -> Result<(), String> {
    let filters = std::fs::read_to_string(filters).map_err(|e| format!("{filters}: {e}"))?;
    // Tests print into the log, and not only text.
    let log = std::fs::read(log).map_err(|e| format!("{log}: {e}"))?;
    check_ran(&filters, &String::from_utf8_lossy(&log))
}

/// Prints shard `part`'s filters, a line each, for the tests the listing at `list` selects, by the times at `times`.
pub fn run(list: &str, times_file: &str, part: Partition) -> Result<(), String> {
    let read = |path: &str| std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
    let tests = listed(&read(list)?)?;
    let times = times(&read(times_file)?)?;
    let shards = plan(&tests, &times, part.n as usize);
    let all: Vec<Vec<String>> = shards.iter().map(|s| filters(s)).collect();
    check_once(&tests, &all)?;
    for (k, shard) in shards.iter().enumerate() {
        let seconds: f64 = shard
            .iter()
            .map(|t| times.get(t).copied().unwrap_or(UNTIMED))
            .sum();
        eprintln!("shard {}: {} tests, {seconds:.0} s", k + 1, shard.len());
    }
    let stale = times.keys().filter(|t| !tests.contains(*t)).count();
    eprintln!("{} tests in all; {stale} times name no test", tests.len());
    for filter in &all[part.k as usize - 1] {
        println!("{filter}");
    }
    Ok(())
}
