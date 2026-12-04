//! `unexpected_cfgs` stays on for every cfg but one: the kernel's manifest declares `target_arch = "spirv"` as an expected
//! value in its `[lints.rust]` table, and no source or other manifest relaxes the lint.
//!
//! They read the workspace's Rust sources and manifests. Each test registers a negative control.

use std::path::{Path, PathBuf};

use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The lint's name, built so that this file does not name it in the form it looks for.
fn lint() -> String {
    ["unexpected", "cfgs"].join("_")
}

/// The kernel manifest's one line for the lint, without whitespace.
const KERNEL_DECLARATION: &str =
    r#"unexpected_cfgs={level="warn",check-cfg=['cfg(target_arch,values("spirv"))']}"#;

/// Every `.rs` file and `Cargo.toml` under the workspace's `crates/` and `xtask/` and the root manifest, as
/// (path relative to the root, text); build output and this file excluded.
fn sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    walk(&p, root, out);
                }
            } else if name.ends_with(".rs") || name == "Cargo.toml" {
                let rel = xtask::repo_path(p.strip_prefix(root).unwrap());
                if rel != "xtask/tests/unexpected_cfgs.rs" {
                    if let Ok(t) = std::fs::read_to_string(&p) {
                        out.push((rel, t));
                    }
                }
            }
        }
    }
    let root = root().canonicalize().unwrap();
    let mut out = Vec::new();
    walk(&root.join("crates"), &root, &mut out);
    walk(&root.join("xtask"), &root, &mut out);
    out.push((
        "Cargo.toml".to_owned(),
        std::fs::read_to_string(root.join("Cargo.toml")).unwrap(),
    ));
    assert!(
        out.iter().any(|(p, _)| p == "crates/kernel/Cargo.toml"),
        "the walk did not reach crates/kernel/Cargo.toml"
    );
    out
}

/// No source silences the lint: no `allow(…)` or `expect(…)` for it in an attribute, and no manifest entry for it but the
/// kernel's one declaration.
fn check_no_blanket_allow(files: &[(String, String)]) {
    let lint = lint();
    for (path, text) in files {
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if path.ends_with(".rs") {
                let squeezed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
                for attr in ["allow(", "expect("] {
                    let mut at = 0;
                    while let Some(i) = squeezed[at..].find(attr) {
                        let start = at + i + attr.len();
                        let args = squeezed[start..].split(')').next().unwrap_or("");
                        assert!(
                            !args.split(',').any(|a| a == lint || a == "warnings"),
                            "{path}:{}: `{attr}{args})` silences {lint}",
                            n + 1
                        );
                        at = start;
                    }
                }
            } else if code.trim_start().starts_with('#') {
                continue;
            } else {
                let squeezed: String = line.chars().filter(|c| !c.is_whitespace()).collect();
                assert!(
                    !line.contains(&lint)
                        || (path == "crates/kernel/Cargo.toml" && squeezed == KERNEL_DECLARATION),
                    "{path}:{}: a manifest configures {lint} ({})",
                    n + 1,
                    line.trim()
                );
            }
        }
    }
}

#[test]
fn unexpected_cfgs_no_source_allows_unexpected_cfgs() {
    check_no_blanket_allow(&sources());
}

negative_control!(
    unexpected_cfgs_no_source_allows_unexpected_cfgs,
    "the kernel's lib.rs with a crate-level allow of the lint",
    expected = "silences unexpected_cfgs",
    {
        let mut files = sources();
        let (_, t) = files
            .iter_mut()
            .find(|(p, _)| p == "crates/kernel/src/lib.rs")
            .unwrap();
        *t = format!("#![allow({})]\n{t}", lint());
        check_no_blanket_allow(&files)
    }
);

#[test]
fn unexpected_cfgs_no_manifest_configures_unexpected_cfgs() {
    check_no_blanket_allow(&sources());
}

negative_control!(
    unexpected_cfgs_no_manifest_configures_unexpected_cfgs,
    "the kernel's manifest with a second [lints.rust] entry for the lint",
    expected = "a manifest configures unexpected_cfgs",
    {
        let mut files = sources();
        let (_, t) = files
            .iter_mut()
            .find(|(p, _)| p == "crates/kernel/Cargo.toml")
            .unwrap();
        *t = format!("{t}\n{} = \"allow\"\n", lint());
        check_no_blanket_allow(&files)
    }
);

/// The kernel's manifest declares the lint exactly once, with `target_arch` and the one value `spirv`.
fn check_the_one_declaration(manifest: &str) {
    let decls: Vec<String> = manifest
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains(&lint()))
        .map(|l| l.chars().filter(|c| !c.is_whitespace()).collect())
        .collect();
    assert_eq!(
        decls,
        [KERNEL_DECLARATION],
        "crates/kernel/Cargo.toml does not declare the one check-cfg, target_arch = \"spirv\""
    );
}

fn kernel_manifest() -> String {
    std::fs::read_to_string(root().join("crates/kernel/Cargo.toml")).unwrap()
}

#[test]
fn unexpected_cfgs_kernel_manifest_declares_spirv_alone() {
    check_the_one_declaration(&kernel_manifest());
}

negative_control!(
    unexpected_cfgs_kernel_manifest_declares_spirv_alone,
    "the manifest declaring every target_arch value expected, a blanket in check-cfg form",
    expected = "does not declare the one check-cfg",
    check_the_one_declaration(&kernel_manifest().replace(r#"values("spirv")"#, r#"values(any())"#))
);
