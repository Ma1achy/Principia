//! Your stains: whole stain graphs the person keeps under names, listed in the library's "Your stains" group. New keeps
//! the graph on the canvas; Rename renames the one selected; Export writes it to a file and Import reads one back
//! (`{format, version, name, graph}` as JSON, the graph as the engine saves any stain). Each is also kept as a file in
//! the stains folder beside your shaders' ([`platform_dir`]), so they outlast the session; with no folder (a browser,
//! a test) they are the session's only.
//!
//! Files are read once, when the folder is given, and written as each change is made: they are small, and nothing here
//! runs between frames.

use std::path::{Path, PathBuf};

use engine::contract::render_state::StainGraph;
use serde_json::{json, Value};

/// The file's `format` field.
pub const FORMAT: &str = "principia-stain";
/// The file's `version`.
pub const VERSION: u32 = 1;
/// How many your-stains rows the keyboard reaches.
pub const MAX: usize = 64;
/// What leads the name Save gives a stain, before a number makes it unique.
pub const MINE: &str = "my ";
/// The name of a stain saved from a graph with none.
const UNNAMED: &str = "stain";

/// One stain of yours.
#[derive(Clone, Debug, PartialEq)]
pub struct Yours {
    pub name: String,
    pub graph: StainGraph,
}

/// What the line under the drawer's list asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A new name for the stain selected.
    Rename,
    /// The path of a stain file to read.
    Import,
    /// The path to write the stain selected to.
    Export,
}

/// The line being typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub kind: Kind,
    pub text: String,
}

/// Your stains, and the line being typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stains {
    list: Vec<Yours>,
    /// The file each stain is kept in, by its place; none for one not written.
    files: Vec<Option<PathBuf>>,
    dir: Option<PathBuf>,
    /// The line being typed for Rename, Import or Export.
    pub form: Option<Form>,
    /// What came of the last ask, said under the list; cleared by the next.
    pub said: Option<String>,
}

/// The stains folder on this platform, beside your shaders': none where there is no per-user data directory.
// The plan is unclear here; chose a folder of its own beside your shaders', because a stain is a whole graph, not a
// node, and the shaders' folder is read as nodes.
pub fn platform_dir() -> Option<PathBuf> {
    let shaders = crate::shaders::platform_dir()?;
    Some(shaders.parent()?.join("stains"))
}

/// The file name a stain called `name` is kept under: its letters and digits, lower case, joined by hyphens.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let kept = out.trim_end_matches('-');
    if kept.is_empty() {
        "stain".to_owned()
    } else {
        kept.to_owned()
    }
}

/// `stain` as the text of a file.
pub fn to_text(stain: &Yours) -> Result<String, String> {
    let graph = serde_json::to_value(&stain.graph).map_err(|e| e.to_string())?;
    let file = json!({
        "format": FORMAT,
        "version": VERSION,
        "name": stain.name,
        "graph": graph,
    });
    serde_json::to_string_pretty(&file).map_err(|e| e.to_string())
}

/// The stain a file's `text` holds, or why it is not one.
pub fn from_text(text: &str) -> Result<Yours, String> {
    let mut file: Value =
        serde_json::from_str(text).map_err(|e| format!("not a stain file: {e}"))?;
    let format = file.get("format").and_then(Value::as_str);
    if format != Some(FORMAT) {
        return Err(format!("not a stain file: its format is {format:?}"));
    }
    let version = file.get("version").and_then(Value::as_u64);
    if version != Some(u64::from(VERSION)) {
        return Err(format!(
            "a stain file of version {version:?}, not {VERSION}"
        ));
    }
    let name = file
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if name.is_empty() {
        return Err("the stain has no name".to_owned());
    }
    let graph = file
        .get_mut("graph")
        .map(Value::take)
        .unwrap_or(Value::Null);
    let graph = serde_json::from_value::<StainGraph>(graph)
        .map_err(|e| format!("the stain's graph is not read: {e}"))?;
    Ok(Yours { name, graph })
}

impl Stains {
    /// Your stains in the folder `dir`, as it holds them; one that is not read is said, not listed.
    pub fn at(dir: &Path) -> Self {
        let mut stains = Self {
            dir: Some(dir.to_owned()),
            ..Self::default()
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|d| d.filter_map(|e| Some(e.ok()?.path())).collect())
            .unwrap_or_default();
        files.sort();
        let mut unread = Vec::new();
        for file in files
            .iter()
            .filter(|f| f.extension().is_some_and(|e| e == "json"))
        {
            let read = std::fs::read_to_string(file)
                .map_err(|e| e.to_string())
                .and_then(|text| from_text(&text));
            match read {
                Ok(_) if stains.list.len() >= MAX => {
                    unread.push(format!("{}: past {MAX} stains", file.display()))
                }
                Ok(stain) => {
                    let name = stains.unique(&stain.name, None, false);
                    stains.list.push(Yours { name, ..stain });
                    stains.files.push(Some(file.clone()));
                }
                Err(why) => unread.push(format!("{}: {why}", file.display())),
            }
        }
        stains.said = (!unread.is_empty()).then(|| unread.join(" · "));
        stains
    }

    /// Your stains in the platform's folder; the session's own where there is none.
    pub fn platform() -> Self {
        platform_dir().map_or_else(Self::default, |dir| Self::at(&dir))
    }

    /// The stains, in the order they were made.
    pub fn list(&self) -> &[Yours] {
        &self.list
    }

    /// A name like `wanted` that no stain but `except` holds, by the file it would be kept in.
    fn unique(&self, wanted: &str, except: Option<usize>, on_disk: bool) -> String {
        let taken = |name: &str| {
            let at = slug(name);
            self.list
                .iter()
                .enumerate()
                .any(|(k, s)| Some(k) != except && slug(&s.name) == at)
                || (on_disk && self.foreign(name, except))
        };
        if !taken(wanted) {
            return wanted.to_owned();
        }
        (2..)
            .map(|n| format!("{wanted} {n}"))
            .find(|name| !taken(name))
            .unwrap_or_else(|| wanted.to_owned())
    }

    /// Whether the file `name` would be kept in exists and is not the one stain `except` is kept in: another stain's, or
    /// one that was not read. Writing to it would replace what only that file holds.
    fn foreign(&self, name: &str, except: Option<usize>) -> bool {
        let Some(path) = self.path(name) else {
            return false;
        };
        let own = except.and_then(|k| self.files.get(k)?.as_ref());
        path.exists() && own != Some(&path)
    }

    fn path(&self, name: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("{}.json", slug(name))))
    }

    /// Writes stain `k` to the file its name gives, the folder made by the first write, then removes the file it was
    /// kept in before, if that was another. The old file goes only after the new one is written: a failed write must
    /// leave the stain where it was.
    fn write(&mut self, k: usize) -> Result<(), String> {
        let Some(path) = self.list.get(k).and_then(|s| self.path(&s.name)) else {
            return Ok(());
        };
        // Don't drop this check for `unique`'s: a file written between the two is still another's.
        if self.foreign(&self.list[k].name, Some(k)) {
            return Err(format!("{}: another file is there", path.display()));
        }
        let text = to_text(&self.list[k])?;
        let said = |e: std::io::Error| format!("{}: {e}", path.display());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(said)?;
        }
        std::fs::write(&path, text).map_err(said)?;
        let before = self.files.get_mut(k).and_then(|f| f.replace(path.clone()));
        if let Some(before) = before.filter(|b| *b != path) {
            // A file that is already gone is the same as one removed.
            let _ = std::fs::remove_file(before);
        }
        Ok(())
    }

    /// Keeps `graph`, called `name` on the canvas, as a new stain; its place.
    pub fn save(&mut self, graph: &StainGraph, name: &str) -> usize {
        let name = name.trim().trim_start_matches(MINE);
        let name = if name.is_empty() { UNNAMED } else { name };
        let name = self.unique(&format!("{MINE}{name}"), None, true);
        self.add(Yours {
            name,
            graph: graph.clone(),
        })
    }

    fn add(&mut self, stain: Yours) -> usize {
        self.said = None;
        self.list.push(stain);
        self.files.push(None);
        let k = self.list.len() - 1;
        if let Err(why) = self.write(k) {
            self.said = Some(why);
        }
        k
    }

    /// Renames stain `k` to `name`, trimmed; its file follows.
    pub fn rename(&mut self, k: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a stain needs a name".to_owned());
        }
        let Some(old) = self.list.get(k).map(|s| s.name.clone()) else {
            return Err("no stain selected".to_owned());
        };
        let same = slug(name) == slug(&old);
        if (!same && self.list.iter().any(|s| slug(&s.name) == slug(name)))
            || self.foreign(name, Some(k))
        {
            return Err(format!("`{name}` is taken"));
        }
        self.said = None;
        self.list[k].name = name.to_owned();
        if let Err(why) = self.write(k) {
            self.list[k].name = old;
            return Err(why);
        }
        Ok(())
    }

    /// The text of the file stain `k` exports to.
    pub fn export_text(&self, k: usize) -> Result<String, String> {
        to_text(self.list.get(k).ok_or("no stain selected")?)
    }

    /// Writes stain `k` to `path`.
    pub fn export_to(&mut self, k: usize, path: &Path) -> Result<(), String> {
        let text = self.export_text(k)?;
        if path.exists() {
            return Err(format!("{}: already there", path.display()));
        }
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Adds the stain a file's `text` holds, renamed if its name is taken; its place.
    pub fn import_text(&mut self, text: &str) -> Result<usize, String> {
        let stain = from_text(text)?;
        let name = self.unique(&stain.name, None, true);
        Ok(self.add(Yours { name, ..stain }))
    }

    /// Adds the stain the file at `path` holds.
    pub fn import_from(&mut self, path: &Path) -> Result<usize, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.import_text(&text)
    }
}
