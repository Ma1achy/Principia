//! `cargo xtask lint constants` (dd_generation_root §3.8; REQ-SYS-001, REQ-SYS-005): it passes on this tree, and a
//! bare numeric `const` in `crates/kernel` fails it, naming the file and line; comments, strings, `const fn` and
//! constants read from the register are not findings; the register and the generated files are exempt; test code, an
//! item under `#[cfg(test)]` and every file of a module declared under it, is not read.

use std::fs;
use std::path::{Path, PathBuf};

use validation::negative_control;
use xtask::lint_constants::{check, exempt};

/// The lint finds nothing under `root`, skipping what it exempts: the register and the generated files (dd_generation_root
/// §3.8).
fn check_clean(root: &Path) {
    let found = check(root, &exempt().expect("exemptions listed")).expect("lint ran");
    assert!(
        found.is_empty(),
        "numeric constant(s) not read from the register: {found:?}"
    );
}

#[test]
fn lint_constants_passes_on_the_tree() {
    check_clean(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
}

/// A tree whose `crates/kernel/src/lib.rs` is `source`.
fn tree(name: &str, source: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let src = root.join("crates/kernel/src");
    fs::create_dir_all(&src).expect("tree created");
    fs::write(src.join("lib.rs"), source).expect("lib.rs written");
    root
}

const KERNEL: &str = r#"//! A kernel. // const IN_DOC: u32 = 1;
/* const IN_BLOCK: f64 = 2.0; */
const fn limit(x: &'static str) -> usize { x.len() + 3 }
const READ: u32 = ledger::constants::FGW_CAPACITY.number() as u32;
const TEXT: &str = "const IN_STRING: u32 = 4;";
pub struct Grid<const N: usize>;
"#;

#[test]
fn lint_constants_bare_const_in_kernel_fails_naming_file_and_line() {
    let root = tree(
        "lint_bare",
        &format!("{KERNEL}pub const BARE: f64 = 2e-3;\n"),
    );
    let found: Vec<String> = check(&root, &[])
        .expect("lint ran")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(found.len(), 1, "not exactly one finding: {found:?}");
    assert!(
        found[0].starts_with("crates/kernel/src/lib.rs:7: numeric constant `BARE`"),
        "{found:?}"
    );
}

negative_control!(
    lint_constants_passes_on_the_tree,
    "a tree with a bare numeric const must fail the clean check",
    expected = "numeric constant(s) not read from the register",
    check_clean(&tree("lint_control_bare", "static LIMIT: u16 = 65535;\n"))
);

negative_control!(
    lint_constants_bare_const_in_kernel_fails_naming_file_and_line,
    "comments, strings, const fn and register reads are not findings, so the finding check must fail on them",
    expected = "not exactly one finding",
    {
        let root = tree("lint_control_clean", KERNEL);
        let found = check(&root, &[]).expect("lint ran");
        assert_eq!(found.len(), 1, "not exactly one finding: {found:?}");
    }
);

/// A tree with a bare numeric `const` in `crates/kernel/src/payload/generated.rs`, the generator's kernel output.
fn generated_tree(name: &str) -> PathBuf {
    let root = tree(name, KERNEL);
    fs::create_dir_all(root.join("crates/kernel/src/payload")).expect("payload dir created");
    fs::write(
        root.join("crates/kernel/src/payload/generated.rs"),
        "pub const EMITTED: u32 = 0x7c00;\n",
    )
    .expect("generated.rs written");
    root
}

#[test]
fn lint_constants_exempts_the_generated_files() {
    let exempted = exempt().expect("exemptions listed");
    assert!(
        exempted.contains(&PathBuf::from("crates/kernel/src/payload/generated.rs")),
        "the kernel's generated file is not exempt: {exempted:?}"
    );
    check_clean(&generated_tree("lint_generated"));
}

negative_control!(
    lint_constants_exempts_the_generated_files,
    "the same generated file checked with only the register exempt must be a finding",
    expected = "numeric constant(s) not read from the register",
    {
        let root = generated_tree("lint_control_generated");
        let found =
            check(&root, &[PathBuf::from(xtask::lint_constants::REGISTER)]).expect("lint ran");
        assert!(
            found.is_empty(),
            "numeric constant(s) not read from the register: {found:?}"
        );
    }
);

/// A kernel whose `lib.rs` holds an inline module with a nested block, then a test module inline, with a numeric
/// `const` and an out-of-line module of its own (`src/tests/deep.rs`), and declares another out of line (`src/probe.rs`,
/// with `src/probe/inner.rs` beneath it), each holding a numeric `const` or `static`, under `attribute`; between the
/// two, right after the inline test module's `}`, a numeric `const` of its own. Beside them two modules that are not
/// test code: `src/real.rs`, with one numeric `const`, and `src/nest/mod.rs`, which declares the test module
/// `src/nest/t.rs` under `attribute`, with a numeric `const`.
fn test_tree(name: &str, attribute: &str) -> PathBuf {
    let root = tree(
        name,
        &format!(
            "pub mod real;\npub mod nest;\npub mod outer {{\n    pub fn f() {{}}\n}}\n{attribute}\nmod tests {{\n    \
             const N: usize = 3;\n    mod deep;\n}}\npub const AFTER: u32 = 6;\n{attribute}\n\
             #[allow(dead_code)]\nmod probe;\n"
        ),
    );
    let src = root.join("crates/kernel/src");
    for dir in ["tests", "probe", "nest"] {
        fs::create_dir_all(src.join(dir)).expect("module dir created");
    }
    for (file, text) in [
        ("real.rs", "pub const REAL: u32 = 5;\n".to_owned()),
        ("tests/deep.rs", "static Z: u8 = 1;\n".to_owned()),
        ("probe.rs", "mod inner;\nconst M: u32 = 4;\n".to_owned()),
        ("probe/inner.rs", "const I: f64 = 0.5;\n".to_owned()),
        ("nest/mod.rs", format!("{attribute}\nmod t;\n")),
        ("nest/t.rs", "const T: u32 = 7;\n".to_owned()),
    ] {
        fs::write(src.join(file), text).expect("module written");
    }
    root
}

/// Checks that the lint over `root` finds exactly `want`, as `file:line: name`.
fn check_finds(root: &Path, want: &[&str]) {
    let found: Vec<String> = check(root, &[])
        .expect("lint ran")
        .iter()
        .map(|f| format!("{}:{}: {}", xtask::repo_path(&f.path), f.line, f.name))
        .collect();
    assert_eq!(found, want, "the lint's findings are not the expected ones");
}

/// The findings of [`test_tree`]: the two numeric constants outside test code.
const NOT_TEST_CODE: [&str; 2] = [
    "crates/kernel/src/lib.rs:11: AFTER",
    "crates/kernel/src/real.rs:1: REAL",
];

#[test]
fn lint_constants_skips_test_code() {
    check_finds(&test_tree("lint_test_code", "#[cfg(test)]"), &NOT_TEST_CODE);
}

negative_control!(
    lint_constants_skips_test_code,
    "the same modules under another attribute are not test code, so their numbers must be findings",
    expected = "the lint's findings are not the expected ones",
    check_finds(
        &test_tree("lint_control_test_code", "#[cfg(feature = \"x\")]"),
        &NOT_TEST_CODE
    )
);

mod register {
    //! QA tests for TASK-M0-08's `cargo xtask lint constants`, written from REQ-SYS-001 and REQ-SYS-005 as the task's
    //! acceptance line and dd_generation_root §3.8 ("Reading a constant") state them: a numeric `const` or `static` in
    //! `crates/{kernel,ledger,engine}` not read from the register fails, naming file and line; the generated files and
    //! the register are exempt. Each test has a registered negative control (R-176).

    use std::fs;
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use xtask::lint_constants::{check, REGISTER};

    /// A fresh tree under the target's temp dir holding `files` (path relative to the root, contents).
    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("qa_m008_{name}"));
        let _ = fs::remove_dir_all(&root);
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("a parent")).expect("dirs created");
            fs::write(path, text).expect("file written");
        }
        root
    }

    /// The findings under `root` (the register excluded), each as `path:line:` followed by the constant's name.
    fn findings(root: &Path) -> Vec<(String, String)> {
        check(root, &[PathBuf::from(REGISTER)])
            .expect("the lint ran")
            .iter()
            .map(|f| {
                let text = f.to_string();
                let head = text.split(": ").next().unwrap_or("").to_string();
                (head, f.name.clone())
            })
            .collect()
    }

    /// Asserts the findings under `root` are exactly `expected` (as `path:line`, name), in any order.
    fn check_findings(root: &Path, expected: &[(&str, &str)]) {
        let mut got = findings(root);
        let mut want: Vec<(String, String)> = expected
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        got.sort();
        want.sort();
        assert_eq!(got, want, "the lint's findings are not the expected ones");
    }

    /// Numeric constants in each of the three crates, a nested module file, `build.rs`, a `static`, a negative literal,
    /// an associated const and a const whose line follows a multi-byte comment and a raw string with a quote in it.
    const KERNEL_NESTED: &str = "// é — ≤ ∞\n\
pub struct S;\n\
impl S {\n\
    pub const ASSOC: u32 = 1 << 4;\n\
}\n\
const RAW: &str = r#\"a \" b\"#;\n\
pub(crate) static NEG: f64 = -1.0;\n";

    fn bad_tree() -> PathBuf {
        tree(
            "bad",
            &[
                ("crates/kernel/src/lib.rs", "pub mod deep;\n"),
                ("crates/kernel/src/deep/mod.rs", KERNEL_NESTED),
                (
                    "crates/engine/src/lib.rs",
                    "\n\npub const E: [f64; 2] = [0.5, 2.0];\n",
                ),
                ("crates/ledger/src/other.rs", "const L: usize = 76;\n"),
                ("crates/ledger/build.rs", "fn main() {}\nconst B: u8 = 7;\n"),
                (REGISTER, "pub const IN_REGISTER: f64 = 65504.0;\n"),
            ],
        )
    }

    #[test]
    fn qa_lint_constants_names_file_and_line_in_every_linted_crate() {
        check_findings(
            &bad_tree(),
            &[
                ("crates/kernel/src/deep/mod.rs:4", "ASSOC"),
                ("crates/kernel/src/deep/mod.rs:7", "NEG"),
                ("crates/engine/src/lib.rs:3", "E"),
                ("crates/ledger/src/other.rs:1", "L"),
                ("crates/ledger/build.rs:2", "B"),
            ],
        );
    }

    negative_control!(
    qa_lint_constants_names_file_and_line_in_every_linted_crate,
    "a tree whose constants all read the register has no findings, so the expected-findings check must fail",
    expected = "the lint's findings are not the expected ones",
    check_findings(
        &tree(
            "clean",
            &[(
                "crates/kernel/src/lib.rs",
                "const R: f64 = ledger::constants::F16_FINITE_MAX.number();\n"
            )]
        ),
        &[("crates/kernel/src/lib.rs:1", "R")]
    )
);

    /// A constant read from the register but altered by a literal is not "read from the register".
    #[test]
    fn qa_lint_constants_flags_a_register_read_altered_by_a_literal() {
        check_findings(
            &tree(
                "altered",
                &[(
                    "crates/kernel/src/lib.rs",
                    "const HALF: f64 = ledger::constants::F16_FINITE_MAX.number() / 2.0;\n",
                )],
            ),
            &[("crates/kernel/src/lib.rs:1", "HALF")],
        );
    }

    negative_control!(
        qa_lint_constants_flags_a_register_read_altered_by_a_literal,
        "an unaltered register read is no finding, so the expected-finding check must fail",
        expected = "the lint's findings are not the expected ones",
        check_findings(
            &tree(
                "unaltered",
                &[(
                    "crates/kernel/src/lib.rs",
                    "const HALF: f64 = ledger::constants::F16_FINITE_MAX.number();\n"
                )]
            ),
            &[("crates/kernel/src/lib.rs:1", "HALF")]
        )
    );

    /// The lint on this workspace, through `cargo xtask lint constants`'s entry point: it passes (acceptance).
    #[test]
    fn qa_lint_constants_run_passes_on_the_workspace() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.toml");
        xtask::lint_constants::run(&manifest).expect("the lint fails on the tree");
    }

    negative_control!(
        qa_lint_constants_run_passes_on_the_workspace,
        "a workspace with a bare numeric const in kernel must fail the run",
        expected = "the lint fails on the tree",
        {
            let root = tree(
                "run_bad",
                &[
                    ("Cargo.toml", "[workspace]\n"),
                    ("crates/kernel/src/lib.rs", "const BARE: f64 = 2e-3;\n"),
                ],
            );
            xtask::lint_constants::run(&root.join("Cargo.toml"))
                .expect("the lint fails on the tree");
        }
    );
}

mod kernel_entry {
    //! QA tests for TASK-M0-10's change to `cargo xtask lint constants`, written from dd_generation_root §3.8 ("Reading a
    //! constant"): through the command's entry point (`run`), a numeric `const` in `crates/kernel` not read from the
    //! register fails the run; the generated files, among them the Rust emitter's `crates/kernel/src/payload/generated.rs`
    //! (TASK-M0-10 Deliverables), are exempt, "their numbers are emitted from the ledger". Each test has a registered
    //! negative control (R-176).

    use std::fs;
    use std::path::{Path, PathBuf};

    use validation::negative_control;

    /// A fresh workspace under the target's temp dir: a `Cargo.toml` plus `files` (path relative to the root, contents).
    /// Returns the manifest path, which is what `run` takes.
    fn workspace(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("qa_m010_{name}"));
        let _ = fs::remove_dir_all(&root);
        let manifest = root.join("Cargo.toml");
        fs::create_dir_all(&root).expect("root created");
        fs::write(&manifest, "[workspace]\n").expect("Cargo.toml written");
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("a parent")).expect("dirs created");
            fs::write(path, text).expect("file written");
        }
        manifest
    }

    const BARE: &str = "pub const BARE: u32 = 0x7c00;\n";
    const GENERATED: &str = "crates/kernel/src/payload/generated.rs";
    const HAND_WRITTEN: &str = "crates/kernel/src/payload/mod.rs";

    /// `run` refuses a workspace holding `BARE` at `path`.
    fn check_run_fails(path: &str) {
        let manifest = workspace(
            &format!("run_fails_{}", path.replace('/', "_")),
            &[(path, BARE)],
        );
        let err =
            xtask::lint_constants::run(&manifest).expect_err("the run passed a bare numeric const");
        assert!(
            err.contains("1 numeric constant(s)"),
            "the run's error does not count the one finding: {err}"
        );
    }

    #[test]
    fn qa_lint_constants_run_fails_on_a_bare_const_in_kernel() {
        check_run_fails(HAND_WRITTEN);
    }

    negative_control!(
    qa_lint_constants_run_fails_on_a_bare_const_in_kernel,
    "the same const in the exempt generated file is no finding, so the run passes and the check must fail",
    expected = "the run passed a bare numeric const",
    check_run_fails(GENERATED)
);

    /// `run` passes a workspace whose only numeric `const` is `BARE` at `path`.
    fn check_run_passes(path: &str) {
        let manifest = workspace(
            &format!("run_passes_{}", path.replace('/', "_")),
            &[(path, BARE)],
        );
        xtask::lint_constants::run(&manifest).expect("the run failed on an exempt file");
    }

    #[test]
    fn qa_lint_constants_run_exempts_the_generated_kernel_file() {
        check_run_passes(GENERATED);
    }

    negative_control!(
        qa_lint_constants_run_exempts_the_generated_kernel_file,
        "the same const in a hand-written kernel file is a finding, so the check must fail",
        expected = "the run failed on an exempt file",
        check_run_passes(HAND_WRITTEN)
    );
}

mod wrapped {
    //! QA tests for TASK-M1-18's change to `cargo xtask lint constants`, written from REQ-SYS-082 ("No number in
    //! crates/{kernel,ledger,engine} that is a register constant may be wrapped … to get past `cargo xtask lint constants`";
    //! "cargo xtask lint constants passes") and dd_generation_root §3.8, not from the implementation.
    //!
    //! The lint now skips test code. REQ-SYS-082's "the lint passes" means something only if that skip reaches no code the
    //! crate ships: a numeric `const` the crate compiles outside `cfg(test)` is still a finding when
    //! - `#[cfg(test)]` appears only in a comment or a string before it;
    //! - it follows a test-only item that ends with `;` (`use`), or whose signature holds `;` or nested braces;
    //! - it sits under `#[cfg(not(test))]`, which ships;
    //! - it sits in a module file whose name matches a test module declared elsewhere (a `#[cfg(test)] mod tests;` in
    //!   `src/a.rs` is `src/a/tests.rs`, never the crate root's `src/tests.rs`).
    //!
    //! Each test has a registered negative control (R-176).

    use std::fs;
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use xtask::lint_constants::{check, scan};

    /// Source whose numeric constants `SHIP_*` are compiled into the crate and `TEST_*` only under `cfg(test)`.
    const SOURCE: &str = r##"// #[cfg(test)]
const SHIP_AFTER_COMMENT: u32 = 1;
/* #[cfg(test)] */
const SHIP_AFTER_BLOCK: u32 = 2;
const LABEL: &str = "#[cfg(test)]";
const SHIP_AFTER_STRING: u32 = 3;
#[cfg(test)]
use std::fmt;
const SHIP_AFTER_USE: u32 = 4;
#[cfg(test)]
fn helper() -> [u8; 4] {
    const TEST_IN_FN: u8 = 7;
    if true { [TEST_IN_FN; 4] } else { [0; 4] }
}
const SHIP_AFTER_FN: u32 = 5;
#[cfg(test)]
#[derive(Debug)]
struct Probe {
    a: [u8; 2],
}
const SHIP_AFTER_STRUCT: u32 = 6;
#[cfg(not(test))]
const SHIP_NOT_TEST: u32 = 7;
#[cfg(test)]
const TEST_CONST: u32 = 8;
#[cfg(test)]
mod tests {
    const TEST_IN_MOD: f64 = 0.5;
    mod inner {
        static TEST_STATIC: u8 = 1;
    }
}
pub const SHIP_LAST: f64 = 2.5;
"##;

    /// The constants of [`SOURCE`] the crate ships, in order.
    const SHIPPED: [&str; 8] = [
        "SHIP_AFTER_COMMENT",
        "SHIP_AFTER_BLOCK",
        "SHIP_AFTER_STRING",
        "SHIP_AFTER_USE",
        "SHIP_AFTER_FN",
        "SHIP_AFTER_STRUCT",
        "SHIP_NOT_TEST",
        "SHIP_LAST",
    ];

    /// The lint's findings in `source` are exactly `want`, by name.
    fn check_scan(source: &str, want: &[&str]) {
        let found: Vec<String> = scan(source).into_iter().map(|(_, name)| name).collect();
        assert_eq!(
            found, want,
            "the lint's findings are not the shipped constants"
        );
    }

    #[test]
    fn qa_lint_constants_test_code_skip_reaches_no_shipped_constant() {
        check_scan(SOURCE, &SHIPPED);
    }

    negative_control!(
        qa_lint_constants_test_code_skip_reaches_no_shipped_constant,
        "a test-only constant is no finding, so expecting it among the shipped ones must fail",
        expected = "the lint's findings are not the shipped constants",
        check_scan(
            "#[cfg(test)]\nconst TEST_CONST: u32 = 8;\nconst SHIP: u32 = 1;\n",
            &["TEST_CONST", "SHIP"]
        )
    );

    /// A kernel tree: `src/lib.rs` declares `a` and `tests`; `src/a.rs` declares its test module `tests` under
    /// `#[cfg(test)]`. `src/tests.rs` is the crate root's module `tests`, declared without `cfg(test)`, so it ships;
    /// `src/a/tests.rs` is `a`'s test module.
    fn tree(name: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let src = root.join("crates/kernel/src");
        fs::create_dir_all(src.join("a")).expect("tree created");
        for (file, text) in [
            ("lib.rs", "pub mod a;\npub mod tests;\n"),
            ("a.rs", "#[cfg(test)]\nmod tests;\n"),
            ("tests.rs", "pub const SHIP_ROOT_TESTS: u32 = 1;\n"),
            ("a/tests.rs", "const TEST_A: u32 = 2;\n"),
        ] {
            fs::write(src.join(file), text).expect("file written");
        }
        root
    }

    /// The lint over `root` finds exactly `want`, as `file: name`.
    fn check_tree(root: &Path, want: &[&str]) {
        let found: Vec<String> = check(root, &[])
            .expect("lint ran")
            .iter()
            .map(|f| format!("{}: {}", xtask::repo_path(&f.path), f.name))
            .collect();
        assert_eq!(
            found, want,
            "the lint's findings are not the shipped module's"
        );
    }

    #[test]
    fn qa_lint_constants_test_module_is_resolved_from_its_declaring_file() {
        check_tree(
            &tree("qa_m1_18_lint_tree"),
            &["crates/kernel/src/tests.rs: SHIP_ROOT_TESTS"],
        );
    }

    negative_control!(
        qa_lint_constants_test_module_is_resolved_from_its_declaring_file,
        "a's test module is skipped, so expecting its constant as a finding must fail",
        expected = "the lint's findings are not the shipped module's",
        check_tree(
            &tree("qa_m1_18_lint_tree_control"),
            &[
                "crates/kernel/src/a/tests.rs: TEST_A",
                "crates/kernel/src/tests.rs: SHIP_ROOT_TESTS",
            ],
        )
    );
}
