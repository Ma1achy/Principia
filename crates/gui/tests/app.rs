//! gui's tests that run the app in-process on the mock, as one test binary: one module per file beside this one, so the
//! crate links one executable for them rather than one per file. `Cargo.toml` sets `autotests = false` and names the
//! test binaries; `layout` fails naming any file under `tests/` that no binary reaches. `binary` is a binary of its own:
//! its switch test sets process environment, which no other test may share a process with.

mod chart_path_consolidate;
mod mirror_step_presets;
mod outcome_legend_recorded;
mod stain_canvas;
mod stain_structure;

mod layout {
    use std::collections::BTreeSet;
    use std::path::Path;

    /// Each `tests/*.rs` file's stem is a module of `app.rs`, or a `[[test]]` target of its own named in `Cargo.toml`.
    /// A file none reaches compiles into nothing, and its tests stop running without a word.
    fn orphans(dir: &Path, app: &str, manifest: &str) -> Vec<String> {
        let declared: BTreeSet<String> = app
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

    fn check_no_orphans(app: &str) -> Result<(), String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("the manifest");
        let found = orphans(&root.join("tests"), app, &manifest);
        if found.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "test files no binary reaches, so their tests never run: {found:?}"
            ))
        }
    }

    /// The control runs in the test, as gui's tests do (gui takes no dependency on validation): an `app.rs` that
    /// declares no module leaves every file unreached, and the check must say so.
    #[test]
    fn every_test_file_is_in_a_binary() {
        let app =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/app.rs"))
                .expect("app.rs");
        if let Err(e) = check_no_orphans(&app) {
            panic!("{e}");
        }
        let err = check_no_orphans("").expect_err("no module declared, so every file is an orphan");
        assert!(err.contains("test files no binary reaches"), "{err}");
    }
}
