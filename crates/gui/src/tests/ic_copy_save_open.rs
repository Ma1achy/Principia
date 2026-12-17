//! Copy, paste, save and open of the Inspector's IC (ic_save §3.2), on the mock's engine side: the Inspector opened on a
//! picked pixel, its IC then edited off the slice. The gui crate has no `controls` feature, so each control runs through
//! `rejects_with` on an input its check must reject.
//!
//! Pass criteria, written before the run:
//! - **Ctrl+C** (`ic_copy_save_open_clipboard`) with the focus in the Inspector puts one text on the clipboard, a
//!   record that opens recovered with `as_built` the window's IC bit for bit. **Copy as text** puts a table whose body
//!   rows are numbered 1, 2, 3, in order. **Ctrl+V** of the Ctrl+C text in a fresh window opens the IC in Create &
//!   locate bit for bit, "recovered" shown. Control: a table numbering bodies 0, 1, 2.
//! - **Save IC… and Open IC…** (`ic_copy_save_open_file`), each by Enter on its File entry: Save writes
//!   `ic.principia-ic.json` (the default label) at the path field's folder; after a further edit, Open reads it back,
//!   the IC bit for bit the one saved, "recovered · residual ‖Δz‖ 0.000e0" shown. A truncated file opens as corrupt and
//!   leaves the IC as it was. Control: a corrupt record that loads (the check run on the truncated file).
//! - **Physics only** (`ic_copy_save_open_physics_only`): a record with its `beta` entry hash changed, pasted, loads
//!   `as_built` bit for bit, and locating is refused naming `links.beta` (no `z` to act on, Lock, Centre, Mark and
//!   Keep off). Control: a default link standing in (the record unchanged).
//! - **A typed field** (`ic_copy_save_open_typed_field`): while the Inspector's IC file field is typed in, Ctrl+V of a
//!   record pastes the text into the field and opens no IC, and Ctrl+C puts no record on the clipboard. Control: a
//!   record pasted over a typed field (the check run with the typing ended).
//! - **The keyboard** (`ic_copy_save_open_keyboard`): Copy as text is in Locate, right after Keep; Save IC… and Open IC…
//!   are File's first two entries; Enter on each acts as its click (above). Controls: any of the three the keyboard
//!   cannot reach; Copy as text out of that order.
//!
//! - **The pixel source** (`ic_copy_save_open_pixel_source`): the Inspector opened on a pinned pixel and not edited, a
//!   record saved under the chart and plane it was picked on names that pixel, its chart and `(s, t)`; saved after the
//!   chart changes, or after the plane moves, it is `built`, never the old `(s, t)` on the new chart. Control: the pick
//!   taken as being on whatever chart the save sees.
//!
//! The plan is unclear here; chose the IC file's path for the typed-field arm because the mass is a drag value, which
//! headless frames cannot put into typing.

use eframe::egui::{self, Event, Key, Modifiers, OutputCommand};
use engine::contract::sim_config::{ChartId, SimConfig};
use engine::contract::view_ui::Window;
use engine::ic_record::{self, Outcome, Source};
use engine::inspector::ic_edit::PlainIc;

use super::support::{frame_texts, headless, press, rejects_with};
use crate::app::App;
use crate::capture::{FORMAT, PIXELS_PER_POINT};
use crate::explore::top_bar::{OPEN_IC, SAVE_IC};
use crate::headless::Headless;
use crate::layout::Layout;
use crate::mock::MockEngine;
use crate::side::MockSide;
use crate::windows::inspector::{self, ic_file};

fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..6 {
        let _ = h.frame(app, Vec::new());
    }
}

/// The mock app with a pixel picked, the Inspector closed.
fn pinned() -> (App<MockSide>, Headless) {
    let mut app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let field = Layout::new(h.screen(), PIXELS_PER_POINT).field;
    for events in crate::capture::click(egui::pos2(
        field.min.x + 0.57 * field.width(),
        field.max.y - 0.55 * field.height(),
    )) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    (app, h)
}

/// The mock app with the Inspector open on a picked pixel, not edited.
fn picked() -> (App<MockSide>, Headless) {
    let (mut app, mut h) = pinned();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    settle(&mut h, &mut app);
    (app, h)
}

/// The mock app with the Inspector open on a picked pixel and its IC edited off the slice, the focus in the window.
fn opened() -> (App<MockSide>, Headless) {
    let (mut app, mut h) = picked();
    if let Some(ic) = &mut app.windows.inspector.ic {
        ic.r[2][0] += 0.05;
        ic.r[2][1] -= 0.03;
    }
    app.windows.inspector.edit.stale = true;
    settle(&mut h, &mut app);
    (app, h)
}

fn bits(ic: &PlainIc) -> Vec<u64> {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.v.iter().flatten())
        .map(|x| x.to_bits())
        .collect()
}

/// The texts one frame with `events` and two more put on the clipboard.
fn copied(h: &mut Headless, app: &mut App<MockSide>, events: Vec<Event>) -> Vec<String> {
    let mut out = Vec::new();
    for events in [events, Vec::new(), Vec::new()] {
        for c in h.frame(app, events).platform_output.commands {
            if let OutputCommand::CopyText(t) = c {
                out.push(t);
            }
        }
    }
    out
}

/// Enter on the scope `id`, the focus put on it in navigation mode, as the keyboard reaches it: what it copied. With
/// keyboard navigation off, a first Enter only turns it on, so one is pressed first.
fn enter_on(h: &mut Headless, app: &mut App<MockSide>, id: &str) -> Vec<String> {
    let tree = app.keyboard.tree(app.view.mode);
    let path = tree.path_to(id);
    assert!(!path.is_empty(), "{id} is not in the keyboard's tree");
    app.view.focus.path = path.clone();
    app.view.focus.mode = engine::contract::view_ui::KeyMode::Navigation;
    if !app.keyboard.navigating() {
        press(h, app, Key::Enter, Modifiers::NONE);
        app.view.focus.path = path;
    }
    let mut out = Vec::new();
    for events in crate::capture::key(Key::Enter, Modifiers::NONE) {
        out.extend(copied(h, app, events));
    }
    settle(h, app);
    out
}

/// The table's body rows are numbered 1, 2, 3 in order.
fn check_table(text: &str) {
    let rows: Vec<&str> = text
        .lines()
        .skip(1)
        .map(|l| l.split('\t').next().unwrap_or_default())
        .collect();
    assert_eq!(
        rows,
        ["1", "2", "3"],
        "the table numbers its bodies {rows:?}"
    );
}

#[test]
fn ic_copy_save_open_clipboard() {
    let (mut app, mut h) = opened();
    let ic = app.windows.inspector.ic.expect("an IC");
    // Ctrl+C: the record's JSON.
    let json = copied(&mut h, &mut app, vec![Event::Copy]);
    assert_eq!(json.len(), 1, "Ctrl+C copied {json:?}");
    let back = ic_record::open(&json[0]);
    assert!(
        matches!(back.outcome, Outcome::Recovered { .. }),
        "{:?}",
        back.outcome
    );
    assert_eq!(
        bits(&back.ic().unwrap()),
        bits(&ic),
        "the record is not the IC"
    );
    // Copy as text: bodies 1, 2, 3, by Enter on it.
    let before = app.windows.inspector.ic;
    let tables = enter_on(&mut h, &mut app, ic_file::COPY_TEXT.0);
    assert_eq!(tables.len(), 1, "Enter on Copy as text copied {tables:?}");
    let table = tables[0].clone();
    assert_eq!(app.windows.inspector.ic, before);
    check_table(&table);
    rejects_with(
        "a table numbering bodies 0, 1, 2",
        "numbers its bodies",
        || {
            check_table(
                &table
                    .replace("\n1\t", "\n0\t")
                    .replace("\n2\t", "\n1\t")
                    .replace("\n3\t", "\n2\t"),
            )
        },
    );
    // Ctrl+V in a fresh window: the IC opens bit for bit, in Create & locate.
    let (mut fresh, mut h2) = opened();
    for events in [vec![Event::Paste(json[0].clone())], Vec::new()] {
        let _ = h2.frame(&mut fresh, events);
    }
    settle(&mut h2, &mut fresh);
    let w = &fresh.windows.inspector;
    assert_eq!(
        bits(&w.ic.unwrap()),
        bits(&ic),
        "the pasted IC is not bitwise"
    );
    assert!(w.create, "the paste did not open Create & locate");
    assert!(w
        .said
        .as_deref()
        .is_some_and(|s| s.starts_with("recovered")));
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = crate::tests::scratch_path::unique(None, format!("principia-gui-ic-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// Open IC… on the file at `path` gives the IC `want`, recovered with a residual of exactly 0.
fn check_open(h: &mut Headless, app: &mut App<MockSide>, want: &PlainIc) {
    let _ = enter_on(h, app, OPEN_IC.0);
    let w = &app.windows.inspector;
    assert_eq!(
        w.said.as_deref(),
        Some("recovered · residual ‖Δz‖ 0.000e0"),
        "the open did not recover"
    );
    assert_eq!(
        bits(&w.ic.unwrap()),
        bits(want),
        "the opened IC is not the saved one"
    );
}

#[test]
fn ic_copy_save_open_file() {
    let dir = scratch("file");
    let (mut app, mut h) = opened();
    let path = dir.join(ic_record::file_name(&ic_file::label(
        &app.windows.inspector,
    )));
    assert!(path.ends_with("ic.principia-ic.json"));
    app.windows.inspector.ic_path = path.display().to_string();
    let saved = app.windows.inspector.ic.expect("an IC");
    let _ = enter_on(&mut h, &mut app, SAVE_IC.0);
    assert!(
        path.is_file(),
        "Save IC… wrote nothing at {}",
        path.display()
    );
    // A further edit, which Open IC… replaces with the IC saved.
    if let Some(ic) = &mut app.windows.inspector.ic {
        ic.v[0][0] += 0.125;
    }
    check_open(&mut h, &mut app, &saved);
    // A truncated file: corrupt, the IC left as it was.
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, &text[..text.len() / 2]).unwrap();
    let before = app.windows.inspector.ic;
    rejects_with(
        "a corrupt record that loads",
        "the open did not recover",
        || {
            let (mut a, mut h) = opened();
            a.windows.inspector.ic_path = path.display().to_string();
            check_open(&mut h, &mut a, &saved)
        },
    );
    let _ = enter_on(&mut h, &mut app, OPEN_IC.0);
    let w = &app.windows.inspector;
    assert!(
        w.said.as_deref().is_some_and(|s| s.starts_with("corrupt")),
        "{:?}",
        w.said
    );
    assert_eq!(w.ic, before, "a corrupt record changed the IC");
}

fn check_physics_only(app: &App<MockSide>, ic: &PlainIc) {
    let w = &app.windows.inspector;
    assert_eq!(bits(&w.ic.unwrap()), bits(ic), "as_built did not load");
    let refused = w.ic_record.as_ref().and_then(|o| o.locate_refused());
    assert!(
        refused.is_some_and(|r| r.contains("links.beta")),
        "locating is not refused naming the link: {:?}",
        w.said
    );
    assert!(
        w.locate_z().is_none() && !w.keeps(),
        "Create & locate acts on it"
    );
}

#[test]
fn ic_copy_save_open_physics_only() {
    let (mut app, mut h) = opened();
    let ic = app.windows.inspector.ic.unwrap();
    let rec = ic_file::record(&app.windows.inspector, &app.snapshot().sim, "now").unwrap();
    let mut v: serde_json::Value =
        serde_json::from_str(&ic_record::to_json(&rec).unwrap()).unwrap();
    let paste = |h: &mut Headless, app: &mut App<MockSide>, text: String| {
        for events in [vec![Event::Paste(text)], Vec::new()] {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    };
    let unchanged = v.to_string();
    v["canonical"]["entry_hashes"]["beta"] = serde_json::json!("12345");
    paste(&mut h, &mut app, v.to_string());
    check_physics_only(&app, &ic);
    rejects_with(
        "a default link standing in",
        "locating is not refused",
        || {
            let (mut a, mut h) = opened();
            paste(&mut h, &mut a, unchanged);
            check_physics_only(&a, &ic)
        },
    );
}

#[test]
fn ic_copy_save_open_corrupt() {
    let (mut app, mut h) = opened();
    let rec = ic_file::copy_json(&app.windows.inspector, &app.snapshot().sim, "now").unwrap();
    let check = |text: &str| {
        let (mut a, mut h) = opened();
        let before = a.windows.inspector.ic;
        for events in [vec![Event::Paste(text.to_owned())], Vec::new()] {
            let _ = h.frame(&mut a, events);
        }
        let w = &a.windows.inspector;
        assert!(
            w.said.as_deref().is_some_and(|s| s.starts_with("corrupt")),
            "the record is not corrupt: {:?}",
            w.said
        );
        assert_eq!(w.ic, before);
        // Opened from the Inspect tab, the line shows there.
        assert!(!w.create, "a corrupt open moved the tab");
        let said = w.said.clone().unwrap_or_default();
        let drawn = |line: &str, h: &mut Headless, a: &mut App<MockSide>| {
            let texts = frame_texts(h, a);
            assert!(
                texts.iter().any(|t| t == line),
                "the line {line:?} is not drawn"
            );
        };
        drawn(&said, &mut h, &mut a);
        rejects_with("a line the window does not draw", "is not drawn", || {
            drawn("corrupt · a line never said", &mut h, &mut a)
        });
    };
    check(&rec[..rec.len() - 7]);
    rejects_with("the whole record", "the record is not corrupt", || {
        check(&rec)
    });
    let _ = h.frame(&mut app, Vec::new());
}

/// While the IC file field is typed in (or, `typing` false, after Esc ends it), Ctrl+V of `record` and Ctrl+C.
fn check_typed(record: &str, typing: bool) {
    let (mut app, mut h) = opened();
    let _ = enter_on(&mut h, &mut app, inspector::CREATE);
    let ic = app.windows.inspector.ic;
    let _ = enter_on(&mut h, &mut app, ic_file::PATH.0);
    assert_eq!(
        app.keyboard.typing(),
        Some(ic_file::PATH.0),
        "the field is not typed in"
    );
    if !typing {
        press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
        settle(&mut h, &mut app);
    }
    let copies = copied(&mut h, &mut app, vec![Event::Paste(record.to_owned())]);
    let copies = [copies, copied(&mut h, &mut app, vec![Event::Copy])].concat();
    let w = &app.windows.inspector;
    assert!(
        w.ic_record.is_none() && w.ic == ic,
        "a record pasted over a typed field opened an IC"
    );
    assert!(
        w.ic_path.contains("principia.ic/1"),
        "the field did not take the text"
    );
    assert!(
        !copies.iter().any(|c| c.contains("principia.ic/1")),
        "Ctrl+C in the field copied the record"
    );
}

#[test]
fn ic_copy_save_open_typed_field() {
    let (app, _h) = opened();
    let record = ic_file::copy_json(&app.windows.inspector, &app.snapshot().sim, "now").unwrap();
    check_typed(&record, true);
    rejects_with("a record pasted over a typed field", "opened an IC", || {
        check_typed(&record, false)
    });
}

/// Copy as text right after Keep in Locate; Save IC… and Open IC… File's first two entries.
fn check_reach(tree: &crate::keyboard::scopes::ScopeTree) {
    let locate = tree.children(Some(inspector::LOCATE));
    let keep = locate.iter().position(|id| *id == "in_keep");
    let copy = locate.iter().position(|id| *id == ic_file::COPY_TEXT.0);
    assert!(copy.is_some(), "the keyboard cannot reach Copy as text");
    assert_eq!(
        copy,
        keep.map(|k| k + 1),
        "Copy as text is not right after Keep"
    );
    let file = tree.children(Some("file"));
    assert_eq!(
        file.first(),
        Some(&SAVE_IC.0),
        "the keyboard cannot reach Save IC…"
    );
    assert_eq!(
        file.get(1),
        Some(&OPEN_IC.0),
        "the keyboard cannot reach Open IC…"
    );
}

#[test]
fn ic_copy_save_open_keyboard() {
    use crate::keyboard::scopes::Scope;
    use crate::keyboard::Keyboard;
    use engine::contract::view_ui::Mode;
    let fresh = Keyboard::new;
    check_reach(fresh().tree(Mode::Explore));
    check_reach(fresh().tree(Mode::Stain));
    for (what, gone) in [
        ("Copy as text", ic_file::COPY_TEXT.0),
        ("Save IC…", SAVE_IC.0),
        ("Open IC…", OPEN_IC.0),
    ] {
        let mut cut = fresh();
        cut.tree_mut(Mode::Explore).remove(gone);
        rejects_with(what, "the keyboard cannot reach", || {
            check_reach(cut.tree(Mode::Explore))
        });
    }
    let mut moved = fresh();
    let tree = moved.tree_mut(Mode::Explore);
    tree.remove(ic_file::COPY_TEXT.0);
    tree.remove("in_keep");
    tree.register(
        Some(inspector::LOCATE),
        Scope::control(ic_file::COPY_TEXT.0, ic_file::COPY_TEXT.1),
    );
    tree.register(Some(inspector::LOCATE), Scope::control("in_keep", "Keep"));
    rejects_with(
        "Copy as text out of that order",
        "not right after Keep",
        || check_reach(moved.tree(Mode::Explore)),
    );
}

fn source(state: &inspector::State, sim: &SimConfig) -> Source {
    ic_file::record(state, sim, "2026-01-01T00:00:00Z")
        .expect("a record")
        .source
}

/// A save on the chart and plane of the pick names the pixel; on another chart or plane it does not. `on_any` takes
/// the pick as being on whatever chart the save sees.
fn check_pixel_source(on_any: bool) {
    let (app, _h) = picked();
    let mut state = app.windows.inspector.clone();
    let sim = app.snapshot().sim.clone();
    let at = state.sample.as_ref().expect("a picked sample").at;
    assert_eq!(
        source(&state, &sim),
        Source::Pixel {
            chart: sim.chart.id,
            uv: at
        },
        "a save on the chart it was picked on"
    );
    let mut other_chart = sim.clone();
    other_chart.chart.id = ChartId::MassSimplex {
        nu0: 0.5,
        eps_m: 0.01,
        tilt: None,
    };
    let mut other_plane = sim.clone();
    other_plane.plane.z0[0] += 0.125;
    for (what, moved) in [("chart", &other_chart), ("plane", &other_plane)] {
        if on_any {
            state.picked_on = Some((moved.chart.clone(), moved.plane.clone()));
        }
        assert_eq!(
            source(&state, moved),
            Source::Built,
            "a save after the {what} changed names the pick's (s, t) on it"
        );
    }
}

#[test]
fn ic_copy_save_open_pixel_source() {
    check_pixel_source(false);
    rejects_with(
        "the pick taken as on the chart the save sees",
        "names the pick's (s, t)",
        || check_pixel_source(true),
    );
}

/// Save IC… shows its outcome: the Inspector open, the file written and the "saved" line drawn.
fn check_saved_shown(h: &mut Headless, app: &mut App<MockSide>, path: &std::path::Path) {
    assert!(app.is_open(Window::Inspector), "the Inspector is not open");
    assert!(path.is_file(), "nothing written at {}", path.display());
    let said = app.windows.inspector.said.clone().unwrap_or_default();
    assert!(said.starts_with("saved"), "the line is {said:?}");
    assert!(
        frame_texts(h, app).contains(&said),
        "the line {said:?} is not drawn"
    );
}

#[test]
fn ic_copy_save_open_save_closed() {
    let dir = scratch("closed");
    let (mut app, mut h) = pinned();
    let path = dir.join("pick.principia-ic.json");
    app.windows.inspector.ic_path = path.display().to_string();
    rejects_with(
        "the app before Save IC…",
        "the Inspector is not open",
        || {
            let (mut a, mut h) = pinned();
            check_saved_shown(&mut h, &mut a, &path)
        },
    );
    let _ = enter_on(&mut h, &mut app, SAVE_IC.0);
    check_saved_shown(&mut h, &mut app, &path);
}
