//! A Chart position node's "Chart" choice and the view chart the host writes reach the assembled code: the production
//! State map, its node set to each target and view, assembles with that target's projection placed.
//!
//! **The criterion**, written before the first run: for the shape sphere, each view chart code 1 to 4, and code 0 (a
//! chart with no projection), the assembled source places exactly the chosen target's generated section (its
//! `fp_<section>_uniforms`), none for code 0 or the sphere, and `CHART_POSITION_SPHERE` is true exactly for the sphere.
//! (Corrected after the first run: the sphere places no section, its n̂ being the fragment's own.)
//!
//! **Control**, which must fail: the choice set on no node, so the node keeps its declared default.

use engine::contract::stain::chart_position::{
    is_source, resolve, Resolved, TARGET_SPHERE, TARGET_VIEW,
};
use engine::stain::{Occupant, StainGraph};
use render::assemble::{assemble, Tier};
use validation::negative_control;

/// The sections a target can place, as the generated projection names them.
const SECTIONS: [&str; 5] = [
    "latent",
    "invariant_le",
    "invariant_lk",
    "mass_simplex",
    "shape_sphere",
];

/// The production State map.
fn state_map() -> StainGraph {
    engine::contract::stain::preset::library()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|p| p.id == "state_map")
        .expect("the State map preset")
        .graph
}

/// The State map assembled with its Chart position node at `target` and `view`, the choice set where `set`.
fn placed(target: u32, view: u32, set: bool) -> (Vec<&'static str>, bool) {
    let mut g = state_map();
    let ids: Vec<_> = g
        .nodes()
        .filter(|n| matches!(&n.occupant, Occupant::Named(name) if is_source(name)))
        .map(|n| n.id)
        .collect();
    assert_eq!(ids.len(), 1, "one Chart position node");
    if set {
        g.set_param(ids[0], "target", vec![f64::from(target)])
            .unwrap_or_else(|e| panic!("{e:?}"));
        g.set_param(ids[0], "view", vec![f64::from(view)])
            .unwrap_or_else(|e| panic!("{e:?}"));
    }
    let stain = g.lower().unwrap_or_else(|e| panic!("{e:?}"));
    let source = assemble(&stain, Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"))
        .source;
    let sections = SECTIONS
        .into_iter()
        .filter(|s| source.contains(&format!("fp_{s}_uniforms")))
        .collect();
    (
        sections,
        source.contains("const CHART_POSITION_SPHERE: bool = true;"),
    )
}

fn check(set: bool) {
    let mut cases = vec![(TARGET_SPHERE, 1)];
    cases.extend((0..=4).map(|v| (TARGET_VIEW, v)));
    for (target, view) in cases {
        let want: Vec<&str> = match resolve(target, view) {
            Resolved::Chart(t) => vec![t.section()],
            // The sphere's n̂ is the fragment's own: it places no chart's section, only the flag.
            Resolved::Sphere | Resolved::None => vec![],
        };
        let (got, sphere) = placed(target, view, set);
        assert_eq!(
            got, want,
            "target {target}, view {view}: the placed projection is not the chosen one"
        );
        assert_eq!(
            sphere,
            target == TARGET_SPHERE,
            "target {target}, view {view}: the sphere flag"
        );
    }
}

#[test]
fn chart_position_choice_reaches_the_code() {
    check(true);
}

negative_control!(
    chart_position_choice_reaches_the_code,
    "the choice set on no node: the node keeps its declared default's chart",
    expected = "the placed projection is not the chosen one",
    check(false)
);
