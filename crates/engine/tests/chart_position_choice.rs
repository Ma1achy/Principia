//! A Chart position node's "Chart" choice and the view chart the host writes reach the assembled code: the production
//! State map, its node set to each target and view, assembles with that target's projection placed.
//!
//! **The criterion**, written before the first run: for the shape sphere, each view chart code 1 to 4, and code 0 (a
//! chart with no projection), the assembled source places exactly the chosen target's generated section (its
//! `fp_<section>_uniforms`), none for code 0 or the sphere, and `CHART_POSITION_SPHERE` is true exactly for the sphere.
//! (Corrected after the first run: the sphere places no section, its n̂ being the fragment's own.)
//!
//! **Control**, which must fail: the choice set on no node, so the node keeps its declared default.
//!
//! A curved view gives a target only where it is the bare chart: see [`view_target_only_on_the_bare_chart`].

use engine::contract::sim_config::{ChartTilt, Mapping, SimConfig, TiltMap};
use engine::contract::stain::chart_position::{
    is_source, resolve, view_target, Resolved, TARGET_SPHERE, TARGET_VIEW,
};
use engine::outcome_presets::Preset;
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

/// `sim` tilted 20° into its hidden coordinate `x`, about the centre of the chart's square.
fn tilted(sim: &SimConfig, x: u32) -> SimConfig {
    let t = ChartTilt {
        tau1: 20.0,
        tau2: 0.0,
        map: TiltMap::Sheet,
        x,
        y: x,
        pivot: [0.5, 0.5],
    };
    let mut s = sim.clone();
    s.chart.id = s.chart.id.with_tilt(Some(t)).expect("a curved chart");
    s
}

/// Each view gives no projection target.
fn check_no_target(views: &[(&str, SimConfig)]) {
    for (name, sim) in views {
        assert_eq!(
            view_target(sim).code,
            0,
            "{name}: a view off the bare chart gave a projection target"
        );
    }
}

/// The bare `(L_z, E)` and mass-simplex views.
fn bare() -> Vec<(&'static str, SimConfig)> {
    vec![
        ("(L_z, E)", Preset::LzEnergy.sim()),
        ("mass simplex", Preset::RotatingSimplex.sim()),
    ]
}

/// **The criterion**, written before the first run: the bare `(L_z, E)` and mass-simplex views give their charts as
/// the target; each tilted, and `(L_z, E)` with either axis linear, gives none (code 0), the View frame having no
/// window in the bare chart for a view whose pixels are off its `(u, v)`.
///
/// **Control**, which must fail: the bare views, which do give a target.
#[test]
fn view_target_only_on_the_bare_chart() {
    for (name, sim) in bare() {
        assert_ne!(
            view_target(&sim).code,
            0,
            "{name}: the bare view gave no target"
        );
    }
    let lz = Preset::LzEnergy.sim();
    let mut linear_e = lz.clone();
    linear_e.chart.mapping = [Mapping::Warped, Mapping::Linear];
    let mut linear_lz = lz.clone();
    linear_lz.chart.mapping = [Mapping::Linear, Mapping::Warped];
    check_no_target(&[
        ("(L_z, E) tilted", tilted(&lz, 0)),
        (
            "mass simplex tilted",
            tilted(&Preset::RotatingSimplex.sim(), 3),
        ),
        ("(L_z, E), E linear", linear_e),
        ("(L_z, E), L_z linear", linear_lz),
    ]);
}

negative_control!(
    view_target_only_on_the_bare_chart,
    "the bare views, which give their charts as the target",
    expected = "a view off the bare chart gave a projection target",
    check_no_target(&bare())
);
