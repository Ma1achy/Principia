//! The kernel's own modules as the Metal and DX12 paths translate them (`engine::compute::continuing_misreads`):
//! no loop's continuing block or `break if` reads a value its body computes, which naga's MSL and HLSL writers would
//! print re-evaluated after the continuing block's stores, and every `break if` is evaluated inside the continuing
//! block, where the MSL writer still names its values. Every WGSL module `cargo xtask build-kernel` writes under
//! `target/spirv` is read; no device is opened.
//!
//! **The criterion, fixed before the run:** none in any module, pinned. **The control** is the survey's module as
//! parsed, which has such loops (its march loops among them): the check must find them there.

use std::path::{Path, PathBuf};

use engine::compute::continuing_misreads;
use validation::negative_control;

fn spirv() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv")
}

fn modules(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| {
        panic!(
            "{}: {e}: run `cargo xtask build-kernel` first",
            dir.display()
        )
    });
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            modules(&path, out);
        } else if path.extension().is_some_and(|x| x == "wgsl") {
            out.push(path);
        }
    }
}

/// Each module in `paths`, read `pinned` or as parsed: no loop's continuing block reads its body.
fn check(paths: &[PathBuf], pinned: bool) {
    for path in paths {
        let wgsl =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let reads = continuing_misreads(&wgsl, pinned)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let parsed = continuing_misreads(&wgsl, false).map_or(0, |r| r.len());
        eprintln!(
            "{}: {parsed} misreads as parsed, {} {}",
            path.display(),
            reads.len(),
            if pinned { "pinned" } else { "checked" }
        );
        assert!(
            reads.is_empty(),
            "{}: {} loops' continuing blocks or breaks are misread, the first {}",
            path.display(),
            reads.len(),
            reads[0]
        );
    }
}

#[test]
fn kernel_continuing_blocks_read_no_body_value() {
    let mut paths = Vec::new();
    modules(&spirv(), &mut paths);
    paths.sort();
    assert!(
        paths.iter().any(|p| p.ends_with("survey.wgsl")) && paths.len() > 1,
        "target/spirv holds {} modules, not the survey's and its variants'",
        paths.len()
    );
    check(&paths, true);
}

negative_control!(
    kernel_continuing_blocks_read_no_body_value,
    "the survey's module as parsed, not pinned",
    expected = "loops' continuing blocks or breaks are misread",
    check(&[spirv().join("survey.wgsl")], false)
);
