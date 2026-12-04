//! The real app does not reach into the mock: no source file outside the mock, its commands and its test rigs names
//! `mock::`. The check also runs on a source it must reject (through `rejects`).

use super::support::rejects;

/// The files that may name the mock: its own module, the mock side and its captures, the benchmark, the browser entry,
/// the CLI's mock commands and the tests.
const MAY_NAME_THE_MOCK: [&str; 6] = [
    "mock/",
    "tests/",
    "capture.rs",
    "bench.rs",
    "web.rs",
    "side.rs",
];

/// `sources` as (path under `src/`, text): none that may not name the mock has a line, outside a comment, with
/// `mock::` in it.
fn check(sources: &[(String, String)]) {
    for (path, text) in sources {
        if MAY_NAME_THE_MOCK.iter().any(|p| path.starts_with(p)) || path == "cli.rs" {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            assert!(
                line.trim_start().starts_with("//") || !line.contains("mock::"),
                "src/{path}:{}: the real app reaches into the mock: {}",
                n + 1,
                line.trim()
            );
        }
    }
}

fn sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&root, &root, &mut out);
    out
}

#[test]
fn real_app_does_not_name_the_mock() {
    let all = sources();
    assert!(
        all.iter().any(|(p, _)| p == "real/mod.rs"),
        "the walk missed real/mod.rs"
    );
    check(&all);
    rejects("a real-app file that names the mock", || {
        let mut all = all.clone();
        all.push((
            "real/extra.rs".to_owned(),
            "use crate::mock::state;\n".to_owned(),
        ));
        check(&all)
    });
}
