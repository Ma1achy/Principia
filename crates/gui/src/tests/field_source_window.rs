//! The field source in the window: the inspector's menu offers one "Field" source, not a choice per field; the
//! inspector draws its field picker, a click on which sets the node's field, one undoable edit, spelt as the stain
//! saves it, that changes the picture; and a stain saved with the old per-field sources opens with each shown as the
//! Field source, its own field picked. Each check also runs on an input it must reject (through `rejects`).

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use eframe::egui::{Event, Key, Modifiers};
use engine::contract::render_state::{NodeId, NodeKind, Occupant, StainGraph};
use engine::contract::set_field::{Edit, RenderField, SetField};
use engine::contract::stain::describe::{describe_node, Control};
use engine::contract::view_ui::Mode;

use super::mock_stain_preview::{check_one_edit, depth, graph, on_stain};
use super::real_stain_drawn::{app as real_app, picture, Counting};
use super::support::{
    click, click_scope, frame_texts, hovered_texts, mock_app, names, nodes, press, rejects,
};
use crate::app::App;
use crate::headless::Headless;
use crate::keyboard::scopes::ScopeId;
use crate::real::RealCanvas;
use crate::side::{EngineSide, RealSide};
use crate::stain::catalogue::{catalogue, Choice, FIELD};
use crate::stain::needs::reads;
use crate::stain::popup::Item;
use crate::stain::{choices, chosen, controls, SHADER};

/// The source of the start graph, the mock's and the real one's: the field `state`.
const SOURCE: NodeId = NodeId(2);
/// The real start graph's colour, the outcome palette.
const PALETTE: NodeId = NodeId(3);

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
            .any(|c| c.occupant == Occupant::Named("field".into())),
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
        .any(|c| c.slot == NodeKind::Source && c.occupant == Occupant::Named("zero".into())));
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

/// The scope of the field picker in node `node`'s inspector, and the rows it lists, each with the value it sets.
fn picker<S: EngineSide>(app: &mut App<S>, node: NodeId) -> (ScopeId, Vec<(Item, f64)>) {
    let c = app.side().stain_content().expect("the stain content");
    let d = &c.described[&node];
    let of = controls::sections(d);
    let (k, part) = of
        .iter()
        .flat_map(|s| &s.controls)
        .find(|(k, _)| d.controls[*k].control == Control::FieldPicker)
        .expect("a field picker");
    (part.scope.id, controls::options(&d.controls[*k]))
}

/// The fields of `items`' rows `found` that can be picked, by their places in [`controls::field_names`].
fn places(items: &[(Item, f64)], found: &[usize]) -> BTreeSet<usize> {
    let rows = found.iter().map(|&k| &items[k]);
    rows.filter(|(item, _)| !item.disabled)
        .map(|(_, v)| *v as usize)
        .collect()
}

/// Opens node `node`'s field picker and types `text` in its search: the fields it lists then, best first.
fn search<S: EngineSide>(
    app: &mut App<S>,
    h: &mut Headless,
    node: NodeId,
    text: &str,
) -> Vec<usize> {
    let (id, items) = picker(app, node);
    click_scope(h, app, id);
    for _ in 0..2 {
        let _ = h.frame(app, Vec::new());
    }
    let _ = h.frame(app, vec![Event::Text(text.to_owned())]);
    let _ = h.frame(app, Vec::new());
    let open = app.stain.drop.as_ref().and_then(|d| d.popup.as_ref());
    let popup = open.expect("the picker's popup");
    assert_eq!(popup.query, text, "the search typed");
    let rows = popup.found.iter().filter(|k| !items[**k].0.disabled);
    rows.map(|k| items[*k].1 as usize).collect()
}

/// Picks `field` in node `node`'s picker as one would in a long list: searches for it, then presses Enter.
pub(super) fn pick<S: EngineSide>(app: &mut App<S>, h: &mut Headless, node: NodeId, field: &str) {
    let found = search(app, h, node, controls::field_label(field));
    assert_eq!(controls::field_names()[found[0]], field, "found first");
    press(h, app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.stain.drop, None, "the pick closes the popup");
    let _ = h.frame(app, Vec::new());
}

/// Asserts that node `node`, selected, shows as the Field source with `field` picked: the shader dropdown reads "Field"
/// and the picker `field`'s label, its own row alone marked as set.
fn check_picked<S: EngineSide>(app: &mut App<S>, h: &mut Headless, node: NodeId, field: &str) {
    app.stain.canvas.selection = [node].into();
    let shown = names(h, app);
    let c = app.side().stain_content().expect("the stain content");
    let n = graph(app).node(node).expect("the node").clone();
    let all = choices(&n, &c);
    let now: Vec<&str> = all
        .iter()
        .filter(|x| chosen(&n, x, &c))
        .map(|c| c.name)
        .collect();
    assert_eq!(now, [FIELD], "the shader chosen");
    let (id, items) = picker(app, node);
    for (scope, reads) in [(SHADER, FIELD), (id, controls::field_label(field))] {
        let place = app.keyboard.place_of(scope).expect("placed").rect;
        let boxed = shown.iter().filter(|t| t.name == reads).any(|t| {
            let scale = f64::from(crate::capture::PIXELS_PER_POINT);
            t.rect
                .is_some_and(|r| (r[1] / scale - f64::from(place.min.y)).abs() < 1.0)
        });
        assert!(boxed, "no dropdown reads `{reads}`");
    }
    let picked: Vec<&String> = items
        .iter()
        .filter(|(item, _)| item.current)
        .map(|(_, v)| &controls::field_names()[*v as usize])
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
    g.set_occupant(PALETTE, Occupant::Named("margin".into()))
        .expect("margin");
    let zero = g
        .add(NodeKind::Source, Occupant::Named("zero".into()))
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
    pick(&mut app, &mut h, SOURCE, "detail");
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

/// Pass criterion: a search by a field's other name finds it first ("lyapunov" the FTLE); its id finds both fields that
/// hold it; a group's word finds that group's fields; a search nothing matches lists no field and Enter picks none; with
/// nothing typed every field is listed.
#[test]
fn the_search_finds_a_field_by_name_group_and_synonym() {
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    let names = controls::field_names();
    let at = |f: &str| names.iter().position(|n| n == f).expect("a field");
    let mut found = |text: &str| {
        let found = search(&mut app, &mut h, SOURCE, text);
        let before = graph(&app).clone();
        if found.is_empty() {
            press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
            assert_eq!(graph(&app), &before, "Enter with nothing found");
        }
        press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
        assert_eq!(app.stain.drop, None, "Esc closes the popup");
        found
    };
    let all: BTreeSet<usize> = found("").into_iter().collect();
    assert_eq!(all.len(), names.len(), "every field with nothing typed");
    let first = |found: &[usize], want: &str| assert_eq!(found.first(), Some(&at(want)));
    let by_synonym = found("lyapunov");
    first(&by_synonym, "ftle");
    let by_id = found("ftle");
    assert!(by_id.contains(&at("ftle_valid")) && by_id.len() < names.len());
    let group: BTreeSet<usize> = found("encounters").into_iter().collect();
    let of = controls::field_groups(names)
        .iter()
        .find(|(title, _)| title.to_lowercase().contains("encounters"))
        .map(|(_, f)| f.iter().copied().collect::<BTreeSet<_>>())
        .expect("the group");
    assert!(group.is_superset(&of), "the group's fields");
    let none = |found: &[usize]| assert!(found.is_empty(), "{found:?}");
    none(&found("zzqx"));
    rejects("every field listed, in order", || {
        first(&all.iter().copied().collect::<Vec<_>>(), "ftle")
    });
    rejects("a search that finds", || none(&by_id));
}

#[test]
fn a_field_picked_from_a_filtered_list_is_one_undoable_edit() {
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    let (g0, d0, rows) = (graph(&app).clone(), depth(&app), app.console().len());
    pick(&mut app, &mut h, SOURCE, "d_min");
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
    // The node's own title and its inspector title's tip read the same table.
    let (mut app, mut h) = on_stain(mock_app());
    app.stain.canvas.selection = [SOURCE].into();
    let _ = h.frame(&mut app, Vec::new());
    let texts = frame_texts(&mut h, &mut app);
    assert!(
        texts.iter().any(|t| t.contains("Field · Status now")),
        "{texts:?}"
    );
    let all = nodes(&mut h, &mut app);
    let title = all.iter().find(|n| n.text == "Source · Field · Status now");
    let at = title.expect("the inspector's title").rect.center();
    let tips = hovered_texts(&mut h, &mut app, at);
    let path = "reads ctx.sample.state → field";
    assert!(tips.iter().any(|t| t.contains(path)), "{tips:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("escape · bounded · collision")),
        "the classes not shown: {texts:?}"
    );
}

/// Asserts that the picker's rows `items` list `names`, each once, by its label.
fn check_rows(items: &[(Item, f64)], names: &[String]) {
    let rows = items.iter().filter(|(item, _)| !item.disabled);
    let mut sorted: Vec<&str> = rows.map(|(item, _)| item.label.as_str()).collect();
    sorted.sort_unstable();
    let mut want: Vec<&str> = names.iter().map(|n| controls::field_label(n)).collect();
    want.sort_unstable();
    assert_eq!(sorted, want, "the fields the picker lists");
}

#[test]
fn a_ramps_picker_lists_the_ramps_own_fields() {
    let d = engine::contract::stain::describe::describe(
        NodeKind::Map,
        &Occupant::Named("field_ramp".into()),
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
    let items = controls::options(c);
    check_rows(&items, &ramp);
    assert_eq!(
        places(&items, &(0..items.len()).collect::<Vec<_>>()).len(),
        ramp.len()
    );
    assert_ne!(ramp, controls::field_names(), "the two lists are one");
    rejects("a source's fields", || {
        check_rows(&items, controls::field_names())
    });
}

/// Asserts that the ramp's picker shows its field `field` by `want`, its description's label, in the group `group`,
/// with a tooltip that starts with `path`.
fn check_ramp_row(
    items: &[(Item, f64)],
    ramp: &[String],
    field: &str,
    (want, group, path): (&str, &str, &str),
) {
    let j = ramp.iter().position(|f| f == field).expect("a ramp field");
    let (item, _) = items
        .iter()
        .find(|(item, v)| *v == j as f64 && !item.disabled)
        .expect("the field's row");
    assert_eq!(item.label, want, "`{field}`'s label");
    assert_eq!(item.group, group, "`{field}`'s group");
    let tip = controls::field_tooltip(&ramp[j]);
    assert!(tip.starts_with(path), "`{field}`'s tooltip: {tip}");
}

#[test]
fn a_ramps_picker_reads_the_field_descriptions() {
    let d = engine::contract::stain::describe::describe(
        NodeKind::Map,
        &Occupant::Named("field_ramp".into()),
        &Default::default(),
    )
    .expect("the field ramp");
    let k = d
        .controls
        .iter()
        .position(|c| c.control == Control::FieldPicker)
        .expect("its field picker");
    let part = controls::options(&d.controls[k]);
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
        NodeKind::Map,
        &Occupant::Named("field_ramp".into()),
        &[("field".to_owned(), vec![m0])].into(),
    )
    .expect("the field ramp on m0");
    assert_eq!(at_m0.name, "Mass of body 1 ramp");
    assert_eq!(at_m0.out.field.as_deref(), Some("ctx.ic.m0"));
    // An undescribed field is titled by its id and names no read path, rather than a made-up `ctx.sample.length`.
    let length = ramp.iter().position(|f| f == "length").expect("length") as f64;
    let at_length = engine::contract::stain::describe::describe(
        NodeKind::Map,
        &Occupant::Named("field_ramp".into()),
        &[("field".to_owned(), vec![length])].into(),
    )
    .expect("the field ramp on length");
    assert_eq!(at_length.name, "length ramp");
    assert_eq!(at_length.out.field, None);
}
