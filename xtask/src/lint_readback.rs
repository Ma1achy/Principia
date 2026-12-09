//! `cargo xtask lint readback` — every device-to-host read in `engine`, `render` and `gui` is on an allow-list.
//! Simulation records stay on the device for colouring; the host reads the device only for a reduction, the
//! live snapshot, a hover or inspector sample, a trace or export the user asked for, or a capture the user asked for.
//! A read added anywhere else, a per-frame state copy for instance, fails here until it is argued onto the list.
//!
//! **What counts as a read.** An identifier of [`READS`] in a product function's body (comments and strings blanked;
//! not `tests`, `mock` or `#[cfg(test)]` modules): a buffer mapped for reading or its range taken, a buffer created
//! readable by the host, or a texture copied into a buffer (the screen texture read into data). The function holding
//! it must be an [`ALLOWED`] entry; an entry holding no read fails too, so the list stays what the code does.

use std::fmt;
use std::path::Path;

use crate::lint_gesture_compile::{product_functions, Func};

/// The crates the lint reads, relative to the workspace root.
pub const DIRS: [&str; 3] = ["crates/engine/src", "crates/render/src", "crates/gui/src"];

/// Identifiers that make a function a reader of the device.
pub const READS: [&str; 4] = [
    "map_async",
    "get_mapped_range",
    "copy_texture_to_buffer",
    "MAP_READ",
];

/// What an allowed read is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The live snapshot of a field's slots, and the reductions beside it: what the host's measurements and the
    /// colouring of a host-resident field read.
    Snapshot,
    /// The one sample under the pointer, for the hover and the inspector.
    Inspect,
    /// A trace or an export the user asked for.
    Pull,
    /// A capture of the screen or an offscreen render, written to a file or compared by a test.
    Capture,
    /// A check of the kernel against the host: a bring-up or cross-backend run, never the app's frame.
    Check,
}

/// One function allowed to read the device.
#[derive(Clone, Copy, Debug)]
pub struct Allowed {
    pub path: &'static str,
    pub name: &'static str,
    pub purpose: Purpose,
    pub why: &'static str,
}

/// The reads the product has.
pub const ALLOWED: [Allowed; 5] = [
    Allowed {
        path: "crates/engine/src/flat_grid.rs",
        name: "read",
        purpose: Purpose::Snapshot,
        why: "the one buffer reader behind the survey's states, words and reductions",
    },
    Allowed {
        path: "crates/engine/src/decode_dispatch.rs",
        name: "dispatch_and_read",
        purpose: Purpose::Check,
        why: "the decode stage's check against the host decode",
    },
    Allowed {
        path: "crates/engine/src/bringup.rs",
        name: "gpu",
        purpose: Purpose::Check,
        why: "the kernel bring-up pattern, read back to compare",
    },
    Allowed {
        path: "crates/render/src/headless.rs",
        name: "read_back",
        purpose: Purpose::Capture,
        why: "an offscreen render read for a golden or a screenshot",
    },
    Allowed {
        path: "crates/gui/src/capture.rs",
        name: "render_at",
        purpose: Purpose::Capture,
        why: "the app's screenshot, taken on request",
    },
];

/// A read where it is not allowed, or an entry that reads nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// `ident` in function `name` of `path`, at `line`, with no entry.
    Unlisted {
        path: String,
        line: usize,
        name: String,
        ident: &'static str,
    },
    /// An entry whose function holds no read, or does not exist.
    Stale {
        path: &'static str,
        name: &'static str,
    },
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Finding::Unlisted {
                path,
                line,
                name,
                ident,
            } => write!(
                f,
                "{path}:{line}: `{ident}` in `{name}`: a device read that is not on the allow-list in \
                 xtask/src/lint_readback.rs"
            ),
            Finding::Stale { path, name } => write!(
                f,
                "{path}: `{name}` is on the readback allow-list but holds no device read"
            ),
        }
    }
}

fn has(body: &str, ident: &str) -> bool {
    body.match_indices(ident).any(|(i, _)| {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        !body[..i].chars().next_back().is_some_and(word)
            && !body[i + ident.len()..].chars().next().is_some_and(word)
    })
}

/// The findings over `funcs` against `allowed`.
pub fn audit(funcs: &[Func], allowed: &[Allowed]) -> Vec<Finding> {
    let mut found = Vec::new();
    for f in funcs {
        let path = crate::repo_path(&f.path);
        let Some(ident) = READS.iter().find(|id| has(&f.body, id)) else {
            continue;
        };
        if !allowed.iter().any(|a| a.path == path && a.name == f.name) {
            found.push(Finding::Unlisted {
                path,
                line: f.line,
                name: f.name.clone(),
                ident,
            });
        }
    }
    for a in allowed {
        let reads = funcs.iter().any(|f| {
            crate::repo_path(&f.path) == a.path
                && f.name == a.name
                && READS.iter().any(|id| has(&f.body, id))
        });
        if !reads {
            found.push(Finding::Stale {
                path: a.path,
                name: a.name,
            });
        }
    }
    found
}

/// Every finding under `root`.
pub fn check(root: &Path) -> Result<Vec<Finding>, String> {
    Ok(audit(&product_functions(root, &DIRS)?, &ALLOWED))
}

/// Runs the lint over the workspace whose `Cargo.toml` is `manifest`.
pub fn run(manifest: &Path) -> Result<(), String> {
    let root = manifest
        .parent()
        .ok_or_else(|| format!("{}: no parent directory", manifest.display()))?;
    let found = check(root)?;
    for finding in &found {
        eprintln!("xtask lint readback: {finding}");
    }
    if found.is_empty() {
        println!(
            "xtask lint readback: every device read in engine, render and gui is on the allow-list ({} entries)",
            ALLOWED.len()
        );
        Ok(())
    } else {
        Err(format!("{} readback finding(s)", found.len()))
    }
}
