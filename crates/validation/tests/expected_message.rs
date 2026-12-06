//! R-212 on libtest itself (REQ-VAL-154): `negative_control!` registers a control with
//! `#[should_panic(expected = …)]`, so a control that panics in its own setup, before its check, fails, and one whose
//! expected message reaches the check passes. Runs `cargo test --features controls` on a copy of xtask's
//! `wrong_message` fixture, which holds one control of each kind.

#[path = "support/fixture_tree.rs"]
mod fixture_tree;
#[path = "support/qa_m0_21.rs"]
mod qa_m0_21;
#[path = "support/qa_m0_21_fixture.rs"]
mod qa_m0_21_fixture;
#[path = "support/qa_m0_21_r2.rs"]
mod qa_m0_21_r2;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use validation::paths::escaped;
use validation::spawn::Spawn;

#[path = "support/own_target.rs"]
mod own_target;
use own_target::{fixture_files, Lease, FIXTURES};

/// libtest's stdout for `cargo test --features controls` on a copy of the `wrong_message` fixture, run once.
fn fixture_run() -> &'static str {
    static RUN: OnceLock<String> = OnceLock::new();
    RUN.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let fixture = root.join("xtask/tests/fixtures/controls/wrong_message");
        let validation = root.join("crates/validation").canonicalize().unwrap();
        let mut files = fixture_files(&fixture);
        for (path, bytes) in &mut files {
            if path == Path::new("Cargo.toml") {
                *bytes = String::from_utf8_lossy(bytes)
                    .replace("../../../../../crates/validation", &escaped(&validation))
                    .into_bytes();
            }
        }
        files.push((
            PathBuf::from("Cargo.lock"),
            std::fs::read(root.join("Cargo.lock")).unwrap(),
        ));
        // The `controls` fixture type's directory, held while it runs: xtask's tests build copies of this fixture
        // there too (REQ-VAL-164, R-270). The copy is kept across runs (R-231).
        let target = Lease::take(FIXTURES, Some("controls"));
        let copy = target.copy("expected_message", &files);
        let output = Command::new(env!("CARGO"))
            .args([
                "test",
                "--features",
                "controls",
                "--tests",
                "--no-fail-fast",
            ])
            .arg("--manifest-path")
            .arg(copy.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", target.dir())
            .timed_output()
            .expect("run cargo test on the fixture");
        String::from_utf8_lossy(&output.stdout).into_owned()
    })
}

/// In `stdout`, the control of `setup` failed and the control of `check` passed.
fn check_outcomes(stdout: &str, setup: &str, check: &str) {
    assert!(
        stdout.contains(&format!(
            "test {setup}::negative_control - should panic ... FAILED"
        )),
        "the control panicking in its setup did not fail:\n{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "test {check}::negative_control - should panic ... ok"
        )),
        "the control tripping its check did not pass:\n{stdout}"
    );
}

#[test]
fn control_panicking_in_setup_fails_and_one_reaching_its_check_passes() {
    check_outcomes(fixture_run(), "doubles_again", "doubles");
}

validation::negative_control!(
    control_panicking_in_setup_fails_and_one_reaching_its_check_passes,
    "the two controls swapped: the one tripping its check, required to fail",
    expected = "the control panicking in its setup did not fail",
    check_outcomes(fixture_run(), "doubles", "doubles_again")
);

/// `xtask controls` pairing, run on fixture crates.
mod controls_pairing {
    use crate::qa_m0_21;
    use crate::qa_m0_21_fixture;
    use qa_m0_21::*;
    use qa_m0_21_fixture::*;

    fn has(text: &str, needle: &str) {
        assert!(text.contains(needle), "{needle:?} not in:\n{text}");
    }

    /// REQ-VAL-147: "fail naming the test when a control leaves its test passing". Two test targets each hold a test
    /// `doubles` with a control named `doubles`; the control in `a_leaky.rs` leaves its test passing. The command must
    /// fail naming `doubles`: a sound control of the same name in another target must not hide the leaky one.
    #[test]
    fn qa_leaky_control_beside_a_sound_one_of_the_same_name_fails_naming_the_test() {
        let v = controls("dup_name", &[]);
        check_leaky_fails(&v);
        has(
            &v.stderr,
            "test `doubles`: its control did not make it fail",
        );
        // Control: with the leaky target removed, only the sound control remains and the command passes.
        let sound = controls("dup_name", &["tests/a_leaky.rs"]);
        assert!(
            sound.ok,
            "control: the sound control alone failed the command:\n{}",
            sound.all()
        );
        // Control: with the sound target removed, the leaky control alone is reported, so the fixture does leak.
        let leaky = controls("dup_name", &["tests/b_sound.rs"]);
        assert!(
            !leaky.ok,
            "control: the leaky control alone passed:\n{}",
            leaky.all()
        );
        has(
            &leaky.stderr,
            "test `doubles`: its control did not make it fail",
        );
    }

    /// R-199: pairing is by the name given in `negative_control!`. A discriminating control registered as `double`
    /// does not pair with the test `doubles`, which the command reports as having no control.
    #[test]
    fn qa_control_under_another_name_does_not_pair() {
        let v = controls("misnamed", &["tests/named.rs"]);
        check_misnamed_fails(&v);
        has(&v.stderr, "test `doubles` has no control");
        // Control: the same control registered as `doubles` pairs, and the command passes.
        let named = controls("misnamed", &["tests/misnamed.rs"]);
        assert!(
            named.ok,
            "control: the control named `doubles` did not pair:\n{}",
            named.all()
        );
        lacks(&named.stderr, "`doubles`");
    }

    /// R-201, REQ-VAL-147 "across all of a crate's test targets": a unit test in the crate's binary target pairs by
    /// name with the control registered in its `tests/`.
    #[test]
    fn qa_unit_test_in_a_binary_target_pairs_with_its_control_in_tests() {
        let v = controls("bin_target", &[]);
        check_bin_target_pairs(&v);
        has(
            &v.stdout,
            "qa_controls_bin_target: 1 test(s), each failed by its control",
        );
        // Control: without the control in tests/, the binary's unit test is reported by name.
        let bare = controls("bin_target", &["tests/controls.rs"]);
        assert!(
            !bare.ok,
            "control: the binary's unit test passed with no control:\n{}",
            bare.all()
        );
        has(&bare.stderr, "test `bin_tests::quadruples` has no control");
    }

    /// REQ-VAL-147: pairing is within a crate's own targets, and a crate without the feature is skipped and reported,
    /// not failed. In a three-crate workspace, `bare`'s `doubles` has no control even though `controlled` registers
    /// one named `doubles`; `plain` is skipped.
    #[test]
    fn qa_workspace_pairs_within_each_crate_and_skips_the_featureless_one() {
        let v = controls("workspace", &[]);
        check_workspace_fails(&v);
        has(
            &v.stderr,
            "qa_controls_ws_bare: test `doubles` has no control",
        );
        lacks(&v.stderr, "qa_controls_ws_controlled: test");
        lacks(&v.stderr, "qa_controls_ws_plain");
        has(
            &v.stdout,
            "qa_controls_ws_plain: skipped: it declares no `controls` feature",
        );
        has(
            &v.stdout,
            "qa_controls_ws_controlled: 1 test(s), each failed by its control",
        );
        // Control: with `bare`'s test removed, nothing is reported, the skipped crate does not fail the command, and it
        // is still reported skipped.
        let clean = controls("workspace", &["bare/tests/doubles.rs"]);
        assert!(
            clean.ok,
            "control: the workspace failed with every test controlled:\n{}",
            clean.all()
        );
        has(&clean.stdout, "qa_controls_ws_plain: skipped");
    }

    /// R-176, REQ-VAL-147 "run every control under the `controls` feature": a control compiles only under the
    /// calling crate's feature, so an ordinary `cargo test` neither lists nor runs it, and a leaky control does not
    /// fail the ordinary suite.
    #[test]
    fn qa_controls_exist_only_under_the_feature() {
        let copy = Copy::new("dup_name", &[]);
        let test = |features: &[&str]| cargo_test(&copy, features);
        let plain = test(&[]);
        assert!(
            plain.ok,
            "cargo test without the feature failed:\n{}",
            plain.all()
        );
        lacks(&plain.stdout, "negative_control");
        has(&plain.stdout, "test doubles ... ok");
        // Control: under the feature the controls are compiled and run, and the leaky one fails.
        let with = test(&["--features", "controls"]);
        assert!(
            !with.ok,
            "control: the leaky control did not run under the feature:\n{}",
            with.all()
        );
        has(&with.stdout, "doubles::negative_control");
    }
}

/// A binary-only crate is checked and passes.
mod controls_binary_only_crate {
    use crate::qa_m0_21_fixture;
    use crate::qa_m0_21_r2;
    use qa_m0_21_fixture::*;
    use qa_m0_21_r2::*;

    fn has(text: &str, needle: &str) {
        assert!(text.contains(needle), "{needle:?} not in:\n{text}");
    }

    /// REQ-VAL-147: every crate declaring the feature has its controls run, and a unit test in `src/` pairs with its
    /// control in `tests/` (R-201). A crate with only a binary target is such a crate: the command must check it and
    /// pass, not stop on it for want of a library (looking for doctests where there can be none).
    #[test]
    fn qa_binary_only_crate_is_checked_and_passes() {
        let v = controls("bin_only", &[]);
        check_bin_only_passes(&v);
        has(
            &v.stdout,
            "qa_controls_bin_only: 1 test(s), each failed by its control",
        );
        // Control: without its control in `tests/`, the same crate fails naming the unit test, so it was checked, not
        // skipped, and the pass above is the control's.
        let bare = controls("bin_only", &["tests/controls.rs"]);
        assert!(
            !bare.ok,
            "control: the binary's unit test passed with no control:\n{}",
            bare.all()
        );
        has(&bare.stderr, "test `tests::doubles` has no control");
    }
}

#[cfg(feature = "controls")]
mod controls_pairing_controls {
    use crate::qa_m0_21;
    use crate::qa_m0_21_fixture;
    use crate::qa_m0_21_r2;
    use qa_m0_21::*;
    use qa_m0_21_fixture::*;
    use qa_m0_21_r2::*;
    use validation::negative_control;

    negative_control!(
        qa_leaky_control_beside_a_sound_one_of_the_same_name_fails_naming_the_test,
        "with the leaky control removed, the command passes, so the must-fail check must fail",
        expected = "a control that leaves `doubles` passing passed the command",
        {
            check_leaky_fails(&controls("dup_name", &["tests/a_leaky.rs"]));
        }
    );

    negative_control!(
    qa_control_under_another_name_does_not_pair,
    "with the misnamed control removed, the rightly named one pairs, so the must-fail check must fail",
    expected = "a test whose only control names another test passed",
    {
        check_misnamed_fails(&controls("misnamed", &["tests/misnamed.rs"]));
    }
);

    negative_control!(
        qa_unit_test_in_a_binary_target_pairs_with_its_control_in_tests,
        "with the control in tests/ removed, the must-pass check must fail",
        expected = "the binary's unit test did not pair with its control",
        {
            check_bin_target_pairs(&controls("bin_target", &["tests/controls.rs"]));
        }
    );

    negative_control!(
    qa_workspace_pairs_within_each_crate_and_skips_the_featureless_one,
    "with bare's uncontrolled test removed, the command passes, so the must-fail check must fail",
    expected = "a test paired with a control in another crate",
    {
        check_workspace_fails(&controls("workspace", &["bare/tests/doubles.rs"]));
    }
);

    negative_control!(
        qa_binary_only_crate_is_checked_and_passes,
        "with the control in tests/ removed, the must-pass check must fail",
        expected =
            "a binary-only crate whose one test has a discriminating control failed the command",
        {
            check_bin_only_passes(&controls("bin_only", &["tests/controls.rs"]));
        }
    );

    negative_control!(
        qa_controls_exist_only_under_the_feature,
        "under the feature the sound control compiles and runs, so the no-control check must fail",
        expected = "\"negative_control\" in:",
        {
            let copy = Copy::new("dup_name", &["tests/a_leaky.rs"]);
            let with = cargo_test(&copy, &["--features", "controls"]);
            assert!(
                with.ok,
                "cargo test with the feature failed:\n{}",
                with.all()
            );
            lacks(&with.stdout, "negative_control");
        }
    );
}

/// Every registered control, listed over the workspace; no doctests; a text block is not a doctest.
mod workspace_doctests {
    use crate::fixture_tree;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::{Mutex, PoisonError};
    use validation::spawn::Spawn;

    /// The workspace manifest (this crate is `crates/validation`).
    fn workspace_manifest() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml")
    }

    fn cargo() -> Command {
        Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
    }

    /// Held by each of this binary's cargo runs on the workspace, for the whole run (REQ-VAL-164, applied per R-227). A
    /// cargo run into the workspace's target replaces `debug/xtask` and `debug/qa_child` even when nothing is rebuilt.
    /// Those runs are all in this process (cargo test runs one test binary at a time), so running them one at a time means
    /// none replaces a binary another run's tests are spawning.
    /// They stay on the workspace's warm target: a target of their own builds cold inside one 300 s child.
    static WORKSPACE_RUN: Mutex<()> = Mutex::new(());

    /// `cargo test` on `manifest`'s package `package`, `cargo_args` before `--` and `harness_args` after: whether it
    /// succeeded, and its stdout.
    fn cargo_test_status(
        manifest: &Path,
        package: &str,
        cargo_args: &[&str],
        harness_args: &[&str],
    ) -> (bool, String) {
        let _run = (manifest == workspace_manifest())
            .then(|| WORKSPACE_RUN.lock().unwrap_or_else(PoisonError::into_inner));
        let mut command = cargo();
        if manifest != workspace_manifest() {
            // A fixture crate builds in a target directory of its own, kept across runs (R-231).
            command.env("CARGO_TARGET_DIR", manifest.with_file_name("target"));
        }
        let output = command
            .arg("test")
            .arg("--manifest-path")
            .arg(manifest)
            .args(["-p", package])
            .args(cargo_args)
            .arg("--")
            .args(harness_args)
            .timed_output()
            .expect("run cargo test");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() && stdout.is_empty() {
            // Nothing ran: a build or argument error, which no judgment below may read as a result.
            panic!(
                "cargo test -p {package} {cargo_args:?} -- {harness_args:?} did not run:\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        (output.status.success(), stdout)
    }

    /// As `cargo_test_status`, asserted successful; the stdout.
    fn cargo_test(
        manifest: &Path,
        package: &str,
        cargo_args: &[&str],
        harness_args: &[&str],
    ) -> String {
        let (ok, stdout) = cargo_test_status(manifest, package, cargo_args, harness_args);
        assert!(
            ok,
            "cargo test -p {package} {cargo_args:?} -- {harness_args:?} failed:\n{stdout}"
        );
        stdout
    }

    /// The test names in a libtest `--list` output (lines `<name>: test`).
    fn listed(stdout: &str) -> Vec<String> {
        stdout
            .lines()
            .filter_map(|line| line.strip_suffix(": test"))
            .map(str::to_owned)
            .collect()
    }

    /// `package` declares the `controls` feature (cargo refuses a feature a package does not declare) and has a direct
    /// dev-dependency on the workspace's `crates/validation`, by `cargo tree`'s dev edges.
    fn assert_declares_controls(package: &str) {
        let tree = |extra: &[&str]| {
            cargo()
                .args(["tree", "--manifest-path"])
                .arg(workspace_manifest())
                .args(["-p", package, "--prefix", "none"])
                .args(extra)
                .timed_output()
                .expect("run cargo tree")
        };
        let featured = tree(&["--features", "controls", "--depth", "0"]);
        assert!(
            featured.status.success(),
            "{package} declares no `controls` feature: {}",
            String::from_utf8_lossy(&featured.stderr)
        );
        let dev = tree(&["--edges", "dev", "--depth", "1"]);
        assert!(dev.status.success(), "cargo tree failed");
        // Without Windows' verbatim prefix, which `canonicalize` adds there and cargo tree never prints (REQ-TOOL-237).
        let validation_dir = validation::paths::plain(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .canonicalize()
                .unwrap(),
        );
        let wanted = format!("({})", validation_dir.display());
        let stdout = String::from_utf8_lossy(&dev.stdout);
        assert!(
            stdout
                .lines()
                .skip(1)
                .any(|l| l.starts_with("validation v") && l.contains(&wanted)),
            "{package} has no dev-dependency on {}:\n{stdout}",
            validation_dir.display()
        );
    }

    #[test]
    fn qa_m0_24_xtask_declares_controls_with_a_validation_dev_dependency() {
        assert_declares_controls("xtask");
    }

    validation::negative_control!(
        qa_m0_24_xtask_declares_controls_with_a_validation_dev_dependency,
        "gui, which has neither the feature nor the dev-dependency (R-187), checked the same way",
        expected = "gui declares no `controls` feature",
        assert_declares_controls("gui")
    );

    /// The doctests `cargo test --doc -- --list` lists for the package at `manifest`.
    fn doctests(manifest: &Path, package: &str) -> Vec<String> {
        listed(&cargo_test(manifest, package, &["--doc"], &["--list"]))
    }

    #[test]
    fn qa_m0_24_validation_lists_no_doctest() {
        let found = doctests(&workspace_manifest(), "validation");
        assert!(found.is_empty(), "validation lists doctests: {found:?}");
    }

    /// A one-file library crate in its own workspace under the target's temporary directory, whose one doc comment
    /// holds `fence` around a statement. One per fence, kept across runs with its own target directory, and written only
    /// where it changed (R-231).
    fn crate_with_fence(fence: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_24")
            .join(fence.replace(|c: char| !c.is_alphanumeric(), "_"));
        fixture_tree::write_tree(
        &dir,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"qa_m0_24_doc\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n"
                    .to_owned(),
            ),
            (
                "src/lib.rs",
                format!("//! {fence}\n//! assert_eq!(1 + 1, 2);\n//! ```\n\n/// {fence}\n/// let _ = 1;\n/// ```\npub fn f() {{}}\n"),
            ),
        ],
    );
        dir.join("Cargo.toml")
    }

    validation::negative_control!(
    qa_m0_24_validation_lists_no_doctest,
    "a crate whose examples are ```ignore blocks (control.rs's fence before R-208): rustdoc still lists them",
    expected = "the crate lists doctests",
    {
        let manifest = crate_with_fence("```ignore");
        let found = doctests(&manifest, "qa_m0_24_doc");
        assert!(found.is_empty(), "the crate lists doctests: {found:?}");
    }
);

    /// The known answer the check above relies on: a ```text block is not a doctest, a ```ignore one is.
    #[test]
    fn qa_m0_24_a_text_block_is_not_a_doctest() {
        let manifest = crate_with_fence("```text");
        let found = doctests(&manifest, "qa_m0_24_doc");
        assert!(
            found.is_empty(),
            "a ```text block is listed as a doctest: {found:?}"
        );
    }

    validation::negative_control!(
        qa_m0_24_a_text_block_is_not_a_doctest,
        "the same crate with ```rust blocks, which are doctests",
        expected = "the crate lists doctests",
        {
            let manifest = crate_with_fence("```rust");
            let found = doctests(&manifest, "qa_m0_24_doc");
            assert!(found.is_empty(), "the crate lists doctests: {found:?}");
        }
    );
}

/// A check lives once in a shared module that a test and its control both call.
mod shared_checks {
    use std::path::{Path, PathBuf};
    use validation::negative_control;

    /// A test file group REQ-VAL-157 names: qa's test files, their controls target, and the shared modules (paths from
    /// the workspace root).
    struct Group {
        tests: &'static [&'static str],
        controls: &'static str,
        supports: &'static [&'static str],
    }

    const GROUPS: &[Group] = &[
        Group {
            tests: &[
                "crates/validation/tests/qa_TASK-M0-04.rs",
                "crates/validation/tests/qa_TASK-M0-04_r2.rs",
            ],
            controls: "crates/validation/tests/qa_TASK-M0-04_controls.rs",
            supports: &[
                "crates/validation/tests/support/qa_m0_04.rs",
                "crates/validation/tests/support/qa_m0_04_r2.rs",
            ],
        },
        Group {
            tests: &[
                "crates/validation/tests/qa_TASK-M0-21.rs",
                "crates/validation/tests/qa_TASK-M0-21_r2.rs",
            ],
            controls: "crates/validation/tests/qa_TASK-M0-21_controls.rs",
            supports: &[
                "crates/validation/tests/support/qa_m0_21.rs",
                "crates/validation/tests/support/qa_m0_21_r2.rs",
                "crates/validation/tests/support/qa_m0_21_fixture.rs",
            ],
        },
    ];

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap()
    }

    /// A lexed source file: `code` is the text with comments and string/char literals blanked (same byte offsets);
    /// `literals` are each string literal's byte range and normalised contents.
    struct Src {
        name: String,
        code: Vec<u8>,
        literals: Vec<(usize, usize, String)>,
    }

    /// The group's files, read from the checkout.
    struct Loaded {
        tests: Vec<Src>,
        controls: Src,
        supports: Vec<Src>,
    }

    fn read(rel: &str) -> String {
        std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    }

    impl Group {
        fn load(&self) -> Loaded {
            Loaded {
                tests: self.tests.iter().map(|f| lex(f, &read(f))).collect(),
                controls: lex(self.controls, &read(self.controls)),
                supports: self.supports.iter().map(|f| lex(f, &read(f))).collect(),
            }
        }
    }

    fn is_ident(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    /// Drops `\`-newline continuations and their indentation, so a message split over lines compares whole.
    fn normalise(inner: &str) -> String {
        let mut out = String::new();
        let mut chars = inner.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' && chars.peek() == Some(&'\n') {
                chars.next();
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn lex(name: &str, text: &str) -> Src {
        let s = text.as_bytes();
        let mut code = s.to_vec();
        let mut literals = Vec::new();
        let blank = |code: &mut Vec<u8>, a: usize, b: usize| {
            for c in &mut code[a..b] {
                if *c != b'\n' {
                    *c = b' ';
                }
            }
        };
        let mut i = 0;
        while i < s.len() {
            let prev_ident = i > 0 && is_ident(s[i - 1]);
            if s[i..].starts_with(b"//") {
                let end = s[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(s.len(), |p| i + p);
                blank(&mut code, i, end);
                i = end;
            } else if s[i..].starts_with(b"/*") {
                let (mut depth, mut j) = (1, i + 2);
                while j < s.len() && depth > 0 {
                    if s[j..].starts_with(b"/*") {
                        depth += 1;
                        j += 2;
                    } else if s[j..].starts_with(b"*/") {
                        depth -= 1;
                        j += 2;
                    } else {
                        j += 1;
                    }
                }
                blank(&mut code, i, j);
                i = j;
            } else if !prev_ident
                && (s[i] == b'r' || (s[i] == b'b' && s.get(i + 1) == Some(&b'r')))
                && {
                    let k = if s[i] == b'b' { i + 2 } else { i + 1 };
                    let hashes = s[k..].iter().take_while(|&&c| c == b'#').count();
                    s.get(k + hashes) == Some(&b'"')
                }
            {
                let k = if s[i] == b'b' { i + 2 } else { i + 1 };
                let hashes = s[k..].iter().take_while(|&&c| c == b'#').count();
                let open = k + hashes + 1;
                let mut close = vec![b'"'];
                close.extend(std::iter::repeat_n(b'#', hashes));
                let at = s[open..]
                    .windows(close.len())
                    .position(|w| w == close.as_slice())
                    .map(|p| open + p)
                    .unwrap_or_else(|| panic!("{name}: unterminated raw string at byte {i}"));
                let end = at + close.len();
                literals.push((i, end, text[open..at].to_owned()));
                blank(&mut code, i, end);
                i = end;
            } else if s[i] == b'"' || (!prev_ident && s[i] == b'b' && s.get(i + 1) == Some(&b'"')) {
                let open = if s[i] == b'b' { i + 2 } else { i + 1 };
                let mut j = open;
                while s[j] != b'"' {
                    j += if s[j] == b'\\' { 2 } else { 1 };
                }
                literals.push((i, j + 1, normalise(&text[open..j])));
                blank(&mut code, i, j + 1);
                i = j + 1;
            } else if s[i] == b'\'' {
                // A char literal ('x', '\n', '\''), else a lifetime or label.
                if s.get(i + 1) == Some(&b'\\') {
                    let end = i + 2 + s[i + 2..].iter().position(|&c| c == b'\'').unwrap() + 1;
                    let end = if end == i + 3 { i + 4 } else { end }; // '\''
                    blank(&mut code, i, end);
                    i = end;
                } else if s.get(i + 2) == Some(&b'\'') {
                    blank(&mut code, i, i + 3);
                    i += 3;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        Src {
            name: name.to_owned(),
            code,
            literals,
        }
    }

    /// Byte offsets where `token` starts in code, not preceded by an identifier character.
    fn find_all(code: &[u8], token: &str) -> Vec<usize> {
        let t = token.as_bytes();
        (0..code.len().saturating_sub(t.len() - 1))
            .filter(|&i| &code[i..i + t.len()] == t && (i == 0 || !is_ident(code[i - 1])))
            .collect()
    }

    /// The index just past the bracket matching the one at `open`.
    fn matching(code: &[u8], open: usize) -> usize {
        let (o, c) = (code[open], if code[open] == b'(' { b')' } else { b'}' });
        let mut depth = 0;
        for (k, &b) in code.iter().enumerate().skip(open) {
            if b == o {
                depth += 1;
            } else if b == c {
                depth -= 1;
                if depth == 0 {
                    return k + 1;
                }
            }
        }
        panic!("unbalanced bracket at byte {open}")
    }

    const ASSERTS: &[&str] = &[
        "assert!(",
        "assert_eq!(",
        "assert_ne!(",
        "panic!(",
        "unreachable!(",
    ];

    /// The argument ranges of every assertion macro in `range`.
    fn assertions(src: &Src, range: (usize, usize)) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for m in ASSERTS {
            for at in find_all(&src.code[..range.1], m) {
                if at >= range.0 {
                    let open = at + m.len() - 1;
                    out.push((open, matching(&src.code, open)));
                }
            }
        }
        out
    }

    /// The messages of every assertion in the file (string literals inside an assertion macro's arguments).
    fn messages(src: &Src) -> Vec<String> {
        let calls = assertions(src, (0, src.code.len()));
        src.literals
            .iter()
            .filter(|(a, _, _)| calls.iter().any(|&(o, c)| *a > o && *a < c))
            .map(|(_, _, t)| t.clone())
            .collect()
    }

    /// A message's fixed words: the text before its first placeholder, trailing `:`, newlines and spaces removed.
    fn stem(message: &str) -> String {
        let head = message.split('{').next().unwrap_or_default();
        head.trim_end_matches([':', ' ', '\n'])
            .trim_end_matches("\\n")
            .trim_end_matches([':', ' '])
            .to_owned()
    }

    /// The shortest stem compared: shorter ones ("child failed") are too generic to name a copied check.
    const MIN_STEM: usize = 12;

    /// REQ-VAL-157's "no check body is copied between qa's test files and the controls targets": no assertion in the
    /// controls target carries a message whose fixed words are those of an assertion in qa's test files or the shared
    /// modules (a copied check keeps its message, as every pre-TASK-M0-27 copy did, reworded or not).
    fn check_no_copied_message(g: &Loaded) {
        let theirs: Vec<String> = g
            .tests
            .iter()
            .chain(&g.supports)
            .flat_map(messages)
            .map(|m| stem(&m))
            .filter(|s| s.len() >= MIN_STEM)
            .collect();
        for mine in messages(&g.controls) {
            let s = stem(&mine);
            if s.len() < MIN_STEM {
                continue;
            }
            if let Some(t) = theirs.iter().find(|t| t.contains(s.as_str())) {
                panic!(
                "{} copies the check message {mine:?} (qa's check: {t:?}) instead of calling the shared module",
                g.controls.name
            );
            }
        }
    }

    /// The body range of `fn name(` in `src`, if defined there.
    fn body(src: &Src, name: &str) -> Option<(usize, usize)> {
        let at = *find_all(&src.code, &format!("fn {name}(")).first()?;
        let open = at + src.code[at..].iter().position(|&c| c == b'{')?;
        Some((open, matching(&src.code, open)))
    }

    /// Whether `range` of `src` calls `name(` (not its definition).
    fn calls(src: &Src, range: (usize, usize), name: &str) -> bool {
        find_all(&src.code[..range.1], &format!("{name}("))
            .into_iter()
            .any(|at| at >= range.0 && !src.code[..at].ends_with(b"fn "))
    }

    /// The shared checks: `pub fn`s of the support modules whose own body holds an assertion.
    fn shared_checks(g: &Loaded) -> Vec<String> {
        let mut out = Vec::new();
        for src in &g.supports {
            for at in find_all(&src.code, "pub fn ") {
                let rest = &src.code[at + 7..];
                let len = rest.iter().take_while(|&&c| is_ident(c)).count();
                let name = String::from_utf8_lossy(&rest[..len]).into_owned();
                if let Some(b) = body(src, &name) {
                    if !assertions(src, b).is_empty() {
                        out.push(name);
                    }
                }
            }
        }
        out
    }

    /// REQ-VAL-157's "each control calls the same check its test does": every `negative_control!` in the controls target
    /// names a test in qa's files, and its body calls a shared check that the test's body calls too.
    fn check_controls_call_their_tests_check(g: &Loaded) {
        let shared = shared_checks(g);
        let c = &g.controls;
        let sites = find_all(&c.code, "negative_control!(");
        assert!(!sites.is_empty(), "{}: no negative_control! found", c.name);
        for at in sites {
            let open = at + "negative_control!".len();
            let end = matching(&c.code, open);
            let head = &c.code[open + 1..end];
            let skip = head.iter().take_while(|b| b.is_ascii_whitespace()).count();
            let len = head[skip..].iter().take_while(|&&b| is_ident(b)).count();
            let test = String::from_utf8_lossy(&head[skip..skip + len]).into_owned();
            let (file, range) = g
                .tests
                .iter()
                .find_map(|t| body(t, &test).map(|r| (t, r)))
                .unwrap_or_else(|| {
                    panic!("{}: control `{test}` names no test in qa's files", c.name)
                });
            let common: Vec<&String> = shared
                .iter()
                .filter(|f| calls(c, (open, end), f) && calls(file, range, f))
                .collect();
            assert!(
            !common.is_empty(),
            "{}: control `{test}` calls no shared check its test calls (shared checks: {shared:?})",
            c.name
        );
        }
    }

    #[test]
    fn qa_m0_27_no_check_message_is_copied_into_a_controls_target() {
        for g in GROUPS {
            check_no_copied_message(&g.load());
        }
    }

    #[test]
    fn qa_m0_27_each_control_calls_the_shared_check_its_test_calls() {
        for g in GROUPS {
            let loaded = g.load();
            assert!(
                !shared_checks(&loaded).is_empty(),
                "{}: no shared check found in {:?}",
                g.controls,
                g.supports
            );
            check_controls_call_their_tests_check(&loaded);
        }
    }

    /// The pre-TASK-M0-27 shape of a control (from `qa_TASK-M0-21_controls.rs` before this task): the test's check
    /// copied inline, its message reworded to `{all}`, calling no shared check.
    #[cfg(feature = "controls")]
    const COPIED_CONTROL: &str = r#"
negative_control!(
    qa_control_under_another_name_does_not_pair,
    "with the misnamed control removed, the rightly named one pairs, so the must-fail check must fail",
    expected = "a test whose only control names another test passed",
    {
        let (ok, all) = controls("misnamed", "tests/misnamed.rs");
        assert!(!ok, "a test whose only control names another test passed:\n{all}");
    }
);
"#;

    /// The M0-21 group with `COPIED_CONTROL` appended to its controls target.
    #[cfg(feature = "controls")]
    fn with_copied_control() -> Loaded {
        let g = &GROUPS[1];
        let text = read(g.controls) + COPIED_CONTROL;
        Loaded {
            controls: lex(g.controls, &text),
            ..g.load()
        }
    }

    negative_control!(
        qa_m0_27_no_check_message_is_copied_into_a_controls_target,
        "a control with its test's check copied inline must fail the no-copy check",
        expected = "copies the check message",
        check_no_copied_message(&with_copied_control())
    );

    negative_control!(
    qa_m0_27_each_control_calls_the_shared_check_its_test_calls,
    "a control with its test's check copied inline calls no shared check, so the both-call check must fail",
    expected = "control `qa_control_under_another_name_does_not_pair` calls no shared check its test calls",
    check_controls_call_their_tests_check(&with_copied_control())
);
}

/// The controls target copies no check; shader text lives in the shared module.
mod shared_checks_in_controls {
    use std::path::Path;
    use validation::negative_control;

    /// The file at `rel` (from the validation crate's root), read to a string.
    fn read(rel: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    /// `text` without its whole-line comments (`//`, `///`, `//!`).
    fn code(text: &str) -> String {
        text.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Each `negative_control!` in `text`: the test it names and its body (the text up to the macro call's closing `);`
    /// at the start of a line).
    fn controls_in(text: &str) -> Vec<(String, String)> {
        code(text)
            .split("negative_control!(")
            .skip(1)
            .map(|chunk| {
                let name: String = chunk
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let body = chunk.split("\n);").next().unwrap_or(chunk).to_owned();
                (name, body)
            })
            .collect()
    }

    /// The names of the `check_*` functions called in `text`.
    fn check_calls(text: &str) -> Vec<String> {
        let mut calls: Vec<String> = text
            .match_indices("check_")
            .filter(|(i, _)| {
                // A whole identifier, not the tail of one.
                !text[..*i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
            .filter_map(|(i, _)| {
                let ident: String = text[i..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                text[i + ident.len()..].starts_with('(').then_some(ident)
            })
            .collect();
        calls.sort();
        calls.dedup();
        calls
    }

    /// The body of the unit test `fn name()` in `src` (up to the end of the function at the `mod tests` indent).
    fn unit_test_body<'a>(src: &'a str, name: &str) -> Option<&'a str> {
        let start = src.find(&format!("fn {name}() {{"))?;
        let rest = &src[start..];
        Some(&rest[..rest.find("\n    }\n").unwrap_or(rest.len())])
    }

    /// The bodies of every `pub mod checks` in `src` (each up to the `mod tests` that follows it: a closing brace at
    /// column 0 also ends a line of the WGSL the module holds), joined.
    fn checks_modules(src: &str) -> String {
        let bodies: Vec<&str> = src
            .match_indices("pub mod checks {")
            .map(|(start, _)| {
                let rest = &src[start..];
                &rest[..rest.find("\nmod tests {").unwrap_or(rest.len())]
            })
            .collect();
        assert!(
            !bodies.is_empty(),
            "no `pub mod checks` in the unit tests' source"
        );
        bodies.join("\n")
    }

    /// REQ-VAL-158's first half: the controls target holds no assertion of its own, so no check body is copied into it;
    /// every check its controls run is called, not written there.
    fn check_no_check_copied_into(controls: &str) {
        let copied: Vec<String> = code(controls)
            .lines()
            .filter(|l| {
                ["assert!", "assert_eq!", "assert_ne!", "panic!("]
                    .iter()
                    .any(|m| l.contains(m))
            })
            .map(str::to_owned)
            .collect();
        assert!(
            copied.is_empty(),
            "the controls target copies a check:\n{}",
            copied.join("\n")
        );
    }

    /// REQ-VAL-158's second half: each control in the controls target names a unit test in `src`, and calls a check of the
    /// shared `checks` module that its test calls too, so it trips the test's own assertion.
    fn check_controls_call_their_tests_checks(src: &str, controls: &str) {
        let found = controls_in(controls);
        assert!(
            !found.is_empty(),
            "no negative_control! in the controls target"
        );
        let checks = checks_modules(src);
        let defined: Vec<String> = checks
            .match_indices("pub fn check_")
            .map(|(i, _)| {
                let s = &checks[i + "pub fn ".len()..];
                s[..s.find('(').unwrap_or(s.len())].to_owned()
            })
            .collect();
        for (name, body) in found {
            let test = unit_test_body(src, &name).unwrap_or_else(|| {
                panic!("control `{name}` names no unit test in gpu.rs or prop.rs")
            });
            let test_calls = check_calls(test);
            let common: Vec<String> = check_calls(&body)
                .into_iter()
                .filter(|c| test_calls.contains(c) && defined.contains(c))
                .collect();
            assert!(
            !common.is_empty(),
            "control `{name}` calls none of its test's shared checks (test calls {test_calls:?})"
        );
        }
    }

    /// The unit tests' source: `src/gpu.rs` and `src/prop.rs`, whose `checks` modules hold the shared checks.
    fn unit_tests_src() -> String {
        format!("{}\n{}", read("src/gpu.rs"), read("src/prop.rs"))
    }

    /// REQ-VAL-158: `tests/controls.rs` holds no copy of a `gpu` or `prop` unit-test check.
    #[test]
    fn qa_m0_28_controls_target_copies_no_check() {
        check_no_check_copied_into(&read("tests/controls.rs"));
    }

    negative_control!(
    qa_m0_28_controls_target_copies_no_check,
    "the controls target with a control that copies its test's assertion inline, as before TASK-M0-28",
    expected = "the controls target copies a check",
    check_no_check_copied_into(&format!(
        "{}\nnegative_control!(\n    gpu_backend_env_selects_backend,\n    \"d\",\n    expected = \"e\",\n    \
         assert_eq!(backend_from(Some(\"metal\")), Ok(wgpu::Backends::VULKAN), \"control: copied\")\n);\n",
        read("tests/controls.rs")
    ))
);

    /// REQ-VAL-158: every control in `tests/controls.rs` calls a check from `gpu::checks` or `prop::checks` that the unit
    /// test it names calls too.
    #[test]
    fn qa_m0_28_each_control_calls_its_tests_shared_check() {
        check_controls_call_their_tests_checks(&unit_tests_src(), &read("tests/controls.rs"));
    }

    negative_control!(
    qa_m0_28_each_control_calls_its_tests_shared_check,
    "a control of gpu_backend_env_selects_backend that calls a check its test does not",
    expected = "control `gpu_backend_env_selects_backend` calls none of its test's shared checks",
    check_controls_call_their_tests_checks(
        &unit_tests_src(),
        "negative_control!(\n    gpu_backend_env_selects_backend,\n    \"d\",\n    expected = \"e\",\n    \
         check_no_persistence(&Config::default())\n);\n"
    )
);

    /// qa's M0-04 test file and its controls target, and the implementer's controls target: none may hold shader text
    /// of its own (REQ-VAL-159).
    const SHADER_USERS: &[&str] = &[
        "tests/qa_TASK-M0-04.rs",
        "tests/qa_TASK-M0-04_controls.rs",
        "tests/controls.rs",
    ];

    /// The shared test-support module of qa's M0-04 files, which holds their shader text (REQ-VAL-159).
    const SHADER_MODULE: &str = "tests/support/qa_m0_04.rs";

    /// REQ-VAL-159: no file in `files` (name, text) holds WGSL; it takes its shader text from the shared module.
    fn check_no_shader_text_in(files: &[(&str, String)]) {
        for (name, text) in files {
            let wgsl: Vec<&str> = text
                .lines()
                .filter(|l| {
                    l.contains("@compute") || l.contains("@group(") || l.contains("@builtin(")
                })
                .collect();
            assert!(
                wgsl.is_empty(),
                "{name} holds shader text outside the shared module:\n{}",
                wgsl.join("\n")
            );
        }
    }

    /// REQ-VAL-159: every `run_wgsl(MODULE, "entry", …)` in `files` dispatches an entry point of a `pub const MODULE`
    /// in `shared`, so the test and its controls run one text; each file dispatches at least once.
    fn check_dispatches_resolve_in(files: &[(&str, String)], shared: &str) {
        for (name, text) in files {
            let text = code(text);
            let dispatches: Vec<(String, String)> = text
                .split("run_wgsl(")
                .skip(1)
                .map(|chunk| {
                    let module = chunk.split(',').next().unwrap_or("").trim().to_owned();
                    let entry = chunk.split('"').nth(1).unwrap_or("").to_owned();
                    (module, entry)
                })
                .collect();
            assert!(!dispatches.is_empty(), "{name} dispatches no shader");
            for (module, entry) in dispatches {
                let decl = format!("pub const {module}: &str = r\"");
                let at = shared.find(&decl).unwrap_or_else(|| {
                    panic!("{name}: `{module}` is not a shader of the shared module")
                });
                let body = &shared[at + decl.len()..];
                let body = &body[..body.find("\";").unwrap_or(body.len())];
                assert!(
                    body.contains(&format!("fn {entry}(")),
                    "{name}: entry `{entry}` of `{module}` is not in the shared module's text"
                );
            }
        }
    }

    fn shader_users() -> Vec<(&'static str, String)> {
        SHADER_USERS.iter().map(|f| (*f, read(f))).collect()
    }

    /// REQ-VAL-159: the shader text lives in the shared module only.
    #[test]
    fn qa_m0_28_no_shader_text_outside_the_shared_module() {
        check_no_shader_text_in(&shader_users());
    }

    negative_control!(
        qa_m0_28_no_shader_text_outside_the_shared_module,
        "qa's M0-04 controls target with its pre-TASK-M0-28 copy of the faulty kernels",
        expected = "tests/qa_TASK-M0-04_controls.rs holds shader text outside the shared module",
        {
            let mut files = shader_users();
            files[1].1.push_str(
            "\nconst FAULTY: &str = r\"\n@group(0) @binding(0) var<storage, read> input: array<u32>;\n\
             @compute @workgroup_size(64)\nfn skip_last(@builtin(global_invocation_id) id: vec3<u32>) {}\n\";\n",
        );
            check_no_shader_text_in(&files);
        }
    );

    /// REQ-VAL-159: qa's M0-04 test and its controls dispatch the shared module's shaders, each entry point found there.
    #[test]
    fn qa_m0_28_dispatched_shaders_are_the_shared_modules() {
        check_dispatches_resolve_in(&shader_users()[..2], &read(SHADER_MODULE));
    }

    negative_control!(
        qa_m0_28_dispatched_shaders_are_the_shared_modules,
        "the controls target dispatching a local copy of the faulty kernels, as before TASK-M0-28",
        expected = "`FAULTY` is not a shader of the shared module",
        {
            let mut files = shader_users();
            files[1].1.push_str(
                "\nfn f(h: &GpuHarness) { h.run_wgsl(FAULTY, \"skip_last\", &[&[1u32]]); }\n",
            );
            check_dispatches_resolve_in(&files[..2], &read(SHADER_MODULE));
        }
    );
}
