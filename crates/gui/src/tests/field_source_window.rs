//! The field source in the window: the inspector's menu offers one "Field" source, not a choice per field; the
//! inspector draws its field picker, a click on which sets the node's field, one undoable edit, spelt as the stain
//! saves it, that changes the picture; and a stain saved with the old per-field sources opens with each shown as the
//! Field source, its own field picked. Each check also runs on an input it must reject (through `rejects`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

use eframe::egui::{Event, Rect, Shape};
use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::describe::{describe_node, Control};
use engine::contract::view_ui::Mode;

use super::mock_stain_preview::{check_one_edit, depth, graph, on_stain};
use super::real_stain_drawn::{app as real_app, picture, Counting};
use super::support::{click, click_scope, frame_texts, mock_app, rejects, shapes};
use crate::app::App;
use crate::headless::Headless;
use crate::keyboard::scopes::ScopeId;
use crate::real::RealCanvas;
use crate::side::{EngineSide, RealSide};
use crate::stain::catalogue::{catalogue, Choice, FIELD};
use crate::stain::needs::reads;
use crate::stain::{choices, controls, CHOICE_IDS};

/// The source of the start graph, the mock's and the real one's: the field `state`.
const SOURCE: NodeId = NodeId(2);
/// The real start graph's colour, the outcome palette.
const PALETTE: NodeId = NodeId(3);

/// A stain saved before the field source was one node: its sources are `source/ctx.E_0` (node 2) and
/// `source/ctx.state` (node 3), each saved as its own generated text.
const BEFORE: &str = include_str!("../../../engine/tests/data/saved_stains/before_change.json");

/// Asserts that `offered` holds one source reading a field, named "Field", and no choice per field.
fn check_menu(offered: &[Choice]) {
    let sources: Vec<&Choice> = offered
        .iter()
        .filter(|c| c.slot == NodeKind::Source)
        .collect();
    let fields: Vec<&str> = sources
        .iter()
        .filter(|c| matches!(c.occupant, Occupant::Field(_)))
        .map(|c| c.name)
        .collect();
    assert_eq!(fields, [FIELD], "the field sources offered");
    assert!(
        !sources.iter().any(|c| c.name.starts_with("ctx.")),
        "a choice per field: {:?}",
        sources.iter().map(|c| c.name).collect::<Vec<_>>()
    );
    assert!(
        !sources
            .iter()
            .any(|c| c.occupant == Occupant::Builtin("field".into())),
        "the field source offered twice"
    );
}

#[test]
fn the_menu_offers_one_field_source() {
    let held = catalogue();
    assert!(held.problems.is_empty(), "{:?}", held.problems);
    let offered = &held.tables.choices;
    check_menu(offered);
    // The other sources are still offered.
    assert!(offered
        .iter()
        .any(|c| c.slot == NodeKind::Source && c.occupant == Occupant::Builtin("zero".into())));
    let mut per_field = offered.to_vec();
    let one = per_field
        .iter()
        .find(|c| matches!(c.occupant, Occupant::Field(_)))
        .cloned()
        .expect("the Field choice");
    per_field.push(Choice {
        occupant: Occupant::Field("ftle".into()),
        name: "ctx.ftle",
        ..one
    });
    rejects("a choice per field", || check_menu(&per_field));
}

/// The field picker's part in node `node`'s inspector, as the editor lists it now (its search and groups applied).
fn picker_part<S: EngineSide>(app: &mut App<S>, node: NodeId) -> controls::Part {
    let c = app.side().stain_content().expect("the stain content");
    let d = &c.described[&node];
    controls::sections_in(d, &app.stain.picker)
        .into_iter()
        .flat_map(|s| s.controls)
        .find(|(k, _)| d.controls[*k].control == Control::FieldPicker)
        .map(|(_, p)| p)
        .expect("a field picker")
}

/// The fields the picker of node `node` lists now, each its place in [`controls::field_names`] with its button's scope.
fn listed<S: EngineSide>(app: &mut App<S>, node: NodeId) -> BTreeMap<usize, ScopeId> {
    let part = picker_part(app, node);
    part.parts
        .iter()
        .flat_map(|g| &g.parts)
        .filter_map(|row| match &row.act {
            controls::Act::Set(_, v) => Some((v[0] as usize, row.scope.id)),
            _ => None,
        })
        .collect()
}

/// The scope of the picker's button for `field` in node `node`'s inspector.
pub(super) fn picker<S: EngineSide>(app: &mut App<S>, node: NodeId, field: &str) -> ScopeId {
    let j = controls::field_names()
        .iter()
        .position(|f| f == field)
        .unwrap_or_else(|| panic!("no field `{field}`"));
    listed(app, node)
        .remove(&j)
        .unwrap_or_else(|| panic!("`{field}` is not listed"))
}

/// Picks `field` in node `node`'s picker as one would in a long list: searches for it, then clicks it.
pub(super) fn pick<S: EngineSide>(app: &mut App<S>, h: &mut Headless, node: NodeId, field: &str) {
    app.stain.picker.search.clear();
    search(app, h, node, field);
    let id = picker(app, node, field);
    click_scope(h, app, id);
    let _ = h.frame(app, Vec::new());
}

/// Whether the widget placed at `id` is drawn selected in `drawn`.
fn lit<S: EngineSide>(
    app: &App<S>,
    drawn: &[Shape],
    fill: eframe::egui::Color32,
    id: &str,
) -> bool {
    let r: Rect = app.keyboard.place_of(id).expect("placed").rect;
    drawn
        .iter()
        .any(|s| matches!(s, Shape::Rect(x) if x.fill == fill && r.contains(x.rect.center())))
}

/// Asserts that node `node`, selected, shows as the Field source with `field` picked: the menu's "Field" lit, the
/// picker's every field drawn and placed for the keyboard, `field`'s alone lit.
fn check_picked<S: EngineSide>(app: &mut App<S>, h: &mut Headless, node: NodeId, field: &str) {
    app.stain.canvas.selection = [node].into();
    let texts = frame_texts(h, app);
    let names = controls::field_names();
    assert!(names.len() > 1, "{names:?}");
    for f in names {
        assert!(
            texts.iter().any(|t| t == controls::field_label(f)),
            "`{f}` not in the picker"
        );
    }
    let fill = h.ctx.global_style().visuals.selection.bg_fill;
    let drawn = shapes(h, app);
    let c = app.side().stain_content().expect("the stain content");
    let n = graph(app).node(node).expect("the node").clone();
    let field_choice = choices(&n, &c)
        .iter()
        .position(|c| c.name == FIELD)
        .expect("the Field choice");
    assert!(
        lit(app, &drawn, fill, CHOICE_IDS[field_choice]),
        "the Field choice is not shown chosen"
    );
    let scopes = listed(app, node);
    assert_eq!(scopes.len(), names.len());
    let picked: Vec<&String> = scopes
        .iter()
        .filter(|(_, id)| lit(app, &drawn, fill, id))
        .map(|(j, _)| &names[*j])
        .collect();
    assert_eq!(picked, [field], "the fields shown picked");
}

#[test]
fn the_picker_shows_the_sources_field() {
    let (mut app, mut h) = on_stain(mock_app());
    check_picked(&mut app, &mut h, SOURCE, "state");
    rejects("another field", || {
        check_picked(&mut app, &mut h, SOURCE, "ftle")
    });
}

/// The field node `node` of `g` reads, as its description says: the one its picker holds.
pub(super) fn picked(g: &StainGraph, node: NodeId) -> Option<String> {
    let d = describe_node(g.node(node)?).ok()?;
    let c = d
        .controls
        .iter()
        .find(|c| c.control == Control::FieldPicker)?;
    let j = *c.value.first()? as usize;
    controls::field_names().get(j).cloned()
}

/// Asserts that `g` saved and opened again reads `field` at node `node`, spelt as the engine reads a field source.
fn check_reopens(g: &StainGraph, node: NodeId, field: &str) {
    let text = serde_json::to_string(g).expect("saved");
    let back: StainGraph = serde_json::from_str(&text).expect("opened");
    assert_eq!(
        picked(&back, node).as_deref(),
        Some(field),
        "the field it opens on"
    );
    let n = back.node(node).expect("the node");
    assert_eq!(n.occupant, Occupant::Field(field.into()));
}

/// The real start graph with the palette swapped for Margin, which draws the field wired into its first input, the zero
/// field into its second (the outcome palette reads the outcome itself, whatever its input).
fn margin(g: &StainGraph) -> StainGraph {
    let mut g = g.clone();
    g.set_occupant(PALETTE, Occupant::Builtin("margin".into()))
        .expect("margin");
    let zero = g
        .add(NodeKind::Source, Occupant::Builtin("zero".into()))
        .expect("the zero field");
    g.connect(zero, PALETTE, 1).expect("into its second input");
    g
}

/// The preview's pixels once the stain the graph asks for has compiled.
fn shown(app: &mut App<RealSide>, h: &mut Headless, canvas: &RealCanvas) -> Vec<[u8; 3]> {
    let _ = h.frame(app, Vec::new());
    app.side().wait_for_stain();
    picture(app, h, canvas, Mode::Stain)
}

/// Sets the graph `g` from outside the editor, then presses Recompile: on the real side such a graph was drawn only once
/// something recompiled it.
fn open_graph(app: &mut App<RealSide>, h: &mut Headless, g: StainGraph) {
    app.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    let _ = h.frame(app, Vec::new());
    click(h, app, "Recompile");
}

#[test]
fn a_picked_field_is_one_edit_that_changes_the_picture() {
    let backend = Counting::default();
    let (mut app, mut h, canvas) = real_app(&backend);
    let opened = backend.0.load(Ordering::SeqCst);
    let start = margin(graph(&app));
    open_graph(&mut app, &mut h, start.clone());
    let before = shown(&mut app, &mut h, &canvas);
    assert_eq!(graph(&app), &start);
    let problems = app.side().stain_content().expect("the content").problems;
    assert!(problems.is_empty(), "{problems:?}");
    let (g0, d0, rows) = (graph(&app).clone(), depth(&app), app.console().len());
    assert_eq!(picked(&g0, SOURCE).as_deref(), Some("state"));
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    let detail = picker(&mut app, SOURCE, "detail");
    click_scope(&mut h, &mut app, detail);
    let _ = h.frame(&mut app, Vec::new());
    let reads =
        |field: &'static str| move |g: &StainGraph| picked(g, SOURCE).as_deref() == Some(field);
    check_one_edit((&g0, d0, rows), &app, reads("detail"));
    rejects("the field unchanged", || {
        check_one_edit((&g0, d0, rows), &app, reads("state"))
    });
    app.side().wait_for_stain();
    let code = app.side().stain_content().expect("the content").code;
    assert!(code.contains("ctx.sample.detail"), "{code}");
    let after = shown(&mut app, &mut h, &canvas);
    assert_eq!(before.len(), after.len());
    let changed = |a: &[[u8; 3]], b: &[[u8; 3]]| {
        assert_ne!(a, b, "the picked field did not change the picture")
    };
    changed(&before, &after);
    rejects("the picture unchanged", || changed(&before, &before));
    assert_eq!(
        backend.0.load(Ordering::SeqCst),
        opened,
        "the field computed again"
    );
    let edited = graph(&app).clone();
    app.undo();
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(graph(&app), &g0);
    assert_eq!(shown(&mut app, &mut h, &canvas), before, "the undo");
    // Saved and opened, it is the field source of the field picked, and draws as it did.
    check_reopens(&edited, SOURCE, "detail");
    rejects("the stain before the pick", || {
        check_reopens(&g0, SOURCE, "detail")
    });
    let back: StainGraph =
        serde_json::from_str(&serde_json::to_string(&edited).expect("saved")).expect("opened");
    open_graph(&mut app, &mut h, back);
    assert_eq!(
        shown(&mut app, &mut h, &canvas),
        after,
        "the stain opened again"
    );
}

#[test]
fn old_per_field_sources_open_as_the_field_source() {
    let g: StainGraph = serde_json::from_str(BEFORE).expect("the old stain opens");
    let (mut app, mut h) = on_stain(mock_app());
    app.set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(g)),
        no_history: false,
    });
    let _ = h.frame(&mut app, Vec::new());
    check_picked(&mut app, &mut h, NodeId(2), "E_0");
    check_picked(&mut app, &mut h, NodeId(3), "state");
    rejects("another field", || {
        check_picked(&mut app, &mut h, NodeId(2), "state")
    });
}

/// Asserts that node `node` of the editor's content is said to read what a source of `field` reads.
fn check_reads<S: EngineSide>(app: &mut App<S>, node: NodeId, field: &str) {
    let c = app.side().stain_content().expect("the stain content");
    let want = reads(NodeKind::Source, &Occupant::Field(field.into()));
    assert!(want.is_some(), "`{field}` has no reads");
    assert_eq!(c.reads.get(&node), want.as_ref(), "what the node reads");
}

#[test]
fn a_picked_field_is_what_the_node_reads() {
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    check_reads(&mut app, SOURCE, "state");
    pick(&mut app, &mut h, SOURCE, "ftle");
    assert_eq!(picked(graph(&app), SOURCE).as_deref(), Some("ftle"));
    check_reads(&mut app, SOURCE, "ftle");
    // The FTLE is a need `state` is not: the inspector says so.
    let texts = frame_texts(&mut h, &mut app);
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Needs from the run") && t.contains("FTLE")),
        "{texts:?}"
    );
    rejects("the field it started on", || {
        check_reads(&mut app, SOURCE, "state")
    });
}

/// Asserts that the library lights the row of `g` where its source reads `field`, the field the row's graph reads.
fn check_loaded(g: &StainGraph, source: NodeId, field: &str) {
    let mut picked = g.clone();
    let j = controls::field_names()
        .iter()
        .position(|f| f == field)
        .expect("the field");
    picked
        .set_param(source, "field", vec![j as f64])
        .expect("a field");
    assert_eq!(catalogue().loaded(&picked), catalogue().loaded(g));
}

#[test]
fn a_library_row_is_lit_only_for_the_field_it_reads() {
    let outcome = engine::presets::outcome().expect("the outcome stain");
    assert!(catalogue().loaded(&outcome).is_some(), "the outcome row");
    let source = outcome
        .nodes()
        .find(|n| matches!(n.occupant, Occupant::Field(_)))
        .map(|n| n.id)
        .expect("its source");
    check_loaded(&outcome, source, "state");
    rejects("another field picked", || {
        check_loaded(&outcome, source, "ftle")
    });
}

// ── The picker's groups and search ───────────────────────────────────────────────────────────────────────────────

/// Asserts that `groups` holds each of `n` fields exactly once.
fn check_partition(groups: &[(&str, Vec<usize>)], n: usize) {
    let mut seen = vec![0; n];
    for (title, fields) in groups {
        assert!(!fields.is_empty(), "the group {title} is empty");
        for &j in fields {
            seen[j] += 1;
        }
    }
    let wrong: Vec<(&String, i32)> = controls::field_names()
        .iter()
        .zip(seen)
        .filter(|(_, k)| *k != 1)
        .collect();
    assert!(
        wrong.is_empty(),
        "fields not in exactly one group: {wrong:?}"
    );
}

#[test]
fn every_field_is_in_exactly_one_group() {
    let groups = controls::field_groups(controls::field_names());
    let n = controls::field_names().len();
    assert!(n > 1);
    check_partition(&groups, n);
    let mut doubled = groups.to_vec();
    let first = doubled[0].1[0];
    doubled[1].1.push(first);
    rejects("a field in two groups", || check_partition(&doubled, n));
    let mut dropped = groups.to_vec();
    dropped[0].1.remove(0);
    rejects("a field in none", || check_partition(&dropped, n));
}

/// Types `text` into node `node`'s field picker search, as a click into it and the keys would.
fn search<S: EngineSide>(app: &mut App<S>, h: &mut Headless, node: NodeId, text: &str) {
    let id = controls::search_scope(picker_part(app, node).scope.id);
    click_scope(h, app, id);
    let _ = h.frame(app, vec![Event::Text(text.to_owned())]);
    let _ = h.frame(app, Vec::new());
    assert_eq!(app.stain.picker.search, text, "the search typed");
}

/// Asserts that `listed`, the fields a picker on `picked` lists under the search `text`, are exactly those whose name or
/// group holds `text`, and the field picked; fewer than all.
fn check_narrowed(listed: &BTreeSet<usize>, text: &str, picked: usize) {
    let names = controls::field_names();
    let want: BTreeSet<usize> = controls::field_groups(names)
        .iter()
        .flat_map(|(title, fields)| fields.iter().map(move |&j| (*title, j)))
        .filter(|&(title, j)| j == picked || controls::passes(text, title, &names[j]))
        .map(|(_, j)| j)
        .collect();
    assert_eq!(listed, &want, "the fields listed under `{text}`");
    assert!(
        listed.len() < controls::field_names().len(),
        "the search narrowed nothing"
    );
}

#[test]
fn the_search_narrows_the_list_by_name_and_group() {
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    let names = controls::field_names();
    let state = names.iter().position(|f| f == "state").expect("state");
    let all: BTreeSet<usize> = listed(&mut app, SOURCE).into_keys().collect();
    assert_eq!(all.len(), names.len());
    // By id: `ftle` and `ftle_valid`.
    search(&mut app, &mut h, SOURCE, "ftle");
    let narrowed: BTreeSet<usize> = listed(&mut app, SOURCE).into_keys().collect();
    check_narrowed(&narrowed, "ftle", state);
    let at = |f: &str| names.iter().position(|n| n == f).expect("a field");
    assert!(narrowed.contains(&at("ftle_valid")));
    // Every field listed is drawn by its label and placed for the keys; the groups with none listed are not drawn.
    let texts = frame_texts(&mut h, &mut app);
    for (j, id) in listed(&mut app, SOURCE) {
        assert!(
            texts.iter().any(|t| t == controls::field_label(&names[j])),
            "`{}` not drawn",
            names[j]
        );
        assert!(
            app.keyboard.place_of(id).is_some(),
            "`{}` not placed",
            names[j]
        );
    }
    assert!(texts.iter().any(|t| t == "▾ Chaos and mixing"), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t == "▾ Shape and return"),
        "a group with no match drawn"
    );
    rejects("a search that narrows nothing", || {
        check_narrowed(&all, "ftle", state)
    });
    // A search nothing matches lists the field picked alone, in its group.
    app.stain.picker.search.clear();
    search(&mut app, &mut h, SOURCE, "zzzz");
    let none: BTreeSet<usize> = listed(&mut app, SOURCE).into_keys().collect();
    check_narrowed(&none, "zzzz", state);
    assert_eq!(none, BTreeSet::from([state]));
}

#[test]
fn a_field_picked_from_a_filtered_list_is_one_undoable_edit() {
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    search(&mut app, &mut h, SOURCE, "encounters");
    let (g0, d0, rows) = (graph(&app).clone(), depth(&app), app.console().len());
    let d_min = picker(&mut app, SOURCE, "d_min");
    click_scope(&mut h, &mut app, d_min);
    let _ = h.frame(&mut app, Vec::new());
    let reads =
        |field: &'static str| move |g: &StainGraph| picked(g, SOURCE).as_deref() == Some(field);
    check_one_edit((&g0, d0, rows), &app, reads("d_min"));
    rejects("the field unchanged", || {
        check_one_edit((&g0, d0, rows), &app, reads("state"))
    });
    app.undo();
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(graph(&app), &g0, "the undo");
}

#[test]
fn a_closed_group_keeps_its_picked_field() {
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    let names = controls::field_names();
    let at = |f: &str| names.iter().position(|n| n == f).expect("a field");
    let part = picker_part(&mut app, SOURCE);
    let heading = part
        .parts
        .iter()
        .find(|g| g.act == controls::Act::Fold("Status and classification".into()))
        .map(|g| g.scope.id)
        .expect("the group");
    click_scope(&mut h, &mut app, heading);
    let _ = h.frame(&mut app, Vec::new());
    let now = listed(&mut app, SOURCE);
    assert!(now.contains_key(&at("state")), "the field picked hidden");
    assert!(
        !now.contains_key(&at("detail")),
        "the closed group's fields listed"
    );
    assert!(now.contains_key(&at("ftle")), "another group closed");
    click_scope(&mut h, &mut app, heading);
    let _ = h.frame(&mut app, Vec::new());
    assert!(
        listed(&mut app, SOURCE).contains_key(&at("detail")),
        "the group opened again"
    );
}

/// Asserts the picker shows `field` by `label`, its description's, never its id, with a tooltip naming its real read
/// path, `ctx.sample.<id>`.
fn check_shown(
    label: &dyn Fn(&str) -> String,
    tooltip: &dyn Fn(&str) -> String,
    field: &str,
    want: &str,
) {
    assert!(
        controls::field_names().iter().any(|f| f == field),
        "a field"
    );
    assert_eq!(label(field), want, "`{field}` is shown by another label");
    let tip = tooltip(field);
    assert!(
        tip.starts_with(&format!("ctx.sample.{field}")),
        "`{field}`'s tooltip names no real path: {tip}"
    );
    assert!(!tip.starts_with(&format!("ctx.{field}")), "the old hint");
}

#[test]
fn the_picker_shows_labels_and_the_tooltip_the_path() {
    let label = |f: &str| controls::field_label(f).to_owned();
    check_shown(&label, &controls::field_tooltip, "state", "Status now");
    check_shown(&label, &controls::field_tooltip, "E_0", "Initial energy");
    check_shown(
        &label,
        &controls::field_tooltip,
        "is_resolved_outcome",
        "Classified yet?",
    );
    let tip = controls::field_tooltip("E_0");
    assert!(tip.contains("E₀") && tip.contains("nbu"), "{tip}");
    rejects("a picker that shows ids", || {
        check_shown(
            &|f: &str| f.to_owned(),
            &controls::field_tooltip,
            "state",
            "Status now",
        )
    });
    rejects("the old ctx.<id> hint", || {
        check_shown(&label, &|f: &str| format!("ctx.{f}"), "state", "Status now")
    });
    // The node's own title and its maps line in the inspector read the same table.
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    let texts = frame_texts(&mut h, &mut app);
    assert!(
        texts.iter().any(|t| t.contains("Field · Status now")),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "reads ctx.sample.state → field"),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("escape · bounded · collision")),
        "the classes not shown: {texts:?}"
    );
}

/// Asserts that `part`, a field picker, lists `names`, each once, by its label.
fn check_rows(part: &controls::Part, names: &[String]) {
    let rows: Vec<&str> = part
        .parts
        .iter()
        .flat_map(|g| &g.parts)
        .map(|row| row.scope.label)
        .collect();
    let mut sorted = rows.clone();
    sorted.sort_unstable();
    let mut want: Vec<&str> = names.iter().map(|n| controls::field_label(n)).collect();
    want.sort_unstable();
    assert_eq!(sorted, want, "the fields the picker lists");
}

#[test]
fn a_ramps_picker_lists_the_ramps_own_fields() {
    let d = engine::contract::stain::describe::describe(
        NodeKind::Colour,
        &Occupant::Builtin("field_ramp".into()),
        &Default::default(),
    )
    .expect("the field ramp");
    let c = d
        .controls
        .iter()
        .find(|c| c.control == Control::FieldPicker)
        .expect("its field picker");
    let ramp = engine::contract::stain::assembled::ramp_fields().expect("the ramp's fields");
    assert_eq!(c.fields, ramp);
    let part = controls::sections(&d)
        .into_iter()
        .flat_map(|s| s.controls)
        .find(|(k, _)| d.controls[*k].control == Control::FieldPicker)
        .map(|(_, p)| p)
        .expect("the picker's part");
    check_rows(&part, &ramp);
    assert_ne!(ramp, controls::field_names(), "the two lists are one");
    rejects("a source's fields", || {
        check_rows(&part, controls::field_names())
    });
}

/// Asserts that the ramp's picker shows its field `field` by `want`, its description's label, in the group `group`,
/// with a tooltip that starts with `path`.
fn check_ramp_row(
    part: &controls::Part,
    ramp: &[String],
    field: &str,
    (want, group, path): (&str, &str, &str),
) {
    let j = ramp.iter().position(|f| f == field).expect("a ramp field");
    let (title, row) = part
        .parts
        .iter()
        .find_map(|g| {
            g.parts
                .iter()
                .find(|r| matches!(&r.act, controls::Act::Set(_, v) if v == &[j as f64]))
                .map(|r| (g.scope.label, r))
        })
        .expect("the field's row");
    assert_eq!(row.scope.label, want, "`{field}`'s label");
    assert_eq!(title, group, "`{field}`'s group");
    let tip = controls::field_tooltip(&ramp[j]);
    assert!(tip.starts_with(path), "`{field}`'s tooltip: {tip}");
}

#[test]
fn a_ramps_picker_reads_the_field_descriptions() {
    let d = engine::contract::stain::describe::describe(
        NodeKind::Colour,
        &Occupant::Builtin("field_ramp".into()),
        &Default::default(),
    )
    .expect("the field ramp");
    let k = d
        .controls
        .iter()
        .position(|c| c.control == Control::FieldPicker)
        .expect("its field picker");
    let part = controls::sections(&d)
        .into_iter()
        .flat_map(|s| s.controls)
        .find(|(j, _)| *j == k)
        .map(|(_, p)| p)
        .expect("the picker's part");
    let ramp = &d.controls[k].fields;
    // The ramp names an initial condition by its ledger entry (`m0`), with no `ic.`: it reads the `ctx.ic.m0`
    // description all the same. The word's fields have no read path of their own, so no description.
    let undescribed: Vec<&str> = ramp
        .iter()
        .filter(|f| controls::described(f).is_none())
        .map(String::as_str)
        .collect();
    assert_eq!(
        undescribed,
        ["payload", "length"],
        "ramp fields with no description"
    );
    check_ramp_row(
        &part,
        ramp,
        "ftle",
        ("FTLE", "Chaos and mixing", "ctx.sample.ftle"),
    );
    check_ramp_row(
        &part,
        ramp,
        "m0",
        ("Mass of body 1", "Initial conditions", "ctx.ic.m0"),
    );
    check_ramp_row(&part, ramp, "length", ("length", controls::OTHER, "length"));
    rejects("an initial condition looked up as a sample's", || {
        check_ramp_row(&part, ramp, "m0", ("m0", controls::OTHER, "ctx.ic.m0"))
    });
    rejects("a row shown by its id", || {
        check_ramp_row(
            &part,
            ramp,
            "ftle",
            ("ftle", "Chaos and mixing", "ctx.sample.ftle"),
        )
    });
    // The ramp's title is written from the same table: `{field} ramp` of its default field.
    assert_eq!(d.name, "FTLE ramp");
    let m0 = ramp.iter().position(|f| f == "m0").expect("m0") as f64;
    let at_m0 = engine::contract::stain::describe::describe(
        NodeKind::Colour,
        &Occupant::Builtin("field_ramp".into()),
        &[("field".to_owned(), vec![m0])].into(),
    )
    .expect("the field ramp on m0");
    assert_eq!(at_m0.name, "Mass of body 1 ramp");
    assert_eq!(at_m0.out.field.as_deref(), Some("ctx.ic.m0"));
    // An undescribed field is titled by its id and names no read path, rather than a made-up `ctx.sample.length`.
    let length = ramp.iter().position(|f| f == "length").expect("length") as f64;
    let at_length = engine::contract::stain::describe::describe(
        NodeKind::Colour,
        &Occupant::Builtin("field_ramp".into()),
        &[("field".to_owned(), vec![length])].into(),
    )
    .expect("the field ramp on length");
    assert_eq!(at_length.name, "length ramp");
    assert_eq!(at_length.out.field, None);
}
