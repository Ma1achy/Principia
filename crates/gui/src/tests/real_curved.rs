//! Curved charts, their mappings and the links on the real engine: the Tilt section of a curved chart tilts into the
//! chart's hidden coordinates and re-integrates; a physical-quantity axis's mapping is one undoable edit that changes
//! the field; the Decoder window's Apply sends the links as one undoable edit and the field decodes with them. Each
//! pass criterion is written above its test, before it was run.

use engine::contract::interface::EngineInterface;
use engine::contract::links::{switched, Block};
use engine::contract::sim_config::{ChartTilt, Links, Mapping, SimConfig, TiltMap};
use engine::field::{Cpu, Field};
use engine::outcome_presets::Preset;

use super::support::{frame_texts, headless, rejects, state};
use crate::app::App;
use crate::explore::manifold_view::curved_tilt::{self, mapping_edit, tilt_edit};
use crate::real::compute;
use crate::side::{EngineSide, RealSide};
use crate::windows::decoder::{apply_edit, Draft};

/// The field of `sim`, `8 × 8`, on the CPU.
fn field(sim: &SimConfig) -> Field {
    compute(&Cpu, sim, [8, 8]).expect("a field")
}

/// The real engine side opened on `sim`.
fn real(sim: SimConfig) -> RealSide {
    RealSide::new(sim, state(0.0).1)
}

/// The real app opened on `sim`.
fn app(sim: SimConfig) -> App<RealSide> {
    let (_, render) = state(0.0);
    App::new(RealSide::new(sim, render), crate::tests::support::FORMAT)
}

// Pass criterion, written before the run: the shape sphere's Tilt section is the curved chart's (its note shown, the
// `τ₁` target a momentum control by default), and a 20° tilt into `z_μ1` sent through the panel's edit is one history
// entry, its key holding the tilt about the view's centre, and changes the field. Controls: the latent chart's Tilt
// section (no note) fails the panel check, and a 0° "tilt" (no edit) fails the field check.
fn check_panel(texts: &[String]) {
    assert!(
        texts.iter().any(|t| t == curved_tilt::NOTE),
        "no curved Tilt section"
    );
    assert!(
        texts.iter().any(|t| t == "z_q0"),
        "the first target is not z_q0"
    );
}

fn check_tilt_reintegrates(tau1: f64) {
    let sim = Preset::ShapeSphere.sim();
    let mut side = real(sim.clone());
    let before = side.engine().snapshot();
    let to = ChartTilt {
        tau1,
        tau2: 0.0,
        map: TiltMap::Sheet,
        x: 6,
        y: 6,
        pivot: [0.0; 2],
    };
    if let Some(edit) = tilt_edit(&sim, to) {
        side.engine().set_field(edit);
    }
    let after = side.engine().snapshot();
    assert_eq!(
        after.sim.chart.id.tilt().map(|t| t.pivot),
        Some(sim.chart.window.centre),
        "the tilt is not held about the view's centre"
    );
    assert_eq!(
        after.history.undo_depth,
        before.history.undo_depth + 1,
        "not one history entry"
    );
    assert!(
        field(&after.sim).outcomes != field(&sim).outcomes,
        "the figure did not change"
    );
}

#[test]
fn real_tilt_every_chart() {
    let texts = frame_texts(&mut headless(), &mut app(Preset::ShapeSphere.sim()));
    check_panel(&texts);
    check_tilt_reintegrates(20.0);
    let latent = frame_texts(&mut headless(), &mut app(state(0.0).0));
    rejects("the latent chart's Tilt section", || check_panel(&latent));
    rejects("a 0° tilt, which sends no edit", || {
        check_tilt_reintegrates(0.0)
    });
}

// Pass criterion, written before the run: on (L_z, E) switching the horizontal (L_z) axis to linear is one history
// entry that changes the sim key and the field, and one undo restores the warped key. Control: the same check on an
// edit to the mapping the axis already has (none sent) fails.
fn check_mapping(to: Mapping) {
    let sim = Preset::LzEnergy.sim();
    let mut side = real(sim.clone());
    let depth = side.engine().snapshot().history.undo_depth;
    if let Some(edit) = mapping_edit(&sim, 0, to) {
        side.engine().set_field(edit);
    }
    let after = side.engine().snapshot();
    assert_eq!(after.history.undo_depth, depth + 1, "not one history entry");
    assert_ne!(after.sim, sim, "the sim key did not change");
    assert!(
        field(&after.sim).outcomes != field(&sim).outcomes,
        "the switch did not re-integrate"
    );
    side.engine().undo();
    assert_eq!(
        side.engine().snapshot().sim,
        sim,
        "undo did not restore the warp"
    );
}

#[test]
fn energy_axis_mapping_control() {
    check_mapping(Mapping::Linear);
    rejects("the mapping the axis already has", || {
        check_mapping(Mapping::Warped)
    });
}

/// The links with the mass block on stick-breaking: off the default, and at the start chart's zero mass logits a
/// different set of masses (softmax of equal logits is equal masses; stick-breaking's is not).
fn stick_breaking() -> Links {
    let mut l = Links::defaults();
    *Block::Mass.of_mut(&mut l) = switched(Block::Mass.of(&l), "stick_breaking");
    l
}

// Pass criterion, written before the run: on the real engine, the Decoder window's Apply with stick-breaking staged
// sends one edit, one history entry, after which the sim key's links are the staged ones and the field differs from
// the default links' field. Control: Revert (nothing staged) sends nothing and fails.
fn check_apply(staged: bool) {
    let mut sim = state(0.0).0;
    sim.horizon.t = Preset::LzEnergy.horizon();
    let mut side = real(sim.clone());
    let depth = side.engine().snapshot().history.undo_depth;
    let mut draft = Draft::default();
    if staged {
        draft.stage(stick_breaking(), &sim.links);
    }
    if let Some(edit) = apply_edit(&draft) {
        side.engine().set_field(edit);
    }
    let after = side.engine().snapshot();
    assert_eq!(
        after.history.undo_depth,
        depth + 1,
        "Apply is not one history entry"
    );
    assert_eq!(
        after.sim.links,
        stick_breaking(),
        "the links were not applied"
    );
    assert!(
        field(&after.sim).outcomes != field(&sim).outcomes,
        "the field is decoded with the default links"
    );
}

#[test]
fn decoder_real_engine() {
    check_apply(true);
    rejects("Revert: nothing staged, nothing sent", || {
        check_apply(false)
    });
}
