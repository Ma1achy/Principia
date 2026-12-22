//! The parity suite's scenes: fixed starts, `fixtures/gates/parity_fixtures/scenes.json`, each marked regular or
//! chaotic, and the measurement that holds the marks.
//!
//! **The marks** are read from the CPU's f64 march alone, under both pairs, never from an arm under test. Every
//! coordinate of the start is moved by `±δ` of the start's largest position or momentum, 24 marches:
//! - **regular**: at `δ = 1e-4`, over a thousand f32 ulps, every one ends in the scene's own class within one landing of
//!   its `t_end`, so an f32 march's rounding cannot move the end;
//! - **chaotic**: at `δ = 1e-6`, some sixteen f32 ulps, at least one ends in another class or further than a landing off.
//!
//! A mark is a pair's own: `none` × KDK resolves no close encounter, so a fall that is regular under the default pair can
//! be chaotic under it. A start that is neither under one of them is no scene.

use std::path::Path;

use engine::contract::sim_config::SimConfig;
use engine::flat_grid::Slots;
use kernel::decode::Ic;
use kernel::stage::survey::{record_words, state_words};
use serde::Deserialize;

use crate::three_arm::{cpu_f64_of, landing_ticks, Case, End, Occupant};

/// The scene file, under the workspace root.
pub const FILE: &str = "fixtures/gates/parity_fixtures/scenes.json";

/// The horizon every scene is marched to.
pub const T: f64 = 50.0;

/// The move a regular scene's end survives, over the start's largest component.
pub const REGULAR: f64 = 1e-4;

/// The move that changes a chaotic scene's end.
pub const CHAOTIC: f64 = 1e-6;

/// What a scene's end does when its start moves (the module's note).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    /// It stays.
    Regular,
    /// It changes at a move of a few ulps.
    Chaotic,
}

/// One start and its marks.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Its name.
    pub name: String,
    /// What it is and where it comes from.
    pub about: String,
    /// Its mark under the default pair.
    pub default: Mark,
    /// Its mark under `none` × KDK.
    pub none_kdk: Mark,
    /// The masses.
    pub m: [f32; 3],
    /// The positions.
    pub r: [[f32; 2]; 3],
    /// The momenta.
    pub p: [[f32; 2]; 3],
}

impl Scene {
    /// Its mark under `occupant`.
    pub fn mark(&self, occupant: Occupant) -> Mark {
        match occupant {
            Occupant::Default => self.default,
            Occupant::NoneKdk => self.none_kdk,
        }
    }

    /// The start, as every arm reads it.
    pub fn ic(&self) -> Ic<f32> {
        Ic {
            m: self.m,
            r: self.r,
            p: self.p,
        }
    }

    /// The start widened.
    pub fn ic64(&self) -> Ic<f64> {
        widen(&self.ic())
    }
}

/// `ic` widened.
pub fn widen(ic: &Ic<f32>) -> Ic<f64> {
    Ic {
        m: ic.m.map(f64::from),
        r: ic.r.map(|v| v.map(f64::from)),
        p: ic.p.map(|v| v.map(f64::from)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "about")]
    _about: String,
    scenes: Vec<Scene>,
}

/// The scenes under the workspace root `root`.
pub fn load(root: &Path) -> Result<Vec<Scene>, String> {
    let path = root.join(FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: File = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file.scenes)
}

/// The scenes' march under `occupant`: a flat grid's 8 × 8 slots.
pub fn case(occupant: Occupant) -> Case {
    Case {
        occupant,
        t: T,
        n: 8,
    }
}

/// The scenes' sim key under `occupant`.
pub fn sim(occupant: Occupant) -> SimConfig {
    case(occupant).sim()
}

/// The scenes in turn over every slot of `case`'s grid, so each is marched in several lanes.
pub fn slots(case: &Case, scenes: &[Scene]) -> Slots {
    let key = case.key();
    let mut out = Slots::with_capacity(case.n * case.n);
    for i in 0..case.n * case.n {
        let ic = scenes[i % scenes.len()].ic();
        out.push(&ic, None, key.radius, key.loop_values.horizon_steps);
    }
    out
}

/// The first `n` of `slots`: of [`slots`], each scene once.
pub fn first(slots: &Slots, n: usize) -> Slots {
    Slots {
        records: slots.records[..n * record_words()].to_vec(),
        states: slots.states[..n * state_words()].to_vec(),
    }
}

/// `ic` with each of its twelve coordinates moved by `±delta` of the largest position or momentum.
fn moves(ic: &Ic<f64>, delta: f64) -> Vec<Ic<f64>> {
    let largest = |v: &[[f64; 2]; 3]| v.iter().flatten().fold(0.0f64, |a, x| a.max(x.abs()));
    let (dr, dp) = (delta * largest(&ic.r), delta * largest(&ic.p));
    let mut out = Vec::new();
    for sign in [1.0, -1.0] {
        for body in 0..3 {
            for axis in 0..2 {
                let (mut a, mut b) = (*ic, *ic);
                a.r[body][axis] += sign * dr;
                b.p[body][axis] += sign * dp;
                out.extend([a, b]);
            }
        }
    }
    out
}

/// What the moved marches of one scene read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    /// The scene's own f64 end.
    pub end: End,
    /// How many of the 24 at [`REGULAR`] end elsewhere: another class, or more than a landing off.
    pub at_regular: usize,
    /// How many at [`CHAOTIC`].
    pub at_chaotic: usize,
}

impl Measured {
    /// Measures `scene` under `occupant`.
    pub fn of(scene: &Scene, occupant: Occupant) -> Measured {
        let case = case(occupant);
        let landing = landing_ticks(&case.key());
        let ic = scene.ic64();
        let mut starts = vec![ic];
        starts.extend(moves(&ic, REGULAR));
        starts.extend(moves(&ic, CHAOTIC));
        let ends = cpu_f64_of(&case, &starts);
        let elsewhere = |a: &[End]| {
            a.iter()
                .filter(|e| e.class != ends[0].class || e.t_end.abs_diff(ends[0].t_end) > landing)
                .count()
        };
        Measured {
            end: ends[0],
            at_regular: elsewhere(&ends[1..25]),
            at_chaotic: elsewhere(&ends[25..]),
        }
    }

    /// The mark measured, if either.
    pub fn mark(&self) -> Option<Mark> {
        match (self.at_regular, self.at_chaotic) {
            (0, 0) => Some(Mark::Regular),
            (_, 1..) => Some(Mark::Chaotic),
            _ => None,
        }
    }
}
