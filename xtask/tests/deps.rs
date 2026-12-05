//! `cargo xtask deps` against the metadata fixtures (REQ-SYS-004): the workspace graph passes, and each
//! fixture that adds one forbidden edge fails, naming the edge and its dependency kind. And R-187's condition,
//! checked by compiling synthetic workspaces (R-191).

use std::path::PathBuf;
use std::process::Command;

// Synthetic workspaces are written only when their content changes (R-231).
#[path = "../../crates/validation/tests/support/fixture_tree.rs"]
mod fixture_tree;

use validation::paths::{escaped, slashed};
use validation::spawn::Spawn;
use xtask::deps::{check, DepKind, Edge, Metadata};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Runs `xtask deps --metadata <fixture>`; returns (success, stderr).
fn run_deps(name: &str) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["deps", "--metadata"])
        .arg(fixture(name))
        .timed_output()
        .expect("run xtask");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn assert_fails_naming(name: &str, expected: &str) {
    let (ok, stderr) = run_deps(name);
    assert!(
        !ok,
        "{name}: xtask deps passed, but the fixture has a forbidden edge"
    );
    assert!(
        stderr.contains(expected),
        "{name}: stderr does not name {expected:?}:\n{stderr}"
    );
    assert_eq!(
        stderr.matches("forbidden edge").count(),
        1,
        "{name}: expected exactly one forbidden edge:\n{stderr}"
    );
}

#[test]
fn deps_workspace_fixture_passes() {
    let (ok, stderr) = run_deps("metadata_workspace.json");
    assert!(ok, "the workspace graph fixture fails:\n{stderr}");
}

#[test]
fn deps_forbidden_kernel_to_engine_fails() {
    assert_fails_naming(
        "metadata_kernel_engine.json",
        "forbidden edge kernel → engine (normal dependency)",
    );
}

#[test]
fn deps_forbidden_engine_to_gui_fails() {
    assert_fails_naming(
        "metadata_engine_gui.json",
        "forbidden edge engine → gui (normal dependency)",
    );
}

#[test]
fn deps_forbidden_ledger_to_engine_fails() {
    assert_fails_naming(
        "metadata_ledger_engine.json",
        "forbidden edge ledger → engine (normal dependency)",
    );
}

#[test]
fn deps_forbidden_kernel_to_ledger_normal_fails_naming_kind() {
    assert_fails_naming(
        "metadata_kernel_ledger_normal.json",
        "forbidden edge kernel → ledger (normal dependency): kernel depends on no workspace crate but validation",
    );
}

#[test]
fn deps_workspace_fixture_kernel_has_no_workspace_dependency() {
    let metadata = Metadata::from_file(&fixture("metadata_workspace.json")).unwrap();
    let edges = metadata.edges().unwrap();
    assert!(
        !edges.iter().any(|e| e.from == "kernel"),
        "kernel must have no workspace dependency"
    );
    assert!(
        !edges.iter().any(|e| e.from == "ledger"),
        "ledger must have no workspace dependency"
    );
    // Non-workspace dependencies (xtask's serde, serde_json) are not edges.
    assert!(!edges.iter().any(|e| e.to.starts_with("serde")));
}

#[test]
fn deps_live_workspace_passes() {
    let edges = Metadata::from_cargo().unwrap().edges().unwrap();
    assert_eq!(
        check(&edges),
        vec![],
        "the workspace crate graph has a forbidden edge"
    );
}

fn edge(from: &str, to: &str, kind: DepKind) -> Edge {
    Edge {
        from: from.to_owned(),
        to: to.to_owned(),
        kind,
    }
}

fn forbidden(from: &str, to: &str, kind: DepKind) -> bool {
    !check(&[edge(from, to, kind)]).is_empty()
}

#[test]
fn deps_table_allows_the_crate_map_edges() {
    use DepKind::*;
    for (from, to, kind) in [
        ("render", "ledger", Normal),
        ("engine", "ledger", Normal),
        ("engine", "kernel", Normal),
        ("engine", "render", Normal),
        ("gui", "engine", Normal),
        ("prin", "engine", Normal),
        ("validation", "ledger", Normal),
        ("validation", "kernel", Normal),
        ("validation", "engine", Normal),
        ("validation", "render", Normal),
        ("xtask", "ledger", Normal),
        ("xtask", "engine", Normal),
        ("engine", "validation", Dev),
        ("xtask", "validation", Dev),
        ("prin", "validation", Dev),
        ("render", "validation", Dev),
        ("kernel", "validation", Dev),
        ("ledger", "validation", Dev),
    ] {
        assert!(
            !forbidden(from, to, kind),
            "{from} → {to} ({kind}) should be allowed"
        );
    }
}

#[test]
fn deps_table_forbids_edges_outside_the_crate_map() {
    use DepKind::*;
    for (from, to, kind) in [
        ("kernel", "ledger", Dev),
        ("kernel", "ledger", Build),
        ("kernel", "render", Build),
        ("ledger", "kernel", Build),
        ("render", "engine", Normal),
        ("validation", "gui", Normal),
        ("prin", "gui", Normal),
        ("gui", "kernel", Normal),
        ("prin", "kernel", Normal),
        ("engine", "validation", Normal),
        ("engine", "validation", Build),
        ("engine", "xtask", Normal),
        ("ledger", "xtask", Normal),
        ("engine", "prin", Normal),
        ("gui", "validation", Dev),
        ("validation", "prin", Normal),
        ("kernel", "validation", Normal),
        ("ledger", "validation", Build),
    ] {
        assert!(
            forbidden(from, to, kind),
            "{from} → {to} ({kind}) should be forbidden"
        );
    }
}

/// R-187, which closes RQ-129: kernel and ledger may take validation as a dev-dependency, never as a normal or
/// build dependency; gui never depends on validation; validation never depends on prin.
#[test]
fn deps_applies_r_187_to_the_validation_edges() {
    use DepKind::*;
    for from in ["kernel", "ledger"] {
        // Allowed: the dev-dependency. It is also the control for the two failing kinds below.
        assert_eq!(
            check(&[edge(from, "validation", Dev)]),
            vec![],
            "{from} → validation (dev) is allowed (R-187)"
        );
        for kind in [Normal, Build] {
            let violations = check(&[edge(from, "validation", kind)]);
            assert_eq!(
                violations.len(),
                1,
                "{from} → validation ({kind}) should be forbidden"
            );
            assert!(
                violations[0].rule.contains("dev-dependency"),
                "{}",
                violations[0].rule
            );
        }
    }
    // gui → validation fails in every kind. Control: the same dev edge from engine passes.
    assert!(!forbidden("engine", "validation", Dev));
    for kind in [Normal, Dev, Build] {
        let violations = check(&[edge("gui", "validation", kind)]);
        assert_eq!(
            violations.len(),
            1,
            "gui → validation ({kind}) should be forbidden"
        );
        assert!(
            violations[0].rule.contains("R-187"),
            "{}",
            violations[0].rule
        );
    }
    // validation → prin fails in every kind. Control: validation → engine passes.
    assert!(!forbidden("validation", "engine", Normal));
    for kind in [Normal, Dev, Build] {
        let violations = check(&[edge("validation", "prin", kind)]);
        assert_eq!(
            violations.len(),
            1,
            "validation → prin ({kind}) should be forbidden"
        );
        assert!(
            violations[0].rule.contains("R-187"),
            "{}",
            violations[0].rule
        );
    }
}

fn metadata_json(dep: &str) -> Metadata {
    let doc = format!(
        r#"{{"workspace_members": ["path+file:///ws/crates/engine#0.1.0", "path+file:///ws/crates/gui#0.1.0"],
            "packages": [
              {{"name": "engine", "id": "path+file:///ws/crates/engine#0.1.0",
                "manifest_path": "/ws/crates/engine/Cargo.toml", "dependencies": [{dep}]}},
              {{"name": "gui", "id": "path+file:///ws/crates/gui#0.1.0",
                "manifest_path": "/ws/crates/gui/Cargo.toml", "dependencies": []}}]}}"#
    );
    Metadata::from_json(doc.as_bytes()).unwrap()
}

/// REQ-SYS-004 constrains workspace edges. A registry package, or a path package outside the workspace, that
/// shares a member's name is not one.
#[test]
fn deps_a_dependency_that_only_shares_a_member_name_is_not_an_edge() {
    let registry = r#"{"name": "gui", "kind": null, "source": "registry+https://github.com/rust-lang/crates.io-index"}"#;
    assert_eq!(metadata_json(registry).edges().unwrap(), vec![]);
    let elsewhere = r#"{"name": "gui", "kind": null, "source": null, "path": "/elsewhere/gui"}"#;
    assert_eq!(metadata_json(elsewhere).edges().unwrap(), vec![]);
}

#[test]
fn deps_a_fixture_skips_the_compile_check_and_says_so() {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["deps", "--metadata"])
        .arg(fixture("metadata_workspace.json"))
        .timed_output()
        .expect("run xtask");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("compile check skipped"), "{stdout}");
}

/// Metadata for kernel, ledger and validation under `root`, each with its library target at `lib` (relative to the
/// crate; none if `None`). For the target check, which reads the metadata only.
fn target_metadata(case: &str, lib: Option<&str>) -> Metadata {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("deps_targets")
        .join(case);
    // Escaped for the JSON strings it is spliced into: a Windows path's `\` is an escape there (REQ-TOOL-237).
    let ws = escaped(&root);
    let package = |name: &str| {
        let targets = lib.map_or(String::new(), |lib| {
            format!(r#", "targets": [{{"kind": ["lib"], "src_path": "{ws}/crates/{name}/{lib}"}}]"#)
        });
        format!(
            r#"{{"name": "{name}", "id": "path+file://{ws}/crates/{name}#0.1.0",
                "manifest_path": "{ws}/crates/{name}/Cargo.toml", "dependencies": []{targets}}}"#
        )
    };
    let doc = format!(
        r#"{{"workspace_members": ["path+file://{ws}/crates/ledger#0.1.0", "path+file://{ws}/crates/kernel#0.1.0",
             "path+file://{ws}/crates/validation#0.1.0"],
            "packages": [{}, {}, {}]}}"#,
        package("ledger"),
        package("kernel"),
        package("validation")
    );
    Metadata::from_json(doc.as_bytes()).unwrap()
}

/// A kernel or ledger library target outside src/ (`[lib] path = "lib/lib.rs"`) fails, naming the crate (R-187,
/// R-191).
#[test]
fn deps_a_kernel_or_ledger_lib_outside_src_fails() {
    let err = target_metadata("outside", Some("lib/lib.rs"))
        .check_targets(true)
        .unwrap_err();
    assert!(
        err.contains("ledger: its lib target is at ") && err.contains("R-191"),
        "{err}"
    );
}

/// The workspace must have its targets to check: metadata without kernel's and ledger's targets is an error, not a
/// silent pass.
#[test]
fn deps_missing_targets_are_an_error_for_a_workspace() {
    let metadata = target_metadata("no_targets", None);
    let err = metadata.check_targets(true).unwrap_err();
    assert!(err.contains("no library or binary target"), "{err}");
}

/// The compile check runs on real cargo workspaces: a synthetic one with ledger, kernel and validation, each tiny. `dev` lists
/// the crates that take validation as a dev-dependency; `files` (paths relative to the workspace root) are written
/// last, over the defaults. Only files whose content changed are written, and `<root>/target` is kept across runs, so a
/// warm run rebuilds nothing of the workspace's own (R-231).
fn cargo_workspace(case: &str, dev: &[&str], files: &[(&str, &str)]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("deps_r191")
        .join(case);
    let package = |name: &str, extra: &str| {
        let dev_dep = if dev.contains(&name) {
            "\n[dev-dependencies]\nvalidation = { path = \"../validation\" }\n"
        } else {
            ""
        };
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}{dev_dep}")
    };
    let mut all: Vec<(String, String)> = vec![
        (
            "Cargo.toml".into(),
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/ledger\", \"crates/kernel\", \"crates/validation\"]\n"
                .into(),
        ),
        ("crates/ledger/Cargo.toml".into(), package("ledger", "")),
        ("crates/ledger/src/lib.rs".into(), "pub fn ledger() {}\n".into()),
        ("crates/kernel/Cargo.toml".into(), package("kernel", "")),
        ("crates/kernel/src/lib.rs".into(), "pub fn kernel() {}\n".into()),
        (
            "crates/validation/Cargo.toml".into(),
            package("validation", "\n[dependencies]\nledger = { path = \"../ledger\" }\nkernel = { path = \"../kernel\" }\n"),
        ),
        ("crates/validation/src/lib.rs".into(), "pub struct Harness;\n".into()),
    ];
    all.extend(files.iter().map(|(p, t)| (p.to_string(), t.to_string())));
    fixture_tree::write_tree(&root, &all);
    root
}

/// Every cargo run on a synthetic workspace at `root` builds in `<root>/target`, its own directory, kept with the
/// workspace, and never in the outer build's, which an inherited `CARGO_TARGET_DIR` would have every test share (R-208).
fn own_target<'a>(command: &'a mut Command, root: &std::path::Path) -> &'a mut Command {
    command.env("CARGO_TARGET_DIR", root.join("target"))
}

/// Runs `xtask deps --manifest-path <root>/Cargo.toml`; returns (success, stdout, stderr).
fn run_workspace(root: &std::path::Path) -> (bool, String, String) {
    run_workspace_in(root, &root.join("target"))
}

/// `run_workspace`, with `CARGO_TARGET_DIR` at `target`.
fn run_workspace_in(root: &std::path::Path, target: &std::path::Path) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["deps", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", target)
        .timed_output()
        .expect("run xtask");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (
        output.status.success(),
        text(&output.stdout),
        text(&output.stderr),
    )
}

/// The control for each failing case: with the dev-dependency, the same workspace compiles its tests, so the use is
/// real and it is removing the dev-dependency, not a broken fixture, that fails the check.
fn assert_compiles_with_the_dependency(root: &std::path::Path, krate: &str) {
    let output = own_target(&mut Command::new(env!("CARGO")), root)
        .args([
            "check",
            "--offline",
            "--tests",
            "-p",
            krate,
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .timed_output()
        .expect("run cargo check");
    assert!(
        output.status.success(),
        "control: {krate} fails to compile with validation:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Asserts that `xtask deps` fails on `root`, citing R-187 and R-191 and showing the compiler's error at `file`
/// (relative to the workspace root, not the copy), and that its control compiles.
fn assert_fails_to_compile(case: &str, root: &std::path::Path, krate: &str, file: &str) {
    let (ok, _, stderr) = run_workspace(root);
    assert!(
        !ok,
        "{case}: a unit test in {krate} src/ that uses validation passes xtask deps"
    );
    assert!(
        stderr.contains("R-187, R-191"),
        "{case}: stderr does not cite R-187 and R-191:\n{stderr}"
    );
    assert!(
        stderr.contains("error[E04"),
        "{case}: stderr does not show the compiler's error:\n{stderr}"
    );
    assert!(
        slashed(&stderr).contains(file),
        "{case}: stderr does not name {file}:\n{stderr}"
    );
    assert_compiles_with_the_dependency(root, krate);
}

const UNIT_TEST: &str =
    "pub fn f() {}\n\n#[cfg(test)]\nmod tests {\n    use validation::Harness;\n\n    \
                         #[test]\n    fn t() {\n        let _ = Harness;\n    }\n}\n";
const INTEGRATION_TEST: &str =
    "use validation::Harness;\n\n#[test]\nfn t() {\n    let _ = Harness;\n}\n";

/// R-187, R-191: in kernel and ledger, a unit test in src/ that uses validation fails `xtask deps`, showing the
/// compiler's error. Controls: the same workspace compiles with the dev-dependency, and the same use as an
/// integration test in tests/ passes.
#[test]
fn deps_a_unit_test_using_validation_fails_and_an_integration_test_passes() {
    for krate in ["kernel", "ledger"] {
        let lib = format!("crates/{krate}/src/lib.rs");
        let tests = format!("crates/{krate}/tests/uses.rs");
        let root = cargo_workspace(&format!("{krate}_unit"), &[krate], &[(&lib, UNIT_TEST)]);
        assert_fails_to_compile(krate, &root, krate, &lib);

        let root = cargo_workspace(
            &format!("{krate}_integration"),
            &[krate],
            &[(&tests, INTEGRATION_TEST)],
        );
        let (ok, stdout, stderr) = run_workspace(&root);
        assert!(
            ok,
            "{krate}: an integration test that uses validation fails xtask deps:\n{stderr}"
        );
        assert!(
            stdout.contains(&format!("compile check passed: {krate} compiles")),
            "{krate}: {stdout}"
        );
        assert_compiles_with_the_dependency(&root, krate);
    }
}

/// R-191: every route by which a kernel unit test can reach validation fails to compile without it: an alias, a
/// macro, and a file outside src/ brought in by `#[path]` or `include!`. The token scan these replace was bypassed by
/// each (R-189, R-190). Control: each workspace compiles with the dev-dependency (`assert_fails_to_compile`).
#[test]
fn deps_every_route_to_validation_from_a_unit_test_fails() {
    /// One route: the kernel lib.rs that takes it, an optional extra file (path, contents) it brings in, and the
    /// file the compiler's error must name.
    struct Route {
        name: &'static str,
        lib_rs: &'static str,
        extra_file: Option<(&'static str, &'static str)>,
        error_file: &'static str,
    }
    let outside = ("crates/kernel/outside/t.rs", INTEGRATION_TEST);
    let routes = [
        Route {
            name: "alias",
            lib_rs: "#[cfg(test)]\nuse validation as v;\n\n#[cfg(test)]\n#[test]\nfn t() {\n    let _ = v::Harness;\n}\n",
            extra_file: None,
            error_file: "crates/kernel/src/lib.rs",
        },
        Route {
            name: "macro",
            lib_rs: "macro_rules! from {\n    ($k:ident) => {\n        #[cfg(test)]\n        #[test]\n        fn t() {\n            \
             let _ = $k::Harness;\n        }\n    };\n}\n\nfrom!(validation);\n",
            extra_file: None,
            error_file: "crates/kernel/src/lib.rs",
        },
        Route {
            name: "path",
            lib_rs: "#[cfg(test)]\n#[path = \"../outside/t.rs\"]\nmod t;\n",
            extra_file: Some(outside),
            error_file: "outside/t.rs",
        },
        Route {
            name: "include",
            lib_rs: "#[cfg(test)]\nmod t {\n    include!(\"../outside/t.rs\");\n}\n",
            extra_file: Some(outside),
            error_file: "outside/t.rs",
        },
    ];
    for route in routes {
        let mut files = vec![("crates/kernel/src/lib.rs", route.lib_rs)];
        files.extend(route.extra_file);
        let root = cargo_workspace(&format!("route_{}", route.name), &["kernel"], &files);
        assert_fails_to_compile(route.name, &root, "kernel", route.error_file);
    }
}

/// R-192, R-194: the compile check builds with `--all-features`, so a kernel unit test behind a feature (`x`, off by
/// default) that uses validation fails, and only that feature set sees it.
#[test]
fn deps_a_unit_test_behind_a_feature_using_validation_fails() {
    let manifest = "[package]\nname = \"kernel\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[features]\nx = []\n\n\
                    [dev-dependencies]\nvalidation = { path = \"../validation\" }\n";
    let with_use = "pub fn f() {}\n\n#[cfg(all(test, feature = \"x\"))]\nmod tests {\n    #[test]\n    fn t() {\n        \
                    let _ = validation::Harness;\n    }\n}\n";
    let lib = "crates/kernel/src/lib.rs";
    let toml = "crates/kernel/Cargo.toml";

    let root = cargo_workspace("feature_unit", &[], &[(toml, manifest), (lib, with_use)]);
    let (ok, _, stderr) = run_workspace(&root);
    assert!(
        !ok,
        "a kernel unit test behind feature x that uses validation passes xtask deps"
    );
    assert!(
        stderr.contains("R-194") && stderr.contains("with --all-features in the dev profile"),
        "stderr does not name --all-features in the dev profile and cite R-194:\n{stderr}"
    );
    assert!(
        stderr.contains("error[E04") && slashed(&stderr).contains(lib),
        "stderr does not show the compiler's error:\n{stderr}"
    );
}

/// A kernel manifest with the validation dev-dependency and the given `[features]` table.
fn kernel_manifest(features: &str) -> String {
    format!(
        "[package]\nname = \"kernel\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[features]\n{features}\n\
         [dev-dependencies]\nvalidation = {{ path = \"../validation\" }}\n"
    )
}

/// validation's manifest, taking kernel without its default features.
const VALIDATION_WITHOUT_KERNEL_DEFAULTS: &str = "[package]\nname = \"validation\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
     [dependencies]\nledger = { path = \"../ledger\" }\nkernel = { path = \"../kernel\", default-features = false }\n";

/// A kernel lib whose unit test sits under `#[cfg(all(test, <gate>))]`, with or without a use of validation.
fn gated_unit_test(gate: &str, uses: bool) -> String {
    let body = if uses {
        "let _ = validation::Harness;"
    } else {
        ""
    };
    format!("pub fn f() {{}}\n\n#[cfg(all(test, {gate}))]\nmod tests {{\n    #[test]\n    fn t() {{\n        {body}\n    }}\n}}\n")
}

/// `assert_gated_unit_test_fails`'s run: the premise checked, `xtask deps` on the workspace whose kernel unit test
/// under `gate` uses validation; whether it passed, and its stderr.
fn run_gated_unit_test(
    case: &str,
    features: &str,
    gate: &str,
    premise_args: &[&str],
    extra: &[(&str, &str)],
) -> (bool, String) {
    let toml = "crates/kernel/Cargo.toml";
    let lib = "crates/kernel/src/lib.rs";
    let manifest = kernel_manifest(features);

    let mut files = vec![(toml, manifest.as_str())];
    files.extend_from_slice(extra);
    let with_use = gated_unit_test(gate, true);
    let root = cargo_workspace(
        case,
        &[],
        &[files.as_slice(), &[(lib, with_use.as_str())]].concat(),
    );
    let premise = own_target(&mut Command::new(env!("CARGO")), &root)
        .args([
            "test",
            "--offline",
            "--lib",
            "-p",
            "kernel",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .args(premise_args)
        .timed_output()
        .expect("run cargo test");
    let stdout = String::from_utf8_lossy(&premise.stdout);
    assert!(
        premise.status.success() && stdout.contains("test tests::t ... ok"),
        "{case}: premise: cargo test {premise_args:?} does not run the unit test:\n{stdout}{}",
        String::from_utf8_lossy(&premise.stderr)
    );
    let (ok, _, stderr) = run_workspace(&root);
    (ok, stderr)
}

/// `assert_gated_unit_test_fails`'s check of the run: it failed, naming `expected` and R-194, with the compiler's
/// error.
fn check_gated_unit_test_fails(case: &str, gate: &str, ok: bool, stderr: &str, expected: &str) {
    let lib = "crates/kernel/src/lib.rs";
    assert!(
        !ok,
        "{case}: a kernel unit test under {gate} that uses validation passes xtask deps"
    );
    assert!(
        stderr.contains(expected),
        "{case}: stderr does not name {expected:?}:\n{stderr}"
    );
    assert!(
        stderr.contains("R-194"),
        "{case}: stderr does not cite R-194:\n{stderr}"
    );
    assert!(
        stderr.contains("error[E04") && slashed(stderr).contains(lib),
        "{case}: stderr does not show the compiler's error:\n{stderr}"
    );
}

/// R-194: a kernel unit test under `gate` that uses validation fails the check at the first run that compiles it,
/// and the failure names that run (`expected`: its feature set and profile) and cites R-194. Premise: plain
/// `cargo test` with `premise_args` builds and runs the test with validation linked. Control: the same workspace
/// without the use passes, with the compile check run, so it is the use, not the gate, that fails the check.
fn assert_gated_unit_test_fails(
    case: &str,
    features: &str,
    gate: &str,
    premise_args: &[&str],
    expected: &str,
    extra: &[(&str, &str)],
) {
    let (ok, stderr) = run_gated_unit_test(case, features, gate, premise_args, extra);
    check_gated_unit_test_fails(case, gate, ok, &stderr, expected);

    let toml = "crates/kernel/Cargo.toml";
    let lib = "crates/kernel/src/lib.rs";
    let manifest = kernel_manifest(features);
    let mut files = vec![(toml, manifest.as_str())];
    files.extend_from_slice(extra);
    let control = format!("{case}_control");
    let without_use = gated_unit_test(gate, false);
    let root = cargo_workspace(
        &control,
        &[],
        &[files.as_slice(), &[(lib, without_use.as_str())]].concat(),
    );
    let (ok, stdout, stderr) = run_workspace(&root);
    assert!(
        ok,
        "{control}: the same unit test without the use fails xtask deps:\n{stderr}"
    );
    assert!(
        stdout.contains("compile check passed: kernel compiles"),
        "{control}: {stdout}"
    );
}

/// R-194: a unit test behind the absence of a non-default feature (`not(feature = "x")`), which plain `cargo test`
/// builds, fails; `--all-features` alone would not see it. Control in `assert_gated_unit_test_fails`.
#[test]
fn deps_a_unit_test_behind_a_missing_feature_using_validation_fails() {
    assert_gated_unit_test_fails(
        "missing_feature",
        "x = []\n",
        "not(feature = \"x\")",
        &[],
        "with --no-default-features in the dev profile",
        &[],
    );
}

/// R-194: a unit test behind `not(debug_assertions)`, which `cargo test --release` builds, fails in the release
/// profile; every dev-profile run passes it. Control in `assert_gated_unit_test_fails`.
#[test]
fn deps_a_unit_test_behind_the_release_profile_using_validation_fails() {
    assert_gated_unit_test_fails(
        "release_profile",
        "",
        "not(debug_assertions)",
        &["--release"],
        "with --no-default-features in the release profile",
        &[],
    );
}

/// R-194: a unit test behind the absence of a default feature (`not(feature = "d")`, `default = ["d"]`), which only
/// `cargo test --no-default-features` builds, fails; neither default features nor `--all-features` see it. Control
/// in `assert_gated_unit_test_fails`. validation takes kernel with `default-features = false` here: with kernel's
/// defaults, cargo would unify `d` back on for `cargo test --no-default-features`, and the test would never be built.
#[test]
fn deps_a_unit_test_present_only_without_default_features_using_validation_fails() {
    assert_gated_unit_test_fails(
        "no_default_features",
        "default = [\"d\"]\nd = []\n",
        "not(feature = \"d\")",
        &["--no-default-features"],
        "with --no-default-features in the dev profile",
        &[(
            "crates/validation/Cargo.toml",
            VALIDATION_WITHOUT_KERNEL_DEFAULTS,
        )],
    );
}

/// R-194: a kernel doctest in src/ may use validation; rustdoc builds it as a separate crate, and the check does not
/// compile doctests. Premise: `cargo test --doc` compiles and runs the doctest with validation linked.
#[test]
fn deps_a_doctest_using_validation_passes() {
    let lib = "crates/kernel/src/lib.rs";
    let doc =
        "/// ```\n/// let _ = validation::Harness;\n/// kernel::f();\n/// ```\npub fn f() {}\n";
    let root = cargo_workspace("doctest", &["kernel"], &[(lib, doc)]);
    let premise = own_target(&mut Command::new(env!("CARGO")), &root)
        .args([
            "test",
            "--offline",
            "--doc",
            "-p",
            "kernel",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .timed_output()
        .expect("run cargo test --doc");
    let stdout = String::from_utf8_lossy(&premise.stdout);
    assert!(
        premise.status.success() && stdout.contains("1 passed"),
        "premise: cargo test --doc does not run the doctest:\n{stdout}{}",
        String::from_utf8_lossy(&premise.stderr)
    );
    let (ok, stdout, stderr) = run_workspace(&root);
    assert!(
        ok,
        "a kernel doctest that uses validation fails xtask deps:\n{stderr}"
    );
    assert!(
        stdout.contains("compile check passed: kernel compiles"),
        "{stdout}"
    );
}

/// R-191 allows a local item named validation again: a unit test that uses kernel's own `mod validation` passes.
#[test]
fn deps_a_local_mod_validation_passes() {
    let test = "\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {\n        crate::validation::run();\n    }\n}\n";
    let lib = format!("mod validation {{\n    pub fn run() {{}}\n}}\n{test}");
    let root = cargo_workspace(
        "local_mod",
        &["kernel"],
        &[("crates/kernel/src/lib.rs", &lib)],
    );
    let (ok, stdout, stderr) = run_workspace(&root);
    assert!(ok, "a local mod validation fails xtask deps:\n{stderr}");
    assert!(stdout.contains("compile check passed"), "{stdout}");
}

/// Without a validation dev-dependency in kernel or ledger there is nothing to check, and `xtask deps` says so.
#[test]
fn deps_the_compile_check_runs_only_with_the_dev_dependency() {
    let root = cargo_workspace("no_dev", &[], &[]);
    let (ok, stdout, stderr) = run_workspace(&root);
    assert!(
        ok && stdout.contains("compile check not needed"),
        "{stdout}\n{stderr}"
    );
}

/// R-187, R-191: `test = false` on a `[[bin]]` keeps its unit tests out of `cargo check --tests`, but
/// `cargo test --bin` still builds them with the dev-dependency, so the check sets `test = true` on every binary. A
/// unit test that uses validation fails, in a `[[bin]]` with a path, in one that names an auto-discovered
/// `src/bin/` file, and in the inline-array form `bin = [{ … }]`. Control: each workspace compiles with the
/// dev-dependency (`assert_fails_to_compile`).
#[test]
fn deps_a_unit_test_of_a_binary_with_test_false_fails() {
    let head = "[package]\nname = \"kernel\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    let tail = "\n[dev-dependencies]\nvalidation = { path = \"../validation\" }\n";
    let cases: [(&str, String, &str); 3] = [
        (
            "bin_path",
            format!("{head}\n[[bin]]\nname = \"k\"\npath = \"src/main.rs\"\ntest = false\n{tail}"),
            "src/main.rs",
        ),
        (
            "bin_auto",
            format!("{head}\n[[bin]]\nname = \"tool\"\ntest = false\n{tail}"),
            "src/bin/tool.rs",
        ),
        (
            "bin_inline",
            format!(
                "bin = [{{ name = \"k\", path = \"src/main.rs\", test = false }}]\n\n{head}{tail}"
            ),
            "src/main.rs",
        ),
    ];
    let with_use = format!("fn main() {{}}\n\n{UNIT_TEST}");
    for (case, manifest, main) in cases {
        let main = format!("crates/kernel/{main}");
        let toml = "crates/kernel/Cargo.toml";
        let root = cargo_workspace(case, &[], &[(toml, &manifest), (&main, &with_use)]);
        assert_fails_to_compile(case, &root, "kernel", &main);
    }
}

/// R-208: the check runs with `CARGO_TARGET_DIR` set to a directory outside the workspace and the repository, as when a developer's
/// environment sets it outside the repository, keeps its own build there, and passes.
#[test]
fn deps_the_compile_check_passes_with_cargo_target_dir_outside_the_workspace() {
    let outside = std::env::temp_dir().join(format!("xtask-deps-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outside);
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = cargo_workspace("outside_target", &["kernel"], &[]);
    assert!(!outside.starts_with(&root) && !outside.starts_with(repo.canonicalize().unwrap()));
    let (ok, stdout, stderr) = run_workspace_in(&root, &outside);
    assert!(
        ok && stdout.contains("compile check passed: kernel compiles"),
        "with CARGO_TARGET_DIR outside the workspace the check fails:\n{stdout}\n{stderr}"
    );
    assert!(
        outside.join(xtask::deps::CHECK_TARGET_DIR).is_dir(),
        "the check did not build under CARGO_TARGET_DIR"
    );
    let _ = std::fs::remove_dir_all(&outside);
}

/// Sets the modification time of every file under `dir` to 1 January 2000, as a copy that keeps its source's times
/// (`cp -p`, an archive) leaves a file older than any build.
fn make_old(dir: &std::path::Path) {
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(946_684_800);
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            make_old(&path);
        } else {
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
    }
}

/// R-208: two workspaces with the same member names share one `CARGO_TARGET_DIR` outside them. Workspace B, whose
/// kernel has a unit test that uses validation and whose files are older than any build, is checked after workspace A,
/// the same without the unit test; B still fails, since the check does not reuse A's build. Controls: A passes in the
/// shared directory (so there is a build to reuse), and B fails alone in a fresh one (so it is B's failure).
#[test]
fn deps_a_workspace_does_not_reuse_another_workspaces_check_build() {
    let shared = std::env::temp_dir().join(format!("xtask-deps-shared-{}", std::process::id()));
    let fresh = std::env::temp_dir().join(format!("xtask-deps-fresh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&shared);
    let _ = std::fs::remove_dir_all(&fresh);
    let lib = "crates/kernel/src/lib.rs";
    let b = cargo_workspace("shared_target_b", &["kernel"], &[(lib, UNIT_TEST)]);
    make_old(&b);
    let a = cargo_workspace("shared_target_a", &["kernel"], &[]);

    let (ok, stdout, stderr) = run_workspace_in(&b, &fresh);
    assert!(
        !ok && stderr.contains("R-191"),
        "control: B passes alone in a fresh target directory:\n{stdout}\n{stderr}"
    );
    let (ok, stdout, stderr) = run_workspace_in(&a, &shared);
    assert!(
        ok && stdout.contains("compile check passed: kernel compiles"),
        "control: A fails in the shared target directory:\n{stdout}\n{stderr}"
    );
    let (ok, stdout, stderr) = run_workspace_in(&b, &shared);
    assert!(
        !ok && stderr.contains("R-191") && stderr.contains("error[E04"),
        "B passes after A in the shared target directory, reusing A's build:\n{stdout}\n{stderr}"
    );
    let _ = std::fs::remove_dir_all(&shared);
    let _ = std::fs::remove_dir_all(&fresh);
}

/// R-208: in one workspace, a unit test that uses validation, written after a passing check with a modification time
/// older than that check, still fails: the check does not take the old copy's build for the new source. Control: the
/// same workspace passed just before, in the same target directory.
#[test]
fn deps_an_edit_with_an_old_modification_time_is_checked_again() {
    let root = cargo_workspace("old_mtime_edit", &["kernel"], &[]);
    let (ok, stdout, stderr) = run_workspace(&root);
    assert!(
        ok && stdout.contains("compile check passed: kernel compiles"),
        "control: the workspace without the unit test fails:\n{stdout}\n{stderr}"
    );
    std::fs::write(root.join("crates/kernel/src/lib.rs"), UNIT_TEST).unwrap();
    make_old(&root.join("crates"));
    let (ok, stdout, stderr) = run_workspace(&root);
    assert!(
        !ok && stderr.contains("R-191") && stderr.contains("error[E04"),
        "an edit older than the last check passes, reusing that check's build:\n{stdout}\n{stderr}"
    );
}

/// R-208: the check's directory is `xtask-deps-check/<root's name>-<FNV-1a hash of the root's path>` under the target
/// directory, so each root has its own, and the same one on every run. Pinned to FNV-1a's published values ("a" is
/// 0xaf63dc4c8601ec8c, the empty string 0xcbf29ce484222325). Control: two roots with the same name differ.
#[test]
fn deps_the_check_directory_is_keyed_by_the_workspace_root() {
    use std::path::Path;
    use xtask::deps::check_target_dir;
    let target = Path::new("/t");
    assert_eq!(
        check_target_dir(target, Path::new("a")),
        Path::new("/t/xtask-deps-check/a-af63dc4c8601ec8c")
    );
    assert_eq!(
        check_target_dir(target, Path::new("")),
        Path::new("/t/xtask-deps-check/workspace-cbf29ce484222325")
    );
    assert_eq!(
        check_target_dir(target, Path::new("/x/ws")),
        check_target_dir(target, Path::new("/x/ws"))
    );
    assert_ne!(
        check_target_dir(target, Path::new("/x/ws")),
        check_target_dir(target, Path::new("/y/ws")),
        "control: two roots with the same name share a check directory"
    );
}

/// A control's case: `<name>_nc`, so a control shares no synthetic workspace, nor its target directory, with a test
/// (R-224). Its workspaces `<case>` and `<case>_control` are kept across runs, as a test's are (R-231); dropped as the
/// control panics, it removes its temporary directory, `outside`.
#[cfg(feature = "controls")]
struct Case(String);

#[cfg(feature = "controls")]
impl Case {
    fn new(name: &str) -> Self {
        let case = Case(format!("{name}_nc"));
        let _ = std::fs::remove_dir_all(case.outside());
        case
    }

    /// A target directory outside the workspace and the repository, `<case>-<pid>` in the system's temporary
    /// directory, which other checkouts share.
    fn outside(&self) -> PathBuf {
        std::env::temp_dir().join(format!("{}-{}", self.0, std::process::id()))
    }

    fn root(&self, dev: &[&str], files: &[(&str, &str)]) -> PathBuf {
        cargo_workspace(&self.0, dev, files)
    }

    /// `run_workspace` on the case's workspace.
    fn run(&self, dev: &[&str], files: &[(&str, &str)]) -> (bool, String, String) {
        run_workspace(&self.root(dev, files))
    }
}

#[cfg(feature = "controls")]
impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.outside());
    }
}

#[cfg(feature = "controls")]
const KERNEL_LIB: &str = "crates/kernel/src/lib.rs";

validation::negative_control!(
    deps_workspace_fixture_passes,
    "a fixture with a forbidden edge, required to pass",
    expected = "control: the fixture with a forbidden edge did not pass",
    assert!(
        run_deps("metadata_kernel_engine.json").0,
        "control: the fixture with a forbidden edge did not pass"
    )
);

validation::negative_control!(
    deps_forbidden_kernel_to_engine_fails,
    "another fixture's forbidden edge, required to name kernel → engine",
    expected = "stderr does not name \"forbidden edge kernel → engine\"",
    assert_fails_naming("metadata_engine_gui.json", "forbidden edge kernel → engine")
);

validation::negative_control!(
    deps_forbidden_engine_to_gui_fails,
    "another fixture's forbidden edge, required to name engine → gui",
    expected = "stderr does not name \"forbidden edge engine → gui\"",
    assert_fails_naming("metadata_ledger_engine.json", "forbidden edge engine → gui")
);

validation::negative_control!(
    deps_forbidden_ledger_to_engine_fails,
    "another fixture's forbidden edge, required to name ledger → engine",
    expected = "stderr does not name \"forbidden edge ledger → engine\"",
    assert_fails_naming(
        "metadata_kernel_engine.json",
        "forbidden edge ledger → engine"
    )
);

validation::negative_control!(
    deps_forbidden_kernel_to_ledger_normal_fails_naming_kind,
    "the workspace fixture, whose kernel → ledger edge is allowed, required to fail on it",
    expected = "metadata_workspace.json: xtask deps passed, but the fixture has a forbidden edge",
    assert_fails_naming("metadata_workspace.json", "forbidden edge kernel → ledger")
);

validation::negative_control!(
    deps_workspace_fixture_kernel_has_no_workspace_dependency,
    "the fixture whose kernel → ledger edge is normal, required to hold no edge from kernel",
    expected = "control: kernel has a workspace dependency",
    {
        let metadata = Metadata::from_file(&fixture("metadata_kernel_ledger_normal.json")).unwrap();
        assert!(
            !metadata.edges().unwrap().iter().any(|e| e.from == "kernel"),
            "control: kernel has a workspace dependency"
        );
    }
);

validation::negative_control!(
    deps_live_workspace_passes,
    "the live graph with kernel → engine added, required to pass",
    expected = "control: the live graph with kernel → engine added has findings",
    {
        let mut edges = Metadata::from_cargo().unwrap().edges().unwrap();
        edges.push(edge("kernel", "engine", DepKind::Normal));
        assert_eq!(
            check(&edges),
            vec![],
            "control: the live graph with kernel → engine added has findings"
        );
    }
);

validation::negative_control!(
    deps_table_allows_the_crate_map_edges,
    "kernel → ledger as a dev-dependency, outside the crate map, required to be allowed",
    expected = "control: kernel → ledger as a dev-dependency is forbidden",
    assert!(
        !forbidden("kernel", "ledger", DepKind::Dev),
        "control: kernel → ledger as a dev-dependency is forbidden"
    )
);

validation::negative_control!(
    deps_table_forbids_edges_outside_the_crate_map,
    "engine → ledger, in the crate map, required to be forbidden",
    expected = "control: engine → ledger is allowed",
    assert!(
        forbidden("engine", "ledger", DepKind::Normal),
        "control: engine → ledger is allowed"
    )
);

validation::negative_control!(
    deps_applies_r_187_to_the_validation_edges,
    "kernel → validation as a normal dependency, required to be allowed",
    expected = "control: kernel → validation as a normal dependency is forbidden",
    assert_eq!(
        check(&[edge("kernel", "validation", DepKind::Normal)]),
        vec![],
        "control: kernel → validation as a normal dependency is forbidden"
    )
);

validation::negative_control!(
    deps_a_dependency_that_only_shares_a_member_name_is_not_an_edge,
    "a path dependency on the member gui, required to be no edge",
    expected = "control: a path dependency on the member gui is an edge",
    {
        let member = r#"{"name": "gui", "kind": null, "source": null, "path": "/ws/crates/gui"}"#;
        assert_eq!(
            metadata_json(member).edges().unwrap(),
            vec![],
            "control: a path dependency on the member gui is an edge"
        );
    }
);

validation::negative_control!(
    deps_a_fixture_skips_the_compile_check_and_says_so,
    "a workspace with sources, required to skip the compile check",
    expected = "control: the compile check was not skipped",
    {
        let (_, stdout, _) = Case::new("skip").run(&[], &[]);
        assert!(
            stdout.contains("compile check skipped"),
            "control: the compile check was not skipped:\n{stdout}"
        );
    }
);

validation::negative_control!(
    deps_a_kernel_or_ledger_lib_outside_src_fails,
    "the libraries at src/lib.rs, required to fail",
    expected = "control: the libraries at src/lib.rs were accepted",
    {
        target_metadata("control_inside", Some("src/lib.rs"))
            .check_targets(true)
            .expect_err("control: the libraries at src/lib.rs were accepted");
    }
);

validation::negative_control!(
    deps_missing_targets_are_an_error_for_a_workspace,
    "the metadata without targets read as a fixture, required to be an error",
    expected = "control: the metadata without targets was accepted as a fixture's",
    {
        target_metadata("control_no_targets", None)
            .check_targets(false)
            .expect_err("control: the metadata without targets was accepted as a fixture's");
    }
);

validation::negative_control!(
    deps_a_unit_test_using_validation_fails_and_an_integration_test_passes,
    "the use as an integration test, required to fail to compile",
    expected = "src/ that uses validation passes xtask deps",
    {
        let case = Case::new("integration");
        let tests = [("crates/kernel/tests/uses.rs", INTEGRATION_TEST)];
        assert_fails_to_compile(
            &case.0,
            &case.root(&["kernel"], &tests),
            "kernel",
            KERNEL_LIB,
        );
    }
);

validation::negative_control!(
    deps_every_route_to_validation_from_a_unit_test_fails,
    "a `#[path]` route to a file that does not use validation, required to fail to compile",
    expected = "src/ that uses validation passes xtask deps",
    {
        let case = Case::new("route");
        let lib = "#[cfg(test)]\n#[path = \"../outside/t.rs\"]\nmod t;\n";
        let files = [
            (KERNEL_LIB, lib),
            ("crates/kernel/outside/t.rs", "#[test]\nfn t() {}\n"),
        ];
        assert_fails_to_compile(
            &case.0,
            &case.root(&["kernel"], &files),
            "kernel",
            "outside/t.rs",
        );
    }
);

validation::negative_control!(
    deps_a_unit_test_behind_a_feature_using_validation_fails,
    "the unit test behind feature x without the use, required to fail",
    expected = "control: the unit test behind feature x without the use passed xtask deps",
    {
        let (toml, lib) = (
            kernel_manifest("x = []\n"),
            gated_unit_test("feature = \"x\"", false),
        );
        let files = [
            ("crates/kernel/Cargo.toml", toml.as_str()),
            (KERNEL_LIB, &lib),
        ];
        assert!(
            !Case::new("feature").run(&[], &files).0,
            "control: the unit test behind feature x without the use passed xtask deps"
        );
    }
);

validation::negative_control!(
    deps_a_unit_test_behind_a_missing_feature_using_validation_fails,
    "the failure required to name --all-features, which does not see the test",
    expected = "stderr does not name \"with --all-features in the dev profile\"",
    {
        let case = Case::new("missing_feature");
        let gate = "not(feature = \"x\")";
        let expected = "with --all-features in the dev profile";
        assert_gated_unit_test_fails(&case.0, "x = []\n", gate, &[], expected, &[]);
    }
);

validation::negative_control!(
    deps_a_unit_test_behind_the_release_profile_using_validation_fails,
    "the failure required to name the dev profile, which does not see the test",
    expected = "stderr does not name \"with --no-default-features in the dev profile\"",
    {
        let case = Case::new("release_profile");
        let gate = "not(debug_assertions)";
        let expected = "with --no-default-features in the dev profile";
        let (ok, stderr) = run_gated_unit_test(&case.0, "", gate, &["--release"], &[]);
        // R-236: the child's expected compile error first, so a run that fails otherwise is not read as the check's.
        assert!(
            !ok && stderr.contains("error[E04") && stderr.contains("crates/kernel/src/lib.rs"),
            "control: xtask deps did not fail with the compiler's error in the kernel unit test:\n{stderr}"
        );
        check_gated_unit_test_fails(&case.0, gate, ok, &stderr, expected);
    }
);

validation::negative_control!(
    deps_a_unit_test_present_only_without_default_features_using_validation_fails,
    "the failure required to name default features, which do not see the test",
    expected = "stderr does not name \"with default features in the dev profile\"",
    {
        let case = Case::new("no_default_features");
        let validation = [(
            "crates/validation/Cargo.toml",
            VALIDATION_WITHOUT_KERNEL_DEFAULTS,
        )];
        assert_gated_unit_test_fails(
            &case.0,
            "default = [\"d\"]\nd = []\n",
            "not(feature = \"d\")",
            &["--no-default-features"],
            "with default features in the dev profile",
            &validation,
        );
    }
);

validation::negative_control!(
    deps_a_doctest_using_validation_passes,
    "the use in a unit test instead of a doctest, required to pass",
    expected = "control: the use in a unit test did not pass xtask deps",
    {
        assert!(
            Case::new("doctest")
                .run(&["kernel"], &[(KERNEL_LIB, UNIT_TEST)])
                .0,
            "control: the use in a unit test did not pass xtask deps"
        );
    }
);

validation::negative_control!(
    deps_a_local_mod_validation_passes,
    "the unit test without the local mod validation, required to pass",
    expected = "control: the unit test without the local mod did not pass xtask deps",
    {
        let test = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {\n        crate::validation::run();\n    }\n}\n";
        assert!(
            Case::new("local_mod")
                .run(&["kernel"], &[(KERNEL_LIB, test)])
                .0,
            "control: the unit test without the local mod did not pass xtask deps"
        );
    }
);

validation::negative_control!(
    deps_the_compile_check_runs_only_with_the_dev_dependency,
    "a workspace with the dev-dependency, required to need no compile check",
    expected = "control: the compile check was needed",
    {
        let (_, stdout, _) = Case::new("with_dev").run(&["ledger"], &[]);
        assert!(
            stdout.contains("compile check not needed"),
            "control: the compile check was needed:\n{stdout}"
        );
    }
);

validation::negative_control!(
    deps_a_unit_test_of_a_binary_with_test_false_fails,
    "a `test = false` binary whose unit test does not use validation, required to fail to compile",
    expected = "src/ that uses validation passes xtask deps",
    {
        let case = Case::new("bin");
        let manifest =
            kernel_manifest("\n[[bin]]\nname = \"k\"\npath = \"src/main.rs\"\ntest = false\n");
        let main = "crates/kernel/src/main.rs";
        let without_use =
            "fn main() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
        let files = [
            ("crates/kernel/Cargo.toml", manifest.as_str()),
            (main, without_use),
        ];
        assert_fails_to_compile(&case.0, &case.root(&[], &files), "kernel", main);
    }
);

validation::negative_control!(
    deps_the_compile_check_passes_with_cargo_target_dir_outside_the_workspace,
    "a unit test that uses validation, with CARGO_TARGET_DIR outside the workspace, required to pass",
    expected = "control: the unit test that uses validation did not pass xtask deps",
    {
        let case = Case::new("outside_target");
        let root = case.root(&["kernel"], &[(KERNEL_LIB, UNIT_TEST)]);
        assert!(
            run_workspace_in(&root, &case.outside()).0,
            "control: the unit test that uses validation did not pass xtask deps"
        );
    }
);

validation::negative_control!(
    deps_a_workspace_does_not_reuse_another_workspaces_check_build,
    "workspace A, without the unit test, required to fail as B does",
    expected = "control: workspace A without the unit test did not fail",
    {
        let case = Case::new("shared_target");
        let a = case.root(&["kernel"], &[]);
        let (ok, _, stderr) = run_workspace_in(&a, &case.outside());
        assert!(
            !ok && stderr.contains("R-191"),
            "control: workspace A without the unit test did not fail:\n{stderr}"
        );
    }
);

validation::negative_control!(
    deps_an_edit_with_an_old_modification_time_is_checked_again,
    "the workspace without the edit, required to fail",
    expected = "control: the workspace without the edit did not fail",
    {
        let (ok, _, stderr) = Case::new("old_mtime_edit").run(&["kernel"], &[]);
        assert!(
            !ok && stderr.contains("R-191"),
            "control: the workspace without the edit did not fail:\n{stderr}"
        );
    }
);

validation::negative_control!(
    deps_the_check_directory_is_keyed_by_the_workspace_root,
    "the root \"b\", required to have \"a\"'s pinned directory",
    expected = "control: the root \"b\" does not have \"a\"'s pinned directory",
    assert_eq!(
        xtask::deps::check_target_dir(std::path::Path::new("/t"), std::path::Path::new("b")),
        std::path::Path::new("/t/xtask-deps-check/a-af63dc4c8601ec8c"),
        "control: the root \"b\" does not have \"a\"'s pinned directory"
    )
);

mod graph_support {
    //! The helpers, inputs and checks of `qa_TASK-M0-01.rs`, in a module so the controls TASK-M0-22 registers in a target
    //! of their own run the test's own check on the test's own inputs, not a copy of them (REQ-VAL-160; R-215, R-218). A
    //! `tests/*.rs` file is a crate of its own, so each includes this file with `#[path]`; every item here is used by each
    //! file that includes it, but the two marked `allow(dead_code)`, which `qa_TASK-M0-01.rs` calls no more since R-909
    //! retired its test of `cargo xtask deps` through the alias. The `_live` module's helpers of the same names differ
    //! (its metadata has the dependencies, its runs return stderr apart), so the two stay apart and qa's calls stay as they
    //! are (R-215).

    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use validation::spawn::Spawn;

    use serde_json::{json, Value};

    pub const CRATES: [&str; 8] = [
        "kernel",
        "ledger",
        "engine",
        "render",
        "gui",
        "validation",
        "prin",
        "xtask",
    ];

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Normal,
        Dev,
        Build,
    }

    pub const KINDS: [Kind; 3] = [Kind::Normal, Kind::Dev, Kind::Build];

    impl Kind {
        pub fn json(self) -> Value {
            match self {
                Kind::Normal => Value::Null,
                Kind::Dev => json!("dev"),
                Kind::Build => json!("build"),
            }
        }
        pub fn word(self) -> &'static str {
            match self {
                Kind::Normal => "normal",
                Kind::Dev => "dev",
                Kind::Build => "build",
            }
        }
    }

    /// The §7.1 allowed-edge table ("arrows read 'depends on'"), transcribed independently; `true` allowed.
    /// R-187 (closes RQ-129) settles the two cases left open before it: every crate but `gui` may take
    /// `validation` as a dev-dependency only (`kernel` and `ledger` included), and `validation` never
    /// depends on `prin`.
    pub fn expected(from: &str, to: &str, kind: Kind) -> bool {
        // "nothing on gui"; xtask: "no crate depends on it".
        if to == "gui" || to == "xtask" {
            return false;
        }
        // "any except gui (dev-dependency only) → validation" (R-176, R-187); gui → validation in no kind.
        if to == "validation" {
            return from != "gui" && kind == Kind::Dev;
        }
        // "ledger depends on nothing" (normal and build; dev-dependencies per the validation row).
        if from == "ledger" {
            return false;
        }
        // "kernel on nothing" but validation, handled above.
        if from == "kernel" {
            return false;
        }
        matches!(
            (from, to),
            ("render", "ledger")
            | ("engine", "ledger" | "kernel" | "render")
            | ("gui", "engine")
            | ("prin", "engine")
            // `cargo xtask codegen` runs the generator (R-241).
            | ("xtask", "ledger")
            | ("xtask", "engine")
            // "validation → any of the above except gui and prin" (R-187).
            | ("validation", "ledger" | "kernel" | "render" | "engine")
        )
    }

    /// The workspace graph §7.1 describes: each allowed edge the stub crates realise.
    pub fn baseline_edges() -> Vec<(&'static str, &'static str, Kind)> {
        vec![
            ("render", "ledger", Kind::Normal),
            ("engine", "ledger", Kind::Normal),
            ("engine", "kernel", Kind::Normal),
            ("engine", "render", Kind::Normal),
            ("gui", "engine", Kind::Normal),
            ("prin", "engine", Kind::Normal),
            ("validation", "ledger", Kind::Normal),
            ("validation", "kernel", Kind::Normal),
            ("validation", "engine", Kind::Normal),
            ("validation", "render", Kind::Normal),
        ]
    }

    pub fn pkg_id(name: &str) -> String {
        format!("path+file:///ws/crates/{name}#0.1.0")
    }

    /// A dependency entry as `cargo metadata --format-version 1` writes it.
    pub fn dep_entry(to: &str, kind: Kind) -> Value {
        json!({
            "name": to, "source": null, "req": "*", "kind": kind.json(), "rename": null,
            "optional": false, "uses_default_features": true, "features": [], "target": null,
            "registry": null, "path": format!("/ws/crates/{to}")
        })
    }

    /// A `cargo metadata` document: the eight workspace crates, `edges` as path dependencies, and `extra`
    /// raw dependency entries appended to the named crate.
    pub fn metadata(
        edges: &[(&str, &str, Kind)],
        extra: &[(&str, Value)],
        extra_packages: &[Value],
    ) -> Value {
        let mut packages: Vec<Value> = CRATES
            .iter()
            .map(|name| {
                let mut deps: Vec<Value> = edges
                    .iter()
                    .filter(|e| e.0 == *name)
                    .map(|e| dep_entry(e.1, e.2))
                    .collect();
                deps.extend(extra.iter().filter(|e| e.0 == *name).map(|e| e.1.clone()));
                json!({
                    "name": name, "version": "0.1.0", "id": pkg_id(name), "license": null,
                    "source": null, "dependencies": deps, "targets": [], "features": {},
                    "manifest_path": format!("/ws/crates/{name}/Cargo.toml"), "edition": "2021",
                    "metadata": null, "publish": [], "authors": []
                })
            })
            .collect();
        packages.extend(extra_packages.iter().cloned());
        json!({
            "packages": packages,
            "workspace_members": CRATES.iter().map(|n| pkg_id(n)).collect::<Vec<_>>(),
            "workspace_default_members": CRATES.iter().map(|n| pkg_id(n)).collect::<Vec<_>>(),
            "resolve": null, "target_directory": "/ws/target", "version": 1,
            "workspace_root": "/ws", "metadata": null
        })
    }

    pub fn tmpdir() -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("qa_TASK-M0-01");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Writes `doc` and runs `xtask deps --metadata <file>`; returns (success, stdout + stderr).
    pub fn run_deps_on(tag: &str, doc: &Value) -> (bool, String) {
        let path = tmpdir().join(format!("{tag}.json"));
        std::fs::write(&path, serde_json::to_vec_pretty(doc).unwrap()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["deps", "--metadata"])
            .arg(&path)
            .timed_output()
            .expect("run xtask");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), text)
    }

    /// `qa_oracle_is_not_trivial`'s check on the oracle `expected` (the test passes the §7.1 oracle above): it both allows
    /// and forbids in every kind, allows each baseline edge, and gives the R-187 cases the ruling's verdicts.
    pub fn check_the_oracle_is_not_trivial(expected: fn(&str, &str, Kind) -> bool) {
        // Control on the oracle itself: it both allows and forbids, in every kind.
        for kind in KINDS {
            let verdicts: Vec<bool> = CRATES
                .iter()
                .flat_map(|f| {
                    CRATES
                        .iter()
                        .filter(move |t| *t != f)
                        .map(move |t| expected(f, t, kind))
                })
                .collect();
            assert!(verdicts.contains(&true), "{kind:?}: oracle allows nothing");
            assert!(
                verdicts.contains(&false),
                "{kind:?}: oracle forbids nothing"
            );
        }
        for (from, to, kind) in baseline_edges() {
            assert!(
                expected(from, to, kind),
                "baseline edge {from} → {to} {kind:?}"
            );
        }
        // The R-187 cases, pinned against the ruling's words.
        assert!(
            expected("kernel", "validation", Kind::Dev)
                && expected("ledger", "validation", Kind::Dev)
        );
        for kind in KINDS {
            assert!(
                !expected("gui", "validation", kind),
                "gui → validation ({kind:?})"
            );
            assert!(
                !expected("validation", "prin", kind),
                "validation → prin ({kind:?})"
            );
        }
        for kind in [Kind::Normal, Kind::Build] {
            assert!(
                !expected("kernel", "validation", kind) && !expected("ledger", "validation", kind)
            );
        }
    }

    /// `qa_baseline_graph_passes`'s check: `xtask deps` passes on the §7.1 workspace graph (`ok`, output `text`).
    pub fn check_the_baseline_graph_passes(ok: bool, text: &str) {
        assert!(ok, "the §7.1 workspace graph fails:\n{text}");
    }

    /// `qa_every_pair_and_kind_matches_the_crate_map`'s check on one case, the baseline plus `from → to` (`kind`), which
    /// §7.1 `allowed` or not: `xtask deps` (`ok`, output `text`) agrees, and a failure names the edge (and, for kernel →
    /// ledger, its kind). Each disagreement is pushed onto `wrong`.
    pub fn check_the_case(
        from: &str,
        to: &str,
        kind: Kind,
        allowed: bool,
        ok: bool,
        text: &str,
        wrong: &mut Vec<String>,
    ) {
        if allowed {
            if !ok {
                wrong.push(format!(
                    "{from} → {to} ({kind:?}) is allowed by §7.1 but fails:\n{text}"
                ));
            }
            return;
        }
        if ok {
            wrong.push(format!(
                "{from} → {to} ({kind:?}) is forbidden by §7.1 but passes"
            ));
            return;
        }
        // Fails naming the edge (REQ-SYS-004 verify: "a fixture with each forbidden edge fails naming it").
        if !text.contains(&format!("{from} → {to}")) {
            wrong.push(format!(
                "{from} → {to} ({kind:?}) fails without naming the edge:\n{text}"
            ));
        }
        // kernel → ledger: the failure names the dependency kind (R-185).
        if from == "kernel" && to == "ledger" && !text.contains(kind.word()) {
            wrong.push(format!(
                "kernel → ledger ({kind:?}) fails without naming its kind:\n{text}"
            ));
        }
    }

    /// `qa_every_pair_and_kind_matches_the_crate_map`'s check over every case: no case disagrees with §7.1.
    pub fn check_no_case_disagrees(wrong: &[String]) {
        assert!(
            wrong.is_empty(),
            "{} case(s) disagree with §7.1:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    /// `qa_kernel_ledger_normal_fails`'s check: `xtask deps` (`ok`, output `text`) fails on
    /// kernel → ledger as a normal dependency, naming the edge and its kind.
    pub fn check_kernel_ledger_normal_fails(ok: bool, text: &str) {
        assert!(!ok, "kernel → ledger as a normal dependency passes");
        assert!(
            text.contains("kernel → ledger") && text.contains("normal"),
            "{text}"
        );
    }

    /// `qa_kernel_ledger_normal_fails`'s check on its control: the baseline alone passes.
    pub fn check_the_baseline_alone_passes(ok: bool, text: &str) {
        assert!(ok, "{text}");
    }

    /// `qa_renamed_workspace_dependency_is_still_an_edge`'s check: kernel → engine, renamed, fails naming the edge.
    pub fn check_the_renamed_edge_fails(ok: bool, text: &str) {
        assert!(!ok, "a renamed forbidden workspace dependency passes");
        assert!(text.contains("kernel → engine"), "{text}");
    }

    /// `qa_target_specific_and_optional_workspace_dependencies_are_edges`'s check: prin → gui, target-specific, fails
    /// naming the edge.
    pub fn check_the_target_specific_edge_fails(ok: bool, text: &str) {
        assert!(
            !ok,
            "a target-specific forbidden workspace dependency passes"
        );
        assert!(text.contains("prin → gui"), "{text}");
    }

    /// `qa_target_specific_and_optional_workspace_dependencies_are_edges`'s check: render → engine, optional, fails naming
    /// the edge.
    pub fn check_the_optional_edge_fails(ok: bool, text: &str) {
        assert!(!ok, "an optional forbidden workspace dependency passes");
        assert!(text.contains("render → engine"), "{text}");
    }

    /// `qa_registry_dependency_sharing_a_workspace_name_is_not_a_workspace_edge`'s check: engine's registry dependency
    /// named `gui` passes.
    pub fn check_the_registry_dependency_passes(ok: bool, text: &str) {
        assert!(ok, "a non-workspace dependency named like a workspace crate is reported as a workspace edge:\n{text}");
    }

    /// `qa_registry_dependency_sharing_a_workspace_name_is_not_a_workspace_edge`'s check on its control: engine → the
    /// workspace's gui fails.
    pub fn check_the_workspace_gui_edge_fails(ok: bool) {
        assert!(!ok, "engine → workspace gui passes");
    }

    // --- The live workspace -------------------------------------------------------------------------------

    pub fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    pub fn live_metadata() -> Value {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let out = Command::new(cargo)
            .args([
                "metadata",
                "--format-version",
                "1",
                "--no-deps",
                "--manifest-path",
            ])
            .arg(workspace_root().join("Cargo.toml"))
            .timed_output()
            .expect("run cargo metadata");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// Workspace edges read independently: a dependency whose `path` is a workspace member's directory.
    pub fn live_edges(doc: &Value) -> Vec<(String, String, Kind)> {
        let members: Vec<&Value> = doc["packages"].as_array().unwrap().iter().collect();
        let dir_of = |p: &Value| {
            Path::new(p["manifest_path"].as_str().unwrap())
                .parent()
                .unwrap()
                .to_path_buf()
        };
        let mut edges = Vec::new();
        for p in &members {
            for d in p["dependencies"].as_array().unwrap() {
                let Some(path) = d["path"].as_str() else {
                    continue;
                };
                let Some(target) = members.iter().find(|m| dir_of(m) == Path::new(path)) else {
                    continue;
                };
                let kind = match d["kind"].as_str() {
                    None => Kind::Normal,
                    Some("dev") => Kind::Dev,
                    Some("build") => Kind::Build,
                    Some(k) => panic!("unknown kind {k}"),
                };
                edges.push((
                    p["name"].as_str().unwrap().to_owned(),
                    target["name"].as_str().unwrap().to_owned(),
                    kind,
                ));
            }
        }
        edges
    }

    /// `qa_live_workspace_has_the_plan_crates_and_no_contract_crate`'s check on the metadata `doc`: its crates are the
    /// plan's, and none is `contract`.
    pub fn check_the_plan_crates_and_no_contract_crate(doc: &Value) {
        let mut names: Vec<String> = doc["packages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        let mut want: Vec<String> = CRATES.iter().map(|s| s.to_string()).collect();
        want.sort();
        assert_eq!(
            names, want,
            "workspace crates differ from the plan's (R-146, R-170, R-172)"
        );
        assert!(
            !names.iter().any(|n| n == "contract"),
            "R-172: there is no contract crate"
        );
    }

    /// `qa_live_workspace_edges_are_all_allowed`'s check on the `edges` read: some were read, §7.1 allows each, kernel →
    /// ledger is build-only, and ledger has none but validation as a dev-dependency.
    pub fn check_the_live_edges_are_all_allowed(edges: Vec<(String, String, Kind)>) {
        assert!(
            !edges.is_empty(),
            "no workspace edges read: the reader is broken"
        );
        for (from, to, kind) in &edges {
            assert!(
                expected(from, to, *kind),
                "live workspace edge {from} → {to} ({kind:?}) is not allowed by §7.1"
            );
        }
        assert!(
            !edges.iter().any(|e| e.0 == "kernel" && e.1 == "ledger"),
            "kernel → ledger exists"
        );
        // "ledger depends on nothing" but validation, as a dev-dependency only (R-187).
        assert!(
            !edges
                .iter()
                .any(|e| e.0 == "ledger" && !(e.1 == "validation" && e.2 == Kind::Dev)),
            "ledger has a workspace dependency"
        );
    }

    /// Runs `cargo <args>` in the workspace root. A separate target dir avoids the lock held by the running `cargo test`.
    // Called by `qa_TASK-M0-01_controls.rs` and `qa_TASK-M0-29.rs`, not by `qa_TASK-M0-01.rs`, which includes this module
    // too: R-909 retired its one caller there, `qa_cargo_xtask_alias_runs_the_deps_check`.
    #[allow(dead_code)]
    pub fn run_cargo_in_the_workspace(args: &[&str]) -> Output {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("qa_TASK-M0-01-alias-target");
        Command::new(&cargo)
            .args(args)
            .current_dir(workspace_root())
            .env("CARGO_TARGET_DIR", &target)
            .timed_output()
            .expect("run cargo xtask")
    }

    /// `qa_cargo_xtask_alias_runs_deps`'s check: the run `out` of `cargo xtask deps` passes.
    // Called by `qa_TASK-M0-01_controls.rs` and `qa_TASK-M0-29.rs`, not by `qa_TASK-M0-01.rs`, which includes this module
    // too: R-909 retired its one caller there, `qa_cargo_xtask_alias_runs_the_deps_check`.
    #[allow(dead_code)]
    pub fn check_the_alias_runs_deps(out: &Output) {
        assert!(
            out.status.success(),
            "cargo xtask deps: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// `qa_cargo_xtask_alias_runs_deps`'s check: the run `out` of `cargo xtask ci --list` passes.
    pub fn check_the_alias_runs_ci(out: &Output) {
        assert!(
            out.status.success(),
            "cargo xtask ci: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// `qa_cargo_xtask_alias_runs_deps`'s check on its control: the run `out` of `cargo xtask qa-no-such-command` fails.
    pub fn check_the_alias_refuses_an_unknown_command(out: &Output) {
        assert!(
            !out.status.success(),
            "cargo xtask accepts an unknown command"
        );
    }

    /// `qa_kernel_is_no_std`'s check on `src`, the kernel's `src/lib.rs`: a line of code declares `#![no_std]`.
    pub fn check_the_kernel_is_no_std(src: &str) {
        let code: Vec<&str> = src
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("//"))
            .collect();
        assert!(
            code.iter()
                .any(|l| l.replace(' ', "").starts_with("#![no_std]")
                    || l.replace(' ', "").starts_with("#![cfg_attr(") && l.contains("no_std")),
            "crates/kernel/src/lib.rs has no #![no_std]"
        );
    }

    /// `qa_ci_workflow_runs_the_per_push_steps_and_not_bench`'s check on `yml`, `.github/workflows/ci.yml`: it triggers on
    /// push and pull_request and does not run bench. (The per-push step list was the old CI's layout; this CI's jobs are
    /// its own, so only the triggers and the bench rule are checked.)
    pub fn check_the_ci_workflow(yml: &str) {
        let lines: Vec<&str> = yml
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#'))
            .collect();
        let has = |s: &str| lines.iter().any(|l| l.contains(s));
        assert!(has("push"), "ci.yml does not trigger on push");
        assert!(
            has("pull_request"),
            "ci.yml does not trigger on pull_request"
        );
        let runs: Vec<&str> = lines
            .iter()
            .filter_map(|l| l.strip_prefix("run:"))
            .map(str::trim)
            .collect();
        assert!(
            !runs.iter().any(|r| r.contains("xtask bench")),
            "R-177: bench is not per-commit"
        );
    }
}

mod graph {
    //! QA tests for TASK-M0-01, written from REQ-SYS-004 and systems_architecture §7.1 ("Allowed workspace
    //! edges"), R-170, R-172, R-177, R-185 and R-187 — not from the implementation.
    //!
    //! The oracle below is an independent transcription of the §7.1 allowed-edge table. Every ordered pair of
    //! workspace crates, in every dependency kind, is run through the `xtask deps` binary on a synthetic
    //! `cargo metadata` document: the §7.1 workspace graph plus that one edge. Each forbidden case is paired
    //! with its control (the same graph without the edge passes), so each red result is shown to come from
    //! the edge and nothing else.

    use super::graph_support::*;
    use std::process::Command;
    use validation::spawn::Spawn;

    use serde_json::json;

    #[test]
    fn qa_oracle_is_not_trivial() {
        check_the_oracle_is_not_trivial(expected);
    }

    #[test]
    fn qa_baseline_graph_passes() {
        let (ok, text) = run_deps_on("baseline", &metadata(&baseline_edges(), &[], &[]));
        check_the_baseline_graph_passes(ok, &text);
    }

    #[test]
    fn qa_every_pair_and_kind_matches_the_crate_map() {
        let mut wrong = Vec::new();
        for from in CRATES {
            for to in CRATES {
                if from == to {
                    continue;
                }
                for kind in KINDS {
                    let allowed = expected(from, to, kind);
                    let mut edges = baseline_edges();
                    edges.push((from, to, kind));
                    let tag = format!("pair_{from}_{to}_{}", kind.word());
                    let (ok, text) = run_deps_on(&tag, &metadata(&edges, &[], &[]));
                    check_the_case(from, to, kind, allowed, ok, &text, &mut wrong);
                }
            }
        }
        check_no_case_disagrees(&wrong);
    }

    #[test]
    fn qa_kernel_ledger_normal_fails() {
        // kernel → ledger fails, whatever else is present.
        let mut edges = baseline_edges();
        edges.push(("kernel", "ledger", Kind::Normal));
        let (ok, text) = run_deps_on("kernel_ledger_both", &metadata(&edges, &[], &[]));
        check_kernel_ledger_normal_fails(ok, &text);
        // Control: the baseline alone passes.
        let (ok, text) = run_deps_on(
            "kernel_ledger_baseline",
            &metadata(&baseline_edges(), &[], &[]),
        );
        check_the_baseline_alone_passes(ok, &text);
    }

    #[test]
    fn qa_renamed_workspace_dependency_is_still_an_edge() {
        // `eng = { package = "engine", path = ... }` in kernel: `cargo metadata` names the package in `name`
        // and the alias in `rename`. The edge kernel → engine is forbidden however it is spelled.
        let mut dep = dep_entry("engine", Kind::Normal);
        dep["rename"] = json!("eng");
        let (ok, text) = run_deps_on(
            "renamed",
            &metadata(&baseline_edges(), &[("kernel", dep)], &[]),
        );
        check_the_renamed_edge_fails(ok, &text);
    }

    #[test]
    fn qa_target_specific_and_optional_workspace_dependencies_are_edges() {
        let mut target = dep_entry("gui", Kind::Normal);
        target["target"] = json!("cfg(unix)");
        let (ok, text) = run_deps_on(
            "target_specific",
            &metadata(&baseline_edges(), &[("prin", target)], &[]),
        );
        check_the_target_specific_edge_fails(ok, &text);

        let mut optional = dep_entry("engine", Kind::Normal);
        optional["optional"] = json!(true);
        let (ok, text) = run_deps_on(
            "optional",
            &metadata(&baseline_edges(), &[("render", optional)], &[]),
        );
        check_the_optional_edge_fails(ok, &text);
    }

    #[test]
    fn qa_registry_dependency_sharing_a_workspace_name_is_not_a_workspace_edge() {
        // REQ-SYS-004 constrains *workspace* edges. A crates.io package that happens to share a workspace
        // crate's name is not one: engine depending on registry `gui` is not engine → workspace gui.
        let registry = "registry+https://github.com/rust-lang/crates.io-index";
        let dep = json!({
            "name": "gui", "source": registry, "req": "^0.1", "kind": null, "rename": null,
            "optional": false, "uses_default_features": true, "features": [], "target": null,
            "registry": null
        });
        let pkg = json!({
            "name": "gui", "version": "0.1.0", "id": format!("{registry}#gui@0.1.0"), "license": null,
            "source": registry, "dependencies": [], "targets": [], "features": {},
            "manifest_path": "/home/.cargo/registry/src/gui-0.1.0/Cargo.toml", "edition": "2021",
            "metadata": null, "publish": null, "authors": []
        });
        let (ok, text) = run_deps_on(
            "registry_same_name",
            &metadata(&baseline_edges(), &[("engine", dep)], &[pkg]),
        );
        check_the_registry_dependency_passes(ok, &text);
        // Control: the same edge as a workspace (path) dependency fails.
        let mut edges = baseline_edges();
        edges.push(("engine", "gui", Kind::Normal));
        let (ok, _) = run_deps_on("registry_same_name_control", &metadata(&edges, &[], &[]));
        check_the_workspace_gui_edge_fails(ok);
    }

    // --- The live workspace -------------------------------------------------------------------------------

    #[test]
    fn qa_live_workspace_has_the_plan_crates_and_no_contract_crate() {
        let doc = live_metadata();
        check_the_plan_crates_and_no_contract_crate(&doc);
    }

    #[test]
    fn qa_live_workspace_edges_are_all_allowed() {
        let edges = live_edges(&live_metadata());
        check_the_live_edges_are_all_allowed(edges);
    }

    /// Runs `cargo <args>` in the workspace root on the workspace's own target directory, the one the running tests were
    /// built in, whose `--features controls` build `ci --list` reuses, as `qa_TASK-M0-06_list`'s listing does. A target
    /// directory of its own was cold in every CI run, and its full `--features controls` build outlasted the child's 600 s
    /// timer (R-214, REQ-VAL-156; gate.yml run 38598243202). `cargo xtask` is `cargo run -p xtask`, which replaces the
    /// workspace's `xtask` binary while other tests spawn it (REQ-VAL-164), so `.config/nextest.toml` runs this test alone,
    /// in the `ci-workspace` profile (R-372, REQ-SYS-078).
    fn run_cargo_on_the_workspace_target(args: &[&str]) -> std::process::Output {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        Command::new(&cargo)
            .args(args)
            .current_dir(workspace_root())
            .timed_output()
            .expect("run cargo xtask")
    }

    #[test]
    fn qa_cargo_xtask_alias_runs_deps() {
        // The acceptance command itself, through the `.cargo/config.toml` alias, on the workspace's own target directory
        // (`run_cargo_on_the_workspace_target`). Its `cargo xtask deps` run was split out so that neither held a CI
        // shard over its target (R-336, REQ-SYS-077), and R-909 retired that test: CI's own `cargo xtask deps` step runs
        // the same command through the same alias. This one keeps the listing-only `cargo xtask ci --list` (R-235,
        // REQ-VAL-166).
        // Control, run first: the alias reaches xtask's own argument handling, which refuses an unknown command. Run
        // first, its child builds xtask, so the `ci --list` child below, under its own timeout (R-214), only lists.
        let out = run_cargo_on_the_workspace_target(&["xtask", "qa-no-such-command"]);
        check_the_alias_refuses_an_unknown_command(&out);
        let out = run_cargo_on_the_workspace_target(&["xtask", "ci", "--list"]);
        check_the_alias_runs_ci(&out);
    }

    #[test]
    fn qa_kernel_is_no_std() {
        // R-185 / §7.1: "The kernel is no_std".
        let src =
            std::fs::read_to_string(workspace_root().join("crates/kernel/src/lib.rs")).unwrap();
        check_the_kernel_is_no_std(&src);
    }

    #[test]
    fn qa_ci_workflow_runs_the_per_push_steps_and_not_bench() {
        // Task deliverable + R-177: on push and pull_request; build, test, deps, `cargo xtask ci`; bench is
        // not in the per-commit workflow.
        let yml =
            std::fs::read_to_string(workspace_root().join(".github/workflows/ci.yml")).unwrap();
        check_the_ci_workflow(&yml);
    }

    #[cfg(feature = "controls")]
    mod controls {
        use super::*;
        // Negative controls for qa's tests in `qa_TASK-M0-01.rs` (REQ-VAL-007; R-199, R-209, R-212): each runs its test's
        // check, called from the shared module its test calls too (REQ-VAL-160; R-215, R-218), on an input the check must
        // reject, so the test can fail (philosophy §4.4). Where a test runs several checks, its control passes the earlier
        // ones and trips the last, as the test would. Metadata documents are written under tags `m022_*`, apart from qa's.
        // No control runs `cargo xtask ci`, which runs every control.

        use serde_json::json;
        use validation::negative_control;

        negative_control!(
            qa_oracle_is_not_trivial,
            "the oracle sign-flipped, which forbids every baseline edge",
            expected = "baseline edge",
            check_the_oracle_is_not_trivial(|from, to, kind| !expected(from, to, kind))
        );

        negative_control!(
            qa_baseline_graph_passes,
            "the baseline graph plus engine → gui, which §7.1 forbids",
            expected = "the §7.1 workspace graph fails",
            {
                let mut edges = baseline_edges();
                edges.push(("engine", "gui", Kind::Normal));
                let (ok, text) = run_deps_on("m022_baseline", &metadata(&edges, &[], &[]));
                check_the_baseline_graph_passes(ok, &text);
            }
        );

        negative_control!(
            qa_every_pair_and_kind_matches_the_crate_map,
            "prin → gui in every kind, with §7.1's verdict sign-flipped",
            expected = "case(s) disagree with §7.1",
            {
                let mut wrong = Vec::new();
                for kind in KINDS {
                    let mut edges = baseline_edges();
                    edges.push(("prin", "gui", kind));
                    let (ok, text) = run_deps_on(
                        &format!("m022_pair_{}", kind.word()),
                        &metadata(&edges, &[], &[]),
                    );
                    let flipped = !expected("prin", "gui", kind);
                    check_the_case("prin", "gui", kind, flipped, ok, &text, &mut wrong);
                }
                check_no_case_disagrees(&wrong);
            }
        );

        negative_control!(
            qa_kernel_ledger_normal_fails,
            "the baseline alone, which passes, given to the normal-edge check",
            expected = "kernel → ledger as a normal dependency passes",
            {
                let (ok, text) = run_deps_on(
                    "m022_kernel_ledger_baseline",
                    &metadata(&baseline_edges(), &[], &[]),
                );
                check_the_baseline_alone_passes(ok, &text);
                check_kernel_ledger_normal_fails(ok, &text);
            }
        );

        negative_control!(
            qa_renamed_workspace_dependency_is_still_an_edge,
            "the renamed dependency on engine in gui, where §7.1 allows it",
            expected = "a renamed forbidden workspace dependency passes",
            {
                let mut dep = dep_entry("engine", Kind::Normal);
                dep["rename"] = json!("m022_eng");
                let (ok, text) = run_deps_on(
                    "m022_renamed",
                    &metadata(&baseline_edges(), &[("gui", dep)], &[]),
                );
                check_the_renamed_edge_fails(ok, &text);
            }
        );

        negative_control!(
    qa_target_specific_and_optional_workspace_dependencies_are_edges,
    "a target-specific prin → gui, which fails, then an optional render → ledger, which §7.1 allows",
    expected = "an optional forbidden workspace dependency passes",
    {
        let mut target = dep_entry("gui", Kind::Normal);
        target["target"] = json!("cfg(windows)");
        let (ok, text) = run_deps_on(
            "m022_target_specific",
            &metadata(&baseline_edges(), &[("prin", target)], &[]),
        );
        check_the_target_specific_edge_fails(ok, &text);
        let mut optional = dep_entry("ledger", Kind::Normal);
        optional["optional"] = json!(true);
        let (ok, text) = run_deps_on(
            "m022_optional",
            &metadata(&baseline_edges(), &[("render", optional)], &[]),
        );
        check_the_optional_edge_fails(ok, &text);
    }
);

        negative_control!(
            qa_registry_dependency_sharing_a_workspace_name_is_not_a_workspace_edge,
            "engine → the workspace's gui, which fails, given to the registry check",
            expected = "is reported as a workspace edge",
            {
                let mut edges = baseline_edges();
                edges.push(("engine", "gui", Kind::Normal));
                let (ok, text) = run_deps_on("m022_workspace_gui", &metadata(&edges, &[], &[]));
                check_the_workspace_gui_edge_fails(ok);
                check_the_registry_dependency_passes(ok, &text);
            }
        );

        negative_control!(
            qa_live_workspace_has_the_plan_crates_and_no_contract_crate,
            "the live metadata with a `contract` package added",
            expected = "workspace crates differ from the plan's",
            {
                let mut doc = live_metadata();
                doc["packages"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({ "name": "contract" }));
                check_the_plan_crates_and_no_contract_crate(&doc);
            }
        );

        negative_control!(
            qa_live_workspace_edges_are_all_allowed,
            "the live edges plus engine → gui, which §7.1 forbids",
            expected = "is not allowed by §7.1",
            {
                let mut edges = live_edges(&live_metadata());
                edges.push(("engine".to_owned(), "gui".to_owned(), Kind::Normal));
                check_the_live_edges_are_all_allowed(edges);
            }
        );

        negative_control!(
            qa_cargo_xtask_alias_runs_deps,
            "the `cargo xtask ci --list` run replaced by an unknown command's, which fails",
            expected = "cargo xtask ci: ",
            {
                check_the_alias_runs_deps(&run_cargo_in_the_workspace(&["xtask", "deps"]));
                let out = run_cargo_in_the_workspace(&["xtask", "m022-no-such-command"]);
                check_the_alias_refuses_an_unknown_command(&out);
                check_the_alias_runs_ci(&out);
            }
        );

        negative_control!(
            qa_kernel_is_no_std,
            "the kernel's source with `#![no_std]` commented out",
            expected = "crates/kernel/src/lib.rs has no #![no_std]",
            {
                let src =
                    std::fs::read_to_string(workspace_root().join("crates/kernel/src/lib.rs"))
                        .unwrap();
                check_the_kernel_is_no_std(&src.replace("#![no_std]", "// #![no_std]"));
            }
        );

        negative_control!(
            qa_ci_workflow_runs_the_per_push_steps_and_not_bench,
            "ci.yml with a `cargo xtask bench` step added",
            expected = "R-177: bench is not per-commit",
            {
                let yml =
                    std::fs::read_to_string(workspace_root().join(".github/workflows/ci.yml"))
                        .unwrap();
                check_the_ci_workflow(&format!("{yml}        run: cargo xtask bench\n"));
            }
        );
    }
}

mod live_support {
    //! The helpers, inputs and checks of `qa_TASK-M0-01_live.rs`, in a module so the controls TASK-M0-22 registers in a
    //! target of their own run the test's own check on the test's own inputs, not a copy of them (REQ-VAL-160; R-215,
    //! R-218). A `tests/*.rs` file is a crate of its own, so each includes this file with `#[path]`; every item here is
    //! used by each file that includes it, but the one marked `allow(dead_code)`, which `qa_TASK-M0-29_live.rs` calls no
    //! more since R-909 retired its test of it. The `qa_m0_01` module's helpers of the same names differ (its metadata has
    //! no dependencies, its runs join stdout and stderr), so the two stay apart and qa's calls stay as they are (R-215).

    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use validation::spawn::Spawn;

    use serde_json::{json, Value};

    pub fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    /// The full `cargo metadata --format-version 1` document (the form `xtask deps` reads by default).
    pub fn live_metadata() -> Value {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let out = Command::new(cargo)
            .args(["metadata", "--format-version", "1", "--manifest-path"])
            .arg(workspace_root().join("Cargo.toml"))
            .timed_output()
            .expect("run cargo metadata");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    pub fn members(doc: &Value) -> Vec<Value> {
        let ids: Vec<&str> = doc["workspace_members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        doc["packages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| ids.contains(&p["id"].as_str().unwrap()))
            .cloned()
            .collect()
    }

    pub fn dir_of(pkg: &Value) -> PathBuf {
        Path::new(pkg["manifest_path"].as_str().unwrap())
            .parent()
            .unwrap()
            .to_path_buf()
    }

    /// Independent count of workspace edges: dependencies whose `path` is a member's directory.
    pub fn independent_edge_count(doc: &Value) -> usize {
        let ms = members(doc);
        ms.iter()
            .flat_map(|p| p["dependencies"].as_array().unwrap().iter())
            .filter(|d| d["source"].is_null())
            .filter_map(|d| d["path"].as_str())
            .filter(|path| ms.iter().any(|m| dir_of(m) == Path::new(path)))
            .count()
    }

    pub fn tmpdir() -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("qa_TASK-M0-01_live");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Runs `xtask deps --metadata <doc>`; returns (success, stdout, stderr).
    pub fn run_deps_on(tag: &str, doc: &Value) -> (bool, String, String) {
        let path = tmpdir().join(format!("{tag}.json"));
        std::fs::write(&path, serde_json::to_vec(doc).unwrap()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["deps", "--metadata"])
            .arg(&path)
            .timed_output()
            .expect("run xtask");
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// The "N workspace edge(s)" figure from a passing run.
    pub fn reported_edges(stdout: &str) -> usize {
        stdout
            .split_whitespace()
            .zip(stdout.split_whitespace().skip(1))
            .find(|(_, next)| *next == "workspace")
            .and_then(|(n, _)| n.parse().ok())
            .unwrap_or_else(|| panic!("no edge count in xtask deps output:\n{stdout}"))
    }

    /// A path dependency entry, as `cargo metadata` writes it.
    pub fn path_dep(name: &str, path: &Path) -> Value {
        json!({
            "name": name, "source": null, "req": "*", "kind": null, "rename": null, "optional": false,
            "uses_default_features": true, "features": [], "target": null, "registry": null,
            "path": path.to_str().unwrap()
        })
    }

    pub fn with_dep_on(doc: &Value, from: &str, dep: Value) -> Value {
        let mut doc = doc.clone();
        let ids: Vec<String> = members(&doc)
            .iter()
            .map(|p| p["id"].as_str().unwrap().to_owned())
            .collect();
        let pkgs = doc["packages"].as_array_mut().unwrap();
        let pkg = pkgs
            .iter_mut()
            .find(|p| p["name"] == from && ids.contains(&p["id"].as_str().unwrap().to_owned()))
            .unwrap_or_else(|| panic!("no workspace member {from}"));
        pkg["dependencies"].as_array_mut().unwrap().push(dep);
        doc
    }

    pub fn member_dir(doc: &Value, name: &str) -> PathBuf {
        dir_of(members(doc).iter().find(|p| p["name"] == name).unwrap())
    }

    /// `qa_live_deps_sees_every_live_workspace_edge`'s check on `want`, the independent count: the reader found edges.
    pub fn check_the_independent_reader_finds_edges(want: usize) {
        assert!(
            want > 0,
            "independent reader found no workspace edges: the reader is broken"
        );
    }

    /// `qa_live_deps_sees_every_live_workspace_edge`'s check on the run `out` of `xtask deps` on the workspace (the
    /// default path, reading cargo metadata itself): it passes and reports `want` edges.
    // Called by `qa_TASK-M0-01_live.rs` and its controls, not by `qa_TASK-M0-29_live.rs`, which includes this module too:
    // R-909 retired its one caller there, `qa_m0_29_live_default_path_check_accepts_the_live_count`.
    #[allow(dead_code)]
    pub fn check_the_default_path_sees_every_edge(out: &Output, want: usize) {
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "xtask deps fails:\n{stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            reported_edges(&stdout),
            want,
            "xtask deps does not see every live workspace edge"
        );
    }

    /// `qa_live_deps_sees_every_live_workspace_edge`'s check on the unmodified document through `--metadata` (`ok`,
    /// `stdout`, `stderr`): it passes and reports `want` edges.
    pub fn check_the_unmodified_metadata_passes(ok: bool, stdout: &str, stderr: &str, want: usize) {
        assert!(ok, "the unmodified live metadata fails:\n{stderr}");
        assert_eq!(reported_edges(stdout), want);
    }

    /// `qa_live_metadata_with_a_forbidden_edge_fails`'s check on one case, the real metadata plus `from → to` (normal):
    /// `xtask deps` (`ok`, `stderr`) fails naming the edge (and, for kernel → ledger, its kind).
    pub fn check_the_forbidden_edge_fails(from: &str, to: &str, ok: bool, stderr: &str) {
        assert!(!ok, "real metadata plus {from} → {to} (normal) passes");
        assert!(
            stderr.contains(&format!("{from} → {to}")),
            "{from} → {to} not named:\n{stderr}"
        );
        if (from, to) == ("kernel", "ledger") {
            assert!(
                stderr.contains("normal"),
                "kernel → ledger failure does not name its kind:\n{stderr}"
            );
        }
    }

    /// `qa_live_path_package_outside_the_workspace_is_not_a_workspace_edge`'s check: engine's path dependency on a `gui`
    /// outside the workspace passes.
    pub fn check_the_outside_package_passes(ok: bool, stderr: &str) {
        assert!(
            ok,
            "a non-member path package named gui is reported as a workspace edge:\n{stderr}"
        );
    }

    /// `qa_live_path_package_outside_the_workspace_is_not_a_workspace_edge`'s check on its control: engine → the
    /// workspace's gui fails.
    pub fn check_the_inside_package_fails(ok: bool) {
        assert!(!ok, "control: engine → workspace gui passes");
    }

    /// A path dependency on the member `to` of `doc`, of the dependency kind `kind`.
    pub fn with_kind(doc: &Value, to: &str, kind: &str) -> Value {
        let mut dep = path_dep(to, &member_dir(doc, to));
        dep["kind"] = json!(kind);
        dep
    }

    /// `qa_live_metadata_with_the_r187_validation_edges`'s check: the real metadata plus `from` → validation (dev) passes.
    pub fn check_the_validation_dev_edge_passes(from: &str, ok: bool, stderr: &str) {
        assert!(
            ok,
            "real metadata plus {from} → validation (dev) fails:\n{stderr}"
        );
    }

    /// `qa_live_metadata_with_the_r187_validation_edges`'s check on its control: the real metadata plus `from` →
    /// validation (normal) fails.
    pub fn check_the_validation_normal_edge_fails(from: &str, ok: bool) {
        assert!(
            !ok,
            "control: real metadata plus {from} → validation (normal) passes"
        );
    }

    /// `qa_live_metadata_with_the_r187_validation_edges`'s check: the real metadata plus gui → validation (dev) fails,
    /// naming the edge.
    pub fn check_gui_validation_dev_fails(ok: bool, stderr: &str) {
        assert!(!ok, "real metadata plus gui → validation (dev) passes");
        assert!(stderr.contains("gui → validation"), "{stderr}");
    }

    /// `qa_live_metadata_with_the_r187_validation_edges`'s check: the real metadata plus validation → prin (of kind
    /// `tag`) fails, naming the edge.
    pub fn check_validation_prin_fails(tag: &str, ok: bool, stderr: &str) {
        assert!(!ok, "real metadata plus validation → prin ({tag}) passes");
        assert!(stderr.contains("validation → prin"), "{stderr}");
    }
}

mod live_workspace {
    //! QA tests for TASK-M0-01 (re-check): `cargo xtask deps` on the *real* `cargo metadata` of this workspace.
    //!
    //! REQ-SYS-004 verify: "cargo xtask deps finds no workspace edge outside systems_architecture §7.1's
    //! allowed-edge table". A pass on the live workspace is evidence only if the check actually sees the live
    //! workspace's edges; a reader that drops them (for example by failing to match real paths) would pass
    //! vacuously. So these tests (1) compare the edge count `xtask deps` reports with an independent count, and
    //! (2) inject a forbidden edge into the real metadata document and require it to fail, with the unmodified
    //! document as the control.

    use super::live_support::*;
    use std::process::Command;
    use validation::spawn::Spawn;

    #[test]
    fn qa_live_deps_sees_every_live_workspace_edge() {
        let doc = live_metadata();
        let want = independent_edge_count(&doc);
        check_the_independent_reader_finds_edges(want);

        // The default path (`cargo xtask deps`, reading cargo metadata itself).
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .arg("deps")
            .current_dir(workspace_root())
            .timed_output()
            .expect("run xtask deps");
        check_the_default_path_sees_every_edge(&out, want);

        // The same document through --metadata (the control used below).
        let (ok, stdout, stderr) = run_deps_on("live_unmodified", &doc);
        check_the_unmodified_metadata_passes(ok, &stdout, &stderr, want);
    }

    #[test]
    fn qa_live_metadata_with_a_forbidden_edge_fails() {
        let doc = live_metadata();
        // Each forbidden edge the task names, injected into the real document as a path dependency on the real
        // member directory. Control: `qa_live_deps_sees_every_live_workspace_edge` (the unmodified doc passes).
        for (from, to) in [
            ("kernel", "engine"),
            ("engine", "gui"),
            ("ledger", "engine"),
            ("kernel", "ledger"),
        ] {
            let dep = path_dep(to, &member_dir(&doc, to));
            let (ok, _, stderr) =
                run_deps_on(&format!("live_{from}_{to}"), &with_dep_on(&doc, from, dep));
            check_the_forbidden_edge_fails(from, to, ok, &stderr);
        }
    }

    #[test]
    fn qa_live_path_package_outside_the_workspace_is_not_a_workspace_edge() {
        // REQ-SYS-004 is about *workspace* edges. A path dependency named `gui` whose directory is not the
        // workspace's gui is not engine → gui. Control: the same entry pointing at the member directory fails.
        let doc = live_metadata();
        let outside = workspace_root().join("target/qa-not-a-member/gui");
        let (ok, _, stderr) = run_deps_on(
            "live_outside_gui",
            &with_dep_on(&doc, "engine", path_dep("gui", &outside)),
        );
        check_the_outside_package_passes(ok, &stderr);
        let inside = member_dir(&doc, "gui");
        let (ok, _, _) = run_deps_on(
            "live_inside_gui",
            &with_dep_on(&doc, "engine", path_dep("gui", &inside)),
        );
        check_the_inside_package_fails(ok);
    }

    #[test]
    fn qa_live_metadata_with_the_r187_validation_edges() {
        // R-187 on the real document. Allowed: kernel and ledger take validation as a dev-dependency (their
        // real src/ does not use it). Forbidden: gui → validation (dev), validation → prin (normal and dev).
        let doc = live_metadata();
        for from in ["kernel", "ledger"] {
            let (ok, _, stderr) = run_deps_on(
                &format!("live_{from}_validation_dev"),
                &with_dep_on(&doc, from, with_kind(&doc, "validation", "dev")),
            );
            check_the_validation_dev_edge_passes(from, ok, &stderr);
            let (ok, _, _) = run_deps_on(
                &format!("live_{from}_validation_normal"),
                &with_dep_on(
                    &doc,
                    from,
                    path_dep("validation", &member_dir(&doc, "validation")),
                ),
            );
            check_the_validation_normal_edge_fails(from, ok);
        }
        let (ok, _, stderr) = run_deps_on(
            "live_gui_validation_dev",
            &with_dep_on(&doc, "gui", with_kind(&doc, "validation", "dev")),
        );
        check_gui_validation_dev_fails(ok, &stderr);
        for (tag, dep) in [
            ("normal", path_dep("prin", &member_dir(&doc, "prin"))),
            ("dev", with_kind(&doc, "prin", "dev")),
        ] {
            let (ok, _, stderr) = run_deps_on(
                &format!("live_validation_prin_{tag}"),
                &with_dep_on(&doc, "validation", dep),
            );
            check_validation_prin_fails(tag, ok, &stderr);
        }
    }

    #[cfg(feature = "controls")]
    mod controls {
        use super::*;
        // Negative controls for qa's tests in `qa_TASK-M0-01_live.rs` (REQ-VAL-007; R-199, R-209, R-212): each runs its
        // test's check, called from the shared module its test calls too (REQ-VAL-160; R-215, R-218), on the real
        // `cargo metadata` document with one input the check must reject, so the test can fail (philosophy §4.4). Where a
        // test runs several checks, its control passes the earlier ones and trips the last, as the test would. Documents are
        // written under tags `m022_*`, apart from qa's.

        use std::process::Command;
        use validation::negative_control;
        use validation::spawn::Spawn;

        negative_control!(
    qa_live_deps_sees_every_live_workspace_edge,
    "the edge count of the real document plus one edge, compared with what `xtask deps` sees in the real one",
    expected = "xtask deps does not see every live workspace edge",
    {
        let doc = live_metadata();
        let want = independent_edge_count(&doc);
        check_the_independent_reader_finds_edges(want);
        let (ok, stdout, stderr) = run_deps_on("m022_live_unmodified", &doc);
        check_the_unmodified_metadata_passes(ok, &stdout, &stderr, want);
        let more = with_dep_on(
            &doc,
            "engine",
            path_dep("ledger", &member_dir(&doc, "ledger")),
        );
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .arg("deps")
            .current_dir(workspace_root())
            .timed_output()
            .expect("run xtask deps");
        check_the_default_path_sees_every_edge(&out, independent_edge_count(&more));
    }
);

        negative_control!(
            qa_live_metadata_with_a_forbidden_edge_fails,
            "the real document plus a second engine → ledger, which §7.1 allows",
            expected = "real metadata plus engine → ledger (normal) passes",
            {
                let doc = live_metadata();
                let dep = path_dep("ledger", &member_dir(&doc, "ledger"));
                let (ok, _, stderr) =
                    run_deps_on("m022_live_engine_ledger", &with_dep_on(&doc, "engine", dep));
                check_the_forbidden_edge_fails("engine", "ledger", ok, &stderr);
            }
        );

        negative_control!(
    qa_live_path_package_outside_the_workspace_is_not_a_workspace_edge,
    "the path dependency on the workspace's own gui, which fails, given to the outside-package check",
    expected = "a non-member path package named gui is reported as a workspace edge",
    {
        let doc = live_metadata();
        let inside = path_dep("gui", &member_dir(&doc, "gui"));
        let (ok, _, stderr) = run_deps_on("m022_live_inside_gui", &with_dep_on(&doc, "engine", inside));
        check_the_inside_package_fails(ok);
        check_the_outside_package_passes(ok, &stderr);
    }
);

        negative_control!(
    qa_live_metadata_with_the_r187_validation_edges,
    "gui → validation (dev), which R-187 forbids, given to the check that kernel's and ledger's pass",
    expected = "real metadata plus gui → validation (dev) fails",
    {
        let doc = live_metadata();
        let normal = path_dep("validation", &member_dir(&doc, "validation"));
        let (ok, _, _) = run_deps_on("m022_live_kernel_validation", &with_dep_on(&doc, "kernel", normal));
        check_the_validation_normal_edge_fails("kernel", ok);
        let prin = with_kind(&doc, "prin", "dev");
        let (ok, _, stderr) = run_deps_on("m022_live_validation_prin", &with_dep_on(&doc, "validation", prin));
        check_validation_prin_fails("dev", ok, &stderr);
        let gui = with_kind(&doc, "validation", "dev");
        let (ok, _, stderr) = run_deps_on("m022_live_gui_validation", &with_dep_on(&doc, "gui", gui));
        check_gui_validation_dev_fails(ok, &stderr);
        check_the_validation_dev_edge_passes("gui", ok, &stderr);
    }
);
    }
}

mod live_workspace_accepts {
    //! QA tests for TASK-M0-29, written from REQ-VAL-160 — "the helpers and inline checks in qa's
    //! `xtask/tests/qa_TASK-M0-01.rs` and `qa_TASK-M0-01_live.rs` must live in shared test-support modules that each test
    //! and a control can both call, so a control in a new target trips the test's own assertion and shares its inputs" —
    //! not from the implementation.
    //!
    //! This file is such a new target for `support/qa_m0_01_live.rs`: it uses every item of the module but
    //! `check_the_default_path_sees_every_edge`, whose test here R-909 retired (`qa_TASK-M0-01_live.rs` still calls it),
    //! and runs each check on an input it must accept (the test) and on one it must reject, tripping the check's own
    //! assertion by its message (the control, R-176, R-212). The inputs are the real `cargo metadata` document with one
    //! edge injected, as in `qa_TASK-M0-01_live.rs`; the allowed and forbidden edges are §7.1's and R-187's. Documents are
    //! written under tags `qa29_*`, apart from that file's.
    // The file name `qa_TASK-M0-29_live` gives a crate name that is not snake case.

    use super::live_support::*;
    use serde_json::Value;
    use validation::negative_control;

    /// The real metadata plus `from → to`, a normal path dependency on the member's directory.
    fn live_plus(from: &str, to: &str) -> Value {
        let doc = live_metadata();
        let dep = path_dep(to, &member_dir(&doc, to));
        with_dep_on(&doc, from, dep)
    }

    /// The real metadata plus `from → to` of dependency kind `kind`.
    fn live_plus_kind(from: &str, to: &str, kind: &str) -> Value {
        let doc = live_metadata();
        let dep = with_kind(&doc, to, kind);
        with_dep_on(&doc, from, dep)
    }

    // --- The independent count and the default path --------------------------------------------------------------

    #[test]
    fn qa_m0_29_live_independent_reader_check_accepts_the_live_count() {
        check_the_independent_reader_finds_edges(independent_edge_count(&live_metadata()));
    }

    negative_control!(
        qa_m0_29_live_independent_reader_check_accepts_the_live_count,
        "a count of zero is a broken reader, so the reader check must reject it",
        expected = "independent reader found no workspace edges",
        check_the_independent_reader_finds_edges(0)
    );

    #[test]
    fn qa_m0_29_live_independent_count_sees_an_injected_edge() {
        // The independent count moves by one with one more member edge, and not with a dependency on a path outside.
        let doc = live_metadata();
        let base = independent_edge_count(&doc);
        assert_eq!(
            independent_edge_count(&live_plus("kernel", "engine")),
            base + 1,
            "the independent count misses an injected member edge"
        );
        let outside = workspace_root().join("target/qa29-not-a-member/gui");
        let off = with_dep_on(&doc, "engine", path_dep("gui", &outside));
        check_the_count_is_unchanged(base, &off);
    }

    /// `qa_m0_29_live_independent_count_sees_an_injected_edge`'s check: `doc`'s independent count is still `base`.
    fn check_the_count_is_unchanged(base: usize, doc: &Value) {
        assert_eq!(
            independent_edge_count(doc),
            base,
            "the independent count counts a non-member path"
        );
    }

    negative_control!(
        qa_m0_29_live_independent_count_sees_an_injected_edge,
        "a member edge injected moves the count, so the unchanged-count check must reject it",
        expected = "the independent count counts a non-member path",
        check_the_count_is_unchanged(
            independent_edge_count(&live_metadata()),
            &live_plus("kernel", "engine"),
        )
    );

    #[test]
    fn qa_m0_29_live_unmodified_check_accepts_the_live_document() {
        let doc = live_metadata();
        let want = independent_edge_count(&doc);
        let (ok, stdout, stderr) = run_deps_on("qa29_live_unmodified", &doc);
        check_the_unmodified_metadata_passes(ok, &stdout, &stderr, want);
    }

    negative_control!(
    qa_m0_29_live_unmodified_check_accepts_the_live_document,
    "the live document plus kernel → engine fails, so the unmodified-document check must reject it",
    expected = "the unmodified live metadata fails",
    {
        let doc = live_plus("kernel", "engine");
        let want = independent_edge_count(&doc);
        let (ok, stdout, stderr) = run_deps_on("qa29_live_unmodified_nc", &doc);
        check_the_unmodified_metadata_passes(ok, &stdout, &stderr, want);
    }
);

    // --- Injected edges -----------------------------------------------------------------------------------------

    #[test]
    fn qa_m0_29_live_forbidden_check_accepts_each_forbidden_edge() {
        for (from, to) in [
            ("kernel", "engine"),
            ("engine", "gui"),
            ("ledger", "engine"),
            ("kernel", "ledger"),
        ] {
            let (ok, _, stderr) =
                run_deps_on(&format!("qa29_live_{from}_{to}"), &live_plus(from, to));
            check_the_forbidden_edge_fails(from, to, ok, &stderr);
        }
    }

    negative_control!(
    qa_m0_29_live_forbidden_check_accepts_each_forbidden_edge,
    "the live document plus engine → ledger (allowed) passes, so the forbidden-edge check must reject it",
    expected = "real metadata plus engine → ledger (normal) passes",
    {
        let (ok, _, stderr) = run_deps_on("qa29_live_engine_ledger_nc", &live_plus("engine", "ledger"));
        check_the_forbidden_edge_fails("engine", "ledger", ok, &stderr);
    }
);

    #[test]
    fn qa_m0_29_live_forbidden_check_accepts_kernel_ledger_naming_its_kind() {
        let (ok, _, stderr) = run_deps_on("qa29_live_kl_kind", &live_plus("kernel", "ledger"));
        check_the_forbidden_edge_fails("kernel", "ledger", ok, &stderr);
    }

    negative_control!(
        qa_m0_29_live_forbidden_check_accepts_kernel_ledger_naming_its_kind,
        "a kernel → ledger failure that does not name its kind must be rejected",
        expected = "kernel → ledger failure does not name its kind",
        check_the_forbidden_edge_fails(
            "kernel",
            "ledger",
            false,
            "forbidden edge: kernel → ledger"
        )
    );

    /// The real metadata plus engine → a path package named `gui`, outside the workspace or the member.
    fn engine_on_gui(outside: bool) -> Value {
        let doc = live_metadata();
        let dir = if outside {
            workspace_root().join("target/qa29-not-a-member/gui")
        } else {
            member_dir(&doc, "gui")
        };
        with_dep_on(&doc, "engine", path_dep("gui", &dir))
    }

    #[test]
    fn qa_m0_29_live_outside_check_accepts_a_non_member_gui() {
        let (ok, _, stderr) = run_deps_on("qa29_live_outside", &engine_on_gui(true));
        check_the_outside_package_passes(ok, &stderr);
    }

    negative_control!(
        qa_m0_29_live_outside_check_accepts_a_non_member_gui,
        "engine on the member gui fails, so the outside-package check must reject it",
        expected = "a non-member path package named gui is reported as a workspace edge",
        {
            let (ok, _, stderr) = run_deps_on("qa29_live_outside_nc", &engine_on_gui(false));
            check_the_outside_package_passes(ok, &stderr);
        }
    );

    #[test]
    fn qa_m0_29_live_inside_check_accepts_the_member_gui() {
        let (ok, _, _) = run_deps_on("qa29_live_inside", &engine_on_gui(false));
        check_the_inside_package_fails(ok);
    }

    negative_control!(
        qa_m0_29_live_inside_check_accepts_the_member_gui,
        "engine on a non-member gui passes, so the inside-package check must reject it",
        expected = "control: engine → workspace gui passes",
        {
            let (ok, _, _) = run_deps_on("qa29_live_inside_nc", &engine_on_gui(true));
            check_the_inside_package_fails(ok);
        }
    );

    // --- R-187 --------------------------------------------------------------------------------------------------

    #[test]
    fn qa_m0_29_live_validation_dev_check_accepts_kernel_and_ledger() {
        for from in ["kernel", "ledger"] {
            let (ok, _, stderr) = run_deps_on(
                &format!("qa29_live_{from}_validation_dev"),
                &live_plus_kind(from, "validation", "dev"),
            );
            check_the_validation_dev_edge_passes(from, ok, &stderr);
        }
    }

    negative_control!(
        qa_m0_29_live_validation_dev_check_accepts_kernel_and_ledger,
        "kernel → validation as a normal dependency fails, so the dev-edge check must reject it",
        expected = "real metadata plus kernel → validation (dev) fails",
        {
            let (ok, _, stderr) = run_deps_on(
                "qa29_live_kernel_validation_dev_nc",
                &live_plus("kernel", "validation"),
            );
            check_the_validation_dev_edge_passes("kernel", ok, &stderr);
        }
    );

    #[test]
    fn qa_m0_29_live_validation_normal_check_accepts_kernel_and_ledger() {
        for from in ["kernel", "ledger"] {
            let (ok, _, _) = run_deps_on(
                &format!("qa29_live_{from}_validation_normal"),
                &live_plus(from, "validation"),
            );
            check_the_validation_normal_edge_fails(from, ok);
        }
    }

    negative_control!(
        qa_m0_29_live_validation_normal_check_accepts_kernel_and_ledger,
        "ledger → validation as a dev-dependency passes, so the normal-edge check must reject it",
        expected = "control: real metadata plus ledger → validation (normal) passes",
        {
            let (ok, _, _) = run_deps_on(
                "qa29_live_ledger_validation_normal_nc",
                &live_plus_kind("ledger", "validation", "dev"),
            );
            check_the_validation_normal_edge_fails("ledger", ok);
        }
    );

    #[test]
    fn qa_m0_29_live_gui_validation_check_accepts_the_dev_edge() {
        let (ok, _, stderr) = run_deps_on(
            "qa29_live_gui_validation_dev",
            &live_plus_kind("gui", "validation", "dev"),
        );
        check_gui_validation_dev_fails(ok, &stderr);
    }

    negative_control!(
    qa_m0_29_live_gui_validation_check_accepts_the_dev_edge,
    "prin → validation as a dev-dependency passes, so the gui → validation check must reject it",
    expected = "real metadata plus gui → validation (dev) passes",
    {
        let (ok, _, stderr) = run_deps_on(
            "qa29_live_gui_validation_dev_nc",
            &live_plus_kind("prin", "validation", "dev"),
        );
        check_gui_validation_dev_fails(ok, &stderr);
    }
);

    #[test]
    fn qa_m0_29_live_validation_prin_check_accepts_both_kinds() {
        for (tag, doc) in [
            ("normal", live_plus("validation", "prin")),
            ("dev", live_plus_kind("validation", "prin", "dev")),
        ] {
            let (ok, _, stderr) = run_deps_on(&format!("qa29_live_validation_prin_{tag}"), &doc);
            check_validation_prin_fails(tag, ok, &stderr);
        }
    }

    negative_control!(
        qa_m0_29_live_validation_prin_check_accepts_both_kinds,
        "validation → engine (allowed) passes, so the validation → prin check must reject it",
        expected = "real metadata plus validation → prin (normal) passes",
        {
            let (ok, _, stderr) = run_deps_on(
                "qa29_live_validation_engine_nc",
                &live_plus("validation", "engine"),
            );
            check_validation_prin_fails("normal", ok, &stderr);
        }
    );

    // --- The reported count --------------------------------------------------------------------------------------

    #[test]
    fn qa_m0_29_live_reported_edges_reads_the_figure() {
        // `dir_of` and `members` are the reader's own: every member's directory holds its manifest.
        let doc = live_metadata();
        for m in members(&doc) {
            assert!(dir_of(&m).join("Cargo.toml").is_file(), "{}", m["name"]);
        }
        check_the_figure(
            "xtask deps: 17 workspace edge(s), all allowed by §7.1\n",
            17,
        );
    }

    /// `qa_m0_29_live_reported_edges_reads_the_figure`'s check: `reported_edges` reads `n` from `stdout`.
    fn check_the_figure(stdout: &str, n: usize) {
        assert_eq!(
            reported_edges(stdout),
            n,
            "reported_edges misreads {stdout}"
        );
    }

    negative_control!(
        qa_m0_29_live_reported_edges_reads_the_figure,
        "output without the figure has no count, so reading it must fail",
        expected = "no edge count in xtask deps output",
        check_the_figure("xtask deps: all allowed\n", 17)
    );
}

mod r191_support {
    //! The helpers, inputs and checks of `qa_TASK-M0-01_r191.rs`, in a module so the controls TASK-M0-22 registers in a
    //! target of their own run the test's own check on the test's own inputs, not a copy of them (REQ-VAL-161; R-215,
    //! R-218). A `tests/*.rs` file is a crate of its own, so each includes this file with `#[path]`; every item here is
    //! used by each file that includes it.

    use std::path::{Path, PathBuf};

    // Written only when their content changes, each with its own target directory kept across runs (R-231).
    use super::fixture_tree;
    use std::process::Command;
    use validation::spawn::Spawn;

    pub const VALIDATION_DEV: &str =
        "\n[dev-dependencies]\nvalidation = { path = \"../validation\" }\n";

    /// A unit test that uses the validation crate by its plain name.
    pub const UNIT_USE: &str =
        "pub fn f() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {\n        \
                        let _ = validation::Harness;\n    }\n}\n";

    /// An integration-test (or example, or bench) body that uses the validation crate.
    pub const EXTERNAL_USE: &str =
        "#[allow(dead_code)]\nfn uses() {\n    let _ = validation::Harness;\n}\n\n\
                            #[test]\nfn t() {\n    uses();\n}\n";

    /// A package manifest: `[package]` for `name`, then `extra` verbatim.
    pub fn manifest(name: &str, extra: &str) -> String {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}")
    }

    /// kernel's manifest, then `extra`.
    pub fn kernel_manifest(extra: &str) -> String {
        manifest("kernel", extra)
    }

    /// Writes the workspace for `case`; `files` (paths relative to the root) are written last, over the defaults, which
    /// give kernel and ledger no dev-dependency.
    pub fn workspace(case: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_TASK-M0-01_r191")
            .join(case);
        let mut all: Vec<(String, String)> = vec![
        (
            "Cargo.toml".into(),
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/ledger\", \"crates/kernel\", \"crates/validation\"]\n"
                .into(),
        ),
        ("crates/ledger/Cargo.toml".into(), manifest("ledger", "")),
        ("crates/ledger/src/lib.rs".into(), "pub fn ledger() {}\n".into()),
        ("crates/kernel/Cargo.toml".into(), kernel_manifest("")),
        ("crates/kernel/src/lib.rs".into(), "pub fn kernel() {}\n".into()),
        (
            "crates/validation/Cargo.toml".into(),
            manifest(
                "validation",
                "\n[dependencies]\nledger = { path = \"../ledger\" }\nkernel = { path = \"../kernel\" }\n",
            ),
        ),
        ("crates/validation/src/lib.rs".into(), "pub struct Harness;\n".into()),
    ];
        all.extend(files.iter().map(|(p, t)| (p.to_string(), t.to_string())));
        fixture_tree::write_tree(&root, &all);
        root
    }

    /// Runs `xtask deps --manifest-path <root>/Cargo.toml`; returns (success, stdout, stderr).
    pub fn deps(root: &Path) -> (bool, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["deps", "--manifest-path"])
            .arg(root.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run xtask");
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.success(), text(&out.stdout), text(&out.stderr))
    }

    /// Control: the workspace, as written (with its dev-dependency), compiles every target of `krate` in test mode.
    pub fn compiles_with_the_dependency(case: &str, root: &Path, krate: &str) {
        let out = Command::new(env!("CARGO"))
            .args([
                "check",
                "--offline",
                "--all-targets",
                "--all-features",
                "-p",
                krate,
                "--manifest-path",
            ])
            .arg(root.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run cargo check");
        assert!(
        out.status.success(),
        "{case}: control: {krate} does not compile even with its validation dev-dependency:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    }

    /// `xtask deps` fails on `root`, showing a compiler error (`error[E…]`) that names `file` (part of a path), and its
    /// control compiles. Returns stderr.
    pub fn fails_with_compiler_error(case: &str, root: &Path, krate: &str, file: &str) -> String {
        let (ok, stdout, stderr) = deps(root);
        assert!(!ok, "{case}: a unit test of {krate} that uses validation passes xtask deps:\n{stdout}\n{stderr}");
        assert!(
            stderr.contains("error[E"),
            "{case}: stderr does not show the compiler's error:\n{stderr}"
        );
        assert!(
            validation::paths::slashed(&stderr).contains(file),
            "{case}: the compiler's error does not name {file}:\n{stderr}"
        );
        compiles_with_the_dependency(case, root, krate);
        stderr
    }

    /// `xtask deps` passes on `root` and says the compile check ran and passed (it was not skipped or not needed).
    pub fn passes_the_compile_check(case: &str, root: &Path) {
        let (ok, stdout, stderr) = deps(root);
        assert!(ok, "{case}: xtask deps fails:\n{stdout}\n{stderr}");
        assert!(
            stdout.contains("compile check passed"),
            "{case}: the compile check did not run:\n{stdout}"
        );
    }

    /// Premise of `qa_unit_test_of_a_lib_with_test_false_fails`: the unit test is built and run by `cargo test --lib`.
    pub fn premise_cargo_test_lib_runs_the_unit_test(root: &Path) {
        let out = Command::new(env!("CARGO"))
            .args([
                "test",
                "--offline",
                "-p",
                "kernel",
                "--lib",
                "--manifest-path",
            ])
            .arg(root.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run cargo test");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("test tests::t ... ok"),
            "premise: {stdout}"
        );
    }

    /// `qa_unit_test_of_a_lib_with_test_false_fails`'s check: `xtask deps` fails on `root`.
    pub fn check_lib_test_false_fails(root: &Path) {
        let (ok, stdout, stderr) = deps(root);
        assert!(
        !ok,
        "a kernel unit test that uses validation, in a lib with `test = false`, passes xtask deps:\n{stdout}\n{stderr}"
    );
    }

    /// The target directory cargo reports for the workspace at `root`, emptied: a fixture's target directory is kept across
    /// runs (R-231), and the stable-target-directory checks need the check's directory made by their own first run.
    pub fn target_directory(root: &Path) -> PathBuf {
        let out = Command::new(env!("CARGO"))
            .args([
                "metadata",
                "--format-version",
                "1",
                "--no-deps",
                "--offline",
                "--manifest-path",
            ])
            .arg(root.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run cargo metadata");
        let doc: serde_json::Value = serde_json::from_slice(&out.stdout).expect("metadata JSON");
        let target = PathBuf::from(doc["target_directory"].as_str().expect("target_directory"));
        let _ = std::fs::remove_dir_all(&target);
        target
    }

    /// The directories directly under `t`, sorted (none if `t` does not exist).
    pub fn dirs(t: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(t)
            .map(|r| {
                r.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// The bytes of `rel` under `root`.
    pub fn read(root: &Path, rel: &str) -> Vec<u8> {
        std::fs::read(root.join(rel)).unwrap()
    }

    /// `xtask deps` fails on `root`, whose kernel unit test uses validation.
    pub fn check_the_use_fails(root: &Path) {
        let (ok, _, stderr) = deps(root);
        assert!(!ok, "the unit test that uses validation passes:\n{stderr}");
    }

    /// kernel's file `rel` under `root` still has the bytes `before`.
    pub fn check_unchanged(root: &Path, rel: &str, before: &[u8]) {
        assert_eq!(
            read(root, rel),
            before,
            "xtask deps changed kernel's {}",
            rel.strip_prefix("crates/kernel/").unwrap_or(rel)
        );
    }

    /// The check left no `Cargo.toml.orig` beside kernel's manifest.
    pub fn check_no_orig(root: &Path) {
        assert!(!root.join("crates/kernel/Cargo.toml.orig").exists());
    }

    /// The first run created a directory under `target` (`after` has one `before` lacks).
    pub fn check_a_new_target_dir(target: &Path, before: &[PathBuf], after: &[PathBuf]) {
        let new: Vec<&PathBuf> = after.iter().filter(|d| !before.contains(d)).collect();
        assert!(
        !new.is_empty(),
        "the compile check left no target directory under {} (before: {before:?}, after: {after:?})",
        target.display()
    );
    }

    /// The second run used the directories of the first: `target` still holds exactly `after_first`.
    pub fn check_the_same_target_dir(target: &Path, after_first: &[PathBuf]) {
        assert_eq!(
            dirs(target),
            after_first,
            "the second run used a different target directory: not stable"
        );
    }
}

mod unit_test_use {
    //! QA tests for TASK-M0-01, R-187's integration-test condition as R-191 and R-192 check it, written from
    //! REQ-SYS-004's verify detail — "in kernel and ledger no unit test uses validation (R-187): when either takes
    //! validation as a dev-dependency, cargo xtask deps copies the workspace to a temporary directory, removes validation
    //! from their dev-dependencies there and runs cargo check -p kernel -p ledger --lib --tests --all-features (R-192),
    //! and fails, showing the compiler's error, when that does not compile, whatever the route of the use (alias, macro,
    //! #[path], include!) (R-191, which lifts R-189's and R-190's token rules)" — and the task's Deliverables ("with a
    //! stable `CARGO_TARGET_DIR` under `target/`"), not from the implementation.
    //!
    //! These replace qa's token-level tests of R-187 to R-190 (R-191's one-round exception). Each case is a real cargo
    //! workspace on disk: `ledger`; `kernel`; `validation`, depending on
    //! both. `xtask deps --manifest-path` runs on it.
    //!
    //! Controls (R-176): every failing case is paired with (1) a plain `cargo check --tests` of the same workspace, with
    //! its dev-dependency, which must pass, so the use is real and compiles where R-187 allows it, and (2) where the case
    //! is about the place of the use, the same workspace with the use moved or removed, which must pass `xtask deps`.

    use super::r191_support::*;

    /// R-187 for ledger as for kernel, in the crate root and in a nested module file; the failure shows the compiler's
    /// error at that file. Control: the same use in `tests/` passes the check.
    #[test]
    fn qa_unit_test_use_in_kernel_or_ledger_fails_and_its_integration_test_passes() {
        for krate in ["kernel", "ledger"] {
            let cargo = format!("crates/{krate}/Cargo.toml");
            let text = if krate == "kernel" {
                kernel_manifest(VALIDATION_DEV)
            } else {
                manifest(krate, VALIDATION_DEV)
            };
            for (at, lib, file) in [
                (
                    "root",
                    UNIT_USE.to_owned(),
                    format!("crates/{krate}/src/lib.rs"),
                ),
                (
                    "nested",
                    "mod a;\n".to_owned(),
                    format!("crates/{krate}/src/a/b.rs"),
                ),
            ] {
                let case = format!("{krate}_{at}");
                let lib_path = format!("crates/{krate}/src/lib.rs");
                let root = workspace(
                    &case,
                    &[
                        (&cargo, &text),
                        (&lib_path, &lib),
                        (&format!("crates/{krate}/src/a/mod.rs"), "mod b;\n"),
                        (&format!("crates/{krate}/src/a/b.rs"), UNIT_USE),
                    ],
                );
                fails_with_compiler_error(&case, &root, krate, &file);
            }
            let case = format!("{krate}_integration");
            let root = workspace(
                &case,
                &[
                    (&cargo, &text),
                    (&format!("crates/{krate}/tests/uses.rs"), EXTERNAL_USE),
                ],
            );
            passes_the_compile_check(&case, &root);
            compiles_with_the_dependency(&case, &root, krate);
        }
    }

    /// "removes validation from their dev-dependencies" covers every way a manifest declares that dev-dependency: renamed
    /// (`harness = { package = "validation" }`), inherited from the workspace (`validation.workspace = true`), inherited
    /// and renamed, and in a platform table (`[target.'cfg(all())'.dev-dependencies]`, which applies on every host).
    /// Control for each: `compiles_with_the_dependency`; and the same manifest with a unit test that does not use the
    /// crate passes the check.
    #[test]
    fn qa_every_form_of_the_dev_dependency_is_removed() {
        let ws_members = "[workspace]\nresolver = \"2\"\nmembers = [\"crates/ledger\", \"crates/kernel\", \"crates/validation\"]\n";
        let ws_dep = format!(
        "{ws_members}\n[workspace.dependencies]\nvalidation = {{ path = \"crates/validation\" }}\n"
    );
        let ws_renamed =
        format!("{ws_members}\n[workspace.dependencies]\nharness = {{ package = \"validation\", path = \"crates/validation\" }}\n");
        let harness_use = UNIT_USE.replace("validation::", "harness::");
        let cases: [(&str, &str, String, String); 4] = [
        (
            "renamed",
            ws_members,
            kernel_manifest("\n[dev-dependencies]\nharness = { package = \"validation\", path = \"../validation\" }\n"),
            harness_use.clone(),
        ),
        ("inherited", &ws_dep, kernel_manifest("\n[dev-dependencies]\nvalidation.workspace = true\n"), UNIT_USE.into()),
        (
            "inherited_renamed",
            &ws_renamed,
            kernel_manifest("\n[dev-dependencies]\nharness = { workspace = true }\n"),
            harness_use,
        ),
        (
            "platform_table",
            ws_members,
            kernel_manifest("\n[target.'cfg(all())'.dev-dependencies]\nvalidation = { path = \"../validation\" }\n"),
            UNIT_USE.into(),
        ),
    ];
        for (case, ws, kernel, lib) in cases {
            let files = |lib: &str| {
                vec![
                    ("Cargo.toml".to_owned(), ws.to_owned()),
                    ("crates/kernel/Cargo.toml".to_owned(), kernel.clone()),
                    ("crates/kernel/src/lib.rs".to_owned(), lib.to_owned()),
                ]
            };
            let as_refs = |v: &[(String, String)]| {
                v.iter()
                    .map(|(a, b)| (a.clone(), b.clone()))
                    .collect::<Vec<_>>()
            };
            let with = as_refs(&files(&lib));
            let with: Vec<(&str, &str)> =
                with.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            let root = workspace(case, &with);
            fails_with_compiler_error(case, &root, "kernel", "crates/kernel/src/lib.rs");

            let control = format!("{case}_control");
            let without = as_refs(&files(
                "pub fn f() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n",
            ));
            let without: Vec<(&str, &str)> = without
                .iter()
                .map(|(a, b)| (a.as_str(), b.as_str()))
                .collect();
            passes_the_compile_check(&control, &workspace(&control, &without));
        }
    }

    /// `--tests` compiles the unit tests of binary targets too: a unit test in kernel's `src/main.rs` or in
    /// `src/bin/tool.rs` that uses validation fails. Control: the same binaries without the use pass.
    #[test]
    fn qa_unit_test_in_a_kernel_binary_fails() {
        let cargo = kernel_manifest(VALIDATION_DEV);
        let main = format!("fn main() {{}}\n\n{UNIT_USE}");
        let plain = "fn main() {}\n";
        for (case, file) in [
            ("bin_main", "crates/kernel/src/main.rs"),
            ("bin_tool", "crates/kernel/src/bin/tool.rs"),
        ] {
            let root = workspace(case, &[("crates/kernel/Cargo.toml", &cargo), (file, &main)]);
            fails_with_compiler_error(case, &root, "kernel", file);
            let control = format!("{case}_control");
            passes_the_compile_check(
                &control,
                &workspace(
                    &control,
                    &[("crates/kernel/Cargo.toml", &cargo), (file, plain)],
                ),
            );
        }
    }

    /// `[lib] test = false` stops `cargo test` from building the unit tests by default, but `cargo test -p kernel --lib`
    /// still builds and runs them (premise, checked below), with the validation dev-dependency, so they are unit tests
    /// that use validation (R-187), and the check must fail. Control: the same manifest without the use passes.
    #[test]
    fn qa_unit_test_of_a_lib_with_test_false_fails() {
        let cargo = kernel_manifest(&format!("\n[lib]\ntest = false\n{VALIDATION_DEV}"));
        let root = workspace(
            "lib_test_false",
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/src/lib.rs", UNIT_USE),
            ],
        );
        // Premise: the unit test is built and run by `cargo test --lib`.
        premise_cargo_test_lib_runs_the_unit_test(&root);
        check_lib_test_false_fails(&root);
        let control = workspace(
            "lib_test_false_control",
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/src/lib.rs", "pub fn f() {}\n"),
            ],
        );
        passes_the_compile_check("lib_test_false_control", &control);
    }

    /// R-192 for ledger: a ledger unit test behind a ledger feature (off by default) that uses validation fails.
    /// Control: the same feature-gated test without the use passes.
    #[test]
    fn qa_ledger_unit_test_behind_a_feature_fails() {
        let cargo = manifest(
            "ledger",
            &format!("\n[features]\nslow = []\n{VALIDATION_DEV}"),
        );
        let gated = UNIT_USE.replace("#[cfg(test)]", "#[cfg(all(test, feature = \"slow\"))]");
        let root = workspace(
            "ledger_feature",
            &[
                ("crates/ledger/Cargo.toml", &cargo),
                ("crates/ledger/src/lib.rs", &gated),
            ],
        );
        fails_with_compiler_error(
            "ledger_feature",
            &root,
            "ledger",
            "crates/ledger/src/lib.rs",
        );
        let plain = "pub fn f() {}\n\n#[cfg(all(test, feature = \"slow\"))]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
        let control = workspace(
            "ledger_feature_control",
            &[
                ("crates/ledger/Cargo.toml", &cargo),
                ("crates/ledger/src/lib.rs", plain),
            ],
        );
        passes_the_compile_check("ledger_feature_control", &control);
    }

    /// The routes qa's token-level tests used (R-188 to R-190), now checked by compiling: in ledger, a `#[path]` under
    /// `cfg_attr`, and an `include!` imported under another name; in kernel, `include` passed to a macro as an ident, a
    /// `path = …` passed as a `meta` fragment, and an `include!` in a macro defined in one file and invoked in another.
    /// Each loads a file outside `src/` whose unit test uses validation, and must fail. Control: R-191 lifts the token
    /// rules, so the same route loading the same file without the use passes.
    #[test]
    fn qa_path_and_include_routes_fail_only_when_the_loaded_file_uses_validation() {
        let used = "#[test]\nfn t() {\n    let _ = validation::Harness;\n}\n";
        let unused = "#[test]\nfn t() {}\n";
        let routes: [(&str, &str, &str, Option<&str>); 5] = [
        ("ledger", "cfg_attr_path", "#[cfg(test)]\n#[cfg_attr(all(), path = \"../gen/t.rs\")]\nmod t;\n", None),
        (
            "ledger",
            "include_alias",
            "use std::include as inc;\n\n#[cfg(test)]\nmod t {\n    super::inc!(\"../gen/t.rs\");\n}\n",
            None,
        ),
        (
            "kernel",
            "macro_ident",
            "macro_rules! load {\n    ($i:ident) => {\n        #[cfg(test)]\n        mod t {\n            \
             $i!(\"../gen/t.rs\");\n        }\n    };\n}\n\nload!(include);\n",
            None,
        ),
        (
            "kernel",
            "meta_fragment",
            "macro_rules! load {\n    ($a:meta) => {\n        #[cfg(test)]\n        #[$a]\n        mod t;\n    };\n}\n\n\
             load!(path = \"../gen/t.rs\");\n",
            None,
        ),
        (
            "kernel",
            "macro_elsewhere",
            "#[macro_use]\nmod m;\n\n#[cfg(test)]\nmod t {\n    load!();\n}\n",
            Some("macro_rules! load {\n    () => {\n        include!(\"../gen/t.rs\");\n    };\n}\n"),
        ),
    ];
        for (krate, route, lib, macros) in routes {
            let cargo_path = format!("crates/{krate}/Cargo.toml");
            let cargo = if krate == "kernel" {
                kernel_manifest(VALIDATION_DEV)
            } else {
                manifest(krate, VALIDATION_DEV)
            };
            let lib_path = format!("crates/{krate}/src/lib.rs");
            let mod_path = format!("crates/{krate}/src/m.rs");
            let gen_path = format!("crates/{krate}/gen/t.rs");
            let files = |body: &'static str| -> Vec<(String, String)> {
                let mut v = vec![
                    (cargo_path.clone(), cargo.clone()),
                    (lib_path.clone(), lib.to_owned()),
                    (gen_path.clone(), body.to_owned()),
                ];
                if let Some(m) = macros {
                    v.push((mod_path.clone(), m.to_owned()));
                }
                v
            };
            let with = files(used);
            let with: Vec<(&str, &str)> =
                with.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            let case = format!("route_{route}");
            let root = workspace(&case, &with);
            fails_with_compiler_error(&case, &root, krate, "gen/t.rs");

            let without = files(unused);
            let without: Vec<(&str, &str)> = without
                .iter()
                .map(|(a, b)| (a.as_str(), b.as_str()))
                .collect();
            let control = format!("route_{route}_control");
            passes_the_compile_check(&control, &workspace(&control, &without));
        }
    }

    /// Integration tests, examples and benches are not unit tests: R-187 lets them use validation, however they are
    /// declared (auto-discovered, `tests/<dir>/main.rs`, or an explicit `[[test]]`, `[[example]]` or `[[bench]]`).
    /// Control: `compiles_with_the_dependency` shows each does use it; the unit-test cases above show the check can fail.
    #[test]
    fn qa_integration_tests_examples_and_benches_may_use_validation() {
        let example = "fn main() {\n    let _ = validation::Harness;\n}\n";
        let explicit = kernel_manifest(&format!(
        "{VALIDATION_DEV}\n[[test]]\nname = \"explicit\"\npath = \"checks/explicit.rs\"\n\n\
         [[example]]\nname = \"demo\"\npath = \"demos/demo.rs\"\n\n[[bench]]\nname = \"b\"\npath = \"perf/b.rs\"\nharness = false\n"
    ));
        let auto = kernel_manifest(VALIDATION_DEV);
        let cases: [(&str, Vec<(&str, &str)>); 2] = [
            (
                "auto",
                vec![
                    ("crates/kernel/Cargo.toml", &auto),
                    ("crates/kernel/tests/dir/main.rs", EXTERNAL_USE),
                    ("crates/kernel/examples/e.rs", example),
                    ("crates/kernel/benches/b.rs", example),
                ],
            ),
            (
                "explicit",
                vec![
                    ("crates/kernel/Cargo.toml", &explicit),
                    ("crates/kernel/checks/explicit.rs", EXTERNAL_USE),
                    ("crates/kernel/demos/demo.rs", example),
                    ("crates/kernel/perf/b.rs", example),
                ],
            ),
        ];
        for (case, files) in cases {
            let case = format!("external_{case}");
            let root = workspace(&case, &files);
            compiles_with_the_dependency(&case, &root, "kernel");
            passes_the_compile_check(&case, &root);
        }
    }

    /// The check edits a copy, never the workspace: after a failing and a passing run, kernel's manifest and sources are
    /// byte-identical. And it compiles with a stable `CARGO_TARGET_DIR` under the workspace's target directory (task
    /// Deliverables): a directory created there by the run, the same one on a second run. Control on the premise: before
    /// the first run, the target directory has no such new directory.
    #[test]
    fn qa_the_check_leaves_the_workspace_unchanged_and_uses_a_stable_target_dir_under_target() {
        let cargo = kernel_manifest(VALIDATION_DEV);
        let root = workspace(
            "unchanged",
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/src/lib.rs", UNIT_USE),
            ],
        );
        let target = target_directory(&root);
        // This workspace's own target directory is inside it (no CARGO_TARGET_DIR in force) only if cargo says so; the
        // check's directory must be under whatever cargo reports.
        let before = dirs(&target);

        let (manifest_before, lib_before) = (
            read(&root, "crates/kernel/Cargo.toml"),
            read(&root, "crates/kernel/src/lib.rs"),
        );
        check_the_use_fails(&root);
        check_unchanged(&root, "crates/kernel/Cargo.toml", &manifest_before);
        check_unchanged(&root, "crates/kernel/src/lib.rs", &lib_before);
        check_no_orig(&root);

        let after_first = dirs(&target);
        check_a_new_target_dir(&target, &before, &after_first);
        std::fs::write(root.join("crates/kernel/src/lib.rs"), "pub fn f() {}\n").unwrap();
        passes_the_compile_check("unchanged_second", &root);
        check_the_same_target_dir(&target, &after_first);
        check_unchanged(&root, "crates/kernel/Cargo.toml", &manifest_before);
    }

    #[cfg(feature = "controls")]
    mod controls {
        use super::*;
        // Negative controls for qa's tests in `qa_TASK-M0-01_r191.rs` (REQ-VAL-007; R-199, R-209, R-212): each runs its
        // test's check, called from the shared module its test calls too (REQ-VAL-161; R-215, R-218), on a workspace the
        // check must reject, so the test can fail (philosophy §4.4). A case's use of validation is taken out by rewriting the
        // shared `UNIT_USE`; where a test runs several checks, its control passes the earlier ones and trips the last, as the
        // test would. Workspaces are named `m022_*`, apart from qa's cases, which write to the same directory.

        use validation::negative_control;

        /// `UNIT_USE` with its use of validation taken out: the same unit test, compiling without the crate.
        fn unused() -> String {
            UNIT_USE.replace("validation::Harness", "()")
        }

        negative_control!(
            qa_unit_test_use_in_kernel_or_ledger_fails_and_its_integration_test_passes,
            "the use in an integration test of kernel, which passes, given to the unit-test check",
            expected =
                "m022_integration: a unit test of kernel that uses validation passes xtask deps",
            {
                let cargo = kernel_manifest(VALIDATION_DEV);
                let root = workspace(
                    "m022_integration",
                    &[
                        ("crates/kernel/Cargo.toml", &cargo),
                        ("crates/kernel/tests/m022.rs", EXTERNAL_USE),
                    ],
                );
                passes_the_compile_check("m022_integration", &root);
                compiles_with_the_dependency("m022_integration", &root, "kernel");
                fails_with_compiler_error("m022_integration", &root, "kernel", "tests/m022.rs");
            }
        );

        negative_control!(
            qa_every_form_of_the_dev_dependency_is_removed,
            "a renamed dev-dependency on validation that kernel's unit test does not use",
            expected = "m022_renamed: a unit test of kernel that uses validation passes xtask deps",
            {
                let cargo = kernel_manifest(
            "\n[dev-dependencies]\nm022 = { package = \"validation\", path = \"../validation\" }\n",
        );
                let root = workspace(
                    "m022_renamed",
                    &[
                        ("crates/kernel/Cargo.toml", &cargo),
                        ("crates/kernel/src/lib.rs", &unused()),
                    ],
                );
                fails_with_compiler_error(
                    "m022_renamed",
                    &root,
                    "kernel",
                    "crates/kernel/src/lib.rs",
                );
            }
        );

        negative_control!(
            qa_unit_test_in_a_kernel_binary_fails,
            "a kernel binary whose unit test does not use validation",
            expected = "m022_bin: a unit test of kernel that uses validation passes xtask deps",
            {
                let cargo = kernel_manifest(VALIDATION_DEV);
                let main = format!("fn main() {{}}\n\n{}", unused());
                let root = workspace(
                    "m022_bin",
                    &[
                        ("crates/kernel/Cargo.toml", &cargo),
                        ("crates/kernel/src/bin/m022.rs", &main),
                    ],
                );
                fails_with_compiler_error(
                    "m022_bin",
                    &root,
                    "kernel",
                    "crates/kernel/src/bin/m022.rs",
                );
            }
        );

        negative_control!(
    qa_unit_test_of_a_lib_with_test_false_fails,
    "a lib with `test = false` whose unit test, which `cargo test --lib` runs, does not use validation",
    expected = "in a lib with `test = false`, passes xtask deps",
    {
        let cargo = kernel_manifest(&format!(
            "{VALIDATION_DEV}\n[lib]\ntest = false\ndoctest = false\n"
        ));
        let root = workspace(
            "m022_lib_test_false",
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/src/lib.rs", &unused()),
            ],
        );
        premise_cargo_test_lib_runs_the_unit_test(&root);
        check_lib_test_false_fails(&root);
    }
);

        negative_control!(
            qa_ledger_unit_test_behind_a_feature_fails,
            "a ledger unit test behind a feature that does not use validation",
            expected =
                "m022_ledger_feature: a unit test of ledger that uses validation passes xtask deps",
            {
                let cargo = manifest(
                    "ledger",
                    &format!("\n[features]\nm022 = []\n{VALIDATION_DEV}"),
                );
                let gated =
                    unused().replace("#[cfg(test)]", "#[cfg(all(test, feature = \"m022\"))]");
                let root = workspace(
                    "m022_ledger_feature",
                    &[
                        ("crates/ledger/Cargo.toml", &cargo),
                        ("crates/ledger/src/lib.rs", &gated),
                    ],
                );
                passes_the_compile_check("m022_ledger_feature", &root);
                fails_with_compiler_error(
                    "m022_ledger_feature",
                    &root,
                    "ledger",
                    "crates/ledger/src/lib.rs",
                );
            }
        );

        negative_control!(
            qa_path_and_include_routes_fail_only_when_the_loaded_file_uses_validation,
            "a `#[path]` route in ledger loading a unit test that does not use validation",
            expected = "m022_route: a unit test of ledger that uses validation passes xtask deps",
            {
                let cargo = manifest("ledger", VALIDATION_DEV);
                let root = workspace(
                    "m022_route",
                    &[
                        ("crates/ledger/Cargo.toml", &cargo),
                        (
                            "crates/ledger/src/lib.rs",
                            "#[cfg(test)]\n#[path = \"../m022/t.rs\"]\nmod t;\n",
                        ),
                        ("crates/ledger/m022/t.rs", "#[test]\nfn t() {}\n"),
                    ],
                );
                fails_with_compiler_error("m022_route", &root, "ledger", "m022/t.rs");
            }
        );

        negative_control!(
            qa_integration_tests_examples_and_benches_may_use_validation,
            "an integration test that uses validation beside a unit test that uses it too",
            expected = "m022_external_and_unit: xtask deps fails",
            {
                let cargo = kernel_manifest(VALIDATION_DEV);
                let root = workspace(
                    "m022_external_and_unit",
                    &[
                        ("crates/kernel/Cargo.toml", &cargo),
                        ("crates/kernel/tests/m022/main.rs", EXTERNAL_USE),
                        ("crates/kernel/src/lib.rs", UNIT_USE),
                    ],
                );
                compiles_with_the_dependency("m022_external_and_unit", &root, "kernel");
                passes_the_compile_check("m022_external_and_unit", &root);
            }
        );

        negative_control!(
    qa_the_check_leaves_the_workspace_unchanged_and_uses_a_stable_target_dir_under_target,
    "the directories under the target after the first run, compared with those from before it",
    expected = "the second run used a different target directory: not stable",
    {
        let cargo = kernel_manifest(VALIDATION_DEV);
        let root = workspace(
            "m022_unchanged",
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/src/lib.rs", UNIT_USE),
            ],
        );
        let target = target_directory(&root);
        let before = dirs(&target);
        let manifest_before = read(&root, "crates/kernel/Cargo.toml");
        check_the_use_fails(&root);
        check_unchanged(&root, "crates/kernel/Cargo.toml", &manifest_before);
        check_no_orig(&root);
        check_a_new_target_dir(&target, &before, &dirs(&target));
        check_the_same_target_dir(&target, &before);
    }
);
    }
}

mod unit_test_use_helpers {
    //! QA tests for TASK-M0-30, written from REQ-VAL-161 — "the helpers and inline checks in qa's
    //! `xtask/tests/qa_TASK-M0-01_r191.rs` ... must live in shared test-support modules that each test and a control can
    //! both call, so a control in a new target trips the test's own assertion and shares its inputs" — not from the
    //! implementation.
    //!
    //! This file is such a new target: it includes `support/qa_m0_01_r191.rs` as a control of TASK-M0-22 will, uses
    //! every item of it (so the module compiles, without dead code, in a target other than the one it was moved from),
    //! and runs each check twice: on an input it must accept (the test), and on one it must reject, tripping the check's
    //! own assertion by its message (the control, R-176, R-212). Workspaces are named `qa30_*`, apart from the cases of
    //! `qa_TASK-M0-01_r191.rs`, which write to the same directory.
    // The file name `qa_TASK-M0-30_…` gives a crate name that is not snake case.

    use super::r191_support::*;
    use std::path::PathBuf;
    use validation::negative_control;

    /// A scratch directory of this file's own, emptied.
    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_TASK-M0-30_r191")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A kernel workspace whose unit test uses validation, with the dev-dependency (R-187 forbids it).
    fn kernel_unit_use(case: &str) -> PathBuf {
        let cargo = kernel_manifest(VALIDATION_DEV);
        workspace(
            case,
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/src/lib.rs", UNIT_USE),
            ],
        )
    }

    /// A kernel workspace whose integration test uses validation, with the dev-dependency (R-187 allows it).
    fn kernel_external_use(case: &str) -> PathBuf {
        let cargo = kernel_manifest(VALIDATION_DEV);
        workspace(
            case,
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/tests/uses.rs", EXTERNAL_USE),
            ],
        )
    }

    /// `fails_with_compiler_error`, called from a new target, accepts a kernel unit test that uses validation.
    #[test]
    fn qa_m0_30_r191_compiler_error_check_accepts_a_unit_test_use() {
        let root = kernel_unit_use("qa30_unit");
        let stderr =
            fails_with_compiler_error("qa30_unit", &root, "kernel", "crates/kernel/src/lib.rs");
        assert!(stderr.contains("error[E"), "{stderr}");
    }

    negative_control!(
        qa_m0_30_r191_compiler_error_check_accepts_a_unit_test_use,
        "the use in an integration test passes xtask deps, so the failure check must reject it",
        expected = "a unit test of kernel that uses validation passes xtask deps",
        {
            fails_with_compiler_error(
                "qa30_unit_nc",
                &kernel_external_use("qa30_unit_nc"),
                "kernel",
                "crates/kernel/tests/uses.rs",
            );
        }
    );

    /// `passes_the_compile_check` and `compiles_with_the_dependency`, called from a new target, accept a ledger
    /// integration test that uses validation.
    #[test]
    fn qa_m0_30_r191_pass_check_accepts_an_integration_test_use() {
        let cargo = manifest("ledger", VALIDATION_DEV);
        let root = workspace(
            "qa30_ledger_it",
            &[
                ("crates/ledger/Cargo.toml", &cargo),
                ("crates/ledger/tests/uses.rs", EXTERNAL_USE),
            ],
        );
        passes_the_compile_check("qa30_ledger_it", &root);
        compiles_with_the_dependency("qa30_ledger_it", &root, "ledger");
    }

    negative_control!(
        qa_m0_30_r191_pass_check_accepts_an_integration_test_use,
        "a unit-test use fails xtask deps, so the pass check must reject it",
        expected = "xtask deps fails",
        passes_the_compile_check("qa30_ledger_it_nc", &kernel_unit_use("qa30_ledger_it_nc"))
    );

    /// `compiles_with_the_dependency` accepts a kernel whose integration test uses its validation dev-dependency.
    #[test]
    fn qa_m0_30_r191_compile_control_accepts_a_real_dependency() {
        let root = kernel_external_use("qa30_compiles");
        compiles_with_the_dependency("qa30_compiles", &root, "kernel");
    }

    negative_control!(
    qa_m0_30_r191_compile_control_accepts_a_real_dependency,
    "without the dev-dependency the use does not compile, so the compile control must reject it",
    expected = "does not compile even with its validation dev-dependency",
    compiles_with_the_dependency(
        "qa30_compiles_nc",
        &workspace(
            "qa30_compiles_nc",
            &[("crates/kernel/tests/uses.rs", EXTERNAL_USE)],
        ),
        "kernel",
    )
);

    /// `premise_cargo_test_lib_runs_the_unit_test` and `check_lib_test_false_fails`, called from a new target, on a lib
    /// with `test = false` whose unit test uses validation.
    #[test]
    fn qa_m0_30_r191_lib_test_false_check_accepts_the_use() {
        let cargo = kernel_manifest(&format!("\n[lib]\ntest = false\n{VALIDATION_DEV}"));
        let root = workspace(
            "qa30_test_false",
            &[
                ("crates/kernel/Cargo.toml", &cargo),
                ("crates/kernel/src/lib.rs", UNIT_USE),
            ],
        );
        premise_cargo_test_lib_runs_the_unit_test(&root);
        check_lib_test_false_fails(&root);
    }

    negative_control!(
        qa_m0_30_r191_lib_test_false_check_accepts_the_use,
        "the same lib without the use passes xtask deps, so the test = false check must reject it",
        expected = "in a lib with `test = false`, passes xtask deps",
        check_lib_test_false_fails(&workspace(
            "qa30_test_false_nc",
            &[
                (
                    "crates/kernel/Cargo.toml",
                    &kernel_manifest(&format!("\n[lib]\ntest = false\n{VALIDATION_DEV}")),
                ),
                ("crates/kernel/src/lib.rs", "pub fn f() {}\n"),
            ],
        ))
    );

    /// The unchanged-workspace and stable-target-directory checks, called from a new target, in the order
    /// `qa_the_check_leaves_the_workspace_unchanged_and_uses_a_stable_target_dir_under_target` runs them.
    #[test]
    fn qa_m0_30_r191_unchanged_and_stable_target_checks_accept_the_check() {
        let root = kernel_unit_use("qa30_unchanged");
        let target = target_directory(&root);
        let before = dirs(&target);
        let (manifest_before, lib_before) = (
            read(&root, "crates/kernel/Cargo.toml"),
            read(&root, "crates/kernel/src/lib.rs"),
        );
        check_the_use_fails(&root);
        check_unchanged(&root, "crates/kernel/Cargo.toml", &manifest_before);
        check_unchanged(&root, "crates/kernel/src/lib.rs", &lib_before);
        check_no_orig(&root);
        let after_first = dirs(&target);
        check_a_new_target_dir(&target, &before, &after_first);
        std::fs::write(root.join("crates/kernel/src/lib.rs"), "pub fn f() {}\n").unwrap();
        passes_the_compile_check("qa30_unchanged_second", &root);
        check_the_same_target_dir(&target, &after_first);
    }

    negative_control!(
        qa_m0_30_r191_unchanged_and_stable_target_checks_accept_the_check,
        "a workspace without the use passes xtask deps, so the use check must reject it",
        expected = "the unit test that uses validation passes",
        check_the_use_fails(&kernel_external_use("qa30_unchanged_nc"))
    );

    /// `check_unchanged` accepts a file whose bytes are those read before.
    #[test]
    fn qa_m0_30_r191_unchanged_check_accepts_the_same_bytes() {
        let root = kernel_unit_use("qa30_bytes");
        let before = read(&root, "crates/kernel/src/lib.rs");
        check_unchanged(&root, "crates/kernel/src/lib.rs", &before);
    }

    negative_control!(
        qa_m0_30_r191_unchanged_check_accepts_the_same_bytes,
        "a file whose bytes changed must fail the unchanged check, naming the file",
        expected = "xtask deps changed kernel's src/lib.rs",
        check_unchanged(
            &kernel_unit_use("qa30_bytes_nc"),
            "crates/kernel/src/lib.rs",
            b"pub fn f() {}\n",
        )
    );

    /// `check_no_orig` accepts a workspace with no `Cargo.toml.orig` beside kernel's manifest.
    #[test]
    fn qa_m0_30_r191_no_orig_check_accepts_a_clean_workspace() {
        check_no_orig(&kernel_unit_use("qa30_orig"));
    }

    negative_control!(
        qa_m0_30_r191_no_orig_check_accepts_a_clean_workspace,
        "a Cargo.toml.orig left beside kernel's manifest must fail the check",
        expected = "Cargo.toml.orig",
        {
            let root = kernel_unit_use("qa30_orig_nc");
            std::fs::write(root.join("crates/kernel/Cargo.toml.orig"), "").unwrap();
            check_no_orig(&root);
        }
    );

    /// `check_a_new_target_dir` accepts a directory the run created.
    #[test]
    fn qa_m0_30_r191_new_target_dir_check_accepts_a_new_directory() {
        let t = scratch("new_dir");
        let before = dirs(&t);
        std::fs::create_dir(t.join("compile-check")).unwrap();
        let after = dirs(&t);
        check_a_new_target_dir(&t, &before, &after);
    }

    negative_control!(
        qa_m0_30_r191_new_target_dir_check_accepts_a_new_directory,
        "no directory created by the run must fail the check",
        expected = "the compile check left no target directory under",
        {
            let t = scratch("new_dir_nc");
            std::fs::create_dir(t.join("compile-check")).unwrap();
            let before = dirs(&t);
            check_a_new_target_dir(&t, &before, &dirs(&t));
        }
    );

    /// `check_the_same_target_dir` accepts a target directory holding exactly the first run's directories.
    #[test]
    fn qa_m0_30_r191_same_target_dir_check_accepts_the_same_directories() {
        let t = scratch("same_dir");
        std::fs::create_dir(t.join("compile-check")).unwrap();
        let after_first = dirs(&t);
        check_the_same_target_dir(&t, &after_first);
    }

    negative_control!(
        qa_m0_30_r191_same_target_dir_check_accepts_the_same_directories,
        "a second run that adds a directory must fail the stability check",
        expected = "the second run used a different target directory: not stable",
        {
            let t = scratch("same_dir_nc");
            std::fs::create_dir(t.join("compile-check")).unwrap();
            let after_first = dirs(&t);
            std::fs::create_dir(t.join("another")).unwrap();
            check_the_same_target_dir(&t, &after_first);
        }
    );
}

mod r193_support {
    //! The helpers and checks of `qa_TASK-M0-01_r193.rs`, in a module so the controls TASK-M0-22 registers in a target
    //! of their own run the test's own check, not a copy of it (REQ-VAL-161; R-215, R-218). A `tests/*.rs` file is a crate
    //! of its own, so each includes this file with `#[path]`; every item here is used by each file that includes it. The
    //! r194 module's helpers are near-duplicates of these, kept apart so qa's calls stay as they are (R-215).

    use std::path::{Path, PathBuf};

    // Written only when their content changes, each with its own target directory kept across runs (R-231).
    use super::fixture_tree;
    use std::process::Command;
    use validation::spawn::Spawn;

    pub const VALIDATION_DEV: &str =
        "\n[dev-dependencies]\nvalidation = { path = \"../validation\" }\n";

    /// A library whose unit test, under `cfg`, uses the validation crate (`used`) or does not.
    pub fn lib_rs(cfg: &str, used: bool) -> String {
        let body = if used {
            "let _ = validation::Harness;"
        } else {
            ""
        };
        format!("pub fn f() {{}}\n\n#[cfg({cfg})]\nmod tests {{\n    #[test]\n    fn t() {{\n        {body}\n    }}\n}}\n")
    }

    /// A package manifest: `pre` (top-level keys before `[package]`), `[package]` for `name`, then `extra`.
    pub fn manifest(pre: &str, name: &str, extra: &str) -> String {
        format!(
            "{pre}[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}"
        )
    }

    /// The manifest of `krate` with the validation dev-dependency.
    pub fn crate_manifest(krate: &str, pre: &str, extra: &str) -> String {
        manifest(pre, krate, &format!("{extra}{VALIDATION_DEV}"))
    }

    /// Writes a cargo workspace (ledger; kernel; validation, depending on both) for `case`,
    /// with `files` written over the defaults.
    pub fn workspace(case: &str, files: &[(String, String)]) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_TASK-M0-01_r193")
            .join(case);
        let mut all: Vec<(String, String)> = vec![
        (
            "Cargo.toml".into(),
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/ledger\", \"crates/kernel\", \"crates/validation\"]\n"
                .into(),
        ),
        ("crates/ledger/Cargo.toml".into(), manifest("", "ledger", "")),
        ("crates/ledger/src/lib.rs".into(), "pub fn ledger() {}\n".into()),
        (
            "crates/kernel/Cargo.toml".into(),
            manifest("", "kernel", ""),
        ),
        ("crates/kernel/src/lib.rs".into(), "pub fn kernel() {}\n".into()),
        (
            "crates/validation/Cargo.toml".into(),
            manifest("", "validation", "\n[dependencies]\nledger = { path = \"../ledger\" }\nkernel = { path = \"../kernel\" }\n"),
        ),
        ("crates/validation/src/lib.rs".into(), "pub struct Harness;\n".into()),
    ];
        all.extend(files.iter().cloned());
        fixture_tree::write_tree(&root, &all);
        root
    }

    /// Runs `xtask deps --manifest-path <root>/Cargo.toml`; returns (success, stdout, stderr).
    pub fn deps(root: &Path) -> (bool, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["deps", "--manifest-path"])
            .arg(root.join("Cargo.toml"))
            .env("CARGO", env!("CARGO"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run xtask");
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.success(), text(&out.stdout), text(&out.stderr))
    }

    /// Premise: `cargo test -p <krate> --lib <flags>` on `root`, with the dev-dependency, builds and runs `tests::t`.
    pub fn premise_cargo_test_runs_the_unit_test(
        case: &str,
        root: &Path,
        krate: &str,
        flags: &[&str],
    ) {
        let out = Command::new(env!("CARGO"))
            .args(["test", "--offline", "-p", krate, "--lib"])
            .args(flags)
            .arg("--manifest-path")
            .arg(root.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run cargo test");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
        out.status.success() && stdout.contains("test tests::t ... ok"),
        "{case}: premise: `cargo test -p {krate} --lib {flags:?}` does not run the unit test that uses validation:\n\
         {stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    }

    /// The case fails `xtask deps` (with the compiler's error naming the file), and its control (no use) passes it with
    /// the compile check run.
    pub fn fails_and_its_control_passes(
        case: &str,
        krate: &str,
        pre: &str,
        extra: &str,
        cfg: &str,
        flags: &[&str],
    ) {
        let toml = format!("crates/{krate}/Cargo.toml");
        let lib = format!("crates/{krate}/src/lib.rs");
        let cargo = crate_manifest(krate, pre, extra);
        let root = workspace(
            case,
            &[
                (toml.clone(), cargo.clone()),
                (lib.clone(), lib_rs(cfg, true)),
            ],
        );
        premise_cargo_test_runs_the_unit_test(case, &root, krate, flags);
        check_the_case_fails(case, &root, krate, &lib, flags);

        let control = format!("{case}_control");
        let root = workspace(&control, &[(toml, cargo), (lib, lib_rs(cfg, false))]);
        check_the_control_passes(&control, &root);
    }

    /// `fails_and_its_control_passes`'s check on the case: `xtask deps` fails on `root`, with the compiler's error naming
    /// `lib`.
    pub fn check_the_case_fails(case: &str, root: &Path, krate: &str, lib: &str, flags: &[&str]) {
        let (ok, stdout, stderr) = deps(root);
        assert!(
        !ok,
        "{case}: a unit test of {krate} that `cargo test --lib {flags:?}` builds with validation passes xtask deps \
         (R-187; R-193's only known limit is another platform):\n{stdout}\n{stderr}"
    );
        assert!(
            stderr.contains("error[E"),
            "{case}: stderr does not show the compiler's error:\n{stderr}"
        );
        assert!(
            validation::paths::slashed(&stderr).contains(lib),
            "{case}: the compiler's error does not name {lib}:\n{stderr}"
        );
    }

    /// `fails_and_its_control_passes`'s check on the control: `xtask deps` passes on `root`, with the compile check run.
    pub fn check_the_control_passes(control: &str, root: &Path) {
        let (ok, stdout, stderr) = deps(root);
        assert!(
            ok,
            "{control}: the same workspace without the use fails xtask deps:\n{stdout}\n{stderr}"
        );
        assert!(
            stdout.contains("compile check passed"),
            "{control}: the compile check did not run:\n{stdout}"
        );
    }
}

mod gated_unit_test {
    //! QA tests for TASK-M0-01 after R-193, written from REQ-SYS-004's statement and verify detail — "in kernel and
    //! ledger no unit test uses validation (R-187) ... runs cargo check -p kernel -p ledger --lib --tests --all-features
    //! (R-192, so a unit test behind any feature is compiled), and fails ... whatever the route of the use ...; the
    //! compile check builds for the host only, so a unit test gated on another platform is not seen, its known limit
    //! (R-193)" — not from the implementation.
    //!
    //! R-193 names one known limit: a unit test gated on another platform. Every other unit test that `cargo test` builds
    //! on the host, with the validation dev-dependency, is one R-187 forbids, and the check must see it:
    //! - a unit test gated on the host's own platform (the scope R-193 keeps);
    //! - a unit test gated on the *absence* of a feature, which plain `cargo test` (default features) builds, and which
    //!   `--all-features` alone switches off;
    //! - a unit test gated on `not(debug_assertions)`, which `cargo test --release` builds;
    //! - a `[lib]` with `test = false` written as an inline or dotted table, and ledger's `[lib] test = false`.
    //!
    //! Each failing case first shows its premise: `cargo test` (with the flags named) builds and runs that unit test with
    //! the dev-dependency, so it is a unit test that uses validation. Control for each (R-176): the same workspace with
    //! the use removed passes `xtask deps` with the compile check run.

    use super::r193_support::*;

    /// R-193 keeps the host in scope: a unit test gated on the host's own `target_os`, and on its family, is seen.
    #[test]
    fn qa_a_unit_test_gated_on_the_host_platform_fails() {
        let os = std::env::consts::OS;
        let family = std::env::consts::FAMILY;
        fails_and_its_control_passes(
            "host_os",
            "kernel",
            "",
            "",
            &format!("all(test, target_os = \"{os}\")"),
            &[],
        );
        fails_and_its_control_passes(
            "host_family",
            "ledger",
            "",
            "",
            &format!("all(test, {family})"),
            &[],
        );
    }

    /// R-192 compiles "a unit test behind any feature"; a unit test behind the absence of a feature is built by plain
    /// `cargo test` (default features) with the dev-dependency, and is not gated on another platform (R-193), so the
    /// check must see it too.
    #[test]
    fn qa_a_unit_test_gated_on_a_missing_feature_fails() {
        let features = "\n[features]\ngpu = []\n";
        let cfg = "all(test, not(feature = \"gpu\"))";
        fails_and_its_control_passes("not_feature_kernel", "kernel", "", features, cfg, &[]);
        fails_and_its_control_passes("not_feature_ledger", "ledger", "", features, cfg, &[]);
    }

    /// `cargo test --release` builds a unit test gated on `not(debug_assertions)` with the dev-dependency, on the host, so
    /// it is a unit test that uses validation (R-187) outside R-193's known limit, and the check must see it.
    #[test]
    fn qa_a_unit_test_gated_on_the_release_profile_fails() {
        fails_and_its_control_passes(
            "release_kernel",
            "kernel",
            "",
            "",
            "all(test, not(debug_assertions))",
            &["--release"],
        );
    }

    /// `test = false` on the library, written as a `[lib]` table for ledger, and as an inline (`lib = { … }`) or dotted
    /// (`lib.test = …`) key for kernel: `cargo test --lib` still builds the unit test with the dev-dependency, so the check
    /// must fail.
    #[test]
    fn qa_a_lib_with_test_false_in_every_toml_form_fails() {
        fails_and_its_control_passes(
            "lib_table_ledger",
            "ledger",
            "",
            "\n[lib]\ntest = false\n",
            "test",
            &[],
        );
        fails_and_its_control_passes(
            "lib_inline_kernel",
            "kernel",
            "lib = { test = false }\n\n",
            "",
            "test",
            &[],
        );
        fails_and_its_control_passes(
            "lib_dotted_kernel",
            "kernel",
            "lib.test = false\n\n",
            "",
            "test",
            &[],
        );
    }

    #[cfg(feature = "controls")]
    mod controls {
        use super::*;
        // Negative controls for qa's tests in `qa_TASK-M0-01_r193.rs` (REQ-VAL-007; R-199, R-209, R-212): each runs its
        // test's case, `fails_and_its_control_passes` from the shared module its test calls too (REQ-VAL-161; R-215, R-218),
        // with the unit test's gate moved outside what the compile check compiles: `b` on and `c` off, two features that are
        // not default, which `cargo test --features b` builds and none of the check's six runs does (R-194's known limit).
        // The premise holds, `xtask deps` passes, and the case's check must fail, so the test can fail (philosophy §4.4).
        // Workspaces are named `m022_*`, apart from qa's cases, which write to the same directory.

        use validation::negative_control;

        /// Two features, neither default.
        const B_AND_C: &str = "\n[features]\nb = []\nc = []\n";

        /// `b` on and `c` off: a combination none of the compile check's runs builds.
        const OUTSIDE: &str = "feature = \"b\", not(feature = \"c\")";

        negative_control!(
            qa_a_unit_test_gated_on_the_host_platform_fails,
            "a unit test of kernel gated on the host platform and on `b` without `c`",
            expected = "builds with validation passes xtask deps (R-187; R-193",
            fails_and_its_control_passes(
                "m022_host",
                "kernel",
                "",
                B_AND_C,
                &format!(
                    "all(test, target_os = \"{}\", {OUTSIDE})",
                    std::env::consts::OS
                ),
                &["--features", "b"],
            )
        );

        negative_control!(
            qa_a_unit_test_gated_on_a_missing_feature_fails,
            "a unit test of ledger gated on the missing `c` and on `b`",
            expected = "builds with validation passes xtask deps (R-187; R-193",
            fails_and_its_control_passes(
                "m022_missing_feature",
                "ledger",
                "",
                B_AND_C,
                &format!("all(test, {OUTSIDE})"),
                &["--features", "b"],
            )
        );

        negative_control!(
            qa_a_unit_test_gated_on_the_release_profile_fails,
            "a unit test of kernel gated on the release profile and on `b` without `c`",
            expected = "builds with validation passes xtask deps (R-187; R-193",
            fails_and_its_control_passes(
                "m022_release",
                "kernel",
                "",
                B_AND_C,
                &format!("all(test, not(debug_assertions), {OUTSIDE})"),
                &["--release", "--features", "b"],
            )
        );

        negative_control!(
            qa_a_lib_with_test_false_in_every_toml_form_fails,
            "a unit test of ledger, in a lib with `test = false`, gated on `b` without `c`",
            expected = "builds with validation passes xtask deps (R-187; R-193",
            fails_and_its_control_passes(
                "m022_lib_test_false",
                "ledger",
                "",
                &format!("\n[lib]\ntest = false\ndoctest = false\n{B_AND_C}"),
                &format!("all(test, {OUTSIDE})"),
                &["--features", "b"],
            )
        );
    }
}

mod gated_unit_test_helpers {
    //! QA tests for TASK-M0-30, written from REQ-VAL-161 — "the helpers and inline checks in qa's
    //! `xtask/tests/qa_TASK-M0-01_r191.rs`, `_r193.rs` and `_r194.rs` must live in shared test-support modules that each
    //! test and a control can both call, so a control in a new target trips the test's own assertion and shares its
    //! inputs" — not from the implementation.
    //!
    //! This file is such a new target for `support/qa_m0_01_r193.rs`: it uses every item of the module, and runs each
    //! check on an input it must accept (the test) and on one it must reject, tripping the check's own assertion by its
    //! message (the control, R-176, R-212). Workspaces are named `qa30_*`, apart from the cases of
    //! `qa_TASK-M0-01_r193.rs`, which write to the same directory.
    // The file name `qa_TASK-M0-30_…` gives a crate name that is not snake case.

    use super::r193_support::*;
    use std::path::{Path, PathBuf};
    use validation::negative_control;

    /// A kernel workspace, with the validation dev-dependency, whose unit test under `cfg(test)` uses validation or not.
    fn kernel(case: &str, used: bool) -> PathBuf {
        workspace(
            case,
            &[
                (
                    "crates/kernel/Cargo.toml".to_owned(),
                    crate_manifest("kernel", "", ""),
                ),
                ("crates/kernel/src/lib.rs".to_owned(), lib_rs("test", used)),
            ],
        )
    }

    /// `fails_and_its_control_passes`, called from a new target, on a plain `cfg(test)` unit test of ledger.
    #[test]
    fn qa_m0_30_r193_case_and_control_accept_a_plain_unit_test_use() {
        fails_and_its_control_passes("qa30_plain_ledger", "ledger", "", "", "test", &[]);
    }

    negative_control!(
        qa_m0_30_r193_case_and_control_accept_a_plain_unit_test_use,
        "`cfg(any())` is never built by cargo test, so the premise must reject it",
        expected = "does not run the unit test that uses validation",
        fails_and_its_control_passes("qa30_plain_ledger_nc", "ledger", "", "", "any()", &[])
    );

    /// `check_the_case_fails` accepts a kernel unit test that uses validation (premise first, as the case runs it).
    #[test]
    fn qa_m0_30_r193_case_check_accepts_a_unit_test_use() {
        let root = kernel("qa30_case", true);
        premise_cargo_test_runs_the_unit_test("qa30_case", &root, "kernel", &[]);
        check_the_case_fails(
            "qa30_case",
            &root,
            "kernel",
            "crates/kernel/src/lib.rs",
            &[],
        );
    }

    negative_control!(
        qa_m0_30_r193_case_check_accepts_a_unit_test_use,
        "the same workspace without the use passes xtask deps, so the case check must reject it",
        expected = "builds with validation passes xtask deps",
        check_the_case_fails(
            "qa30_case_nc",
            &kernel("qa30_case_nc", false),
            "kernel",
            "crates/kernel/src/lib.rs",
            &[],
        )
    );

    /// `check_the_control_passes` accepts the same kernel workspace without the use.
    #[test]
    fn qa_m0_30_r193_control_check_accepts_the_workspace_without_the_use() {
        check_the_control_passes("qa30_control", &kernel("qa30_control", false));
    }

    negative_control!(
        qa_m0_30_r193_control_check_accepts_the_workspace_without_the_use,
        "a workspace with the use fails xtask deps, so the control check must reject it",
        expected = "the same workspace without the use fails xtask deps",
        check_the_control_passes("qa30_control_nc", &kernel("qa30_control_nc", true))
    );

    /// `qa_m0_30_r193_deps_passes_without_a_dev_dependency`'s check, called by the test and its control: `xtask deps`
    /// passes on `root`.
    fn check_deps_passes(root: &Path) {
        let (ok, stdout, stderr) = deps(root);
        assert!(
            ok,
            "xtask deps fails on {}:\n{stdout}\n{stderr}",
            root.display()
        );
    }

    /// `deps` and `manifest`, called directly: `xtask deps` passes on a workspace whose kernel has no dev-dependency.
    #[test]
    fn qa_m0_30_r193_deps_passes_without_a_dev_dependency() {
        let root = workspace(
            "qa30_deps",
            &[(
                "crates/kernel/Cargo.toml".to_owned(),
                manifest("", "kernel", ""),
            )],
        );
        check_deps_passes(&root);
    }

    negative_control!(
        qa_m0_30_r193_deps_passes_without_a_dev_dependency,
        "a unit test that uses validation fails xtask deps, so `deps` must report failure",
        expected = "xtask deps fails on",
        {
            check_deps_passes(&kernel("qa30_deps_nc", true));
        }
    );
}

mod r194_support {
    //! The helpers, inputs and checks of `qa_TASK-M0-01_r194.rs`, in a module so the controls TASK-M0-22 registers in a
    //! target of their own run the test's own check on the test's own inputs, not a copy of them (REQ-VAL-161; R-215,
    //! R-218). A `tests/*.rs` file is a crate of its own, so each includes this file with `#[path]`; every item here is
    //! used by each file that includes it. The r193 module's helpers are near-duplicates of these, kept apart so qa's
    //! calls stay as they are (R-215).

    use std::path::{Path, PathBuf};

    // Written only when their content changes, each with its own target directory kept across runs (R-231).
    use super::fixture_tree;
    use std::process::Command;
    use validation::spawn::Spawn;

    pub const VALIDATION_DEV: &str =
        "\n[dev-dependencies]\nvalidation = { path = \"../validation\" }\n";

    /// A library whose unit test, under `cfg`, uses the validation crate (`used`) or does not.
    pub fn lib_rs(cfg: &str, used: bool) -> String {
        let body = if used {
            "let _ = validation::Harness;"
        } else {
            ""
        };
        format!("pub fn f() {{}}\n\n#[cfg({cfg})]\nmod tests {{\n    #[test]\n    fn t() {{\n        {body}\n    }}\n}}\n")
    }

    /// A package manifest for `name`, then `extra`.
    pub fn manifest(name: &str, extra: &str) -> String {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}")
    }

    /// The manifest of `krate` with the validation dev-dependency.
    pub fn crate_manifest(krate: &str, extra: &str) -> String {
        manifest(krate, &format!("{extra}{VALIDATION_DEV}"))
    }

    /// Writes a cargo workspace (ledger; kernel; validation, depending on both) for `case`,
    /// with `files` written over the defaults.
    pub fn workspace(case: &str, files: &[(String, String)]) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_TASK-M0-01_r194")
            .join(case);
        let mut all: Vec<(String, String)> = vec![
        (
            "Cargo.toml".into(),
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/ledger\", \"crates/kernel\", \"crates/validation\"]\n"
                .into(),
        ),
        ("crates/ledger/Cargo.toml".into(), manifest("ledger", "")),
        ("crates/ledger/src/lib.rs".into(), "pub fn ledger() {}\n".into()),
        (
            "crates/kernel/Cargo.toml".into(),
            manifest("kernel", ""),
        ),
        ("crates/kernel/src/lib.rs".into(), "pub fn kernel() {}\n".into()),
        (
            "crates/validation/Cargo.toml".into(),
            manifest("validation", "\n[dependencies]\nledger = { path = \"../ledger\" }\nkernel = { path = \"../kernel\" }\n"),
        ),
        ("crates/validation/src/lib.rs".into(), "pub struct Harness;\n".into()),
    ];
        all.extend(files.iter().cloned());
        fixture_tree::write_tree(&root, &all);
        root
    }

    /// Runs `xtask deps --manifest-path <root>/Cargo.toml`; returns (success, stdout, stderr).
    pub fn deps(root: &Path) -> (bool, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["deps", "--manifest-path"])
            .arg(root.join("Cargo.toml"))
            .env("CARGO", env!("CARGO"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run xtask");
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.success(), text(&out.stdout), text(&out.stderr))
    }

    /// Runs `cargo test --offline -p <krate> <args>` on `root`, with the dev-dependency; returns (success, stdout+stderr).
    pub fn cargo_test(root: &Path, krate: &str, args: &[&str]) -> (bool, String) {
        let out = Command::new(env!("CARGO"))
            .args(["test", "--offline", "-p", krate])
            .args(args)
            .arg("--manifest-path")
            .arg(root.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", root.join("target"))
            .timed_output()
            .expect("run cargo test");
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), text)
    }

    /// The case fails `xtask deps` (with the compiler's error naming the file), and its control (no use) passes it with
    /// the compile check run. Premise: `cargo test --lib <flags>` builds and runs the unit test that uses validation.
    /// Premise of isolation: `cargo test --lib <other>` for each `others` cell does not build it.
    pub fn fails_and_its_control_passes(
        case: &str,
        krate: &str,
        extra: &str,
        cfg: &str,
        flags: &[&str],
        others: &[&[&str]],
    ) {
        let toml = format!("crates/{krate}/Cargo.toml");
        let lib = format!("crates/{krate}/src/lib.rs");
        let cargo = crate_manifest(krate, extra);
        let root = workspace(
            case,
            &[
                (toml.clone(), cargo.clone()),
                (lib.clone(), lib_rs(cfg, true)),
            ],
        );

        let args: Vec<&str> = ["--lib"].iter().chain(flags).copied().collect();
        premise_the_cell_runs_the_unit_test(case, &root, krate, &args);
        premise_no_other_cell_builds_it(case, &root, krate, others);
        check_the_case_fails(case, &root, krate, &lib, &args);

        let control = format!("{case}_control");
        let root = workspace(&control, &[(toml, cargo), (lib, lib_rs(cfg, false))]);
        check_the_control_passes(&control, &root);
    }

    /// Premise: `cargo test -p <krate> <args>` on `root` builds and runs the unit test that uses validation.
    pub fn premise_the_cell_runs_the_unit_test(
        case: &str,
        root: &Path,
        krate: &str,
        args: &[&str],
    ) {
        let (ok, out) = cargo_test(root, krate, args);
        assert!(
        ok && out.contains("test tests::t ... ok"),
        "{case}: premise: `cargo test -p {krate} {args:?}` does not run the unit test that uses validation:\n{out}"
    );
    }

    /// Premise of isolation: `cargo test -p <krate> --lib <other>` on `root`, for each `others` cell, does not build it.
    pub fn premise_no_other_cell_builds_it(
        case: &str,
        root: &Path,
        krate: &str,
        others: &[&[&str]],
    ) {
        for other in others {
            let args: Vec<&str> = ["--lib"].iter().chain(other.iter()).copied().collect();
            let (ok, out) = cargo_test(root, krate, &args);
            assert!(
            ok && !out.contains("tests::t"),
            "{case}: premise: `cargo test -p {krate} {args:?}` builds the unit test too, so the case does not isolate \
             one cell of the matrix:\n{out}"
        );
        }
    }

    /// `fails_and_its_control_passes`'s check on the case: `xtask deps` fails on `root`, with the compiler's error naming
    /// `lib`.
    pub fn check_the_case_fails(case: &str, root: &Path, krate: &str, lib: &str, args: &[&str]) {
        let (ok, stdout, stderr) = deps(root);
        assert!(
        !ok,
        "{case}: a unit test of {krate} that `cargo test {args:?}` builds with validation passes xtask deps \
         (R-187; R-194 compiles every cell of --no-default-features / default / --all-features × dev / release):\n\
         {stdout}\n{stderr}"
    );
        assert!(
            stderr.contains("error[E"),
            "{case}: stderr does not show the compiler's error:\n{stderr}"
        );
        assert!(
            validation::paths::slashed(&stderr).contains(lib),
            "{case}: the compiler's error does not name {lib}:\n{stderr}"
        );
    }

    /// `fails_and_its_control_passes`'s check on the control: `xtask deps` passes on `root`, with the compile check run.
    pub fn check_the_control_passes(control: &str, root: &Path) {
        let (ok, stdout, stderr) = deps(root);
        assert!(
            ok,
            "{control}: the same workspace without the use fails xtask deps:\n{stdout}\n{stderr}"
        );
        assert!(
            stdout.contains("compile check passed"),
            "{control}: the compile check did not run:\n{stdout}"
        );
    }

    /// `qa_a_ledger_doctest_using_validation_passes`'s premise: `cargo test --doc` runs the doctest with the
    /// dev-dependency.
    pub fn premise_the_doctest_runs(root: &Path) {
        let (ok, out) = cargo_test(root, "ledger", &["--doc"]);
        assert!(
        ok && out.contains("1 passed"),
        "premise: `cargo test -p ledger --doc` does not run the doctest that uses validation:\n{out}"
    );
    }

    /// `qa_a_ledger_doctest_using_validation_passes`'s check: `xtask deps` passes on `root`, with the compile check run.
    pub fn check_the_doctest_passes(root: &Path) {
        let (ok, stdout, stderr) = deps(root);
        assert!(ok, "a ledger doctest that uses validation fails xtask deps (R-194 allows it):\n{stdout}\n{stderr}");
        assert!(
            stdout.contains("compile check passed"),
            "the compile check did not run:\n{stdout}"
        );
    }

    /// `qa_a_ledger_doctest_using_validation_passes`'s check on its control: `xtask deps` fails on `root`, whose ledger
    /// unit test uses validation, with the compiler's error.
    pub fn check_the_unit_test_use_fails(root: &Path) {
        let (ok, stdout, stderr) = deps(root);
        assert!(
            !ok,
            "control: the same use in a ledger unit test passes xtask deps:\n{stdout}\n{stderr}"
        );
        assert!(
            stderr.contains("error[E"),
            "control: stderr does not show the compiler's error:\n{stderr}"
        );
    }

    pub const A_DEFAULT_B_NOT: &str = "\n[features]\ndefault = [\"a\"]\na = []\nb = []\n";
    pub const X_NOT_DEFAULT: &str = "\n[features]\nx = []\n";
}

mod feature_matrix {
    //! QA tests for TASK-M0-01 after R-194, written from REQ-SYS-004's statement and verify detail — "runs cargo check
    //! -p kernel -p ledger --lib --tests six times, with --no-default-features, with default features and with
    //! --all-features, each in the dev and the release profile (R-194, amending R-192, so a unit test behind a feature,
    //! behind a feature's absence or behind the release profile is compiled), and fails, showing the compiler's error ...;
    //! any cfg combination outside that 3×2 matrix ... is not seen, a known limit too (R-194); a kernel or ledger doctest
    //! may use validation, and the check does not compile doctests (R-194)" — not from the implementation.
    //!
    //! Each of the six runs must count. A unit test that uses validation is placed where exactly one cell of the 3×2
    //! matrix compiles it, for the cells the implementer's own tests do not isolate:
    //! - default features, dev: `all(feature = "a", not(feature = "b"))`, `default = ["a"]` (no-default has `a` off,
    //!   all-features has `b` on);
    //! - default features, release: the same gate and `not(debug_assertions)`;
    //! - all features, release: `all(feature = "x", not(debug_assertions))`, `x` not default.
    //!
    //! Each failing case first shows its premise: `cargo test` with the flags of that cell builds and runs the unit test
    //! with the dev-dependency, so it is a unit test that uses validation, inside the matrix. Control for each (R-176):
    //! the same workspace with the use removed passes `xtask deps` with the compile check run.
    //!
    //! Doctests: a ledger doctest that uses validation passes the check (premise: `cargo test --doc` runs it with the
    //! dev-dependency); negative control: the same use in a ledger unit test fails.

    use super::r194_support::*;

    /// Default features, dev profile: only that cell compiles a unit test under `a` on and `b` off, `a` default.
    #[test]
    fn qa_a_unit_test_seen_only_with_default_features_in_dev_fails() {
        let cfg = "all(test, feature = \"a\", not(feature = \"b\"))";
        let others: &[&[&str]] = &[&["--features", "b"]];
        fails_and_its_control_passes(
            "default_dev_kernel",
            "kernel",
            A_DEFAULT_B_NOT,
            cfg,
            &[],
            others,
        );
        fails_and_its_control_passes(
            "default_dev_ledger",
            "ledger",
            A_DEFAULT_B_NOT,
            cfg,
            &[],
            others,
        );
    }

    /// Default features, release profile: only that cell compiles a unit test under `a` on, `b` off and
    /// `not(debug_assertions)`.
    #[test]
    fn qa_a_unit_test_seen_only_with_default_features_in_release_fails() {
        let cfg = "all(test, feature = \"a\", not(feature = \"b\"), not(debug_assertions))";
        let others: &[&[&str]] = &[&[], &["--release", "--features", "b"]];
        fails_and_its_control_passes(
            "default_release_kernel",
            "kernel",
            A_DEFAULT_B_NOT,
            cfg,
            &["--release"],
            others,
        );
    }

    /// All features, release profile: only that cell compiles a unit test under non-default `x` and
    /// `not(debug_assertions)`.
    #[test]
    fn qa_a_unit_test_seen_only_with_all_features_in_release_fails() {
        let cfg = "all(test, feature = \"x\", not(debug_assertions))";
        let others: &[&[&str]] = &[&["--release"], &["--features", "x"]];
        fails_and_its_control_passes(
            "all_release_kernel",
            "kernel",
            X_NOT_DEFAULT,
            cfg,
            &["--release", "--all-features"],
            others,
        );
        fails_and_its_control_passes(
            "all_release_ledger",
            "ledger",
            X_NOT_DEFAULT,
            cfg,
            &["--release", "--all-features"],
            others,
        );
    }

    /// R-194: a ledger doctest may use validation. Premise: `cargo test --doc` runs the doctest with the dev-dependency.
    /// Negative control: the same use in a ledger unit test fails the check.
    #[test]
    fn qa_a_ledger_doctest_using_validation_passes() {
        let toml = "crates/ledger/Cargo.toml".to_owned();
        let lib = "crates/ledger/src/lib.rs".to_owned();
        let cargo = crate_manifest("ledger", "");
        let doc = "/// ```\n/// let _ = validation::Harness;\n/// ```\npub fn f() {}\n".to_owned();
        let root = workspace(
            "doctest_ledger",
            &[(toml.clone(), cargo.clone()), (lib.clone(), doc)],
        );

        premise_the_doctest_runs(&root);
        check_the_doctest_passes(&root);

        let root = workspace(
            "doctest_ledger_control",
            &[(toml, cargo), (lib, lib_rs("test", true))],
        );
        check_the_unit_test_use_fails(&root);
    }

    #[cfg(feature = "controls")]
    mod controls {
        use super::*;
        // Negative controls for qa's tests in `qa_TASK-M0-01_r194.rs` (REQ-VAL-007; R-199, R-209, R-212): each runs its
        // test's checks, from the shared module its test calls too (REQ-VAL-161; R-215, R-218), on a workspace they must
        // reject, so the test can fail (philosophy §4.4). A matrix case keeps its test's features and profile, with the unit
        // test's gate moved to a combination outside the 3×2 matrix (R-194's known limit): its cell's premises hold, `xtask
        // deps` passes, and the case's check must fail. Workspaces are named `m022_*`, apart from qa's cases, which write to
        // the same directory.

        use validation::negative_control;

        negative_control!(
    qa_a_unit_test_seen_only_with_default_features_in_dev_fails,
    "a unit test of kernel under `b` without a third feature `c`, in dev, which no run of the matrix builds",
    expected = "builds with validation passes xtask deps (R-187; R-194",
    fails_and_its_control_passes(
        "m022_b_without_c_dev",
        "kernel",
        &format!("{A_DEFAULT_B_NOT}c = []\n"),
        "all(test, feature = \"b\", not(feature = \"c\"))",
        &["--features", "b"],
        &[&[]],
    )
);

        negative_control!(
    qa_a_unit_test_seen_only_with_default_features_in_release_fails,
    "a unit test of ledger under `b` without a third feature `c`, in release, which no run of the matrix builds",
    expected = "builds with validation passes xtask deps (R-187; R-194",
    fails_and_its_control_passes(
        "m022_b_without_c_release",
        "ledger",
        &format!("{A_DEFAULT_B_NOT}c = []\n"),
        "all(test, feature = \"b\", not(feature = \"c\"), not(debug_assertions))",
        &["--release", "--features", "b"],
        &[&["--features", "b"]],
    )
);

        negative_control!(
    qa_a_unit_test_seen_only_with_all_features_in_release_fails,
    "a unit test of kernel under `x` without a second feature `y`, in release, which no run of the matrix builds",
    expected = "builds with validation passes xtask deps (R-187; R-194",
    fails_and_its_control_passes(
        "m022_x_without_y_release",
        "kernel",
        &format!("{X_NOT_DEFAULT}y = []\n"),
        "all(test, feature = \"x\", not(feature = \"y\"), not(debug_assertions))",
        &["--release", "--features", "x"],
        &[&["--features", "x"]],
    )
);

        negative_control!(
    qa_a_ledger_doctest_using_validation_passes,
    "a ledger whose doctest runs and whose unit test uses validation, given to the doctest check",
    expected = "a ledger doctest that uses validation fails xtask deps",
    {
        let lib = format!(
            "/// ```\n/// assert_eq!(1 + 1, 2);\n/// ```\n{}",
            lib_rs("test", true)
        );
        let root = workspace(
            "m022_doctest_and_unit_use",
            &[
                (
                    "crates/ledger/Cargo.toml".to_owned(),
                    crate_manifest("ledger", ""),
                ),
                ("crates/ledger/src/lib.rs".to_owned(), lib),
            ],
        );
        premise_the_doctest_runs(&root);
        check_the_unit_test_use_fails(&root);
        check_the_doctest_passes(&root);
    }
);
    }
}

mod feature_matrix_helpers {
    //! QA tests for TASK-M0-30, written from REQ-VAL-161 — "the helpers and inline checks in qa's
    //! `xtask/tests/qa_TASK-M0-01_r191.rs`, `_r193.rs` and `_r194.rs` must live in shared test-support modules that each
    //! test and a control can both call, so a control in a new target trips the test's own assertion and shares its
    //! inputs" — not from the implementation.
    //!
    //! This file is such a new target for `support/qa_m0_01_r194.rs`: it uses every item of the module, including the
    //! shared feature tables `A_DEFAULT_B_NOT` and `X_NOT_DEFAULT` (R-218), and runs each check on an input it must accept
    //! (the test) and on one it must reject, tripping the check's own assertion by its message (the control, R-176,
    //! R-212). Workspaces are named `qa30_*`, apart from the cases of `qa_TASK-M0-01_r194.rs`, which write to the same
    //! directory.
    // The file name `qa_TASK-M0-30_…` gives a crate name that is not snake case.

    use super::r194_support::*;
    use std::path::{Path, PathBuf};
    use validation::negative_control;

    /// A workspace whose `krate`, with the validation dev-dependency and `features`, has `lib`.
    fn with_lib(case: &str, krate: &str, features: &str, lib: String) -> PathBuf {
        workspace(
            case,
            &[
                (
                    format!("crates/{krate}/Cargo.toml"),
                    crate_manifest(krate, features),
                ),
                (format!("crates/{krate}/src/lib.rs"), lib),
            ],
        )
    }

    /// A ledger whose doctest uses validation.
    const DOC_USE: &str = "/// ```\n/// let _ = validation::Harness;\n/// ```\npub fn f() {}\n";

    /// `fails_and_its_control_passes`, called from a new target, on a ledger unit test under non-default `x` that only
    /// `--all-features` builds (dev profile), with the default cell as the other.
    #[test]
    fn qa_m0_30_r194_case_and_control_accept_an_all_features_cell() {
        fails_and_its_control_passes(
            "qa30_all_dev_ledger",
            "ledger",
            X_NOT_DEFAULT,
            "all(test, feature = \"x\")",
            &["--all-features"],
            &[&[]],
        );
    }

    negative_control!(
        qa_m0_30_r194_case_and_control_accept_an_all_features_cell,
        "`--features x` builds the unit test too, so the isolation premise must reject it",
        expected = "builds the unit test too, so the case does not isolate",
        fails_and_its_control_passes(
            "qa30_all_dev_ledger_nc",
            "ledger",
            X_NOT_DEFAULT,
            "all(test, feature = \"x\")",
            &["--all-features"],
            &[&["--features", "x"]],
        )
    );

    /// `premise_the_cell_runs_the_unit_test` accepts the default-features cell of a unit test under `a` on, `b` off.
    #[test]
    fn qa_m0_30_r194_cell_premise_accepts_the_cell_that_builds_the_test() {
        let root = with_lib(
            "qa30_cell",
            "kernel",
            A_DEFAULT_B_NOT,
            lib_rs("all(test, feature = \"a\", not(feature = \"b\"))", true),
        );
        premise_the_cell_runs_the_unit_test("qa30_cell", &root, "kernel", &["--lib"]);
    }

    negative_control!(
        qa_m0_30_r194_cell_premise_accepts_the_cell_that_builds_the_test,
        "`--features b` does not build the unit test, so the cell premise must reject it",
        expected = "does not run the unit test that uses validation",
        premise_the_cell_runs_the_unit_test(
            "qa30_cell_nc",
            &with_lib(
                "qa30_cell_nc",
                "kernel",
                A_DEFAULT_B_NOT,
                lib_rs("all(test, feature = \"a\", not(feature = \"b\"))", true),
            ),
            "kernel",
            &["--lib", "--features", "b"],
        )
    );

    /// `premise_no_other_cell_builds_it` accepts a cell that does not build the unit test.
    #[test]
    fn qa_m0_30_r194_isolation_premise_accepts_a_cell_that_does_not_build_it() {
        let root = with_lib(
            "qa30_iso",
            "kernel",
            X_NOT_DEFAULT,
            lib_rs("all(test, feature = \"x\")", true),
        );
        premise_no_other_cell_builds_it("qa30_iso", &root, "kernel", &[&[]]);
    }

    negative_control!(
        qa_m0_30_r194_isolation_premise_accepts_a_cell_that_does_not_build_it,
        "`--all-features` builds the unit test, so the isolation premise must reject it",
        expected = "builds the unit test too, so the case does not isolate",
        premise_no_other_cell_builds_it(
            "qa30_iso_nc",
            &with_lib(
                "qa30_iso_nc",
                "kernel",
                X_NOT_DEFAULT,
                lib_rs("all(test, feature = \"x\")", true),
            ),
            "kernel",
            &[&["--all-features"]],
        )
    );

    /// `check_the_case_fails` accepts a kernel unit test that uses validation.
    #[test]
    fn qa_m0_30_r194_case_check_accepts_a_unit_test_use() {
        let root = with_lib("qa30_case", "kernel", "", lib_rs("test", true));
        check_the_case_fails(
            "qa30_case",
            &root,
            "kernel",
            "crates/kernel/src/lib.rs",
            &["--lib"],
        );
    }

    negative_control!(
        qa_m0_30_r194_case_check_accepts_a_unit_test_use,
        "the same workspace without the use passes xtask deps, so the case check must reject it",
        expected = "builds with validation passes xtask deps",
        check_the_case_fails(
            "qa30_case_nc",
            &with_lib("qa30_case_nc", "kernel", "", lib_rs("test", false)),
            "kernel",
            "crates/kernel/src/lib.rs",
            &["--lib"],
        )
    );

    /// `check_the_control_passes` accepts the workspace without the use.
    #[test]
    fn qa_m0_30_r194_control_check_accepts_the_workspace_without_the_use() {
        let root = with_lib("qa30_control", "kernel", "", lib_rs("test", false));
        check_the_control_passes("qa30_control", &root);
    }

    negative_control!(
        qa_m0_30_r194_control_check_accepts_the_workspace_without_the_use,
        "a workspace with the use fails xtask deps, so the control check must reject it",
        expected = "the same workspace without the use fails xtask deps",
        check_the_control_passes(
            "qa30_control_nc",
            &with_lib("qa30_control_nc", "kernel", "", lib_rs("test", true)),
        )
    );

    /// `premise_the_doctest_runs` and `check_the_doctest_passes` accept a ledger doctest that uses validation.
    #[test]
    fn qa_m0_30_r194_doctest_checks_accept_a_doctest_use() {
        let root = with_lib("qa30_doc", "ledger", "", DOC_USE.to_owned());
        premise_the_doctest_runs(&root);
        check_the_doctest_passes(&root);
    }

    negative_control!(
        qa_m0_30_r194_doctest_checks_accept_a_doctest_use,
        "the same use in a ledger unit test fails xtask deps, so the doctest check must reject it",
        expected = "a ledger doctest that uses validation fails xtask deps",
        check_the_doctest_passes(&with_lib("qa30_doc_nc", "ledger", "", lib_rs("test", true),))
    );

    /// `check_the_unit_test_use_fails` accepts a ledger unit test that uses validation.
    #[test]
    fn qa_m0_30_r194_unit_test_use_check_accepts_a_unit_test_use() {
        let root = with_lib("qa30_unit", "ledger", "", lib_rs("test", true));
        check_the_unit_test_use_fails(&root);
    }

    negative_control!(
        qa_m0_30_r194_unit_test_use_check_accepts_a_unit_test_use,
        "a doctest use passes xtask deps, so the unit-test check must reject it",
        expected = "the same use in a ledger unit test passes xtask deps",
        check_the_unit_test_use_fails(&with_lib("qa30_unit_nc", "ledger", "", DOC_USE.to_owned()))
    );

    /// `qa_m0_30_r194_runners_report_a_passing_doctest`'s doctest check, called by the test and its control: `cargo test
    /// --doc` on `root`'s ledger passes and reports one doctest passed.
    fn check_the_doctest_count(root: &Path) {
        let (ok, out) = cargo_test(root, "ledger", &["--doc"]);
        assert!(ok && out.contains("1 passed"), "cargo test --doc: {out}");
    }

    /// `cargo_test` and `deps`, called directly: the doctest premise's runner reports the doctest's pass, and `xtask deps`
    /// passes the doctest workspace.
    #[test]
    fn qa_m0_30_r194_runners_report_a_passing_doctest() {
        let root = with_lib("qa30_runners", "ledger", "", DOC_USE.to_owned());
        check_the_doctest_count(&root);
        let (ok, stdout, stderr) = deps(&root);
        assert!(
            ok,
            "xtask deps on the doctest workspace fails:\n{stdout}\n{stderr}"
        );
    }

    negative_control!(
        qa_m0_30_r194_runners_report_a_passing_doctest,
        "a ledger without the doctest runs none, so the doctest-count check must reject it",
        expected = "cargo test --doc:",
        {
            let root = with_lib(
                "qa30_runners_nc",
                "ledger",
                "",
                "pub fn f() {}\n".to_owned(),
            );
            check_the_doctest_count(&root);
        }
    );
}
