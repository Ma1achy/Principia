//! `cargo xtask lint builtin` — no private path for a shipped node (the node SDK, `docs/design/principia_node_sdk.md`
//! §4, "The lock"). Outside the registry and the saved-form reader ([`ALLOWED`]) the non-test code of the render,
//! engine and gui crates may not
//! - hold a shipped source's id, or its name where it is not an everyday word ([`names`]), as a string literal: a
//!   source is asked of the registry by what its own file says, never by a spelling written into the editor or the
//!   engine; or
//! - spell `Builtin` or `BuiltIn`, a variant that tells a shipped node from one a person wrote.
//!
//! Test code is not read: a file under a `tests` directory, `tests.rs`, and everything from a `#[cfg(test)]` that opens
//! a block. The shipped ids come from the files under the render crate's `shaders/wgsl/frag`, and the generated views
//! by their directories ([`GENERATED`]).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::lint_constants::strip;

/// The crates whose `src` is read, relative to the workspace root.
pub const CRATES: [&str; 3] = ["crates/render/src", "crates/engine/src", "crates/gui/src"];

/// Where the shipped sources are: ours, scanned.
const FRAG: &str = "crates/render/shaders/wgsl/frag";

/// The directories whose files are generated at build time, so their ids are not in the tree: a literal that starts
/// with one is a shipped id.
pub const GENERATED: [&str; 2] = ["debug/generated/", "debug/reductions/"];

/// The files and directories that may name a shipped node: the registry, which is the one list of them, the reader of
/// a saved stain's forms, and the structural presets, which are built from shipped nodes by name.
pub const ALLOWED: [&str; 4] = [
    "crates/render/src/registry",
    "crates/render/src/registry.rs",
    "crates/engine/src/contract/stain/saved.rs",
    "crates/engine/src/structural.rs",
];

/// Names that are also everyday words: the id is checked, the bare name is not.
const EVERYDAY: [&str; 8] = [
    "field", "colour", "number", "step", "clamp", "power", "screen", "mask",
];

/// Read-side fields a shipped source is named after. A stain draws a field and its source is called by the same word
/// (`chazy_final` is both): as a literal the word names the field, as the Chazy table's `name` does; a spelling of the
/// source is its id, `colour/chazy_final`, which stays a finding. They are Rust read-side functions
/// (`ledger::gen::read`), so no ledger table lists them.
const FIELDS: [&str; 3] = ["chazy_final", "chazy_status", "chazy_structure"];

/// One finding: its file, line and what was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub path: PathBuf,
    pub line: usize,
    pub what: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}, outside the registry and the saved-form reader: a shipped node is reached only through the \
             registry, as a node of yours is",
            crate::repo_path(&self.path),
            self.line,
            self.what
        )
    }
}

/// The ids of the shipped sources under `root`, from their files: `combiner/multiply`.
fn ids(root: &Path) -> Result<Vec<String>, String> {
    let base = root.join(FRAG);
    let mut out = Vec::new();
    let mut stack = vec![base.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x == "wgsl") {
                let rel = path.strip_prefix(&base).map_err(|e| e.to_string())?;
                let id = rel.with_extension("");
                out.push(
                    id.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The names a node of a slot calls the sources by: an id without its slot's directory, a debug id whole. Bare words
/// of [`EVERYDAY`] are left out.
pub fn names(ids: &[String]) -> Vec<String> {
    ids.iter()
        .filter(|id| !id.starts_with("debug/"))
        .filter_map(|id| id.split_once('/').map(|(_, n)| n.to_owned()))
        .filter(|n| !EVERYDAY.contains(&n.as_str()))
        .collect()
}

/// `source` without its test code: the lines from a `#[cfg(test)]` that opens a block to the end.
fn non_test(source: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let mut keep = Vec::new();
    let mut k = 0;
    while k < lines.len() {
        if lines[k].trim() == "#[cfg(test)]" {
            let next = lines[k + 1..].iter().find(|l| !l.trim().is_empty());
            // `#[cfg(test)] mod tests;` is one line, not a block: what follows is code.
            if next.is_some_and(|l| l.trim_end().ends_with(';')) {
                keep.push("");
                k += 1;
                continue;
            }
            break;
        }
        keep.push(lines[k]);
        k += 1;
    }
    keep.join("\n")
}

/// The string literals of `line`, outside a `//` comment; none for a comment line.
fn literals(line: &str) -> Vec<String> {
    let c: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '/' && c.get(i + 1) == Some(&'/') {
            break;
        }
        if c[i] == '"' {
            let mut j = i + 1;
            let mut s = String::new();
            while j < c.len() && c[j] != '"' {
                if c[j] == '\\' {
                    j += 1;
                }
                if let Some(&x) = c.get(j) {
                    s.push(x);
                }
                j += 1;
            }
            out.push(s);
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// Whether `line` holds `word` as a whole word.
fn has_word(line: &str, word: &str) -> bool {
    line.match_indices(word).any(|(i, _)| {
        let id = |c: char| c.is_alphanumeric() || c == '_';
        !line[..i].chars().next_back().is_some_and(id)
            && !line[i + word.len()..].chars().next().is_some_and(id)
    })
}

/// The findings in `source`, a file's text, given the shipped `ids` and `names`: line and what was found.
pub fn scan(source: &str, ids: &[String], names: &[String]) -> Vec<(usize, String)> {
    let text = non_test(source);
    let code = strip(&text);
    let mut found = Vec::new();
    for (n, (raw, stripped)) in text.lines().zip(code.lines()).enumerate() {
        for word in ["Builtin", "BuiltIn"] {
            if has_word(stripped, word) {
                found.push((n + 1, format!("`{word}`")));
            }
        }
        for lit in literals(raw) {
            let shipped = ids.contains(&lit)
                || names.contains(&lit)
                || GENERATED.iter().any(|g| lit.starts_with(g));
            if shipped {
                found.push((n + 1, format!("the shipped id or name \"{lit}\"")));
            }
        }
    }
    found
}

/// The `.rs` files under `root/dir`, relative to `root`, into `files`, but those of tests.
fn collect(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(root.join(dir)) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(entry.file_name());
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() {
            if name != "tests" {
                collect(root, &path, files)?;
            }
        } else if path.extension().is_some_and(|x| x == "rs") && name != "tests.rs" {
            files.push(path);
        }
    }
    Ok(())
}

/// Every finding under `root`, in file order.
pub fn check(root: &Path) -> Result<Vec<Finding>, String> {
    let ids = ids(root)?;
    if ids.is_empty() {
        return Err(format!("no shipped source under {FRAG}"));
    }
    let mut names = names(&ids);
    if !fields_are_nodes() {
        names.retain(|n| !FIELDS.contains(&n.as_str()));
    }
    let mut files = Vec::new();
    for dir in CRATES {
        collect(root, Path::new(dir), &mut files)?;
    }
    files.sort();
    let mut found = Vec::new();
    for path in files {
        if ALLOWED.iter().any(|a| path.starts_with(a)) {
            continue;
        }
        let source =
            fs::read_to_string(root.join(&path)).map_err(|e| format!("{}: {e}", path.display()))?;
        found.extend(
            scan(&source, &ids, &names)
                .into_iter()
                .map(|(line, what)| Finding {
                    path: path.clone(),
                    line,
                    what,
                }),
        );
    }
    Ok(found)
}

/// A test's control: a lint that takes a field's name for a node's.
#[cfg(feature = "controls")]
pub mod probe {
    use std::cell::Cell;

    thread_local! {
        static FIELDS_ARE_NODES: Cell<bool> = const { Cell::new(false) };
    }

    /// `f` run with a field's name read as a shipped source's.
    pub fn fields_are_nodes_in<T>(f: impl FnOnce() -> T) -> T {
        let before = FIELDS_ARE_NODES.with(|l| l.replace(true));
        let out = f();
        FIELDS_ARE_NODES.with(|l| l.set(before));
        out
    }

    pub(super) fn on() -> bool {
        FIELDS_ARE_NODES.with(Cell::get)
    }
}

fn fields_are_nodes() -> bool {
    #[cfg(feature = "controls")]
    return probe::on();
    #[cfg(not(feature = "controls"))]
    false
}

/// Runs the lint over the workspace whose `Cargo.toml` is `manifest`.
pub fn run(manifest: &Path) -> Result<(), String> {
    let root = manifest.parent().ok_or("lint builtin: no workspace root")?;
    let found = check(root)?;
    if found.is_empty() {
        println!("lint builtin: no shipped id or built-in match outside the registry and the saved-form reader");
        return Ok(());
    }
    for f in &found {
        eprintln!("{f}");
    }
    Err(format!("lint builtin: {} finding(s)", found.len()))
}
