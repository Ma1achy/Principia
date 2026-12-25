//! The colour strip beside each stain of the library. The pass criteria:
//! - every row of the library has a strip, and it is what its own graph gives;
//! - a stain whose colour is shaded by a value fades, and one that is not does not;
//! - an edit of the colours it is made of moves the strip.
//!
//! And where the parts of a stain are: every shader a node can be given is in the add menu, and none is a row of the
//! library.
//!
//! And what Edit WGSL opens on: no shipped shader's text cites a document or a ruling by its id.

use engine::contract::render_state::{NodeKind, Occupant, StainGraph};
use engine::contract::stain::assembled::node_source;
use engine::contract::stain::preset::{self, Section};

use super::support::rejects;
use crate::stain::catalogue::catalogue;
use crate::stain::key;
use crate::stain::picture::Picture;

fn preset(id: &str) -> StainGraph {
    preset::graph(Section::Production, id).expect("a preset")
}

fn check_rows(of: &dyn Fn(&StainGraph) -> Option<Picture>) {
    let c = crate::mock::stain::content(&preset("outcome"));
    let mut rows = 0;
    for row in c.library.iter().flat_map(|g| &g.rows) {
        let want = of(&c.graphs[row.place]);
        assert!(want.is_some(), "{}: no strip", row.name);
        assert_eq!(row.key, want, "{}: another's strip", row.name);
        rows += 1;
    }
    assert!(rows > 80, "{rows} rows");
}

#[test]
fn every_stain_of_the_library_has_its_own_strip() {
    check_rows(&key::of);
    let one = key::of(&preset("outcome"));
    rejects("one strip for every stain", || check_rows(&|_| one.clone()));
}

#[test]
fn a_strip_fades_where_a_value_shades_the_colour() {
    let fades = |id: &str| matches!(key::of(&preset(id)), Some(Picture::Fade(_)));
    let check = |shaded: &str, flat: &str| {
        assert!(fades(shaded), "{shaded} does not fade");
        assert!(!fades(flat), "{flat} fades");
    };
    check("outcome_time", "outcome");
    check("outcome_ftle", "ftle");
    check("chazy_final_energy", "outcome");
    check("chazy_structure_energy", "outcome");
    check("chazy_when_decided", "outcome");
    check("chazy_just_changed", "outcome");
    rejects("a flat colour that fades", || check("outcome", "ftle"));
}

#[test]
fn a_strip_follows_an_edit_of_its_colours() {
    let g = preset("ftle");
    let map = g.nodes().find(|n| n.kind == NodeKind::Map).expect("a map");
    let check = |uniform: &str, value: f64| {
        let mut edited = g.clone();
        edited
            .set_param(map.id, uniform, vec![value])
            .expect("a value");
        assert_ne!(edited, g);
        assert_ne!(key::of(&edited), key::of(&g), "{uniform}");
    };
    check("ramp", 9.0);
    rejects("an edit that is of no colour", || check("compaction", 1.0));
}

#[test]
fn the_parts_of_a_stain_are_in_the_add_menu_and_not_in_the_library() {
    let g = preset("outcome");
    let c = crate::mock::stain::content(&g);
    let menu = crate::stain::palette::entries(&c);
    let parts: Vec<&Occupant> = c.choices.iter().map(|c| &c.occupant).collect();
    assert!(parts.len() > 40, "{}", parts.len());
    let check = |menu: &[crate::stain::palette::Entry]| {
        for part in &parts {
            assert!(menu.iter().any(|e| e.occupant == **part), "{part:?}");
        }
    };
    check(&menu);
    // The last entry is the reroute, which holds nothing.
    rejects("a part left out", || check(&menu[..menu.len() - 2]));
    let whole =
        |g: &StainGraph| g.nodes().any(|n| n.kind == NodeKind::Out) && !g.wires().is_empty();
    assert!(catalogue().tables.graphs.iter().all(whole));
    rejects("a node by itself", || {
        let mut one = StainGraph::new();
        one.add(NodeKind::Map, parts[0].clone()).expect("a node");
        assert!(whole(&one))
    });
}

/// The first id of a document in `text`: `R-`, `RQ-`, `REQ-` or `TASK-` at the start of a word, then a digit or a
/// capital.
fn cited(text: &str) -> Option<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|word| {
            ["R-", "RQ-", "REQ-", "TASK-"].iter().any(|p| {
                let rest = word.strip_prefix(p).and_then(|r| r.chars().next());
                rest.is_some_and(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
            })
        })
}

/// Every shader Edit WGSL can open on, by name: each one a node can be given, and each of a library stain's nodes.
fn editable() -> Vec<(String, String)> {
    let c = crate::mock::stain::content(&preset("outcome"));
    let mut out: Vec<(String, String)> = Vec::new();
    for choice in catalogue().tables.choices.iter() {
        out.push((choice.name.to_owned(), choice.source.clone()));
    }
    for g in c.graphs.iter() {
        for n in g.nodes() {
            if let Ok(Some(source)) = node_source(n.kind, &n.occupant) {
                out.push((format!("{:?}", n.occupant), source));
            }
        }
    }
    out
}

#[test]
fn the_shaders_edit_wgsl_opens_on_cite_no_ids() {
    let check = |shaders: &[(String, String)]| {
        assert!(shaders.len() > 200, "{} shaders", shaders.len());
        for (name, text) in shaders {
            assert_eq!(cited(text), None, "{name} cites an id");
        }
    };
    let mut shaders = editable();
    check(&shaders);
    shaders[0].1.push_str("// The guard (R-436).\n");
    rejects("a header with an id", || check(&shaders));
}

/// Every wire of every library stain fits the pin it is on: a wire that does not is read as no input, and a maths node
/// without one of its inputs leaves the stain blank.
#[test]
fn every_stain_of_the_library_is_wired_without_a_problem() {
    let check = |name: &str, g: &StainGraph| {
        assert_eq!(
            crate::stain::status::misfits(g),
            Vec::<String>::new(),
            "{name}"
        );
    };
    let c = crate::mock::stain::content(&preset("outcome"));
    for row in c.library.iter().flat_map(|g| &g.rows) {
        check(row.name, &c.graphs[row.place]);
    }
    rejects("a field on a pin that takes a value", || {
        let mut g = StainGraph::new();
        let field = Occupant::Field("t_end_fraction".into());
        let from = g.add(NodeKind::Source, field).expect("a source");
        let remap = Occupant::Named("remap".into());
        let to = g.add(NodeKind::Math, remap).expect("a node");
        g.connect(from, to, 0).expect("a wire");
        check("a remap", &g);
    });
}
