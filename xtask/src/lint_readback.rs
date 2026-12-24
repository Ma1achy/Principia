//! The `readback` lint: every device-to-host read in `engine`, `render` and `gui`, and every function that
//! can reach one, is on an allow-list. Simulation records stay on the device for colouring; the host reads the device
//! for a reduction or the live snapshot, a capture the user asked for, or a decode check.
//! A new read, or a new caller of an existing reader (a per-frame `Survey::states()` from
//! the GUI, say), fails here until it is argued onto the list.
//!
//! **What counts.** A *reader* is a product function (not in `tests`, `mock` or a `#[cfg(test)]` module, comments and
//! strings blanked) whose body names one of [`READS`]: a buffer mapped for reading or its range taken, a buffer made
//! readable by the host, a texture copied into a buffer (the screen read into data). The set the lint holds is the
//! readers and every function that reaches one through calls, by the call graph of
//! [`lint_gesture_compile`](crate::lint_gesture_compile) (so a caller is found by name as that lint finds one). Each
//! member must be an [`ALLOWED`] entry, and an entry that is no member fails too, so the list stays what the code does.
//! A call through a receiver whose type the caller's file does not name, to a method whose name is common, is not
//! followed, so such a caller is missed.

use std::fmt;
use std::path::Path;

use crate::lint_gesture_compile::{callers_of, product_functions, Func};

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
    /// The survey's slot states, marks, words and reductions, read back as one buffer, and the live-slot total after a
    /// chunk.
    Snapshot,
    /// A capture of the screen or of an offscreen render, written to a file or compared by a test.
    Capture,
    /// A check of the kernel against the host: a bring-up or decode run, never the app's frame.
    Check,
}

/// The functions of one file allowed to read the device or to reach a read.
#[derive(Clone, Copy, Debug)]
pub struct Allowed {
    pub path: &'static str,
    pub names: &'static [&'static str],
    pub purpose: Purpose,
    pub why: &'static str,
}

/// The reads the product has, with the functions that lead to them.
pub const ALLOWED: [Allowed; 16] = [
    Allowed {
        path: "crates/engine/src/dispatch/readback.rs",
        names: &["new", "whole", "read_after", "ready", "wait", "sections"],
        purpose: Purpose::Snapshot,
        why: "the one staging buffer the survey's reads go through: `ready` never waits, `wait` is a worker thread's",
    },
    Allowed {
        path: "crates/engine/src/flat_grid.rs",
        names: &[
            "read",
            "states",
            "read_landing",
            "marks",
            "words",
            "reductions",
            "list",
            "rounds",
            "march",
            "run",
            "run_chunked",
        ],
        purpose: Purpose::Snapshot,
        why: "the survey's buffer readers, the landing's uniforms, states and words among them, its public reads, and the rounds that read the live-slot total, one word, after each chunk",
    },
    Allowed {
        path: "crates/engine/src/quadtree/gpu.rs",
        names: &[
            "run",
            "marched",
            "field",
            "stored",
            "stored_until",
            "stored_copy_until",
            "stored_at",
            "run_to",
            "to_checkered",
            "forget_carried",
        ],
        purpose: Purpose::Snapshot,
        why: "a GPU quad's slot states and words, read once when its march has ended or its kept survey has settled at a landing, for the quad cache to keep as it keeps the CPU's; and a control's read of the kept survey's marks",
    },
    Allowed {
        path: "crates/engine/src/field/kept.rs",
        names: &["step"],
        purpose: Purpose::Snapshot,
        why: "a kept march stepped from the calling thread, by default its whole landing, so a device's reads as \
              `to_checkered` does; the page, which alone steps one, marches on the CPU, and a GPU source there needs \
              a read that never waits first",
    },
    Allowed {
        path: "crates/engine/src/decode_dispatch.rs",
        names: &[
            "dispatch_and_read",
            "dispatch_uniforms",
            "describe_gpu",
            "dispatch",
            "dispatch_with",
            "dispatch_held",
            "run",
            "run_with",
            "run_held",
            "run_kernel",
            "run_entry",
            "canonicalise_gpu",
            "encode_gpu",
            "beta_gpu",
            "arctan2_gpu",
            "sine_cosine_gpu",
        ],
        purpose: Purpose::Check,
        why: "the decode stages' checks against the host decode",
    },
    Allowed {
        path: "crates/engine/src/bringup.rs",
        names: &["gpu"],
        purpose: Purpose::Check,
        why: "the kernel bring-up pattern, read back to compare",
    },
    Allowed {
        path: "crates/render/src/headless.rs",
        names: &["read_back", "render", "render_with"],
        purpose: Purpose::Capture,
        why: "an offscreen render read for a golden or a screenshot",
    },
    Allowed {
        path: "crates/render/src/stain_view.rs",
        names: &["render", "render_at"],
        purpose: Purpose::Capture,
        why: "a stain rendered offscreen and read back",
    },
    Allowed {
        path: "crates/render/src/resolve.rs",
        names: &["draw"],
        purpose: Purpose::Capture,
        why: "the resolve check's offscreen draw, read back to compare",
    },
    Allowed {
        path: "crates/engine/src/inspector/gpu_trace.rs",
        names: &["rounds", "run_f32", "run_f32_each", "compare", "spawn"],
        purpose: Purpose::Snapshot,
        why: "the f32 trace's marks, read after each interval, and its state at the end: one pixel's for a \
              comparison the Inspector or a pin asked for, on the comparison's own thread, never per frame; many \
              pixels' only for the horizon gate",
    },
    Allowed {
        path: "crates/engine/src/inspector/traces.rs",
        names: &["traces"],
        purpose: Purpose::Snapshot,
        why: "one pixel's two traces, asked for by a click: its f32 one is the read above, never per frame",
    },
    Allowed {
        path: "crates/gui/src/side.rs",
        names: &["compare"],
        purpose: Purpose::Snapshot,
        why: "the real side's comparison service, started on the first request and handed each one",
    },
    Allowed {
        path: "crates/gui/src/capture.rs",
        names: &[
            "final_shot",
            "render_at",
            "render",
            "render_frame",
            "render_frame_on",
            "shoot",
            "shoot_case",
            "shoot_real",
            "shoot_screen",
        ],
        purpose: Purpose::Capture,
        why: "the app's screenshot, taken on request",
    },
    Allowed {
        path: "crates/gui/src/share.rs",
        names: &["read_figure"],
        purpose: Purpose::Capture,
        why: "the image export: the figure drawn offscreen at the size asked for and read back to write the file",
    },
    Allowed {
        path: "crates/gui/src/app.rs",
        names: &["draw_and_write", "prepare"],
        purpose: Purpose::Capture,
        why: "the figure's paint callback, which runs an image export the user asked for, on that one frame only",
    },
    Allowed {
        path: "crates/gui/src/cli.rs",
        names: &["dispatch"],
        purpose: Purpose::Capture,
        why: "the command line's capture commands",
    },
];

/// A function that reads or reaches a read where it is not allowed, or an entry that is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// `name` of `path`, at `line`, is a reader or reaches one, with no entry.
    Unlisted {
        path: String,
        line: usize,
        name: String,
    },
    /// An entry's name that is no reader and reaches none, or no function.
    Stale {
        path: &'static str,
        name: &'static str,
    },
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Finding::Unlisted { path, line, name } => write!(
                f,
                "{path}:{line}: `{name}` reads the device or reaches a read, and is not on the allow-list in \
                 xtask/src/lint_readback.rs"
            ),
            Finding::Stale { path, name } => write!(
                f,
                "{path}: `{name}` is on the readback allow-list but reads nothing and reaches no read"
            ),
        }
    }
}

fn reads(f: &Func) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    READS.iter().any(|ident| {
        f.body.match_indices(ident).any(|(i, _)| {
            !f.body[..i].chars().next_back().is_some_and(word)
                && !f.body[i + ident.len()..].chars().next().is_some_and(word)
        })
    })
}

/// The findings over `funcs` against `allowed`.
pub fn audit(funcs: &[Func], allowed: &[Allowed]) -> Vec<Finding> {
    let readers: Vec<usize> = (0..funcs.len()).filter(|&i| reads(&funcs[i])).collect();
    let mut members = readers.clone();
    members.extend(callers_of(funcs, &readers));
    let listed = |f: &Func| {
        let path = crate::repo_path(&f.path);
        allowed
            .iter()
            .any(|a| a.path == path && a.names.contains(&f.name.as_str()))
    };
    let mut found = Vec::new();
    for &i in &members {
        let f = &funcs[i];
        if !listed(f) {
            found.push(Finding::Unlisted {
                path: crate::repo_path(&f.path),
                line: f.line,
                name: f.name.clone(),
            });
        }
    }
    found.sort_by(|a, b| match (a, b) {
        (
            Finding::Unlisted {
                path: p, line: l, ..
            },
            Finding::Unlisted {
                path: q, line: m, ..
            },
        ) => (p, l).cmp(&(q, m)),
        _ => std::cmp::Ordering::Equal,
    });
    for a in allowed {
        for &name in a.names {
            let member = members
                .iter()
                .any(|&i| crate::repo_path(&funcs[i].path) == a.path && funcs[i].name == name);
            if !member {
                found.push(Finding::Stale { path: a.path, name });
            }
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
            "xtask lint readback: every function that reads the device or reaches a read is on the allow-list ({} \
             files)",
            ALLOWED.len()
        );
        Ok(())
    } else {
        Err(format!("{} readback finding(s)", found.len()))
    }
}
