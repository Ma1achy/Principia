//! Your stains (render_gui_spec §11, §G14 item 11): New keeps the canvas's graph under a name, Rename renames it,
//! Export writes it to a file and Import reads one back, and each is also kept in the stains folder. A row of "Your
//! stains" loads its graph, and the library's filter narrows the rows. Each check also runs on an input it must reject
//! (through `rejects`).
//!
//! Pass criteria: a stain exported and imported again is equal to the one exported, in name and
//! graph, byte for byte of its text; one folder read after writes lists what was written, in the names written; a
//! file that is not a stain is refused and adds none; a name already taken is never held twice; a filter that matches
//! no name leaves no row and one that matches leaves it.

use std::path::PathBuf;

use engine::contract::render_state::{Occupant, StainGraph};
use engine::contract::view_ui::Mode;

use super::support::{click, click_scope, frame_texts, headless, mock_app, rejects};
use crate::mock::stain::{default_graph, COMBINER};
use crate::stain::library;
use crate::stain::your_stains::{from_text, slug, Stains};

/// A folder of this test's own, empty.
fn folder(test: &str) -> PathBuf {
    let dir = crate::tests::scratch_path::unique(
        None,
        format!("principia_stains_{}_{test}", std::process::id()),
    );
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The default graph with its combiner changed: a graph no other here equals.
fn edited() -> StainGraph {
    let base = default_graph();
    let mut g = base.clone();
    g.set_occupant(COMBINER, Occupant::Named("replace_l".into()))
        .expect("the combiner takes it");
    assert_ne!(g, base);
    g
}

/// Create, rename, export and re-import a stain:  it round-trips.
#[test]
fn your_stains_roundtrip() {
    let dir = folder("roundtrip");
    let g = edited();
    let mut stains = Stains::at(&dir);
    let k = stains.save(&g, "New stain");
    assert_eq!(stains.list()[k].name, "my New stain");
    stains.rename(k, "  Late fade  ").expect("a free name");
    assert_eq!(stains.list()[k].name, "Late fade");

    // Export, then import into a session of its own.
    let file = dir.join("out").join("late.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    stains.export_to(k, &file).expect("the file is written");
    let mut other = Stains::default();
    let j = other.import_from(&file).expect("the file is read");
    assert_eq!(other.list()[j], stains.list()[k]);
    assert_eq!(other.export_text(j), stains.export_text(k));

    // The folder holds it as renamed, once: the first name's file is gone.
    let again = Stains::at(&dir);
    assert_eq!(again.list(), stains.list());
    assert!(dir.join("late-fade.json").exists());
    assert!(!dir.join("my-new-stain.json").exists());

    rejects("an import that changed the graph", || {
        let mut tampered = other.list()[j].clone();
        tampered.graph = default_graph();
        assert_eq!(tampered, stains.list()[k]);
    });
    rejects("a rename left in the old file", || {
        assert!(dir.join("my-new-stain.json").exists());
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn your_stains_names_are_unique_and_files_are_checked() {
    let g = default_graph();
    let mut stains = Stains::default();
    let a = stains.save(&g, "New stain");
    let b = stains.save(&g, "New stain");
    assert_eq!(stains.list()[a].name, "my New stain");
    assert_eq!(stains.list()[b].name, "my New stain 2");
    // A name that is the same file as another's is taken.
    assert!(stains.rename(b, "my new  STAIN").is_err());
    assert!(stains.rename(b, "   ").is_err());
    assert_eq!(slug("A b!"), slug("a-B"));
    // Renaming to its own name, in other case, is allowed.
    assert!(stains.rename(a, "MY NEW STAIN").is_ok());
    assert_eq!(stains.list()[a].name, "MY NEW STAIN");

    let text = stains.export_text(a).unwrap();
    let before = stains.list().len();
    for bad in [
        "{}",
        "not json",
        &text.replace("principia-stain", "other"),
        &text.replace("\"version\": 1", "\"version\": 9"),
    ] {
        assert!(from_text(bad).is_err(), "{bad}");
        assert!(stains.import_text(bad).is_err());
    }
    assert_eq!(stains.list().len(), before);
    rejects("a refused file added", || {
        assert_eq!(stains.list().len(), before + 1)
    });
    // The same stain imported twice is two, named apart.
    let c = stains.import_text(&text).unwrap();
    assert_eq!(slug(&stains.list()[c].name), "my-new-stain-3");
}

/// The drawer lists the stains, the filter narrows them, and a row loads its graph.
#[test]
fn your_stains_rows_filter_and_load() {
    let mut app = mock_app();
    app.view.mode = Mode::Stain;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let g = edited();
    app.stain.stains.save(&g, "New stain");
    app.stain.stains.rename(0, "Late fade").unwrap();
    app.stain.stains.save(&default_graph(), "New stain");
    app.stain.stains.rename(1, "Plain").unwrap();
    let texts = frame_texts(&mut h, &mut app);
    assert!(texts.iter().any(|t| t.contains("Late fade")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("Plain")));

    app.stain.library.filter = "fade".into();
    let rows = library::yours_visible(&app.stain.stains, &app.stain.library);
    assert_eq!(rows, [0]);
    let texts = frame_texts(&mut h, &mut app);
    assert!(!texts.iter().any(|t| t.contains("Plain")), "{texts:?}");
    rejects("a filter that passes every row", || {
        assert_eq!(rows.len(), 2)
    });
    app.stain.library.filter = "zzz".into();
    assert!(library::yours_visible(&app.stain.stains, &app.stain.library).is_empty());
    app.stain.library.filter.clear();

    // Clicking the row replaces the canvas's graph by the stain's.
    assert_ne!(app.snapshot().render.stain_graph, g);
    let _ = h.frame(&mut app, Vec::new());
    // By its scope: a node on the canvas has the name too.
    click_scope(&mut h, &mut app, crate::stain::YOURS_IDS[0]);
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(app.snapshot().render.stain_graph, g);
    assert_eq!(app.stain.library.yours_selected, Some(0));
    rejects("a load of the other stain", || {
        assert_eq!(app.snapshot().render.stain_graph, default_graph())
    });
}

/// Save, from its button: the canvas's graph is kept under "my" and its name, selected, and Rename and Export come
/// alive. New then empties the canvas and keeps what was saved.
#[test]
fn your_stains_save_keeps_the_canvas_graph_and_new_empties_it() {
    let mut app = mock_app();
    app.view.mode = Mode::Stain;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.stain.stains.list().is_empty());
    assert!(library::selected_stain(&app.stain).is_none());
    let on = app.snapshot().render.stain_graph.clone();
    click(&mut h, &mut app, "Save");
    let _ = h.frame(&mut app, Vec::new());
    let kept = app.stain.stains.list();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].name.starts_with("my "), "{}", kept[0].name);
    assert_eq!(kept[0].graph, app.snapshot().render.stain_graph);
    assert_eq!(library::selected_stain(&app.stain), Some(0));
    rejects("no stain kept", || {
        assert!(app.stain.stains.list().is_empty())
    });
    click(&mut h, &mut app, "New");
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(app.snapshot().render.stain_graph, StainGraph::new());
    assert_eq!(library::selected_stain(&app.stain), None);
    assert_eq!(app.stain.stains.list()[0].graph, on);
    rejects("the saved stain emptied with the canvas", || {
        assert_eq!(app.stain.stains.list()[0].graph, StainGraph::new())
    });
}

/// A rename whose write fails leaves the old file and the old name, and says why.
#[test]
fn your_stains_a_failed_rename_keeps_the_old_file() {
    let dir = folder("blocked");
    let mut stains = Stains::at(&dir);
    let k = stains.save(&default_graph(), "New stain");
    let old = dir.join("my-new-stain.json");
    assert!(old.exists());
    // A directory where the new name's file would go: the write cannot happen.
    std::fs::create_dir_all(dir.join("blocked.json")).unwrap();
    assert!(stains.rename(k, "Blocked").is_err());
    assert_eq!(stains.list()[k].name, "my New stain");
    assert!(old.exists(), "the only copy was removed");
    assert_eq!(Stains::at(&dir).list().len(), 1);
    // The control: a rename that can be written does remove the old file.
    stains.rename(k, "Free").unwrap();
    assert!(!old.exists());
    rejects("a rename that keeps the old file", || assert!(old.exists()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file named by hand is replaced by the rename, not left to come back as a second stain.
#[test]
fn your_stains_a_rename_removes_the_file_the_stain_was_read_from() {
    let dir = folder("handnamed");
    std::fs::create_dir_all(&dir).unwrap();
    let text = Stains::default();
    let mut other = Stains::default();
    let k = other.save(&default_graph(), "New stain");
    let body = other.export_text(k).unwrap();
    drop(text);
    std::fs::write(dir.join("bar.json"), body).unwrap();
    let mut stains = Stains::at(&dir);
    assert_eq!(stains.list().len(), 1);
    stains.rename(0, "Foo").unwrap();
    assert!(!dir.join("bar.json").exists());
    assert_eq!(Stains::at(&dir).list().len(), 1);
    rejects("the old file kept", || {
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// Import on an empty list opens a line the keyboard reaches.
#[test]
fn your_stains_the_import_line_is_reached_by_the_keyboard_with_no_stains() {
    let mut app = mock_app();
    app.view.mode = Mode::Stain;
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.stain.stains.list().is_empty());
    let reach = |app: &crate::app::App<crate::side::MockSide>| {
        app.keyboard.tree(Mode::Stain).path_to("stain_lib_form")
    };
    let before = reach(&app);
    click(&mut h, &mut app, "Import");
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.stain.stains.form.is_some());
    assert_eq!(reach(&app), ["stain_library", "stain_lib_form"]);
    rejects("a line that was reachable before Import", || {
        assert!(!before.is_empty())
    });
}

/// A filter that matches no stain still leaves the open line reachable.
#[test]
fn your_stains_the_open_line_survives_a_filter_that_hides_every_row() {
    let mut app = mock_app();
    app.view.mode = Mode::Stain;
    let mut h = headless();
    app.stain.stains.save(&default_graph(), "New stain");
    app.stain.stains.form = Some(crate::stain::your_stains::Form {
        kind: crate::stain::your_stains::Kind::Rename,
        text: String::new(),
    });
    app.stain.library.filter = "zzz".into();
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    assert!(library::yours_visible(&app.stain.stains, &app.stain.library).is_empty());
    let path = app.keyboard.tree(Mode::Stain).path_to("stain_lib_form");
    assert_eq!(path, ["stain_library", "stain_lib_form"]);
    rejects("the row the filter hides", || {
        assert!(!app
            .keyboard
            .tree(Mode::Stain)
            .path_to(crate::stain::YOURS_IDS[0])
            .is_empty())
    });
}

/// A write never lands on a file that holds another stain, or one that was not read.
#[test]
fn your_stains_a_write_never_replaces_another_file() {
    let dir = folder("foreign");
    std::fs::create_dir_all(&dir).unwrap();
    let mut maker = Stains::default();
    let k = maker.save(&default_graph(), "New stain");
    maker.rename(k, "Foo").unwrap();
    let foo = maker.export_text(k).unwrap();
    std::fs::write(dir.join("bar.json"), &foo).unwrap();
    std::fs::write(dir.join("my-new-stain.json"), "not a stain").unwrap();

    let mut stains = Stains::at(&dir);
    assert_eq!(stains.list().len(), 1, "the unreadable file is not listed");
    // New takes a name whose file is free, not the unreadable file's.
    let n = stains.save(&edited(), "New stain");
    assert_eq!(slug(&stains.list()[n].name), "my-new-stain-2");
    assert_eq!(
        std::fs::read_to_string(dir.join("my-new-stain.json")).unwrap(),
        "not a stain"
    );
    // Renaming it to "Bar" would replace Foo's only file: refused, the name kept.
    let before = stains.list()[n].name.clone();
    assert!(stains.rename(n, "Bar").is_err());
    assert_eq!(stains.list()[n].name, before);
    assert_eq!(std::fs::read_to_string(dir.join("bar.json")).unwrap(), foo);
    // Import of a stain called "Bar" is renamed apart too.
    let j = stains.import_text(&foo.replace("Foo", "Bar")).unwrap();
    assert_eq!(slug(&stains.list()[j].name), "bar-2");
    // Both survive a re-read.
    assert_eq!(Stains::at(&dir).list().len(), 3);
    rejects("Foo's file replaced", || {
        assert_ne!(std::fs::read_to_string(dir.join("bar.json")).unwrap(), foo)
    });
    // Export does not replace a file either.
    assert!(stains.export_to(n, &dir.join("bar.json")).is_err());
    assert_eq!(std::fs::read_to_string(dir.join("bar.json")).unwrap(), foo);
    let _ = std::fs::remove_dir_all(&dir);
}
