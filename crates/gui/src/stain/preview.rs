//! The preview and the node inspector (render_gui_spec Part II §1, §9; GUI_DESIGN_NOTES § "Rules that hold
//! everywhere", § "02 Stain"; 02_stain.png), right. The preview is the engine side's, drawn through the canvas as the
//! figure is, live: it is redrawn from the graph as it stands, so an edit shows at once. It keeps the viewport's aspect
//! (§G1: "Every preview of the slice keeps the viewport's aspect ratio — square for the slice"), the Explore figure's
//! rect, fitted into its area, never stretched or cropped. Under it the inspector shows the selected node from its
//! description: its title, what it is and maps on hover, what it needs from the run and what the run lacks of it ([`needs`]), the shaders of its kind, its controls ([`controls`]) and its shader's
//! actions, each edit one `SetField` of the graph (a slider's drag applied every frame its value changes, one history
//! entry); with no node selected, the graph's.

use std::collections::BTreeSet;

use eframe::egui::{self, pos2, vec2, Button, Rect, RichText, Sense, Ui, UiBuilder, Vec2};
use eframe::egui_wgpu;
use engine::contract::display::fields::Kind;
use engine::contract::legend::{out_key, LegendKey};
use engine::contract::render_state::{NodeKind, StainGraph};
use engine::contract::stain::describe::{OutPort, Standing};

use super::{
    canvas, choices, chosen, controls, description, duplicable, library, morph, needs, palette,
    picture, standing, yours, Out, Page, Scratch, DUPLICATE, EDIT_WGSL, REVERT, SEVERAL, SHADER,
};
use crate::keyboard::scopes::ScopeId;
use crate::windows::Keys;

/// The preview's area's height, in points (02_stain.png's, a look choice, R-390).
pub const PREVIEW_H: f32 = 190.0;

/// The largest rect of `viewport`'s aspect inside `area`, centred across it at its top: a square viewport gives a
/// square; an empty one, a square too.
pub fn fit(area: Rect, viewport: Vec2) -> Rect {
    let v = if viewport.x > 0.0 && viewport.y > 0.0 {
        viewport
    } else {
        Vec2::splat(1.0)
    };
    // The largest scale at which both sides fit.
    let size = v * (area.width() / v.x).min(area.height() / v.y);
    Rect::from_min_size(pos2(area.center().x - size.x / 2.0, area.min.y), size)
}

/// Draws the preview and the inspector in `rect`.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    page: &Page<'_>,
    s: &mut Scratch,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
    out: &mut Out,
) {
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 0.0, visuals.panel_fill);
    ui.painter().line_segment(
        [rect.left_top(), rect.left_bottom()],
        visuals.widgets.noninteractive.bg_stroke,
    );
    let inner = rect.shrink2(vec2(12.0, 10.0));
    let mut panel = ui.new_child(UiBuilder::new().max_rect(inner));
    panel.label(RichText::new("Preview").heading());
    panel.add_space(4.0);
    let (area, _) = panel.allocate_exact_size(vec2(inner.width(), PREVIEW_H), egui::Sense::hover());
    let shown = fit(area, page.viewport.size());
    match &page.preview {
        Some((canvas, format)) => {
            panel.painter().add(egui_wgpu::Callback::new_paint_callback(
                shown,
                crate::app::FigureCallback {
                    canvas: canvas.clone(),
                    format: *format,
                    export: Default::default(),
                },
            ));
        }
        None => {
            panel
                .painter()
                .rect_filled(shown, 0.0, visuals.extreme_bg_color);
        }
    }
    s.preview = Some(shown);
    panel.add_space(6.0);
    panel.separator();
    egui::ScrollArea::vertical()
        .id_salt("stain_inspector")
        .auto_shrink(false)
        .show(&mut panel, |ui| inspector(ui, page, s, keys, clicked, out));
}

/// A section's heading, dimmed as its controls are where none of them can matter now.
fn heading(ui: &mut Ui, title: &str, dead: bool) -> egui::Response {
    ui.scope(|ui| {
        if dead {
            ui.multiply_opacity(standing::DIMMED);
        }
        ui.add(Button::new(RichText::new(title).strong()).frame(false))
    })
    .inner
}

/// The inspector of a comment, or of several nodes and comments: how many, and what is done to them together.
fn selection(
    ui: &mut Ui,
    g: &StainGraph,
    s: &Scratch,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
) {
    let many = s.canvas.selected();
    if many == 1 {
        let c = s.canvas.framed.iter().next();
        ui.label(RichText::new("Comment").heading());
        if let Some(c) = c.and_then(|id| g.layout().comment(*id)) {
            ui.label(&c.title);
        }
        return;
    }
    ui.label(RichText::new("Selection").heading());
    ui.label(RichText::new(format!("{many} selected")).weak());
    ui.horizontal(|ui| {
        for (id, label) in SEVERAL {
            let button = ui.button(label);
            if button.clicked() {
                clicked.push(id);
            }
            keys.place(id, &button);
        }
    });
}

/// The inspector: the selected node's, or the graph's.
fn inspector(
    ui: &mut Ui,
    page: &Page<'_>,
    s: &mut Scratch,
    keys: &mut Keys<'_>,
    clicked: &mut Vec<ScopeId>,
    out: &mut Out,
) {
    let g = page.graph;
    let Some(n) = s.selected().and_then(|id| g.node(id)) else {
        if s.canvas.selected() > 0 {
            return selection(ui, g, s, keys, clicked);
        }
        let preset = s.preset.as_ref().filter(|p| !p.name.is_empty());
        let row = page.content.and_then(|c| {
            library::highlighted(c, &s.library, s.preset.as_ref()).and_then(|k| library::row(c, k))
        });
        let (heading, locked) = match preset {
            Some(p) => (p.name.clone(), p.locked),
            None => (row.unwrap_or(library::UNTITLED).to_owned(), false),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(heading).heading());
            if locked {
                let (rect, response) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                library::badge(ui, rect, response);
            }
        });
        let nodes = g.nodes().count();
        let mut counts = format!("{nodes} nodes · {} wires", g.wires().len());
        match g.layout().comments.len() {
            0 => {}
            1 => counts.push_str(" · 1 comment"),
            n => counts.push_str(&format!(" · {n} comments")),
        }
        ui.label(RichText::new(counts).weak());
        if let Some(c) = page.content {
            yours::panel(ui, &c.yours, &s.yours, keys, clicked);
        }
        return;
    };
    let d = description(page.content, n);
    let mut title = canvas::title(n.kind, &d);
    if let Some(first) = title.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    let says = [d.about.as_str(), d.maps.as_str()];
    let says = says.into_iter().chain(d.out.field.as_deref());
    let says: Vec<&str> = says.filter(|t| !t.is_empty()).collect();
    ui.label(RichText::new(title).heading())
        .on_hover_text(says.join("\n"));
    let none = palette::holds_none(n);
    if let Some(line) = reads_as(&d.out) {
        ui.label(RichText::new(line).weak());
    }
    if let Some(c) = page.content {
        needs::show(ui, c, n);
    }
    ui.add_space(6.0);
    let mut edits = Vec::new();
    if let Some(c) = page.content {
        yours::offer(ui, &c.yours, n.id, keys, clicked);
        let options = choices(n, c);
        if !options.is_empty() {
            let now = options.iter().find(|x| chosen(n, x, c));
            let name = now.map_or(d.name.as_str(), |x| x.name);
            let mut draw = controls::Draw {
                focus: page.focus,
                open: &BTreeSet::new(),
                keys,
                clicked,
                edits: &mut edits,
                standing: &[],
                drop: &mut s.drop,
                unmappable: &[],
            };
            let width = ui.available_width();
            controls::dropdown(ui, name, picture::of(&d), width, 1.0, SHADER, &mut draw);
            ui.add_space(6.0);
        }
    }
    let open: BTreeSet<ScopeId> = s
        .open
        .iter()
        .filter(|(of, _)| *of == n.id)
        .map(|(_, scope)| *scope)
        .collect();
    let standing = page.content.and_then(|c| c.standing.get(&n.id));
    let standing: &[Standing] = standing.map_or(&[], |s| s);
    let morph = morph::of(g, n.id, &d);
    if let Some(m) = &morph {
        ui.label(RichText::new(format!("{} editor", m.editor.name())).strong());
    }
    let unmappable: &[String] = morph.as_ref().map_or(&[], |m| &m.unmappable);
    for section in controls::sections(&d) {
        let folded = s.folded.contains(&section.title);
        let arrow = if folded { "▸" } else { "▾" };
        let mut each = section.controls.iter();
        let dead = each.all(|(k, _)| standing::words(&d.controls[*k], standing).is_some());
        let heading = heading(ui, &format!("{arrow} {}", section.title), dead);
        if heading.clicked() {
            clicked.push(section.scope.id);
        }
        keys.place(section.scope.id, &heading);
        if !folded {
            let mut draw = controls::Draw {
                focus: page.focus,
                open: &open,
                keys,
                clicked,
                edits: &mut edits,
                standing,
                drop: &mut s.drop,
                unmappable,
            };
            for (k, part) in &section.controls {
                controls::show(ui, &d.controls[*k], part, &mut draw);
            }
        }
        ui.add_space(6.0);
    }
    for (uniform, value) in edits {
        out.edits.extend(s.set_param(g, n.id, &uniform, value));
    }
    // The plan is unclear here (§9 gives every node its WGSL); chose no Shader section on a None node, which holds no
    // code to edit, copy or save.
    if n.kind != NodeKind::Out && !none {
        ui.label(RichText::new("▾ Shader").strong());
        ui.horizontal(|ui| {
            let edit = ui.button("Edit WGSL…");
            if edit.clicked() {
                clicked.push(EDIT_WGSL);
            }
            keys.place(EDIT_WGSL, &edit);
            let can = page.content.is_some_and(|c| duplicable(n, c));
            let duplicate = ui
                .add_enabled(can, Button::new("Duplicate"))
                .on_disabled_hover_text(
                    "this node holds no code, or is the graph's only one of its kind",
                );
            if duplicate.clicked() {
                clicked.push(DUPLICATE);
            }
            keys.place(DUPLICATE, &duplicate);
            let revert = page
                .content
                .is_some_and(|c| c.yours.held(n.id).is_some_and(|h| h.revert));
            let revert = ui
                .add_enabled(revert, Button::new("Revert"))
                .on_disabled_hover_text("this node's code is not an edit of one here");
            if revert.clicked() {
                clicked.push(REVERT);
            }
            keys.place(REVERT, &revert);
        });
        if let Some(c) = page.content {
            yours::shader(ui, &c.yours, &mut s.yours, n.id, keys, clicked);
        }
    }
}

/// The inspector's line on what a node's out-port reads as: a categorical field's classes, else from the key the legend
/// would draw for it: a flag's answers or a custom's classes, a number's range, unit and "not set" value, a point's
/// space.
pub fn reads_as(out: &OutPort) -> Option<String> {
    // A categorical field's own classes, not the palette's: the outcome palette keys `state` and `detail` together.
    if let Some(Kind::Categorical { classes, not_set }) = out.described().map(|f| &f.kind) {
        let mut names: Vec<&str> = classes.iter().map(|c| c.name).collect();
        if not_set.is_some() {
            names.push("not set");
        }
        return Some(names.join(" · "));
    }
    let line = match out_key("", out)? {
        LegendKey::Categorical { entries, .. } => entries
            .iter()
            .map(|e| e.label.as_str())
            .collect::<Vec<_>>()
            .join(" · "),
        LegendKey::Number {
            range,
            unit,
            not_set,
            ..
        } => crate::explore::legend::number_line(&range, unit.as_deref(), not_set.as_deref()),
        LegendKey::Ramp { .. } | LegendKey::Values { .. } | LegendKey::Chart { .. } => return None,
    };
    let symbol = out
        .symbol
        .as_deref()
        .map(|s| format!("{s} · "))
        .unwrap_or_default();
    (!line.is_empty()).then(|| format!("{symbol}{line}"))
}
