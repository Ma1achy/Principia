//! The golden scenes of the debug checks that need samples of their own, not the showcase's (`crate::golden_scene`):
//! `drift-shape`'s, the drift max-vs-final view of each quantity over [`DRIFT_SHAPES`]; and `substep-heatmap`'s, the
//! interval steps of one marched picture at each landing of [`HEATMAP_LANDINGS`].

use std::sync::OnceLock;

use engine::field::interval_steps::Counted;
use engine::field::{Cancel, Cpu, FieldBackend, Kept, Stored};
use engine::synthetic::Synthetic;
use kernel::payload::{angular_momentum_z, hamiltonian};

use render::raster::Grid;

use crate::golden_scene::{context, row_scene, Colouring, DebugCase, Scene};
use crate::three_arm::zero_view;

/// The scenes, by name.
pub const NAMES: [&str; 5] = [
    "drift_shape_energy",
    "drift_shape_lz",
    "substep_heatmap_10",
    "substep_heatmap_11",
    "substep_heatmap_14",
];

/// The landings of the `substep-heatmap` scenes, `Δ_sync` = 0.125 apart: `t` = 1.25, 1.375 and 1.75, as the first
/// encounters that pass and do not collide move inward from the picture's top and bottom edges.
pub const HEATMAP_LANDINGS: [u32; 3] = [10, 11, 14];

/// The samples across and up of the `substep-heatmap` scenes.
pub const HEATMAP_SIZE: usize = 20;

/// `name`'s scene, or why not.
pub fn scene(name: &str) -> Result<Scene, String> {
    match name {
        "drift_shape_energy" => drift_shape(NAMES[0], 0),
        "drift_shape_lz" => drift_shape(NAMES[1], 1),
        "substep_heatmap_10" => heatmap(NAMES[2], &marched(HEATMAP_LANDINGS[0])?),
        "substep_heatmap_11" => heatmap(NAMES[3], &marched(HEATMAP_LANDINGS[1])?),
        "substep_heatmap_14" => heatmap(NAMES[4], &marched(HEATMAP_LANDINGS[2])?),
        _ => Err(format!(
            "no check scene `{name}`; the scenes are {}",
            NAMES.join(", ")
        )),
    }
}

/// The `drift-shape` scenes' samples, each its current drift and its latched maximum: secular, the maximum the drift;
/// nearly so; three spikes, most and all of each recovered; a latch below its drift, which no march writes; none latched;
/// and a maximum past f16's range, stored as its greatest finite value. The energy takes them in this order and `L_z` in
/// reverse, so neither quantity's picture is the other's.
pub const DRIFT_SHAPES: [(f32, f32); 8] = [
    (0.0625, 0.0625),
    (-0.058, 0.0625),
    (0.031, 0.0625),
    (-0.0011, 0.0625),
    (0.0, 0.0625),
    (0.0625, 0.031_25),
    (0.0, 0.0),
    (0.0625, f32::INFINITY),
];

/// The scene of [`DRIFT_SHAPES`] through the drift max-vs-final view at `quantity`, 0 the energy, 1 `L_z`: one state,
/// its `E_0` and `Lz_0` placed so that its drifts are the table's.
fn drift_shape(name: &'static str, quantity: usize) -> Result<Scene, String> {
    static CASES: OnceLock<[DebugCase; 2]> = OnceLock::new();
    let cases = CASES.get_or_init(|| {
        [("energy", 0.0), ("lz", 1.0)].map(|(name, quantity)| DebugCase {
            name: format!("drift_shape_{name}"),
            id: "debug/accumulators/drift_max_vs_final".to_owned(),
            params: vec![("u_quantity".to_owned(), vec![quantity])],
            nudge: 0,
        })
    });
    let r = [[0.6f32, -0.2], [-0.45, 0.55], [-0.15, -0.35]];
    let p = [[0.1f32, 0.3], [-0.25, -0.05], [0.15, -0.25]];
    let m = [0.4f32, 0.35, 0.25];
    let (e, l) = (hamiltonian(r, p, m), angular_momentum_z(r, p));
    let mut s = row_scene(name, 8, Colouring::Debug(&cases[quantity]))?;
    let reversed = DRIFT_SHAPES.into_iter().rev();
    for (i, ((de, e_max), (dl, l_max))) in (0u32..).zip(DRIFT_SHAPES.into_iter().zip(reversed)) {
        s.set
            .sample(i)
            .r(r)
            .p(p)
            .E_0(e - de)
            .Lz_0(l - dl)
            .times(1000, 0)
            .drift_max(e_max, l_max);
        let ic = s.set.ic(i);
        (ic.m0, ic.m1, ic.m2) = (m[0], m[1], m[2]);
    }
    Ok(s)
}

/// The capture's view, `z_α × z_β` with every other coordinate 0, marched to landing `k` with its interval steps.
pub fn marched(k: u32) -> Result<Stored, String> {
    let mut kept = Counted::new(
        Cpu.kept(&zero_view(10.0), [HEATMAP_SIZE; 2], 0)
            .ok_or("the CPU keeps its march")?
            .map_err(|e| e.to_string())?,
    );
    kept.to(Some(k), &Cancel::new())
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "a march nothing cancelled".to_owned())
}

/// `stored`'s picture through the interval steps' view, a sample to a block of pixels.
pub fn heatmap(name: &'static str, stored: &Stored) -> Result<Scene, String> {
    static CASE: OnceLock<DebugCase> = OnceLock::new();
    let case = CASE.get_or_init(|| DebugCase {
        name: "substep_heatmap".to_owned(),
        id: "debug/accumulators/interval_steps".to_owned(),
        params: Vec::new(),
        nudge: 0,
    });
    let grid =
        Grid::new(stored.field.size.map(|n| n as u32), 1, 0, 1).map_err(|e| e.to_string())?;
    let mut set = Synthetic::flat(grid, 0);
    let steps = stored.steps.as_ref().ok_or("the march counted no steps")?;
    for (i, (record, &n)) in (0u32..).zip(stored.records.iter().zip(steps)) {
        set.set_record(i, record).set_steps(i, n);
    }
    Ok(Scene {
        name,
        set,
        context: context(grid),
        colouring: Colouring::Debug(case),
    })
}
