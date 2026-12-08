//! prin's tests as one test binary: one module per file beside this one, so the crate links one executable for them
//! rather than one per file. `Cargo.toml` sets `autotests = false` and names the test binary; `layout` fails naming
//! any file under `tests/` that no binary reaches. None of these tests sets process environment: each one that needs
//! another process spawns it.

// Shared by `profile` and the scratch guard's tests, so it is loaded once here: a file loaded as two modules is a lint
// error.
#[path = "../../validation/tests/support/scratch.rs"]
mod scratch;

mod node;
mod profile;

/// The scratch guard's own tests, shared with the other crates', run in prin's tests.
#[path = "../../validation/tests/support/scratch_guard.rs"]
mod scratch_guard;

mod layout {
    use std::collections::BTreeSet;
    use std::path::Path;
    use validation::negative_control;

    /// Each `tests/*.rs` file's stem is a module of `cli.rs`, or a `[[test]]` target of its own named in `Cargo.toml`.
    /// A file none reaches compiles into nothing, and its tests stop running without a word.
    fn orphans(dir: &Path, cli: &str, manifest: &str) -> Vec<String> {
        let declared: BTreeSet<String> = cli
            .lines()
            .filter_map(|l| l.trim().strip_prefix("mod ")?.strip_suffix(';'))
            .map(str::to_owned)
            .collect();
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir).expect("the tests folder") {
            let path = entry.expect("an entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).expect("a name");
            let target = manifest.contains(&format!("path = \"tests/{stem}.rs\""));
            if !target && !declared.contains(stem) {
                out.push(stem.to_owned());
            }
        }
        out
    }

    fn check_no_orphans(cli: &str) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("the manifest");
        let found = orphans(&root.join("tests"), cli, &manifest);
        assert!(
            found.is_empty(),
            "test files no binary reaches, so their tests never run: {found:?}"
        );
    }

    #[test]
    fn every_test_file_is_in_a_binary() {
        check_no_orphans(
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cli.rs"))
                .expect("cli.rs"),
        );
    }

    negative_control!(
        every_test_file_is_in_a_binary,
        "a cli.rs that declares no module leaves every file unreached",
        expected = "test files no binary reaches",
        check_no_orphans("")
    );
}
