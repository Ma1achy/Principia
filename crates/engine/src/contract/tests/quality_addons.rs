//! The Potato and Low tiers' add-ons, `quality.spread_copy` and `quality.ftle`, and the checkerboard's states,
//! `quality.checkerboard`, on the sim key.
//!
//! - `addons_on_the_sim_key`: each add-on changes the `SimConfig` and its canonical text, and the ViewState record
//!   carries it through an export and a restore. Controls: a restore that drops the quality group; a record whose
//!   quality group is written at its default.
//! - `addons_on_the_quad_key`: no add-on and no checkerboard state changes any copy's quad key, since no march reads
//!   them (spread copy is the copy count, each copy its own key; the checkerboard picks a texel's landing, never its
//!   record), so a change of the setting invalidates no quad, and copy 1 is a key apart from copy 0. Control: a key that keeps the
//!   quality group.

use crate::contract::canonical;
#[cfg(feature = "controls")]
use crate::contract::keys::SimKey;
use crate::contract::sim_config::{
    Chart, Checkerboard, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane,
    Quality, SimConfig, Slice, SliceFrame, Window, Z_Q3,
};
use crate::contract::view_state::{export, restore};
use crate::quadtree::cache::{QuadKey, Source};
use crate::quadtree::Quad;

/// The skeleton's sim key with `quality`.
fn sim(quality: Quality) -> SimConfig {
    SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            id: Default::default(),
            mapping: Default::default(),
            lz_star: None,
        },
        plane: Plane {
            z0: [0.0; 8],
            q1: std::array::from_fn(|i| if i == 0 { 1.0 } else { 0.0 }),
            q2: std::array::from_fn(|i| if i == 1 { 1.0 } else { 0.0 }),
        },
        slice: Slice {
            frame: SliceFrame::along(Z_Q3),
        },
        lock: Lock {
            locked: false,
            z_locked: [0.0; 8],
        },
        links: Links::defaults(),
        integrator: Integrator::default(),
        kernel_variant: KernelVariant::Physics,
        fast_math: Default::default(),
        horizon: Horizon::at(50.0),
        collision: Collision::default(),
        escape: Default::default(),
        quality,
    }
}

/// Each add-on alone, and each checkerboard state past the default, with its name.
fn each() -> [(&'static str, Quality); 4] {
    [
        (
            "spread copy",
            Quality {
                spread_copy: true,
                ..Quality::default()
            },
        ),
        (
            "FTLE",
            Quality {
                ftle: true,
                ..Quality::default()
            },
        ),
        (
            "checkerboard motion only",
            Quality {
                checkerboard: Checkerboard::MotionOnly,
                ..Quality::default()
            },
        ),
        (
            "checkerboard off",
            Quality {
                checkerboard: Checkerboard::Off,
                ..Quality::default()
            },
        ),
    ]
}

/// Each add-on changes the sim key and its text, and `round` (a save and a load of the view) gives it back.
fn check_sim_key(round: &dyn Fn(&SimConfig) -> SimConfig) {
    let off = sim(Quality::default());
    for (name, quality) in each() {
        let on = sim(quality);
        assert_ne!(on, off, "the {name} add-on is not on the sim key");
        assert_ne!(
            canonical::to_string(&on).expect("canonical"),
            canonical::to_string(&off).expect("canonical"),
            "the {name} add-on is not in the sim key's text"
        );
        assert_eq!(
            round(&on),
            on,
            "the view record does not carry the {name} add-on"
        );
    }
}

fn saved_and_loaded(sim: &SimConfig) -> SimConfig {
    restore(&export(sim).expect("exports")).expect("restores")
}

#[test]
fn addons_on_the_sim_key() {
    check_sim_key(&saved_and_loaded);
}

validation::negative_control!(
    addons_on_the_sim_key,
    "a load that drops the quality group",
    expected = "the view record does not carry the spread copy add-on",
    check_sim_key(&|s| SimConfig {
        quality: Quality::default(),
        ..saved_and_loaded(s)
    })
);

validation::negative_control!(
    addons_on_the_sim_key_written_at_default,
    "a record whose quality group is written at its default",
    expected = "the view record does not carry the spread copy add-on",
    check_sim_key(&|s| saved_and_loaded(&SimConfig {
        quality: Quality::default(),
        ..s.clone()
    }))
);

/// The quad key of copy `copy` of the root quad under `anchor`.
type KeyOf = dyn Fn(&SimConfig, u32) -> QuadKey;

fn shipped(anchor: &SimConfig, copy: u32) -> QuadKey {
    QuadKey::of_copy(anchor, &Quad::root(16), Source::cpu(), copy)
}

/// No add-on or checkerboard state changes a copy's quad key, and copy 1 is keyed apart from copy 0.
fn check_quad_key(key: &KeyOf) {
    let off = sim(Quality::default());
    for (name, quality) in each() {
        let on = sim(quality);
        for copy in [0, 1] {
            assert_eq!(
                key(&on, copy),
                key(&off, copy),
                "the {name} add-on changes copy {copy}'s quad key"
            );
        }
        assert_ne!(key(&on, 1), key(&on, 0), "copy 1 shares copy 0's key");
    }
}

#[test]
fn addons_on_the_quad_key() {
    check_quad_key(&shipped);
}

validation::negative_control!(
    addons_on_the_quad_key,
    "a quad key that keeps the quality group",
    expected = "the spread copy add-on changes copy 0's quad key",
    check_quad_key(&|anchor, copy| {
        let mut k = shipped(anchor, copy);
        let mut config = k.sim.config().clone();
        config.quality = anchor.quality.clone();
        k.sim = SimKey::raw(config);
        k
    })
);
