//! Stain mode, the plain node-graph editor (render_gui_spec Part II §1, §7, §8; GUI_DESIGN_NOTES § "02 Stain";
//! 02_stain.png; R-390, ORDER item 6): the library drawer, collapsible, left (`library`); the graph canvas centre,
//! with its `Graph · Pipeline WGSL` toggle (`canvas`) and its strip of tools (`tools`); the preview and the node
//! inspector right (`preview`); and the status line in the app's footer (`status`). The graph is
//! the snapshot's stain graph (gui_state_contract §2, §5), and every edit of it is one `SetField` of the whole graph,
//! undoable: the inspector's. Every edit goes through the preset loaded ([`settle`]): a locked one forks on its first
//! (render_gui_spec §11). Where a node is, the comments and what is collapsed are the graph's layout, so they save and
//! undo with it; the canvas's view and selection, the drawer's state, the toggle and the code being typed are the
//! editor's own. Your shaders' folder is the app's (`crate::shaders`); what is shown of it is in [`yours`].
//!
//! **Keys** (render_gui_spec §G3): in Stain mode the big scopes
//! in Tab order are the top bar, the library drawer, the graph canvas, the preview and node inspector, the status
//! line, and the footer last. Enter goes into one, landing on its first element in navigation mode,
//! and the arrows move between its elements: the drawer's collapse, filter, groups and rows; the canvas's toggle, its
//! nodes, in their order on the canvas, and the tools; the inspector's fields for the selected node; and the status
//! line's problems, auto-recompile and Recompile. Enter on a button, a row or a node acts as its click (a node's selects it, opening its inspector), on
//! the filter starts typing; on the inspector's controls it acts as [`controls`] says.
//!
//! Everything shown of a node is its description's (`engine::contract::stain::describe`), read from its source: its
//! title, its glyph, its "maps … → …" line, its controls, and the library's rows and headings. Nothing here asks where a
//! node's source comes from. What the engine says cannot change the picture now is dimmed ([`standing`]).

pub mod canvas;
pub mod catalogue;
pub mod code_view;
pub mod controls;
pub mod key;
pub mod library;
pub mod morph;
pub mod needs;
pub mod palette;
pub mod picture;
pub mod popup;
pub mod preview;
pub mod search;
pub mod standing;
pub mod status;
pub mod tools;
pub mod your_stains;
pub mod yours;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, Mutex};

use eframe::egui::{pos2, Rect, Ui, UiBuilder};
use engine::contract::canvas::Canvas;
use engine::contract::render_state::{Node, NodeId, NodeKind, StainGraph};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::assembled::node_source;
use engine::contract::stain::custom::Status;
use engine::contract::stain::describe::{
    self, describe_node, from_source, Description, Shown, Standing,
};
use engine::contract::stain::edit::{self, StainEdit};
use engine::contract::stain::layout::CommentId;
use engine::contract::stain::preset::Loaded;

use crate::keyboard::scopes::{Adjust, Scope, ScopeId, ScopeTree};
use crate::layout::{Layout, ARTBOARD};
use crate::windows::Keys;

pub use catalogue::Choice;

/// The Stain editor's content the engine side serves (`crate::side::EngineSide::stain_content`).
#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    /// The library's groups, in order.
    pub library: Arc<[Group]>,
    /// How many modes the catalogue holds.
    pub modes: u32,
    /// The library row of the stain loaded, by its place in the library.
    pub loaded: Option<usize>,
    /// The graph's own code, without the library it calls.
    pub code: String,
    /// The whole pipeline's code (Pipeline WGSL).
    pub pipeline: String,
    /// Each node's description.
    pub described: BTreeMap<NodeId, Description>,
    /// What the engine says each node's controls can do now, of the nodes it has been asked of and has answered for.
    pub standing: BTreeMap<NodeId, Arc<[Standing]>>,
    /// Each node's code, its own source: never the compile cache's, which a label edit does not reach.
    pub node_code: BTreeMap<NodeId, String>,
    /// The status beside each node whose code did not compile: it is drawn at its last valid code.
    pub status: BTreeMap<NodeId, Status>,
    /// The compile status line.
    pub compiled: String,
    /// Whether the graph is still compiling: the code, and the picture drawn, are the last valid ones.
    pub compiling: bool,
    /// Whether the graph was edited since it was last asked to compile.
    pub stale: bool,
    /// The problems, one line each: a node's opens "node N" ([`status::node_named`]).
    pub problems: Vec<String>,
    /// The notes, one line each.
    pub notes: Vec<String>,
    /// The shaders the inspector offers, every kind's.
    pub choices: Arc<[Choice]>,
    /// The whole graph each library row loads, by its place in the library.
    pub graphs: Arc<[StainGraph]>,
    /// Your shaders' folder and what the nodes hold of it.
    pub yours: yours::Shelf,
    /// What each node reads from the run, of the nodes the engine has read the source of.
    pub reads: BTreeMap<NodeId, needs::Reads>,
    /// What the run provides; none where the engine side has no records.
    pub run: Option<needs::Run>,
    /// The measured range the window wrote into each node that takes one.
    pub ranges: BTreeMap<NodeId, [f64; 2]>,
}

/// One group of the library.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Its heading.
    pub title: &'static str,
    /// Its rows.
    pub rows: Vec<Row>,
}

/// One row of the library: a whole stain.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Its place in the whole library.
    pub place: usize,
    /// Its name.
    pub name: &'static str,
    /// What the filter finds it by.
    pub index: search::Index,
    /// Its colour strip.
    pub key: Option<picture::Picture>,
    /// Where it comes from, as its tooltip says.
    pub from: String,
    /// Whether its graph loads locked: the first edit forks a custom copy.
    pub locked: bool,
    /// What it measures, in words, where it is a quantitative preset.
    pub measure: Option<String>,
}

/// What the canvas shows: the toggle's two views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The graph.
    #[default]
    Graph,
    /// The whole pipeline's WGSL.
    Pipeline,
}

/// The big scopes, in Tab order after the top bar.
pub const LIBRARY: ScopeId = "stain_library";
/// See [`LIBRARY`].
pub const CANVAS: ScopeId = "stain_canvas";
/// See [`LIBRARY`].
pub const INSPECTOR: ScopeId = "stain_inspector";
/// See [`LIBRARY`].
pub const STATUS: ScopeId = "stain_status";

/// The toggle's buttons, each with its view and its label.
pub const VIEWS: [(ScopeId, View, &str); 2] = [
    ("stain_view_graph", View::Graph, "Graph"),
    ("stain_view_pipeline", View::Pipeline, "Pipeline WGSL"),
];

/// The drawer's collapse.
pub const COLLAPSE: ScopeId = "stain_lib_collapse";
/// The drawer's filter.
pub const FILTER: ScopeId = "stain_lib_filter";
/// The drawer's buttons; Rename and Export act on the stain of yours selected, and are disabled with none.
pub const BUTTONS: [(ScopeId, &str); 5] = [
    ("stain_lib_new", "New"),
    ("stain_lib_rename", "Rename"),
    ("stain_lib_save", "Save"),
    ("stain_lib_import", "Import"),
    ("stain_lib_export", "Export"),
];
/// The "Your stains" heading.
pub const YOURS_HEADING: ScopeId = "stain_lib_yours";
/// The line typed for Rename, Import or Export, and its two buttons.
pub const FORM: ScopeId = "stain_lib_form";
/// See [`FORM`].
pub const FORM_OK: ScopeId = "stain_lib_form_ok";
/// See [`FORM`].
pub const FORM_CANCEL: ScopeId = "stain_lib_form_cancel";
/// The inspector's "Edit WGSL…": the dialog the node's code is typed in.
pub const EDIT_WGSL: ScopeId = "stain_insp_edit_wgsl";
/// The inspector's Duplicate: a copy of the node whose code is its own source, written out, to edit.
pub const DUPLICATE: ScopeId = "stain_insp_duplicate";
/// The inspector's Revert: an edit's, back to the source it was made from.
pub const REVERT: ScopeId = "stain_insp_revert";
/// A comment's title, being typed.
pub const COMMENT_NAME: ScopeId = "stain_comment_name";
/// The inspector's buttons for several nodes and comments selected.
pub const SEVERAL: [(ScopeId, &str); 3] = [
    ("stain_several_comment", "Comment"),
    ("stain_several_duplicate", "Duplicate"),
    ("stain_several_delete", "Delete"),
];
/// The status line's problems: the console opened.
pub const PROBLEMS: ScopeId = "stain_problems";
/// The status line's auto-recompile.
pub const AUTO_RECOMPILE: ScopeId = "stain_auto_recompile";
/// The status line's Recompile.
pub const RECOMPILE: ScopeId = "stain_recompile";

/// `count` scopes, `<stem>0`, `<stem>1`, …
fn ids(stem: &str, count: usize) -> Vec<ScopeId> {
    (0..count).map(|k| intern(&format!("{stem}{k}"))).collect()
}

/// The nodes' scopes, by node id: a node past them is drawn but not reached by the keyboard.
pub static NODE_IDS: LazyLock<Vec<ScopeId>> = LazyLock::new(|| ids("stain_node_", 1024));
/// The comments' scopes, by comment id.
pub static COMMENT_IDS: LazyLock<Vec<ScopeId>> = LazyLock::new(|| ids("stain_comment_", 256));
/// The library's rows' scopes, by their place in the library: more than the registry holds, so every row is reached.
pub static ROW_IDS: LazyLock<Vec<ScopeId>> = LazyLock::new(|| ids("stain_lib_row_", 512));
/// The library's groups' headings' scopes.
pub static GROUP_IDS: LazyLock<Vec<ScopeId>> = LazyLock::new(|| ids("stain_lib_group_", 320));
/// Your stains' rows' scopes.
pub static YOURS_IDS: LazyLock<Vec<ScopeId>> =
    LazyLock::new(|| ids("stain_lib_yours_", your_stains::MAX));
/// The inspector's dropdown of the shaders the node can be given.
pub const SHADER: ScopeId = "stain_insp_shader";
/// `s` as a `'static` label: a scope's label is `'static`, and the labels the graph gives (a node's title, a param's
/// name) are few, each kept once for the session.
pub fn intern(s: &str) -> &'static str {
    static SEEN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(kept) = seen.get(s) {
        return kept;
    }
    let kept: &'static str = Box::leak(s.to_owned().into_boxed_str());
    seen.insert(kept);
    kept
}

/// The drawer's right edge and the canvas's, in the artboard's pixels.
const LIBRARY_RIGHT: f32 = 411.0;
const CANVAS_RIGHT: f32 = 1643.0;
/// The collapsed drawer's width, in points (a look choice, R-390).
pub const COLLAPSED_W: f32 = 28.0;

/// The Stain page's regions, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Regions {
    /// The library drawer.
    pub library: Rect,
    /// The strip of tools.
    pub tools: Rect,
    /// The graph canvas.
    pub canvas: Rect,
    /// The preview and the node inspector.
    pub right: Rect,
}

impl Regions {
    /// The regions of `layout`'s page, in the artboard's proportions of the window, each edge on a whole pixel; the
    /// drawer `collapsed` to its strip, the canvas taking its width.
    pub fn new(layout: &Layout, pixels_per_point: f32, collapsed: bool) -> Self {
        let (x0, x1) = (layout.top_bar.min.x, layout.top_bar.max.x);
        let whole = |v: f32| (v * pixels_per_point).round() / pixels_per_point;
        let x = |edge: f32| x0 + whole(edge / ARTBOARD[0] * (x1 - x0));
        let (top, bottom) = (layout.page.min.y, layout.page.max.y);
        let left = if collapsed {
            x0 + whole(COLLAPSED_W)
        } else {
            x(LIBRARY_RIGHT)
        };
        let (right, tools) = (x(CANVAS_RIGHT), left + whole(tools::WIDTH));
        let rect = |a: f32, b: f32, c: f32, d: f32| Rect::from_min_max(pos2(a, b), pos2(c, d));
        Self {
            library: rect(x0, top, left, bottom),
            tools: rect(left, top, tools, bottom),
            canvas: rect(tools, top, right, bottom),
            right: rect(right, top, x1, bottom),
        }
    }
}

/// A dropdown, open: the box it opened from, of a node.
#[derive(Clone, Debug, PartialEq)]
pub struct Drop {
    pub node: NodeId,
    pub scope: ScopeId,
    /// Its popup, once its box is drawn, which says where.
    pub popup: Option<popup::Popup>,
}

/// The editor's own state: the GUI's, never the engine's, never undoable.
#[derive(Clone, Debug)]
pub struct Scratch {
    /// The canvas: its view, the nodes' places, the selection.
    pub canvas: canvas::Canvas,
    /// What the canvas shows.
    pub view: View,
    /// The drawer.
    pub library: library::State,
    /// The node whose WGSL the dialog edits, while it is open.
    pub editing: Option<NodeId>,
    /// Whether an edit recompiles at once (the status line's checkbox).
    pub auto_recompile: bool,
    /// The preview's rect as last drawn.
    pub preview: Option<Rect>,
    /// The inspector's sections closed, by their titles.
    pub folded: BTreeSet<String>,
    /// The colours of the inspector the mouse opened, each its node and its scope.
    pub open: BTreeSet<(NodeId, ScopeId)>,
    /// Your shaders': the code being typed, the save being named and what came of the last ask.
    pub yours: yours::Scratch,
    /// Your stains, and the line typed for them.
    pub stains: your_stains::Stains,
    /// The dropdown open.
    pub drop: Option<Drop>,
    /// The preset the graph is, as last loaded or edited; `None` until the first edit or undo asks.
    pub preset: Option<Loaded>,
    /// Edits sent as they are, past the preset: the fault the preset tests must catch.
    #[cfg(test)]
    pub(crate) unguarded: bool,
    /// The uniforms no edit is taken of.
    #[cfg(test)]
    pub(crate) locked: BTreeSet<String>,
}

impl Default for Scratch {
    fn default() -> Self {
        Self {
            canvas: canvas::Canvas::default(),
            view: View::Graph,
            library: library::State::default(),
            editing: None,
            auto_recompile: true,
            preview: None,
            folded: BTreeSet::new(),
            open: BTreeSet::new(),
            yours: yours::Scratch::default(),
            stains: your_stains::Stains::default(),
            drop: None,
            preset: None,
            #[cfg(test)]
            unguarded: false,
            #[cfg(test)]
            locked: BTreeSet::new(),
        }
    }
}

impl Scratch {
    /// The one selected node, when it is all that is.
    pub fn selected(&self) -> Option<NodeId> {
        if !self.canvas.framed.is_empty() {
            return None;
        }
        let mut it = self.canvas.selection.iter();
        match (it.next(), it.next()) {
            (Some(id), None) => Some(*id),
            _ => None,
        }
    }

    /// The `SetField` by which node `node`'s `uniform` is `value`, as every control edits it.
    fn set_param(
        &self,
        g: &StainGraph,
        node: NodeId,
        uniform: &str,
        value: Vec<f64>,
    ) -> Option<SetField> {
        #[cfg(test)]
        if self.locked.contains(uniform) {
            return None;
        }
        edited(g, |next| {
            next.set_param(node, uniform, value)?;
            edit::follow(g, next, node)
        })
    }
}

/// Joins Stain mode's big scopes after the top bar: the drawer, the canvas, the inspector and the status line, with
/// the status line's three controls; the rest join as they are drawn ([`join`]).
pub fn register(tree: &mut ScopeTree) {
    tree.register(None, Scope::group(LIBRARY, "Library drawer"));
    tree.register(None, Scope::group(CANVAS, "Graph canvas"));
    tree.register(None, Scope::group(INSPECTOR, "Preview & node inspector"));
    tree.register(None, Scope::group(STATUS, "Status line"));
    for (id, name) in [
        (PROBLEMS, "problems"),
        (AUTO_RECOMPILE, "auto-recompile"),
        (RECOMPILE, "Recompile"),
    ] {
        tree.register(Some(STATUS), Scope::control(id, name));
    }
    for (_, name, key) in tools::TOOLS {
        tree.register_shortcut(key, name);
    }
    for (keys, does) in [
        ("Shift + click or drag", "Add to the selection"),
        ("Ctrl / Cmd + A", "Select all"),
        ("Ctrl / Cmd + C", "Copy the selection"),
        ("Ctrl / Cmd + V", "Paste at the pointer"),
        ("Ctrl / Cmd + D", "Duplicate the selection"),
        ("Delete / Backspace", "Delete the selection"),
        ("Double-click a wire", "Add a reroute"),
    ] {
        tree.register_shortcut(keys, does);
    }
    tree.register_shortcut("Space, held", "Drag to pan");
}

/// The nodes of `g` in their order on the canvas: by column, then down it.
pub fn node_order(g: &StainGraph, canvas: &canvas::Canvas) -> Vec<NodeId> {
    let mut ids: Vec<(NodeId, eframe::egui::Pos2)> = g
        .nodes()
        .filter_map(|n| canvas.positions.get(&n.id).map(|p| (n.id, *p)))
        .collect();
    ids.sort_by(|a, b| {
        (a.1.x, a.1.y, a.0)
            .partial_cmp(&(b.1.x, b.1.y, b.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    ids.into_iter().map(|(id, _)| id).collect()
}

/// Every node of `g` described, and its problems: why one could not be, and each wire that does not fit.
pub fn described(g: &StainGraph) -> (BTreeMap<NodeId, Description>, Vec<String>) {
    let mut problems = Vec::new();
    let nodes = g
        .nodes()
        .map(|n| {
            let d = describe_node(n).unwrap_or_else(|why| {
                problems.push(format!("node {}: {why}", n.id.0));
                plain(n.kind)
            });
            (n.id, d)
        })
        .collect();
    problems.extend(status::misfits(g));
    (nodes, problems)
}

/// Each node's own source, as written.
pub fn node_code(g: &StainGraph) -> BTreeMap<NodeId, String> {
    g.nodes()
        .map(|n| {
            let text = match node_source(n.kind, &n.occupant) {
                Ok(Some(text)) => text,
                Ok(None) => "// None: the identity\n".to_owned(),
                Err(why) => format!("// {why}\n"),
            };
            (n.id, text)
        })
        .collect()
}

/// The description of a node of `kind` with nothing in it.
fn plain(kind: NodeKind) -> Description {
    from_source(kind, None, &BTreeMap::new()).unwrap_or_else(|why| Description {
        name: why.to_string(),
        group: String::new(),
        about: String::new(),
        maps: String::new(),
        glyph: Shown::None,
        picture: None,
        controls: Vec::new(),
        ports: Vec::new(),
        out: Default::default(),
    })
}

/// Node `n`'s description in `content`; of nothing where it holds none.
pub fn description<'a>(content: Option<&'a Content>, n: &Node) -> Cow<'a, Description> {
    match content.and_then(|c| c.described.get(&n.id)) {
        Some(d) => Cow::Borrowed(d),
        None => Cow::Owned(plain(n.kind)),
    }
}

/// The inspector's choices for node `n`: the shaders of its kind.
pub fn choices<'a>(n: &Node, content: &'a Content) -> Vec<&'a Choice> {
    content
        .choices
        .iter()
        .filter(|c| c.slot == n.kind)
        .collect()
}

/// Whether node `n` is `choice`: its source is, the fields its `field` parameters start on aside, since a node of one
/// shader with another field picked is still that shader.
pub fn chosen(n: &Node, choice: &Choice, content: &Content) -> bool {
    let Some(code) = content.node_code.get(&n.id) else {
        return false;
    };
    *code == choice.source || fields_aside(code) == fields_aside(&choice.source)
}

/// `text` with the default of each `field` parameter it declares left out: `// @uniform f: field = state any` reads
/// `// @uniform f: field any`.
fn fields_aside(text: &str) -> String {
    let line = |l: &str| match field_uniform(l) {
        Some((name, _, any)) => {
            format!("// @uniform {name}: field{}", if any { " any" } else { "" })
        }
        None => l.to_owned(),
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// The `field` parameter line `l` declares, `// @uniform <name>: field = <default>[ any]`: its name, its default and
/// whether it takes a field of either kind.
pub(crate) fn field_uniform(l: &str) -> Option<(&str, &str, bool)> {
    let (name, rest) = l
        .trim_start()
        .strip_prefix("// @uniform ")?
        .split_once(':')?;
    let default = rest
        .trim_start()
        .strip_prefix("field")?
        .trim_start()
        .strip_prefix('=')?
        .trim();
    match default.strip_suffix(" any") {
        Some(default) => Some((name.trim(), default.trim(), true)),
        None => Some((name.trim(), default, false)),
    }
}

/// Whether node `n` can be duplicated: it holds code, and is not one of the graph's fixed singletons.
pub fn duplicable(n: &Node, content: &Content) -> bool {
    let code = content.yours.held(n.id).is_some_and(|h| h.code.is_some());
    code && !matches!(n.kind, NodeKind::Combiner | NodeKind::Out)
}

/// The sections of the selected node's controls.
fn selected_sections(s: &Scratch, content: Option<&Content>) -> Vec<controls::Section> {
    s.selected()
        .and_then(|id| content?.described.get(&id))
        .map(controls::sections)
        .unwrap_or_default()
}

/// The scopes below each of the page's big ones, for the graph, the content and the editor's state, each with its
/// parent.
fn wanted(g: &StainGraph, s: &Scratch, content: Option<&Content>) -> Vec<(ScopeId, Scope)> {
    let mut out = vec![(
        LIBRARY,
        Scope::control(
            COLLAPSE,
            if s.library.collapsed {
                "expand"
            } else {
                "collapse"
            },
        ),
    )];
    if !s.library.collapsed {
        out.push((LIBRARY, Scope::text(FILTER, "filter")));
        if let Some(c) = content {
            for item in library::visible(c, &s.library) {
                let scope = match item {
                    library::Item::Group(g, title) => Scope::control(GROUP_IDS[g], title),
                    library::Item::Row(k, row) => Scope::control(ROW_IDS[k], row),
                };
                out.push((LIBRARY, scope));
            }
        }
        out.extend(
            library::yours_scopes(s)
                .into_iter()
                .map(|scope| (LIBRARY, scope)),
        );
        let chosen = library::selected_stain(s).is_some();
        out.extend(BUTTONS.map(|(id, label)| {
            let on = chosen || !matches!(id, "stain_lib_rename" | "stain_lib_export");
            let scope = if on {
                Scope::control(id, label)
            } else {
                Scope::disabled(id, label)
            };
            (LIBRARY, scope)
        }));
        if content.is_some() {
            out.push((LIBRARY, Scope::control(yours::SHELF, "Your shaders")));
        }
    }
    // While the dialog is open it is all the canvas has.
    let editing = s.editing.filter(|id| g.node(*id).is_some());
    if let (Some(node), Some(c)) = (editing, content) {
        let scopes = yours::code_scopes(c, s, node);
        out.extend(scopes.into_iter().map(|scope| (CANVAS, scope)));
    } else {
        out.extend(VIEWS.map(|(id, _, label)| (CANVAS, Scope::control(id, label))));
    }
    if s.view == View::Graph && editing.is_none() {
        for id in node_order(g, &s.canvas) {
            let (Some(scope), Some(n)) = (canvas::node_scope(id), g.node(id)) else {
                continue;
            };
            let title = canvas::title(n.kind, &description(content, n));
            out.push((CANVAS, Scope::control(scope, intern(&title))));
        }
        for c in &g.layout().comments {
            if let Some(scope) = canvas::comment_scope(c.id) {
                out.push((CANVAS, Scope::control(scope, intern(&c.title))));
            }
        }
        if s.canvas.renaming.is_some() {
            // Lines, so Enter reaches the field and only Esc is the layer's: that is how the two are told apart.
            out.push((CANVAS, Scope::lines(COMMENT_NAME, "comment title")));
        }
    }
    if editing.is_none() {
        out.extend(tools::TOOLS.map(|(id, name, _)| (CANVAS, Scope::control(id, name))));
    }
    if let (true, Some(c)) = (s.canvas.selected() == 0, content) {
        let scopes = yours::panel_scopes(&c.yours);
        out.extend(scopes.into_iter().map(|scope| (INSPECTOR, scope)));
    }
    if s.canvas.selected() > 1 {
        out.extend(SEVERAL.map(|(id, label)| (INSPECTOR, Scope::control(id, label))));
    }
    if let (Some(n), Some(c)) = (s.selected().and_then(|id| g.node(id)), content) {
        let offered = yours::offer_scopes(&c.yours, n.id);
        out.extend(offered.into_iter().map(|scope| (INSPECTOR, scope)));
        if !choices(n, c).is_empty() {
            out.push((INSPECTOR, Scope::control(SHADER, "Shader")));
        }
        for section in selected_sections(s, content) {
            out.push((INSPECTOR, section.scope));
            if !s.folded.contains(&section.title) {
                for (_, part) in &section.controls {
                    parts(INSPECTOR, part, &mut out);
                }
            }
        }
        if n.kind != NodeKind::Out && !palette::holds_none(n) {
            out.push((INSPECTOR, Scope::control(EDIT_WGSL, "Edit WGSL…")));
            let duplicate = match duplicable(n, c) {
                true => Scope::control(DUPLICATE, "Duplicate"),
                false => Scope::disabled(DUPLICATE, "Duplicate"),
            };
            out.push((INSPECTOR, duplicate));
            let shader = yours::shader_scopes(&c.yours, &s.yours, n.id);
            out.extend(shader.into_iter().map(|scope| (INSPECTOR, scope)));
        }
    }
    out
}

/// `part` under `parent`, then its own parts.
fn parts(parent: ScopeId, part: &controls::Part, out: &mut Vec<(ScopeId, Scope)>) {
    out.push((parent, part.scope));
    for p in &part.parts {
        parts(part.scope.id, p, out);
    }
}

/// The scopes `tree` has below `parent`, in the order [`wanted`] lists them.
fn below(tree: &ScopeTree, parent: ScopeId, out: &mut Vec<(ScopeId, Scope)>) {
    for id in tree.children(Some(parent)) {
        out.extend(tree.get(id).map(|scope| (parent, *scope)));
        below(tree, id, out);
    }
}

/// Joins the drawer's, the canvas's and the inspector's elements to `tree` as they stand, again whenever they change.
pub fn join(tree: &mut ScopeTree, g: &StainGraph, s: &Scratch, content: Option<&Content>) {
    let mut now = Vec::new();
    for big in [LIBRARY, CANVAS, INSPECTOR] {
        below(tree, big, &mut now);
    }
    let scopes = wanted(g, s, content);
    if now == scopes {
        return;
    }
    for big in [LIBRARY, CANVAS, INSPECTOR] {
        tree.remove_children(big);
    }
    for (parent, scope) in scopes {
        tree.register(Some(parent), scope);
    }
}

/// What the editor's controls ask of the app.
#[derive(Debug, Default, PartialEq)]
pub struct Out {
    /// The graph's edits, each a `SetField`.
    pub edits: Vec<SetField>,
    /// The canvas's edits, each whole when it is made: a step of the history by itself, even under a held button.
    pub steps: Vec<SetField>,
    /// Recompile.
    pub recompile: bool,
    /// What your shaders' controls ask, which needs the folder.
    pub asks: Vec<yours::Ask>,
    /// Whether an edit replaces the graph by another stain.
    pub loads: bool,
    /// The library row selected to replace the graph: a load, not an edit, so it never forks ([`settle`]).
    pub select: Option<Loaded>,
}

/// The `SetField` of the graph `g` after `edit`, or nothing when the graph refuses it.
pub(crate) fn edited(
    g: &StainGraph,
    edit: impl FnOnce(&mut StainGraph) -> Result<(), engine::contract::render_state::GraphError>,
) -> Option<SetField> {
    let mut next = g.clone();
    edit(&mut next).ok()?;
    (next != *g).then_some(SetField {
        edit: Edit::Render(RenderField::StainGraph(next)),
        no_history: false,
    })
}

/// Control `id`, clicked or Enter on it: each acts on its own (the one path for both).
pub fn activate(
    id: &str,
    s: &mut Scratch,
    g: &StainGraph,
    content: Option<&Content>,
    out: &mut Out,
) {
    if yours::activate(id, s, g, content, out) {
    } else if let Some((_, view, _)) = VIEWS.iter().find(|(v, ..)| *v == id) {
        s.view = *view;
    } else if let Some(node) = NODE_IDS.iter().position(|n| *n == id) {
        s.canvas.select(NodeId(node as u32));
    } else if let Some(k) = COMMENT_IDS.iter().position(|c| *c == id) {
        s.canvas.select_comment(CommentId(k as u32));
    } else if let Some(k) = SEVERAL.iter().position(|(b, _)| *b == id) {
        match k {
            0 => _ = tools::activate(tools::COMMENT, &mut s.canvas),
            1 => s.canvas.duplicate(),
            _ => s.canvas.delete(),
        }
    } else if id == COLLAPSE {
        s.library.collapsed = !s.library.collapsed;
    } else if let Some(group) = GROUP_IDS.iter().position(|g| *g == id) {
        if !s.library.closed.remove(&group) {
            s.library.closed.insert(group);
        }
    } else if let Some(k) = ROW_IDS.iter().position(|r| *r == id) {
        if let Some(load) = content.and_then(|c| preset_at(&c.library, &c.graphs, k)) {
            s.library.yours_selected = None;
            library::load(load, s, g, out);
        }
    } else if library::activate(id, s, g, out) {
    } else if id == EDIT_WGSL {
        s.editing = s.selected();
    } else if id == DUPLICATE {
        let Some(node) = s.selected() else {
            return;
        };
        let mut copy = None;
        let beside = canvas::places(g).get(&node).map(|p| {
            let at = [p.x + canvas::BESIDE, p.y + canvas::BESIDE];
            at.map(f64::from)
        });
        let edit = edited(g, |g| {
            let id = g.duplicate_as_custom(node)?;
            copy = Some(id);
            *g = canvas::laid(g, |l| l.places.extend(beside.map(|at| (id, at))))
                .map_err(engine::contract::render_state::GraphError)?;
            Ok(())
        });
        if let (Some(edit), Some(copy)) = (edit, copy) {
            out.edits.push(edit);
            s.canvas.select(copy);
        }
    } else if tools::activate(id, &mut s.canvas) {
        s.view = View::Graph;
    } else if id == AUTO_RECOMPILE {
        s.auto_recompile = !s.auto_recompile;
    } else if id == RECOMPILE {
        out.recompile = true;
    } else if let (SHADER, Some(node)) = (id, s.selected()) {
        s.drop = Some(Drop {
            node,
            scope: SHADER,
            popup: None,
        });
    } else if let Some(node) = s.selected() {
        let sections = selected_sections(s, content);
        if let Some(section) = sections.iter().find(|t| t.scope.id == id) {
            if !s.folded.remove(&section.title) {
                s.folded.insert(section.title.clone());
            }
        } else if let Some(part) = controls::find(&sections, id) {
            match &part.act {
                controls::Act::Set(uniform, value) => {
                    out.edits
                        .extend(s.set_param(g, node, uniform, value.clone()))
                }
                controls::Act::Open => {
                    let key = (node, part.scope.id);
                    if !s.open.remove(&key) {
                        s.open.insert(key);
                    }
                }
                controls::Act::Drop => {
                    s.drop = Some(Drop {
                        node,
                        scope: part.scope.id,
                        popup: None,
                    })
                }
                controls::Act::Step(_) => {}
            }
        }
    }
}

/// Draws the open dropdown's popup, if its box was drawn: a pick sets what the box holds, as one edit.
fn dropped(ui: &Ui, g: &StainGraph, content: Option<&Content>, s: &mut Scratch, out: &mut Out) {
    let Some(mut open) = s.drop.take() else {
        return;
    };
    let (Some(popup), Some(c), Some(n)) = (open.popup.as_mut(), content, g.node(open.node)) else {
        return;
    };
    let done = if open.scope == SHADER {
        let arriving = g.arriving(n.id, 0).ok().flatten();
        let shaders = choices(n, c);
        let items: Vec<popup::Item> = shaders
            .iter()
            .map(|x| {
                palette::item(x, &x.described.group)
                    .current(chosen(n, x, c))
                    .disabled(!palette::fits(x, arriving))
            })
            .collect();
        let done = popup::show(ui, "stain_drop", "", true, &items, popup);
        if let Some(popup::Done::Pick(k)) = done {
            if !items[k].current {
                let occupant = shaders[k].occupant.clone();
                out.edits
                    .extend(edited(g, |g| g.set_occupant(n.id, occupant)));
            }
        }
        done
    } else {
        let d = description(content, n);
        let sections = controls::sections(&d);
        let of = sections.iter().flat_map(|t| &t.controls);
        let Some((k, _)) = of.into_iter().find(|(_, p)| p.scope.id == open.scope) else {
            return;
        };
        let control = &d.controls[*k];
        let (items, values): (Vec<_>, Vec<_>) = controls::options(control).into_iter().unzip();
        let done = popup::show(ui, "stain_drop", "", true, &items, popup);
        if let Some(popup::Done::Pick(k)) = done {
            out.edits
                .extend(s.set_param(g, n.id, &control.uniform, vec![values[k]]));
        }
        done
    };
    if done.is_none() {
        s.drop = Some(open);
    }
}

/// Makes each edit the canvas's gestures asked one `SetField`, in turn, each on the graph the ones before it left.
pub fn asked(s: &mut Scratch, g: &StainGraph, out: &mut Out) {
    let mut now = g.clone();
    for ask in std::mem::take(&mut s.canvas.asked) {
        if let Some(edit) = canvas::resolve(ask, &now, &mut s.canvas) {
            if let Edit::Render(RenderField::StainGraph(next)) = &edit.edit {
                now = next.clone();
            }
            out.steps.push(edit);
        }
    }
}

/// Row `k` of `library`, whose graphs are `graphs`, as a loaded preset.
pub fn preset_at(library: &[Group], graphs: &[StainGraph], k: usize) -> Option<Loaded> {
    let graph = graphs.get(k)?.clone();
    let row = library
        .iter()
        .flat_map(|g| &g.rows)
        .find(|r| r.place == k)?;
    Some(Loaded {
        from: row.name,
        name: row.name.to_owned(),
        locked: row.locked,
        graph,
    })
}

/// The preset `g` is: the library row whose graph is exactly `g`, else none of them, editable, named as `was` if that
/// was editable too (a step back within a custom copy keeps its name).
pub fn preset_of(
    g: &StainGraph,
    library: &[Group],
    graphs: &[StainGraph],
    was: Option<&Loaded>,
) -> Loaded {
    let k = graphs.iter().position(|x| x == g);
    if let Some(p) = k.and_then(|k| preset_at(library, graphs, k)) {
        return p;
    }
    let (from, name) = match was.filter(|p| !p.locked) {
        Some(p) => (p.from, p.name.clone()),
        None => ("", String::new()),
    };
    Loaded {
        from,
        name,
        locked: false,
        graph: g.clone(),
    }
}

/// The graph is now `g` by an undo or a redo: the preset is the one `g` is, a locked preset's graph locked again.
pub fn stepped(s: &mut Scratch, g: &StainGraph) {
    #[cfg(test)]
    if s.unguarded {
        return;
    }
    if s.preset.as_ref().is_some_and(|p| p.graph == *g) {
        return;
    }
    let t = &catalogue::catalogue().tables;
    s.preset = Some(preset_of(g, &t.groups, &t.graphs, s.preset.as_ref()));
}

/// Puts every stain edit of `out` through the preset loaded, as [`Loaded::apply`] takes it: on a locked preset the first
/// forks a renamed copy, which the edit lands on and which is then the preset loaded; the library's preset is never
/// touched. Then a row selected replaces the graph, and is the preset loaded.
// Don't fork in the app's send: an undo or a load must be able to tell a preset's graph from its fork's, so the window
// keeps the preset with the graph it sent.
pub fn settle(s: &mut Scratch, g: &StainGraph, out: &mut Out) {
    let steps = std::mem::take(&mut out.steps);
    out.steps = guarded(s, g, steps);
    let edits = std::mem::take(&mut out.edits);
    out.edits = guarded(s, g, edits);
    if let Some(load) = out.select.take() {
        if load.graph != *g {
            out.edits.push(SetField {
                edit: Edit::Render(RenderField::StainGraph(load.graph.clone())),
                no_history: false,
            });
        }
        s.preset = Some(load);
    }
}

/// `edits` of `g` as the preset loaded takes them ([`settle`]).
fn guarded(s: &mut Scratch, g: &StainGraph, edits: Vec<SetField>) -> Vec<SetField> {
    let mut out = Vec::new();
    for e in edits {
        let Edit::Render(RenderField::StainGraph(next)) = &e.edit else {
            out.push(e);
            continue;
        };
        #[cfg(test)]
        if s.unguarded {
            out.push(e);
            continue;
        }
        let p = s.preset.get_or_insert_with(|| {
            let t = &catalogue::catalogue().tables;
            preset_of(g, &t.groups, &t.graphs, None)
        });
        p.graph = g.clone();
        if p.apply(&StainEdit::Graph(next.clone())).is_ok() {
            out.push(SetField {
                edit: Edit::Render(RenderField::StainGraph(p.graph.clone())),
                no_history: e.no_history,
            });
        }
    }
    out
}

/// The arrows on one of the inspector's numbers, in interaction mode: one step of it, one `SetField`.
pub fn adjust(
    adjust: &Adjust,
    s: &Scratch,
    g: &StainGraph,
    content: Option<&Content>,
    out: &mut Out,
) {
    let Some(node) = s.selected() else {
        return;
    };
    let sections = selected_sections(s, content);
    let Some(controls::Act::Step(step)) =
        controls::find(&sections, adjust.scope).map(|part| &part.act)
    else {
        return;
    };
    let next = step.moved(adjust);
    out.edits.extend(s.set_param(g, node, &step.uniform, next));
}

/// What the page draws from.
pub struct Page<'a> {
    /// The graph.
    pub graph: &'a StainGraph,
    /// The content, if the engine side serves one.
    pub content: Option<&'a Content>,
    /// The preview's canvas, if any, with its target format.
    pub preview: Option<(Arc<dyn Canvas>, wgpu::TextureFormat)>,
    /// The Explore figure's rect: the viewport whose aspect the preview keeps.
    pub viewport: Rect,
    /// The keyboard's focus path.
    pub focus: &'a [String],
}

/// Draws the Stain page in `layout`'s page; the controls clicked go to `clicked`, the edits to `out`.
pub fn show(
    ui: &mut Ui,
    layout: &Layout,
    page: &Page<'_>,
    s: &mut Scratch,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
    out: &mut Out,
) {
    let regions = Regions::new(layout, ui.ctx().pixels_per_point(), s.library.collapsed);
    s.yours.forget_gone(page.graph);
    keys.keyboard.place(LIBRARY, regions.library);
    keys.keyboard.place(CANVAS, regions.canvas);
    keys.keyboard.place(INSPECTOR, regions.right);
    let mut own = |salt: &str| ui.new_child(UiBuilder::new().id_salt(salt).max_rect(ui.max_rect()));
    library::show(
        &mut own("stain_library"),
        regions.library,
        page,
        &mut s.library,
        &mut s.stains,
        s.preset.as_ref(),
        keys,
        clicked,
    );
    let mut frame = canvas::Frame {
        graph: page.graph,
        content: page.content,
        view: &mut s.view,
        canvas: &mut s.canvas,
    };
    canvas::show(
        &mut own("stain_canvas"),
        regions.canvas,
        &mut frame,
        keys,
        clicked,
    );
    asked(s, page.graph, out);
    let mut strip = own("stain_tools");
    tools::show(&mut strip, regions.tools, s.canvas.tool, keys, clicked);
    preview::show(
        &mut own("stain_inspector"),
        regions.right,
        page,
        s,
        keys,
        clicked,
        out,
    );
    dropped(ui, page.graph, page.content, s, out);
    if let Some(c) = s.canvas.copied.as_mut().filter(|c| c.fresh) {
        c.fresh = false;
        ui.ctx().copy_text(c.text.clone());
    }
    // After the popups, or the click that opens this one is outside it and closes it.
    if let Some((node, at)) = s.canvas.choose.take() {
        let field = page.graph.node(node).and_then(|n| {
            let d = description(page.content, n);
            let picks = |c: &describe::ControlView| c.control == describe::Control::FieldPicker;
            d.controls.iter().position(picks).map(controls::scope)
        });
        s.drop = Some(Drop {
            node,
            scope: field.unwrap_or(SHADER),
            popup: Some(popup::Popup::new(at)),
        });
    }
    if let Some(node) = s.editing {
        s.editing = yours::dialog(ui, page, node, &mut s.yours, keys, clicked);
    }
}
