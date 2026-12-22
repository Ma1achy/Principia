//! The `gesture-compile` lint: no instant gesture reaches pipeline or shader-module creation (lowering contract
//! Part 4). A gesture (pan, zoom, tilt, the window's move, hover) is uniform writes and new records: the pipelines
//! it runs on exist already, so creating one inside its call graph is a compile on the frame the user is dragging.
//!
//! **How.** The lint reads every product `.rs` file of `engine`, `render` and `gui` (not `tests`, `mock` or
//! `#[cfg(test)]` modules), comments and string literals blanked, and cuts it into functions. A function *creates* if
//! its body names one of [`CREATION`]. The call graph is by name, narrowed by what the text shows: `Type::f(`,
//! `Self::f(` and `self.f(` resolve inside that impl's type, `module::f(` to the free `f` of that module's file, a
//! bare `f(` to the free `f` of its own file or of a module its `use` names, and any other `.f(` to a method `f` whose
//! type the caller's file names, or to the only `f` there is when it is not one the standard library or egui have too
//! ([`COMMON`]). So the graph can miss an edge through a method called on a receiver whose type its file does not
//! name; it does not invent one from a name that is not called. From each [`GESTURES`] root the search follows calls
//! and fails, printing the chain, on reaching a creating function.
//!
//! **Hand-offs.** [`HAND_OFFS`] are the functions where a gesture's work leaves the gesture's call graph for a worker:
//! the search does not follow their calls, so a pipeline a worker makes, inside a re-integration, is not a gesture's. Each carries the reason. Don't widen the list to make a finding go away: a
//! function belongs in it only if it returns before the work runs. A root or hand-off that matches no function fails
//! the lint, and so does a hand-off no gesture reaches, so the lists cannot go stale.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::lint_constants::strip;

/// The crates the lint reads, relative to the workspace root.
pub const DIRS: [&str; 3] = ["crates/engine/src", "crates/render/src", "crates/gui/src"];

/// Identifiers whose appearance in a function's body makes it a creator of a pipeline or shader module.
pub const CREATION: [&str; 6] = [
    "create_shader_module",
    "create_shader_module_passthrough",
    "create_render_pipeline",
    "create_compute_pipeline",
    "create_render_pipeline_async",
    "create_compute_pipeline_async",
];

/// A function named by its file, its impl's type (none for a free function) and its name.
#[derive(Clone, Copy, Debug)]
pub struct Named {
    pub path: &'static str,
    pub owner: Option<&'static str>,
    pub name: &'static str,
    pub why: &'static str,
}

/// The instant gestures' entry points: what the figure's pan, wheel, tilt and slice handlers, the playhead and the
/// hover call into the engine through.
pub const GESTURES: [Named; 9] = [
    Named {
        path: "crates/gui/src/explore/manifold_view/navigate.rs",
        owner: None,
        name: "pan",
        why: "a drag pans: one `SetField`",
    },
    Named {
        path: "crates/gui/src/explore/manifold_view/navigate.rs",
        owner: None,
        name: "zoom_by",
        why: "the wheel zooms: one `SetField`",
    },
    Named {
        path: "crates/gui/src/explore/manifold_view/navigate.rs",
        owner: None,
        name: "zoom_to",
        why: "a typed magnification: one `SetField`",
    },
    Named {
        path: "crates/gui/src/explore/manifold_view/navigate.rs",
        owner: None,
        name: "pan_by_keys",
        why: "arrow keys pan",
    },
    Named {
        path: "crates/gui/src/explore/manifold_view/navigate.rs",
        owner: None,
        name: "figure",
        why: "the figure's own drag, wheel and key handler",
    },
    Named {
        path: "crates/gui/src/explore/manifold_view/tilt.rs",
        owner: None,
        name: "show",
        why: "the tilt sliders",
    },
    Named {
        path: "crates/gui/src/side.rs",
        owner: Some("RealSide"),
        name: "show_span",
        why: "the figure's window moved: quads are wanted for it",
    },
    Named {
        path: "crates/gui/src/side.rs",
        owner: Some("RealSide"),
        name: "figure_view",
        why: "the figure's view changed",
    },
    Named {
        path: "crates/gui/src/side.rs",
        owner: Some("RealSide"),
        name: "follow_hover",
        why: "the pointer moved over the figure",
    },
];

/// Functions the search does not enter: the call returns to the gesture before the compile runs. None: the quad
/// source a gesture submits to is a trait object (`QuadSource`), which a call graph by name does not follow into a
/// worker's march, so no gesture's graph reaches the march's backend; add an entry only where a graph does reach one.
/// The stepped march runs on the calling thread inside a gesture's frame, but creates no pipeline.
pub const HAND_OFFS: [Named; 0] = [];

/// One function: where it is, whose impl it is in, its line and its body, comments and strings blanked.
#[derive(Clone, Debug)]
pub struct Func {
    pub path: PathBuf,
    pub owner: Option<String>,
    pub name: String,
    pub line: usize,
    pub body: String,
    /// The `use` statements of its file, whitespace collapsed.
    pub uses: std::rc::Rc<Vec<String>>,
    /// Every identifier its file names: a type named there is one its methods can be called on.
    pub words: std::rc::Rc<std::collections::HashSet<String>>,
}

/// The module a file is: its stem, or its directory for `mod.rs`.
fn module_of(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if stem == "mod" {
        path.parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    } else {
        stem.to_string()
    }
}

/// The `use` statements in `code`.
fn use_statements(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = code;
    while let Some(i) = rest.find("use ") {
        let before = rest[..i].chars().next_back();
        let tail = &rest[i..];
        let end = tail.find(';').unwrap_or(tail.len());
        if !before.is_some_and(word) {
            out.push(tail[..end].split_whitespace().collect::<Vec<_>>().join(" "));
        }
        rest = &tail[end..];
    }
    out
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The index of the `}` closing the `{` at `open`, in `c`.
fn close(c: &[char], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, &x) in c.iter().enumerate().skip(open) {
        match x {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    c.len().saturating_sub(1)
}

/// `code` with each `#[cfg(test)]` item's braces blanked.
fn without_tests(code: &str) -> String {
    let mut c: Vec<char> = code.chars().collect();
    let text: String = c.iter().collect();
    let mut from = 0;
    while let Some(i) = text[from..].find("#[cfg(test)]") {
        let at = text[..from + i].chars().count();
        if let Some(open) = (at..c.len()).find(|&j| c[j] == '{' || c[j] == ';') {
            // Don't blank a field's: a `#[cfg(test)]` struct field or literal field has no braces of its own, and the
            // next `{` is past the struct's end, whose closing brace would go with it and every function after it.
            if c[open] == '{' && !a_field(&c[at..open]) {
                let end = close(&c, open);
                (at..=end).for_each(|j| {
                    if c[j] != '\n' {
                        c[j] = ' '
                    }
                });
            }
        }
        from += i + "#[cfg(test)]".len();
    }
    c.into_iter().collect()
}

/// Whether `item`, an attribute and what follows it up to its first `{` or `;`, is a struct field or a field of a
/// struct literal: a `,` or a struct's closing `}` outside every bracket. A signature's commas are inside its
/// parentheses or angle brackets (an arrow's `>` closes none).
fn a_field(item: &[char]) -> bool {
    let mut depth = 0i32;
    let mut prev = ' ';
    for &x in item.iter().skip_while(|&&x| x != ']').skip(1) {
        match x {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' if !(x == '>' && (prev == '-' || prev == '=')) => depth -= 1,
            ',' | '}' if depth <= 0 => return true,
            _ => {}
        }
        prev = x;
    }
    false
}

/// The type an `impl` header names: after `for` where there is one, else the first path.
fn impl_owner(header: &str) -> Option<String> {
    let header = header.trim();
    let tail = match header.rsplit_once(" for ") {
        Some((_, t)) => t,
        None => header,
    };
    let tail = tail.split(" where ").next().unwrap_or(tail);
    let mut depth = 0;
    let flat: String = tail
        .chars()
        .filter(|&x| {
            match x {
                '<' => depth += 1,
                '>' => depth -= 1,
                _ => {}
            }
            depth == 0 && x != '>'
        })
        .collect();
    flat.split("::")
        .last()
        .map(|s| {
            s.trim_start_matches(['&', ' '])
                .trim_start_matches("dyn ")
                .trim()
        })
        .map(|s| s.split(|x: char| !word(x)).next().unwrap_or("").to_string())
        .filter(|s| !s.is_empty())
}

/// Every function in `source`, which is the file at `path`.
pub fn functions(path: &Path, source: &str) -> Vec<Func> {
    let code = without_tests(&strip(source));
    let c: Vec<char> = code.chars().collect();
    let keyword_at = |i: usize, kw: &str| {
        let k: Vec<char> = kw.chars().collect();
        c[i..].starts_with(&k)
            && !(i > 0 && word(c[i - 1]))
            && !c.get(i + k.len()).is_some_and(|&x| word(x))
    };
    // The impl blocks: their span and type.
    let mut impls: Vec<(usize, usize, Option<String>)> = Vec::new();
    for i in 0..c.len() {
        if keyword_at(i, "impl") {
            if let Some(open) = (i..c.len()).find(|&j| c[j] == '{' || c[j] == ';') {
                if c[open] == '{' {
                    let header: String = c[i + 4..open].iter().collect();
                    impls.push((open, close(&c, open), impl_owner(&header)));
                }
            }
        }
    }
    let uses = std::rc::Rc::new(use_statements(&code));
    let words: std::collections::HashSet<String> = code
        .split(|x: char| !word(x))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    let words = std::rc::Rc::new(words);
    let mut out = Vec::new();
    let mut line_of = vec![1usize; c.len() + 1];
    for i in 0..c.len() {
        line_of[i + 1] = line_of[i] + usize::from(c[i] == '\n');
    }
    let mut i = 0;
    while i < c.len() {
        if keyword_at(i, "fn") {
            let mut j = i + 2;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            let start = j;
            while j < c.len() && word(c[j]) {
                j += 1;
            }
            let name: String = c[start..j].iter().collect();
            if name.is_empty() {
                i += 2;
                continue;
            }
            let mut depth = 0i32;
            let mut open = None;
            let mut k = j;
            while k < c.len() {
                match c[k] {
                    '(' | '[' => depth += 1,
                    ')' | ']' => depth -= 1,
                    ';' if depth == 0 => break,
                    '{' if depth == 0 => {
                        open = Some(k);
                        break;
                    }
                    _ => {}
                }
                k += 1;
            }
            if let Some(open) = open {
                let end = close(&c, open);
                let owner = impls
                    .iter()
                    .filter(|(a, b, _)| *a < i && i < *b)
                    .max_by_key(|(a, _, _)| *a)
                    .and_then(|(_, _, o)| o.clone());
                out.push(Func {
                    path: path.to_path_buf(),
                    owner,
                    name,
                    line: line_of[i],
                    body: c[open..=end].iter().collect(),
                    uses: uses.clone(),
                    words: words.clone(),
                });
                // Nested functions are found by the scan continuing into the body.
                i = open;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The product `.rs` files under `root/dir`, relative to `root`: not `tests`, `mock` or a `tests.rs`.
pub(crate) fn product_files(
    root: &Path,
    dir: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(root.join(dir)) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = entry.file_name();
        let path = dir.join(&name);
        if entry.path().is_dir() {
            if !["tests", "mock", "target"].iter().any(|x| name == *x) {
                product_files(root, &path, files)?;
            }
        } else if path.extension().is_some_and(|x| x == "rs") && name != "tests.rs" {
            files.push(path);
        }
    }
    Ok(())
}

/// Every product function of `engine`, `render` and `gui` under `root`.
pub fn product_functions(root: &Path, dirs: &[&str]) -> Result<Vec<Func>, String> {
    let mut files = Vec::new();
    for dir in dirs {
        product_files(root, Path::new(dir), &mut files)?;
    }
    files.sort();
    let mut funcs = Vec::new();
    for path in files {
        let source =
            fs::read_to_string(root.join(&path)).map_err(|e| format!("{}: {e}", path.display()))?;
        funcs.extend(functions(&path, &source));
    }
    Ok(funcs)
}

/// One call in a body: the path segment before it (a type or module) or `.` for a method, and the name.
pub(crate) struct Call {
    qualifier: Option<String>,
    method_on_self: bool,
    method: bool,
    name: String,
}

pub(crate) fn calls(body: &str) -> Vec<Call> {
    let c: Vec<char> = body.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if word(c[i]) && !(i > 0 && word(c[i - 1])) {
            let start = i;
            while i < c.len() && word(c[i]) {
                i += 1;
            }
            let name: String = c[start..i].iter().collect();
            let mut j = i;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            // A turbofish: `f::<T>(`.
            if c.get(j) == Some(&':') && c.get(j + 1) == Some(&':') && c.get(j + 2) == Some(&'<') {
                let mut depth = 0;
                let mut k = j + 2;
                while k < c.len() {
                    match c[k] {
                        '<' => depth += 1,
                        '>' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    k += 1;
                }
                j = k + 1;
                while j < c.len() && c[j].is_whitespace() {
                    j += 1;
                }
            }
            if c.get(j) != Some(&'(') || name.chars().next().is_some_and(|x| x.is_ascii_digit()) {
                continue;
            }
            let mut b = start;
            while b > 0 && c[b - 1].is_whitespace() {
                b -= 1;
            }
            let (mut qualifier, mut method, mut on_self) = (None, false, false);
            if b > 0 && c[b - 1] == '.' {
                method = true;
                let mut r = b - 1;
                while r > 0 && c[r - 1].is_whitespace() {
                    r -= 1;
                }
                let end = r;
                while r > 0 && word(c[r - 1]) {
                    r -= 1;
                }
                on_self = c[r..end].iter().collect::<String>() == "self";
            } else if b >= 2 && c[b - 1] == ':' && c[b - 2] == ':' {
                let end = b - 2;
                let mut r = end;
                while r > 0 && word(c[r - 1]) {
                    r -= 1;
                }
                qualifier = Some(c[r..end].iter().collect::<String>());
            }
            out.push(Call {
                qualifier,
                method_on_self: on_self,
                method,
                name,
            });
        } else {
            i += 1;
        }
    }
    out
}

/// Method names the standard library and egui have on their own types: a call on some receiver by one of these says
/// nothing about a function of that name here unless the caller's file names the type that has it.
const COMMON: [&str; 28] = [
    "take", "find", "map", "min", "max", "first", "last", "next", "len", "push", "pop", "insert",
    "remove", "clone", "iter", "contains", "clear", "join", "split", "abs", "sqrt", "floor",
    "ceil", "round", "keys", "entry", "from", "into",
];

/// The workspace crate a file of `crates/<name>/` is in; `None` outside them.
fn crate_of(path: &Path) -> Option<String> {
    let parts: Vec<_> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    parts
        .windows(2)
        .rev()
        .find(|w| w[0] == "crates")
        .map(|w| w[1].to_string())
}

/// Each workspace crate's workspace dependencies, through any chain, from the `[dependencies]` of each
/// `crates/<name>/Cargo.toml`.
fn depends() -> &'static std::collections::HashMap<String, std::collections::HashSet<String>> {
    static DEPS: std::sync::OnceLock<
        std::collections::HashMap<String, std::collections::HashSet<String>>,
    > = std::sync::OnceLock::new();
    DEPS.get_or_init(|| {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates");
        let names: Vec<String> = std::fs::read_dir(&crates)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("Cargo.toml").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let direct: std::collections::HashMap<String, Vec<String>> = names
            .iter()
            .map(|n| {
                let toml =
                    std::fs::read_to_string(crates.join(n).join("Cargo.toml")).unwrap_or_default();
                let section = toml
                    .split("\n[")
                    .find(|s| s.starts_with("dependencies]"))
                    .unwrap_or("");
                let deps = names
                    .iter()
                    .filter(|m| {
                        *m != n
                            && section.lines().any(|l| {
                                l.trim_start().starts_with(m.as_str())
                                    && l.trim_start()[m.len()..]
                                        .trim_start()
                                        .starts_with(['=', '.'])
                            })
                    })
                    .cloned()
                    .collect();
                (n.clone(), deps)
            })
            .collect();
        names
            .iter()
            .map(|n| {
                let mut seen = std::collections::HashSet::new();
                let mut stack = vec![n.clone()];
                while let Some(c) = stack.pop() {
                    for d in direct.get(&c).into_iter().flatten() {
                        if seen.insert(d.clone()) {
                            stack.push(d.clone());
                        }
                    }
                }
                (n.clone(), seen)
            })
            .collect()
    })
}

/// Whether a function in `from` can call one in `to`: the same crate, or one it depends on. Don't link by name across
/// the other way: a lower crate's `run.idle()` is never a higher crate's `Run::idle`, however the types are named.
fn reachable(from: &Path, to: &Path) -> bool {
    match (crate_of(from), crate_of(to)) {
        (Some(a), Some(b)) if a != b => depends().get(&a).is_none_or(|d| d.contains(&b)),
        _ => true,
    }
}

/// Whether the modules of `a` and `b` are the same, parent and child, or siblings: what a `super::` or `self::` import
/// can reach.
fn near(a: &Path, b: &Path) -> bool {
    let dir = |p: &Path| {
        let d = p.parent().map(Path::to_path_buf).unwrap_or_default();
        if p.file_stem().is_some_and(|s| s == "mod") {
            d.parent().map(Path::to_path_buf).unwrap_or_default()
        } else {
            d
        }
    };
    let (da, db) = (dir(a), dir(b));
    da == db || a.parent() == Some(&db) || b.parent() == Some(&da)
}

/// The functions `call`, made inside `from`, can be. A method on a receiver other than `self` is linked to a method of
/// that name whose type the caller's file names, or else to the only function of the name when it is not a
/// [`COMMON`] one.
pub(crate) fn resolve<'a>(funcs: &'a [Func], from: &Func, call: &Call) -> Vec<&'a Func> {
    let named = || {
        funcs
            .iter()
            .filter(|f| f.name == call.name && reachable(&from.path, &f.path))
    };
    if call.method_on_self {
        return named().filter(|f| f.owner == from.owner).collect();
    }
    if call.method {
        let unique = funcs.iter().filter(|f| f.name == call.name).count() == 1
            && !COMMON.contains(&call.name.as_str());
        return named()
            .filter(|f| {
                f.owner
                    .as_ref()
                    .is_some_and(|o| unique || from.words.contains(o))
            })
            .collect();
    }
    match call.qualifier.as_deref() {
        Some("Self") => named().filter(|f| f.owner == from.owner).collect(),
        Some(q) if q.starts_with(|x: char| x.is_ascii_uppercase()) => {
            named().filter(|f| f.owner.as_deref() == Some(q)).collect()
        }
        Some(q) => named()
            .filter(|f| f.owner.is_none() && module_of(&f.path) == q)
            .collect(),
        None => named()
            .filter(|f| {
                f.owner.is_none()
                    && (f.path == from.path
                        || from.uses.iter().any(|u| {
                            has_word(u, &call.name)
                                && (has_word(u, &module_of(&f.path))
                                    || ((has_word(u, "super") || has_word(u, "self"))
                                        && near(&from.path, &f.path)))
                        }))
            })
            .collect(),
    }
}

fn has_word(text: &str, w: &str) -> bool {
    !w.is_empty()
        && text.match_indices(w).any(|(i, _)| {
            !text[..i].chars().next_back().is_some_and(word)
                && !text[i + w.len()..].chars().next().is_some_and(word)
        })
}

/// A root that reaches a creator: the chain of `path:line name` from the root to the creating function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub root: String,
    pub chain: Vec<String>,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "gesture `{}` reaches pipeline or shader-module creation (lowering Part 4): {}",
            self.root,
            self.chain.join(" -> ")
        )
    }
}

fn label(f: &Func) -> String {
    let owner = f
        .owner
        .as_deref()
        .map(|o| format!("{o}::"))
        .unwrap_or_default();
    format!("{}:{} {owner}{}", crate::repo_path(&f.path), f.line, f.name)
}

fn matches(f: &Func, n: &Named) -> bool {
    f.path == Path::new(n.path) && f.name == n.name && f.owner.as_deref() == n.owner
}

fn creates(f: &Func) -> bool {
    let c: Vec<char> = f.body.chars().collect();
    CREATION.iter().any(|id| {
        let k: Vec<char> = id.chars().collect();
        (0..c.len()).any(|i| {
            c[i..].starts_with(&k)
                && !(i > 0 && word(c[i - 1]))
                && !c.get(i + k.len()).is_some_and(|&x| word(x))
        })
    })
}

/// The functions reachable from `root` (itself first), each with the index of the function it was reached from;
/// `hand_offs` are reached but their calls not followed, and neither are those of a creator.
fn walk(funcs: &[Func], root: &Named, hand_offs: &[Named]) -> Vec<(usize, Option<usize>)> {
    let mut order: Vec<(usize, Option<usize>)> = (0..funcs.len())
        .filter(|&i| matches(&funcs[i], root))
        .map(|i| (i, None))
        .collect();
    let mut seen = vec![false; funcs.len()];
    order.iter().for_each(|&(i, _)| seen[i] = true);
    let mut next = 0;
    while next < order.len() {
        let (i, _) = order[next];
        next += 1;
        let f = &funcs[i];
        if creates(f) || hand_offs.iter().any(|h| matches(f, h)) {
            continue;
        }
        for call in calls(&f.body) {
            for target in resolve(funcs, f, &call) {
                let t = funcs
                    .iter()
                    .position(|g| std::ptr::eq(g, target))
                    .expect("a function of the list");
                if !seen[t] {
                    seen[t] = true;
                    order.push((t, Some(i)));
                }
            }
        }
    }
    order
}

/// Whether `root` reaches `target`: a hand-off that no gesture reaches is a boundary that guards nothing.
pub fn reaches(funcs: &[Func], root: &Named, hand_offs: &[Named], target: &Named) -> bool {
    walk(funcs, root, hand_offs)
        .iter()
        .any(|&(i, _)| matches(&funcs[i], target))
}

/// The findings of `roots` over `funcs`, `hand_offs` not entered; a root or hand-off that is no function is an error.
pub fn search(
    funcs: &[Func],
    roots: &[Named],
    hand_offs: &[Named],
) -> Result<Vec<Finding>, String> {
    for n in roots.iter().chain(hand_offs) {
        if !funcs.iter().any(|f| matches(f, n)) {
            return Err(format!(
                "{}: no function `{}{}` ({}): the lint's list is stale",
                n.path,
                n.owner.map(|o| format!("{o}::")).unwrap_or_default(),
                n.name,
                n.why
            ));
        }
    }
    let mut found = Vec::new();
    for root in roots {
        let order = walk(funcs, root, hand_offs);
        for &(i, _) in &order {
            if !creates(&funcs[i]) {
                continue;
            }
            let mut chain = vec![label(&funcs[i])];
            let mut at = i;
            while let Some(p) = order.iter().find(|&&(j, _)| j == at).and_then(|&(_, p)| p) {
                chain.push(label(&funcs[p]));
                at = p;
            }
            chain.reverse();
            found.push(Finding {
                root: label(&funcs[at]),
                chain,
            });
        }
    }
    Ok(found)
}

/// Every finding under `root`.
pub fn check(root: &Path) -> Result<Vec<Finding>, String> {
    let funcs = product_functions(root, &DIRS)?;
    for h in &HAND_OFFS {
        if !GESTURES.iter().any(|g| reaches(&funcs, g, &HAND_OFFS, h)) {
            return Err(format!(
                "{}: no gesture reaches the hand-off `{}`: the lint's list is stale",
                h.path, h.name
            ));
        }
    }
    search(&funcs, &GESTURES, &HAND_OFFS)
}

/// Runs the lint over the workspace whose `Cargo.toml` is `manifest`.
pub fn run(manifest: &Path) -> Result<(), String> {
    let root = manifest
        .parent()
        .ok_or_else(|| format!("{}: no parent directory", manifest.display()))?;
    let found = check(root)?;
    for finding in &found {
        eprintln!("xtask lint gesture-compile: {finding}");
    }
    if found.is_empty() {
        println!(
            "xtask lint gesture-compile: no gesture handler reaches pipeline or shader-module creation"
        );
        Ok(())
    } else {
        Err(format!(
            "{} gesture handler(s) reach pipeline or shader-module creation",
            found.len()
        ))
    }
}

/// The indices of the functions of `funcs` that call, through any chain, one of `targets`, `targets` not included.
pub fn callers_of(funcs: &[Func], targets: &[usize]) -> Vec<usize> {
    let mut callers: Vec<Vec<usize>> = vec![Vec::new(); funcs.len()];
    for (i, f) in funcs.iter().enumerate() {
        for call in calls(&f.body) {
            for target in resolve(funcs, f, &call) {
                if let Some(j) = funcs.iter().position(|g| std::ptr::eq(g, target)) {
                    callers[j].push(i);
                }
            }
        }
    }
    let mut seen = vec![false; funcs.len()];
    let mut queue: std::collections::VecDeque<usize> = targets.iter().copied().collect();
    targets.iter().for_each(|&t| seen[t] = true);
    let mut out = Vec::new();
    while let Some(j) = queue.pop_front() {
        for &i in &callers[j] {
            if !seen[i] {
                seen[i] = true;
                out.push(i);
                queue.push_back(i);
            }
        }
    }
    out
}
