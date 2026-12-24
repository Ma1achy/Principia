//! The status line: the app's footer in Stain mode, from its counts on. The compile state, the problems, the first of
//! them said, what the graph is, auto-recompile and Recompile.

use std::collections::BTreeSet;

use eframe::egui::{
    self, vec2, Align, Button, Label, Layout, Rect, RichText, Sense, TextStyle, Ui, UiBuilder,
};
use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::stain::assembled::node_source;
use engine::contract::stain::custom::problem_of;
use engine::contract::stain::view::CompileError;

use super::{canvas, Content, AUTO_RECOMPILE, PROBLEMS, RECOMPILE};
use crate::keyboard::scopes::ScopeId;
use crate::windows::Keys;

/// The pipeline's error `e` of the graph `g`, one line: a node's names the node and, where the error says where, the
/// line of the node's own code it is at, never the assembled text's, which the author never sees whole.
pub fn located(g: &StainGraph, e: &CompileError) -> String {
    let CompileError::Node { key, error, .. } = e else {
        return e.to_string();
    };
    let id = NodeId(*key as u32);
    let text = g
        .node(id)
        .and_then(|n| node_source(n.kind, &n.occupant).ok().flatten())
        .unwrap_or_default();
    let found = problem_of(Some(*key), &text, error);
    match found.line {
        Some(line) => format!("node {}, line {line} · {}", id.0, found.message),
        None => format!("node {} · {}", id.0, found.message),
    }
}

/// The node a line names: every problem of a node, and every console line on one, opens "node N".
pub fn node_named(line: &str) -> Option<NodeId> {
    let rest = line.strip_prefix("node ")?;
    let end = rest.find(|c: char| !c.is_ascii_digit())?;
    rest[..end].parse().ok().map(NodeId)
}

/// The problems of node `id`, as the node says them: each past its "node N".
pub fn of_node(content: &Content, id: NodeId) -> impl Iterator<Item = &str> {
    let named = move |p: &&String| node_named(p) == Some(id);
    content.problems.iter().filter(named).map(|p| {
        p.split_once([':', '·'])
            .map_or(p.as_str(), |(_, said)| said.trim())
    })
}

/// Each wire of `g` that does not fit the port it feeds, as a problem of the node fed.
pub fn misfits(g: &StainGraph) -> Vec<String> {
    let Ok((ids, stain)) = g.keyed() else {
        return Vec::new();
    };
    let problems = stain.problems().iter();
    problems
        .map(|p| {
            let (wants, got) = (canvas::flows(p.wants, None), canvas::flows(p.got, None));
            format!("node {} · takes a {wants}, not a {got}", ids[p.node].0)
        })
        .collect()
}

/// What the console answers to the command `typed`, in lines.
pub fn answer(typed: &str, g: &StainGraph, content: Option<Content>) -> Vec<String> {
    let Some(c) = content else {
        return vec!["no stain yet".to_owned()];
    };
    let named = |n: &engine::contract::render_state::Node| {
        let name = c.described.get(&n.id).map_or("OUT", |d| d.name.as_str());
        format!("node {} · {name}", n.id.0)
    };
    let mut lines: Vec<String> = match typed {
        "help" => crate::windows::console::COMMANDS_HINT
            .split(" · ")
            .map(str::to_owned)
            .collect(),
        "nodes" => g.nodes().map(named).collect(),
        "wgsl" => c.code.lines().map(str::to_owned).collect(),
        "problems" => c.problems,
        "frame" => return Vec::new(),
        _ => vec![format!("no command: {typed}")],
    };
    if lines.is_empty() {
        lines.push("none".to_owned());
    }
    lines
}

/// The problems as the status line counts them.
pub fn count(problems: &[String]) -> String {
    match problems {
        [first] => format!("1 problem · {first}"),
        [first, ..] => format!("{} problems · {first}", problems.len()),
        [] => "0 problems".to_owned(),
    }
}

/// What the graph is: its nodes, the shader's lines and the fields it reads.
pub fn graph(g: &StainGraph, content: &Content) -> String {
    let fields: BTreeSet<&str> = g
        .nodes()
        .filter_map(|n| {
            let out = &content.described.get(&n.id)?.out;
            match (&out.field, &n.occupant) {
                (Some(path), _) => Some(path.rsplit('.').next().unwrap_or(path)),
                // A shipped source that computes its field, named by its id: one that says what its output is.
                (None, Occupant::Named(id)) if n.kind == NodeKind::Source => {
                    (out.symbol.is_some() || !out.classes.is_empty()).then_some(id.as_str())
                }
                _ => None,
            }
        })
        .collect();
    let reads = match fields.is_empty() {
        true => "nothing".to_owned(),
        false => fields.into_iter().collect::<Vec<_>>().join(", "),
    };
    let lines = content.pipeline.lines().count();
    let nodes = g.nodes().count();
    format!("{nodes} nodes · {lines} lines of WGSL · reads {reads}")
}

/// Draws the line in `rect`.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    g: &StainGraph,
    content: Option<&Content>,
    auto_recompile: bool,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let area = |layout| UiBuilder::new().max_rect(rect).layout(layout);
    let mut right = ui.new_child(area(Layout::right_to_left(Align::Center)));
    let recompile = right.add(Button::new("Recompile"));
    if recompile.clicked() {
        clicked.push(RECOMPILE);
    }
    keys.place(RECOMPILE, &recompile);
    let mut on = auto_recompile;
    let auto = right.checkbox(&mut on, "auto-recompile");
    if auto.clicked() {
        clicked.push(AUTO_RECOMPILE);
    }
    keys.place(AUTO_RECOMPILE, &auto);
    let edge = right.min_rect().min.x - 12.0;
    let Some(c) = content else {
        return;
    };
    let mut row = ui.new_child(area(Layout::left_to_right(Align::Center)));
    row.set_clip_rect(Rect::from_min_max(rect.min, egui::pos2(edge, rect.max.y)));
    let visuals = row.visuals().clone();
    // An error names itself in red; a compile under way, or none asked for yet, is not one.
    let (colour, bad) = match (c.compiling || c.stale, c.problems.is_empty()) {
        (true, _) => (visuals.warn_fg_color, false),
        (_, true) => (canvas::OK, false),
        (_, false) => (visuals.error_fg_color, true),
    };
    let (dot, _) = row.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    row.painter().circle_filled(dot.center(), 3.5, colour);
    row.label(RichText::new(&c.compiled).monospace());
    let mut said = RichText::new(count(&c.problems)).monospace();
    if bad {
        said = said.color(visuals.error_fg_color);
    }
    // The first problem is a line of any length, and the graph's line follows it.
    let room = (edge - row.cursor().min.x) * 0.6;
    let problems = row
        .scope(|ui| {
            ui.set_max_width(room.max(0.0));
            ui.add(Button::new(said).frame(false).truncate())
        })
        .inner;
    if problems.clicked() {
        clicked.push(PROBLEMS);
    }
    keys.place(PROBLEMS, &problems);
    let text = RichText::new(graph(g, c)).text_style(TextStyle::Monospace);
    row.add(Label::new(text.weak()).truncate());
}
