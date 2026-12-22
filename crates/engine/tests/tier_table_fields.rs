//! A field with no tier does not build (`engine::contract::tiers`).
//!
//! Pass criterion, fixed before any run:
//! - `tier_table_needs_every_field`: the engine built with a field added to each struct and no tier for it fails in
//!   `contract/tiers.rs` with E0063 naming each field.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use validation::negative_control;
use validation::paths::{escaped, slashed};
use validation::spawn::Spawn;

use crate::fixture_tree;

/// The fields added, each with the struct it is added to, its file and the table's line its row goes before.
const ADDED: [(&str, &str, &str, &str); 2] = [
    (
        "SimConfig",
        "untiered_sim",
        "contract/sim_config.rs",
        "        kernel_variant: Physics,",
    ),
    (
        "RenderState",
        "untiered_render",
        "contract/render_state.rs",
        "        debug_view: View,",
    ),
];

/// Every file under `dir`, by its path below `root`.
fn files(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(root, &path, out);
        } else {
            let rel = path.strip_prefix(root).unwrap().to_owned();
            out.push((rel, std::fs::read(&path).unwrap()));
        }
    }
}

/// `text` with `new` before its one `at`.
fn insert(text: &[u8], at: &str, new: &str) -> Vec<u8> {
    let text = std::str::from_utf8(text).unwrap().replace("\r\n", "\n");
    assert_eq!(
        text.matches(at).count(),
        1,
        "`{at}` is not in the source once"
    );
    text.replace(at, &format!("{new}{at}")).into_bytes()
}

/// `cargo check` of the engine's own source with [`ADDED`]'s fields, each given a tier where `tiered`, in a copy and a
/// target directory of its own, kept across runs and written only where it changed.
fn check_engine(own: &str, tiered: bool) -> Output {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .unwrap();
    let crates = engine.parent().unwrap();
    let mut tree = Vec::new();
    files(&engine, &engine.join("src"), &mut tree);
    for (rel, bytes) in &mut tree {
        let rel = slashed(rel.to_str().unwrap());
        for (ty, field, file, row) in ADDED {
            if rel == format!("src/{file}") {
                let open = format!("pub struct {ty} {{\n");
                let text = std::str::from_utf8(bytes).unwrap().replace("\r\n", "\n");
                assert_eq!(
                    text.matches(&open).count(),
                    1,
                    "`{ty}` is not in {file} once"
                );
                *bytes = text
                    .replace(&open, &format!("{open}    pub {field}: u8,\n"))
                    .into_bytes();
            }
            if tiered && rel == "src/contract/tiers.rs" {
                *bytes = insert(bytes, row, &format!("        {field}: Physics,\n"));
            }
        }
    }
    let manifest = std::fs::read_to_string(engine.join("Cargo.toml")).unwrap();
    let manifest = manifest
        .split("\n# The profiler tests validate")
        .next()
        .unwrap()
        .replace("version.workspace = true", "version = \"0.1.0\"")
        .replace("edition.workspace = true", "edition = \"2021\"")
        .replace("publish.workspace = true", "publish = false")
        .replace("path = \"../", &format!("path = \"{}/", escaped(crates)));
    let lock = std::fs::read(crates.parent().unwrap().join("Cargo.lock")).unwrap();
    tree.push((
        "Cargo.toml".into(),
        format!("{manifest}\n[workspace]\n").into_bytes(),
    ));
    tree.push(("Cargo.lock".into(), lock));
    let copy = validation::kept_path!(format!("tier_table-{own}-src"));
    fixture_tree::write_tree(&copy, &tree);
    Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
        .current_dir(crates)
        .env(
            "CARGO_TARGET_DIR",
            validation::kept_path!(format!("tier_table-{own}")),
        )
        .args([
            "check",
            "--quiet",
            "--message-format",
            "short",
            "--manifest-path",
        ])
        .arg(copy.join("Cargo.toml"))
        .timed_output()
        .expect("run cargo check on the copy")
}

/// The build failed at the table for want of a row for each added field, named. Other files may fail too, where
/// they write one of the structs.
fn check_untiered(o: &Output) {
    let stderr = String::from_utf8_lossy(&o.stderr);
    for (ty, field, ..) in ADDED {
        assert!(
            !o.status.success()
                && stderr.lines().any(|l| {
                    slashed(l).contains("src/contract/tiers.rs")
                        && l.contains("error[E0063]")
                        && l.contains(&format!("`{field}`"))
                }),
            "`{ty}` with a field that has no tier passed the table:\n{stderr}"
        );
    }
}

#[test]
fn tier_table_needs_every_field() {
    check_untiered(&check_engine("test", false));
}

negative_control!(
    tier_table_needs_every_field,
    "the same fields with a tier each pass the table",
    expected = "passed the table",
    {
        let o = check_engine("control", true);
        // Without these the control could fail for a copy the compiler never reached, or whose table does not build.
        let stderr = String::from_utf8_lossy(&o.stderr);
        assert!(
            o.status.success() || stderr.contains("error[E"),
            "the copy was not compiled:\n{stderr}"
        );
        assert!(
            !stderr.contains("tiers.rs"),
            "the table does not build:\n{stderr}"
        );
        check_untiered(&o)
    }
);
