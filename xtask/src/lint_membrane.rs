//! The `membrane` lint: what crosses between the browser build's wasm contexts and the page is on one of two lists,
//! systems_architecture §3's: the three crossings of engine state ([`State`]), and the platform crossings, numbered as its
//! table is ([`PLATFORM`]). A crossing on neither fails, and so does an entry nothing uses, so the lists stay what the code
//! does.
//!
//! **The source** ([`check`]).
//! - Every `#[wasm_bindgen]` item of the product is an [`EXPORTS`] entry, takes and returns plain data, and is no struct
//!   with a field: a struct with one is a live handle into the module, which the page could hold.
//! - Every `postMessage` of the page's scripts is a [`MESSAGES`] entry, by the message's `type`, or by its text where that
//!   is not a literal.
//! - Every type a message is made of ([`ROOTS`]), followed through its fields, is defined where GUI-sized types are
//!   ([`GUI_SIZED`]). So a snapshot that comes to hold a quad's records fails, named by the field.
//!
//! **The built page** ([`check_site`]). Every browser function the module imports is a line of `membrane_imports.txt`, with
//! the platform crossing it belongs to. Libraries bring most of them, so the source does not show them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use syn::visit::Visit;

/// A crossing of engine state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// An edit in, with the input as it stood.
    SetField,
    /// The snapshot out.
    Snapshot,
    /// The figure's canvas, handed over once.
    Canvas,
}

/// The platform crossings, by their rows in systems_architecture §3.
pub const PLATFORM: [&str; 14] = [
    "input",
    "resize",
    "the inspector's messages",
    "GPU commands",
    "downloads",
    "video frames",
    "file drops and picks",
    "the clipboard",
    "the page's URL",
    "audio out",
    "persistent storage",
    "device and page facts",
    "a wake lock",
    "the live profiler query",
];

/// What an export or a message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carries {
    State(State),
    /// A row of [`PLATFORM`], from 1.
    Platform(usize),
    /// Starts or probes something and carries no data of the app's.
    Nothing,
}

use Carries::{Nothing, Platform, State as Crosses};

/// The exports, by name; a method as `Struct::method`.
pub const EXPORTS: [(&str, Carries); 11] = [
    ("engine_frame", Crosses(State::Snapshot)),
    ("engine_input", Platform(1)),
    ("engine_open", Nothing),
    ("engine_posted", Platform(12)),
    ("engine_set_field", Crosses(State::SetField)),
    ("engine_shared_input", Platform(1)),
    ("inspect", Platform(3)),
    ("start_main", Platform(12)),
    ("title", Platform(12)),
    ("WorkerApp", Nothing),
    ("WorkerApp::start", Nothing),
];

/// The exports whose array is the input's cells or the inspector's stop word. No other export takes or returns one.
const CELLS: [&str; 4] = [
    "engine_input",
    "engine_set_field",
    "engine_shared_input",
    "inspect",
];

/// The messages, by script and type.
pub const MESSAGES: [(&str, &str, Carries); 21] = [
    ("engine-worker.js", "failed", Platform(12)),
    ("engine-worker.js", "refused", Platform(12)),
    ("engine-worker.js", "snapshot", Crosses(State::Snapshot)),
    ("input.js", "input", Platform(1)),
    ("inspector-worker.js", "failed", Platform(3)),
    ("inspector-worker.js", "inspected", Platform(3)),
    ("inspector.js", "inspect", Platform(3)),
    ("loader.js", "call", Platform(1)),
    ("loader.js", "start", Crosses(State::Canvas)),
    ("loader.js", "{ role: \"first\", memory }", Nothing),
    ("loader.js", "{ role: \"second\", memory }", Nothing),
    ("membrane.js", "canvas", Crosses(State::Canvas)),
    ("membrane.js", "set_field", Crosses(State::SetField)),
    ("probe-worker.js", "\"written\"", Nothing),
    (
        "probe-worker.js",
        "\"the second worker's write never arrived\"",
        Nothing,
    ),
    (
        "probe-worker.js",
        "read.every((v) => v === VALUE) ? \"ok\" : `read ${read}, not ${VALUE}`",
        Nothing,
    ),
    ("probe-worker.js", "`${e.name}: ${e.message}`", Nothing),
    ("worker.js", "failed", Platform(12)),
    ("worker.js", "report", Platform(12)),
    ("worker.js", "started", Platform(12)),
    ("worker.js", "{ type, value }", Platform(8)),
];

/// The types the messages are made of, by name and file.
pub const ROOTS: [(&str, &str); 4] = [
    ("Call", "crates/engine/src/wasm/membrane.rs"),
    ("Update", "crates/engine/src/wasm/membrane.rs"),
    ("Request", "crates/engine/src/wasm/inspector_entry.rs"),
    ("Answer", "crates/engine/src/wasm/inspector_entry.rs"),
];

/// Where a type a message carries may be defined: the contract, the messages themselves, and the one legend block the
/// render crate owns. The quadtree, the field and the payload are elsewhere.
pub const GUI_SIZED: [&str; 3] = [
    "crates/engine/src/contract/",
    "crates/engine/src/wasm/",
    "crates/render/src/chart_position/legend.rs",
];

/// The crates whose types and exports are read.
const DIRS: [&str; 5] = [
    "crates/engine/src",
    "crates/render/src",
    "crates/kernel/src",
    "crates/ledger/src",
    "crates/gui/src",
];
/// The page's scripts.
const SCRIPTS: &str = "web/skeleton";
/// The vendored service worker: it talks to the browser's cache, not to the app.
const VENDORED: &str = "coi-serviceworker.js";

/// One finding: where, and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub what: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.what)
    }
}

/// An export as the source has it.
struct Export {
    path: String,
    name: String,
    /// The last names of the paths in its signature, or in its fields.
    types: Vec<String>,
    handle: bool,
}

/// A struct or enum as the source has it: its file and each field with the types in it.
struct Def {
    path: String,
    fields: Vec<(String, Vec<Vec<String>>)>,
}

#[derive(Default)]
struct Source {
    exports: Vec<Export>,
    defs: BTreeMap<String, Vec<Def>>,
    /// Each file's `use`s: the name in scope to the path it names.
    uses: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

/// The paths named in a type, each as its segments.
#[derive(Default)]
struct Paths(Vec<Vec<String>>);

impl<'a> Visit<'a> for Paths {
    fn visit_path(&mut self, p: &'a syn::Path) {
        self.0
            .push(p.segments.iter().map(|s| s.ident.to_string()).collect());
        syn::visit::visit_path(self, p);
    }
}

fn paths(visit: impl FnOnce(&mut Paths)) -> Vec<Vec<String>> {
    let mut paths = Paths::default();
    visit(&mut paths);
    paths.0
}

fn last(paths: Vec<Vec<String>>) -> Vec<String> {
    paths.into_iter().filter_map(|mut p| p.pop()).collect()
}

fn is_export(attrs: &[syn::Attribute]) -> bool {
    let named = |a: &syn::Attribute| {
        let last = a.path().segments.last();
        last.is_some_and(|s| s.ident == "wasm_bindgen")
    };
    attrs.iter().any(named)
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && matches!(&a.meta, syn::Meta::List(l) if l.tokens.to_string() == "test")
    })
}

/// Reads one file into a [`Source`].
struct Reader<'s> {
    path: String,
    out: &'s mut Source,
}

impl Reader<'_> {
    fn export(&mut self, name: String, types: Vec<String>, handle: bool) {
        self.out.exports.push(Export {
            path: self.path.clone(),
            name,
            types,
            handle,
        });
    }

    fn def(&mut self, name: &syn::Ident, fields: Vec<(String, Vec<Vec<String>>)>) {
        self.out
            .defs
            .entry(name.to_string())
            .or_default()
            .push(Def {
                path: self.path.clone(),
                fields,
            });
    }

    fn uses(&mut self, tree: &syn::UseTree, at: &mut Vec<String>) {
        let mut add = |name: String, path: Vec<String>| {
            let file = self.out.uses.entry(self.path.clone()).or_default();
            file.insert(name, path);
        };
        match tree {
            syn::UseTree::Path(p) => {
                at.push(p.ident.to_string());
                self.uses(&p.tree, at);
                at.pop();
            }
            syn::UseTree::Name(n) => {
                let mut path = at.clone();
                path.push(n.ident.to_string());
                add(n.ident.to_string(), path);
            }
            syn::UseTree::Rename(r) => {
                let mut path = at.clone();
                path.push(r.ident.to_string());
                add(r.rename.to_string(), path);
            }
            syn::UseTree::Group(g) => g.items.iter().for_each(|t| self.uses(t, at)),
            syn::UseTree::Glob(_) => {}
        }
    }
}

fn fields(of: &syn::Fields, prefix: &str) -> Vec<(String, Vec<Vec<String>>)> {
    of.iter()
        .enumerate()
        .map(|(i, f)| {
            let name = f.ident.as_ref().map_or(i.to_string(), |n| n.to_string());
            (format!("{prefix}{name}"), paths(|p| p.visit_type(&f.ty)))
        })
        .collect()
}

impl<'a> Visit<'a> for Reader<'_> {
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        if !is_test(&m.attrs) {
            syn::visit::visit_item_mod(self, m);
        }
    }

    fn visit_item_use(&mut self, u: &'a syn::ItemUse) {
        self.uses(&u.tree, &mut Vec::new());
    }

    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if is_export(&f.attrs) {
            let types = last(paths(|p| p.visit_signature(&f.sig)));
            self.export(f.sig.ident.to_string(), types, false);
        }
    }

    fn visit_item_struct(&mut self, s: &'a syn::ItemStruct) {
        if is_export(&s.attrs) {
            self.export(s.ident.to_string(), Vec::new(), !s.fields.is_empty());
        }
        self.def(&s.ident, fields(&s.fields, ""));
    }

    fn visit_item_enum(&mut self, e: &'a syn::ItemEnum) {
        if is_export(&e.attrs) {
            self.export(e.ident.to_string(), Vec::new(), false);
        }
        let all = e.variants.iter();
        let all = all.flat_map(|v| fields(&v.fields, &format!("{}.", v.ident)));
        self.def(&e.ident, all.collect());
    }

    fn visit_item_type(&mut self, t: &'a syn::ItemType) {
        let of = paths(|p| p.visit_type(&t.ty));
        self.def(&t.ident, vec![("=".to_owned(), of)]);
    }

    fn visit_item_impl(&mut self, i: &'a syn::ItemImpl) {
        if is_export(&i.attrs) {
            let of = last(paths(|p| p.visit_type(&i.self_ty)));
            let of = of.first().cloned().unwrap_or_default();
            for item in &i.items {
                if let syn::ImplItem::Fn(f) = item {
                    let mut types = last(paths(|p| p.visit_signature(&f.sig)));
                    types.retain(|t| *t != of && t != "Self");
                    self.export(format!("{of}::{}", f.sig.ident), types, false);
                }
            }
        }
    }

    fn visit_item_foreign_mod(&mut self, m: &'a syn::ItemForeignMod) {
        if is_export(&m.attrs) {
            for item in &m.items {
                if let syn::ForeignItem::Fn(f) = item {
                    let types = last(paths(|p| p.visit_signature(&f.sig)));
                    self.export(format!("extern::{}", f.sig.ident), types, false);
                }
            }
        }
    }
}

/// The files under `dir` with the extension `ext`, sorted, without any `tests` directory or `tests.rs`.
fn files(dir: &Path, ext: &str) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
            let test = path.file_stem().is_some_and(|s| s == "tests");
            if test {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x == ext) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn relative(root: &Path, path: &Path) -> String {
    crate::repo_path(path.strip_prefix(root).unwrap_or(path)).to_string()
}

fn source(root: &Path, edit: Edit) -> Result<Source, String> {
    let mut out = Source::default();
    for dir in DIRS {
        for file in files(&root.join(dir), "rs")? {
            let path = relative(root, &file);
            let parsed =
                syn::parse_file(&edit(&path, read(&file)?)).map_err(|e| format!("{path}: {e}"))?;
            Reader {
                path,
                out: &mut out,
            }
            .visit_file(&parsed);
        }
    }
    Ok(out)
}

/// The types an export may take or give: text, numbers, a browser handle that holds nothing of the engine's, and the
/// callbacks and the canvas the page starts the app with.
const PLAIN: [&str; 18] = [
    "String",
    "str",
    "bool",
    "f64",
    "f32",
    "u32",
    "i32",
    "usize",
    "Option",
    "Result",
    "JsValue",
    "Function",
    "HtmlCanvasElement",
    "OffscreenCanvas",
    "Vec",
    "Int32Array",
    "Uint32Array",
    "Float64Array",
];
/// Those of [`PLAIN`] that are arrays.
const ARRAYS: [&str; 4] = ["Vec", "Int32Array", "Uint32Array", "Float64Array"];

fn exports(source: &Source, out: &mut Vec<Finding>) {
    let on = |path: &str, what: String| Finding {
        path: path.to_owned(),
        what,
    };
    for e in &source.exports {
        if e.handle {
            out.push(on(
                &e.path,
                format!(
                    "the exported struct `{}` has fields, so the page would hold a live handle into the module",
                    e.name
                ),
            ));
        }
        if !EXPORTS.iter().any(|(n, _)| *n == e.name) {
            out.push(on(
                &e.path,
                format!("the export `{}` is on neither list of crossings", e.name),
            ));
        }
        for t in &e.types {
            if !PLAIN.contains(&t.as_str()) {
                out.push(on(
                    &e.path,
                    format!(
                        "the export `{}` carries `{t}`, which is not plain data",
                        e.name
                    ),
                ));
            } else if ARRAYS.contains(&t.as_str()) && !CELLS.contains(&e.name.as_str()) {
                out.push(on(
                    &e.path,
                    format!(
                        "the export `{}` carries an array that is not the input's",
                        e.name
                    ),
                ));
            }
        }
    }
    for (name, _) in EXPORTS {
        if !source.exports.iter().any(|e| e.name == name) {
            out.push(on(
                "xtask/src/lint_membrane.rs",
                format!("the export `{name}` is listed and does not exist"),
            ));
        }
    }
}

/// Names a field may use without a definition in the tree.
const STANDARD: [&str; 22] = [
    "Option", "Vec", "String", "Result", "Box", "BTreeMap", "BTreeSet", "HashMap", "Arc", "bool",
    "f64", "f32", "u8", "u16", "u32", "u64", "i32", "i64", "usize", "char", "str", "Self",
];

impl Source {
    /// The definition `path` names in the file `at`: the one in that file, else the one its `use` leads to, else the only
    /// one of that name.
    fn resolve(&self, at: &str, path: &[String]) -> Option<(&String, &Def)> {
        let (first, name) = (path.first()?, path.last()?);
        let used = self.uses.get(at).and_then(|u| u.get(first));
        let full: Vec<String> = match used {
            Some(used) => used.iter().chain(&path[1..]).cloned().collect(),
            None => path.to_vec(),
        };
        let name = full.last().unwrap_or(name);
        let (name, defs) = self.defs.get_key_value(name)?;
        let local = defs.iter().find(|d| d.path == at && used.is_none());
        let score = |d: &&Def| {
            let stem = d.path.trim_end_matches(".rs").replace("/src/", "/");
            let parts: Vec<&str> = stem.split('/').collect();
            full.iter()
                .filter(|s| {
                    parts.contains(&s.as_str()) || (*s == "crate" && same_crate(at, &d.path))
                })
                .count()
        };
        local
            .or_else(|| defs.iter().max_by_key(score))
            .map(|d| (name, d))
    }
}

fn same_crate(a: &str, b: &str) -> bool {
    a.split('/').take(2).eq(b.split('/').take(2))
}

/// Every type the roots reach is GUI-sized by where it is defined.
fn message_types(source: &Source, out: &mut Vec<Finding>) {
    let mut seen = BTreeSet::new();
    let mut queue: VecDeque<(String, String, String)> = VecDeque::new();
    for (name, path) in ROOTS {
        let at = source.defs.get(name);
        if at.is_some_and(|defs| defs.iter().any(|d| d.path == path)) {
            queue.push_back((name.to_owned(), path.to_owned(), name.to_owned()));
        } else {
            out.push(Finding {
                path: path.to_owned(),
                what: format!("the message type `{name}` is listed and does not exist"),
            });
        }
    }
    while let Some((name, path, trail)) = queue.pop_front() {
        if !seen.insert((name.clone(), path.clone())) {
            continue;
        }
        let defs = source.defs.get(&name).into_iter().flatten();
        for (field, types) in defs.filter(|d| d.path == path).flat_map(|d| &d.fields) {
            let trail = format!("{trail}.{field}");
            for t in types {
                let Some(last) = t.last() else { continue };
                if STANDARD.contains(&last.as_str()) {
                    continue;
                }
                match source.resolve(&path, t) {
                    None => out.push(Finding {
                        path: path.clone(),
                        what: format!("the message field `{trail}` is a `{last}`, defined nowhere this lint reads"),
                    }),
                    Some((_, d)) if !GUI_SIZED.iter().any(|g| d.path.starts_with(g)) => {
                        out.push(Finding {
                            path: d.path.clone(),
                            what: format!(
                                "the message field `{trail}` carries `{last}`, defined outside the GUI-sized types: \
                                 engine-sized data never crosses"
                            ),
                        });
                    }
                    Some((name, d)) => {
                        queue.push_back((name.clone(), d.path.clone(), trail.clone()));
                    }
                }
            }
        }
    }
}

/// The first argument of each `postMessage(…)` in `script`, whitespace collapsed.
fn posted(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    let code: String = script
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| format!("{l}\n"))
        .collect();
    for (at, call) in code.match_indices("postMessage(") {
        let mut depth = 0usize;
        let mut quote = None;
        let mut arg = String::new();
        let mut chars = code[at + call.len()..].chars();
        while let Some(c) = chars.next() {
            match quote {
                Some(q) => {
                    if c == q {
                        quote = None;
                    }
                    if c == '\\' {
                        arg.push(c);
                        arg.extend(chars.next());
                        continue;
                    }
                }
                None => match c {
                    '"' | '\'' | '`' => quote = Some(c),
                    '(' | '{' | '[' => depth += 1,
                    ')' | ',' if depth == 0 => break,
                    ')' | '}' | ']' => depth -= 1,
                    _ => {}
                },
            }
            arg.push(c);
        }
        out.push(arg.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    out
}

/// A message's name on the list: its literal `type`, else its text.
fn message_name(arg: &str) -> &str {
    arg.split_once("type: \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or(arg, |(name, _)| name)
}

fn messages(root: &Path, edit: Edit, out: &mut Vec<Finding>) -> Result<(), String> {
    let mut used = BTreeSet::new();
    let dir = root.join(SCRIPTS);
    for file in files(&dir, "js")? {
        let script = relative(&dir, &file);
        if script == VENDORED || script.contains('/') {
            continue;
        }
        let text = edit(&format!("{SCRIPTS}/{script}"), read(&file)?);
        for arg in posted(&text) {
            let name = message_name(&arg);
            match MESSAGES
                .iter()
                .position(|(s, n, _)| *s == script && *n == name)
            {
                Some(i) => {
                    used.insert(i);
                }
                None => out.push(Finding {
                    path: format!("{SCRIPTS}/{script}"),
                    what: format!("the message `{name}` is on neither list of crossings"),
                }),
            }
        }
    }
    for (i, (script, name, _)) in MESSAGES.iter().enumerate() {
        if !used.contains(&i) {
            out.push(Finding {
                path: "xtask/src/lint_membrane.rs".to_owned(),
                what: format!("the message `{name}` of {script} is listed and never posted"),
            });
        }
    }
    Ok(())
}

/// What a file's text is read as, given its path from the root: itself, or a control's broken form.
pub type Edit<'a> = &'a dyn Fn(&str, String) -> String;

/// Every finding in the source under `root`, each file passed through `edit`.
pub fn check(root: &Path, edit: Edit) -> Result<Vec<Finding>, String> {
    let source = source(root, edit)?;
    let mut out = Vec::new();
    exports(&source, &mut out);
    message_types(&source, &mut out);
    messages(root, edit, &mut out)?;
    Ok(out)
}

/// The built page's imports, each with its [`PLATFORM`] row or 0 for what carries nothing: a line `<row> <name>…`.
const IMPORTS: &str = include_str!("membrane_imports.txt");

/// The rows of `text`, by import name, a name ending in `*` a prefix.
pub fn import_rows(text: &str) -> Result<BTreeMap<&str, usize>, String> {
    let mut rows = BTreeMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let mut words = line.split_whitespace();
        let Some(row) = words.next() else { continue };
        let row: usize = row.parse().map_err(|_| format!("{row:?} is no row"))?;
        if row > PLATFORM.len() {
            return Err(format!("{row} is past the platform list"));
        }
        for name in words {
            if rows.insert(name, row).is_some() {
                return Err(format!("the import `{name}` is listed twice"));
            }
        }
    }
    Ok(rows)
}

/// The browser functions the glue `js` gives the module: each `__wbg_<name>_<hash>`, by name.
pub fn imports(js: &str) -> BTreeSet<&str> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    js.match_indices("__wbg_")
        .filter_map(|(at, _)| {
            let word = js[at..].split(|c| !is_word(c)).next()?;
            let (name, hash) = word.strip_prefix("__wbg_")?.rsplit_once('_')?;
            let hashed = hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit());
            hashed.then_some(name)
        })
        .collect()
}

/// Every import of the built page in `site` that no line of `list` names.
pub fn check_imports(js: &str, list: &str) -> Result<Vec<Finding>, String> {
    let rows = import_rows(list)?;
    let found = imports(js);
    if found.is_empty() {
        return Err("the page's glue names no import: its form has changed".to_owned());
    }
    let listed = |name: &str| {
        rows.keys().any(|k| match k.strip_suffix('*') {
            Some(prefix) => name.starts_with(prefix),
            None => *k == name,
        })
    };
    Ok(found
        .into_iter()
        .filter(|name| !listed(name))
        .map(|name| Finding {
            path: "gui.js".to_owned(),
            what: format!(
                "the module imports the browser's `{name}`, which is on no platform crossing \
                 (xtask/src/membrane_imports.txt)"
            ),
        })
        .collect())
}

/// [`check_imports`] on the page built in `site`.
pub fn check_site(site: &Path) -> Result<Vec<Finding>, String> {
    check_imports(&read(&site.join("gui.js"))?, IMPORTS)
}

/// The command: the source, and the built page in `site` where one is given.
pub fn run(manifest: &Path, site: Option<&Path>) -> Result<(), String> {
    let root = manifest.parent().ok_or("the manifest has no directory")?;
    let mut found = check(root, &|_, text| text)?;
    if let Some(site) = site {
        found.extend(check_site(site)?);
    }
    if found.is_empty() {
        println!("lint membrane: every crossing is on its list");
        return Ok(());
    }
    let lines: Vec<String> = found.iter().map(Finding::to_string).collect();
    Err(format!("lint membrane:\n{}", lines.join("\n")))
}
