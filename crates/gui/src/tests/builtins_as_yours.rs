//! The library the editor lists with the shipped sources removed and the same files given as a user's folder.
//!
//! Pass criterion, written before the run: the library's groups and rows, each row's graph, the shaders a node can be
//! given (their slot, occupant, name, source but for the added `// @id` line, and where each is from) and the
//! problems list are equal to the shipped build's, field by field. What each inspector draws is the description of the
//! node's source (`engine`'s `builtins_as_yours`), which is equal there.
//!
//! Control: the folder lacks `combiner/multiply`, which a preset names; the tables must then differ.

use std::path::PathBuf;

use super::support::rejects;
use engine::contract::stain::folder::{Choices, Disk, Folder, Limits};
use engine::render::registry::{self, Entry};

use crate::stain::catalogue::{build, Catalogue};

/// The tables as text, the one added line taken out of each source.
fn observed(c: &Catalogue) -> Vec<String> {
    let t = &c.tables;
    let mut out = vec![
        format!("{:?}", t.groups),
        format!("{}", t.modes),
        format!("{:?}", t.graphs),
    ];
    for choice in t.choices.iter() {
        out.push(format!(
            "{:?} {:?} {} {} {}",
            choice.slot,
            choice.occupant,
            choice.name,
            without_id(&choice.source),
            choice.from
        ));
    }
    out.push(format!("problems {:?}", c.problems));
    out
}

fn without_id(text: &str) -> String {
    match text.strip_prefix("// @id ") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, r)| r).to_owned(),
        None => text.to_owned(),
    }
}

/// The folder: each shipped file but those in `leave_out`, each with its `@id` line, read with nothing shipped.
fn folder_entries(dir: &PathBuf, leave_out: &[&str]) -> Vec<Entry> {
    for e in registry::registry()
        .expect("the shipped registry")
        .iter()
        .filter(|e| !leave_out.contains(&e.id.as_str()))
    {
        let file = dir.join(format!("{}.wgsl", e.id));
        std::fs::create_dir_all(file.parent().expect("a directory")).expect("a folder");
        std::fs::write(&file, format!("// @id {}\n{}", e.id, e.source)).expect("a file");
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

fn check_same(leave_out: &[&str]) {
    let dir = crate::tests::scratch_path::unique(
        None,
        format!(
            "principia-m7-88-gui-{}-{}",
            leave_out.len(),
            std::process::id()
        ),
    );
    let _ = std::fs::remove_dir_all(&dir);
    let shipped = observed(&build());
    assert!(
        shipped.len() >= 10 && shipped[0].len() > 4000,
        "the observation is nearly empty: {} lines, groups {} bytes",
        shipped.len(),
        shipped[0].len()
    );
    let entries = folder_entries(&dir, leave_out);
    let yours = registry::replaced_in(entries, || observed(&build()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        shipped == yours,
        "the library tables differ with no shipped sources: {} against {} lines, first differing: {:?}",
        shipped.len(),
        yours.len(),
        shipped.iter().zip(&yours).position(|(a, b)| a != b)
    );
}

#[test]
fn the_library_is_the_same_with_the_shipped_files_as_yours() {
    check_same(&[]);
    rejects("a folder without the one file a preset names by id", || {
        check_same(&["combiner/multiply"]);
    });
}
