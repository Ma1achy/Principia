//! The golden scenes of the debug checks that need samples of their own, not the showcase's (`crate::golden_scene`):
//! `drift-shape`'s, the drift max-vs-final view of each quantity over [`DRIFT_SHAPES`].

use std::sync::OnceLock;

use kernel::payload::{angular_momentum_z, hamiltonian};

use crate::golden_scene::{row_scene, Colouring, DebugCase, Scene};

/// The scenes, by name.
pub const NAMES: [&str; 2] = ["drift_shape_energy", "drift_shape_lz"];

/// `name`'s scene, or why not.
pub fn scene(name: &str) -> Result<Scene, String> {
    match name {
        "drift_shape_energy" => drift_shape(NAMES[0], 0),
        "drift_shape_lz" => drift_shape(NAMES[1], 1),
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
