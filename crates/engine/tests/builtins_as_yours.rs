//! The built-ins prove the path (node SDK §4): the shipped sources removed, the same files given as a user's folder, and
//! what the engine shows is what it showed.
//!
//! Pass criterion, written before the run: with the registry holding nothing the build ships, and the folder holding
//! each shipped file under its own id (the one added line `// @id <id>`), every one of these is equal to what the
//! shipped registry gives, field by field:
//! - the library: each row's id, slot, name, locked flag, graph and description (its inspector's controls, ports and
//!   glyph);
//! - the legend key each row's out-port gives;
//! - each row's WGSL as written, but for the added line;
//! - the code every library graph and every preset assembles to, which is the picture: the same code draws the same
//!   pixels;
//! - the presets' graphs, and the outcome palette read from the folder's entries.
//!
//! Control: the folder lacks `combiner/multiply`, the one file a preset names by id and nothing else holds; the
//! check must then fail.

use std::path::{Path, PathBuf};

use engine::contract::legend::out_key;
use engine::contract::stain::assembled::{assemble, library, node_source, Tier};
use engine::contract::stain::folder::{Choices, Disk, Folder, Limits};
use engine::contract::stain::preset;
use render::registry::{self, Entry};
use validation::negative_control;

/// Everything the editor and the pictures read from the registry, as text, so two worlds compare field by field.
fn observed() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut put = |what: String, value: String| out.push((what, value));
    match library() {
        Err(why) => put("library".into(), format!("refused: {why}")),
        Ok(rows) => {
            put(
                "library ids".into(),
                rows.iter()
                    .map(|r| r.id.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            for r in &rows {
                put(
                    format!("row {}", r.id),
                    format!(
                        "{:?} {} {} {} {:?} {:?}",
                        r.slot, r.name, r.debug, r.locked, r.graph, r.description
                    ),
                );
                put(
                    format!("legend {}", r.id),
                    format!("{:?}", out_key(&r.description.name, &r.description.out)),
                );
                let source = node_source(
                    r.slot,
                    &engine::contract::stain::graph::Occupant::Named(r.name.clone()),
                )
                .map(|s| s.map(|s| without_id(&s)))
                .map_err(|e| e.to_string());
                put(format!("source {}", r.id), format!("{source:?}"));
                if let Some(g) = &r.graph {
                    put(
                        format!("picture {}", r.id),
                        format!("{:?}", assemble(g, Tier::FULL).map(|a| plain(&a.code))),
                    );
                }
            }
        }
    }
    match preset::library() {
        Err(why) => put("presets".into(), format!("refused: {why}")),
        Ok(presets) => {
            for p in presets {
                put(
                    format!("preset {}", p.id),
                    format!("{:?} {:?} {:?}", p.name, p.section, p.graph),
                );
                put(
                    format!("picture preset {}", p.id),
                    format!(
                        "{:?}",
                        assemble(&p.graph, Tier::FULL).map(|a| plain(&a.code))
                    ),
                );
            }
        }
    }
    put(
        "outcome palette".into(),
        format!(
            "{:?}",
            registry::registry()
                .map_err(|e| e.to_string())
                .and_then(|e| render::colour::outcome::find(&e))
                .map(|p| (p.name, without_id(&p.source)))
        ),
    );
    out
}

/// `code` without its empty lines: the assembler blanks each declaration line rather than removing it, so the author's
/// line numbers hold, and the one line `@id` adds is one more blank. WGSL ignores blank lines, so the picture is the
/// same.
fn plain(code: &str) -> String {
    code.lines()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A shipped file's text as the folder holds it: the added `@id` line, and nothing else.
fn with_id(id: &str, source: &str) -> String {
    format!("// @id {id}\n{source}")
}

/// `text` without the line [`with_id`] added.
fn without_id(text: &str) -> String {
    match text.strip_prefix("// @id ") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, r)| r).to_owned(),
        None => text.to_owned(),
    }
}

/// The folder: each shipped file but those in `leave_out`, written as a person's folder is, then read as the app reads
/// it, with nothing shipped.
fn folder_entries(dir: &Path, leave_out: &[&str]) -> Vec<Entry> {
    let shipped = registry::registry().expect("the shipped registry");
    for e in shipped
        .iter()
        .filter(|e| !leave_out.contains(&e.id.as_str()))
    {
        let file = dir.join(format!("{}.wgsl", e.id));
        std::fs::create_dir_all(file.parent().expect("a directory")).expect("a folder");
        std::fs::write(&file, with_id(&e.id, &e.source)).expect("a file");
    }
    registry::replaced_in(Vec::new(), || {
        let folder = Folder::scan(&Disk::new(dir), &Choices::new(), Limits::default());
        assert!(
            folder.problems().is_empty(),
            "the folder has problems: {:?}",
            folder.problems()
        );
        let mut entries: Vec<Entry> = folder.shaders().map(|s| s.entry.clone()).collect();
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        entries
    })
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("principia-m7-88-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The check: what the editor reads is the same shipped and as a user's folder, leaving out `leave_out`.
fn check_same(leave_out: &[&str]) {
    let dir = scratch(if leave_out.is_empty() { "all" } else { "left" });
    let shipped = observed();
    assert!(
        shipped.len() > 200,
        "the observation is nearly empty: {} entries",
        shipped.len()
    );
    let entries = folder_entries(&dir, leave_out);
    let yours = registry::replaced_in(entries, observed);
    let _ = std::fs::remove_dir_all(&dir);
    let differ: Vec<&str> = shipped
        .iter()
        .zip(&yours)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.0.as_str())
        .collect();
    assert!(
        differ.is_empty() && shipped.len() == yours.len(),
        "the library, inspectors, legends, pictures and presets differ with no shipped sources: {} of {} observations \
         (first: {:?}), {} against {}",
        differ.len(),
        shipped.len(),
        differ.iter().take(5).collect::<Vec<_>>(),
        shipped.len(),
        yours.len()
    );
}

#[test]
fn builtins_through_the_user_path_are_the_same() {
    check_same(&[]);
}

negative_control!(
    builtins_through_the_user_path_are_the_same,
    "a folder without the one file a preset names by id fails",
    expected = "differ with no shipped sources",
    check_same(&["combiner/multiply"])
);
