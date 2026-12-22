//! What each setting invalidates when it changes, and the collision radius on the sim key.
//!
//! Pass criteria, written before the runs. All are equalities: nothing here has a tolerance.
//!
//! - `blast_radius_per_knob`: each edit of the sim config, of the render state, of `N` and of the device has the blast
//!   radius its row names. The cache agrees, asked apart from the rule: with one quad held of the view and one of
//!   another picture, an edit that keeps or re-addresses serves both; one that names a new picture serves neither for the
//!   view, and both still for the pictures they are of; one that invalidates serves neither for anything. No edit drops
//!   an entry, and the edit undone finds the view's quad again.
//! - `quality_generation_unchanged`: at a held landing `E` from 3 to 1 and back marches nothing, the sim key and copy
//!   0's records unmoved; at the next landing under `E = 1` copies 0 and 1 go on from where they stood, and under `E = 3`
//!   again only copies 2 and 3 are asked for.
//! - `scheduler_knobs_invalidate_nothing`: no planner setting (jobs in flight, budget, weights, foveation, the periphery's
//!   drop) asks for a held quad again or changes the key a missing one is asked for under.
//! - `r_coll_sim_key`: the default is the register's, not 0; another `r_coll` changes the key and the records and marches
//!   again from `t = 0`; and the CPU's march at f32, at f64 and the GPU's uniforms carry one threshold, `r_coll²` rounded
//!   once to f32, bit for bit.

use engine::contract::invalidate::{Blast, Quads, View};
use engine::contract::keys::{in_plane, SimKey};
use engine::contract::sim_config::{Collision, SimConfig};
use engine::contract::sim_uniforms::SimUniforms;
use engine::first_slice::uniforms_for;
use engine::flat_grid::survey_uniforms;
use engine::quadtree::cache::{QuadCache, QuadKey, Source};
use engine::quadtree::planner::{Foveation, Settings};
use engine::quadtree::Quad;
use validation::negative_control;

#[cfg(feature = "controls")]
use crate::keys::each_dropped;
use crate::keys::{
    edited, gpu, look, lower, view, whole, RenderEdit, Rig, SimEdit, COLOURED, IN_PLANE, KEY_ONLY,
    MARCHED, N, UNKEYED_RENDER, UNREAD,
};

// ── The rule, setting by setting ─────────────────────────────────────────────────────────────────────────────────────

fn before() -> View {
    View {
        sim: view(),
        render: look(),
        n: N,
        source: Source::cpu(),
    }
}

/// One setting changed alone, and what that does.
struct Row {
    name: &'static str,
    after: View,
    want: Blast,
}

/// Every setting's row, each a change of `held` alone. The first five of [`MARCHED`] and the first of [`KEY_ONLY`] edit the chart or the plane.
fn rows(held: &View) -> Vec<Row> {
    let sim = |edits: &[SimEdit], quads: Quads| -> Vec<Row> {
        edits
            .iter()
            .map(|&(name, edit)| Row {
                name,
                after: View {
                    sim: edited(edit),
                    ..held.clone()
                },
                want: Blast {
                    quads,
                    recolours: false,
                },
            })
            .collect()
    };
    let render = |edits: &[RenderEdit], recolours: bool| -> Vec<Row> {
        edits
            .iter()
            .map(|&(name, edit)| {
                let mut after = held.clone();
                edit(&mut after.render);
                Row {
                    name,
                    after,
                    want: Blast {
                        quads: Quads::Kept,
                        recolours,
                    },
                }
            })
            .collect()
    };
    let mut out = sim(&MARCHED[..5], Quads::NewPicture);
    out.extend(sim(&KEY_ONLY[..1], Quads::NewPicture));
    out.extend(sim(&MARCHED[5..], Quads::Invalidated));
    out.extend(sim(&KEY_ONLY[1..], Quads::Invalidated));
    out.extend(sim(&UNREAD, Quads::Kept));
    out.extend(sim(&IN_PLANE, Quads::Readdressed));
    out.extend(render(&COLOURED, true));
    out.extend(render(&UNKEYED_RENDER, false));
    let invalidated = Blast {
        quads: Quads::Invalidated,
        recolours: false,
    };
    out.push(Row {
        name: "N",
        after: View {
            n: 2 * N,
            ..held.clone()
        },
        want: invalidated,
    });
    out.push(Row {
        name: "the device",
        after: View {
            source: gpu("llvmpipe", "Mesa 24.0.5", "a"),
            ..held.clone()
        },
        want: invalidated,
    });
    out
}

/// The root quad of the picture `picture`'s chart and plane name, as `as_set` computes it.
fn key_of(picture: &SimConfig, as_set: &View) -> QuadKey {
    let sim = SimConfig {
        chart: picture.chart.clone(),
        plane: picture.plane.clone(),
        ..as_set.sim.clone()
    };
    QuadKey {
        sim: SimKey::of(&sim),
        ..QuadKey::from(&view(), &Quad::root(as_set.n), as_set.source.clone())
    }
}

/// The rows against `blast`. `held` and `rows` are passed in: reading the default stain is most of the time a run takes.
fn check_rows(held: &View, rows: &[Row], blast: &dyn Fn(&View, &View) -> Blast) {
    let elsewhere = edited(|s| s.plane.z0[4] += 0.5);
    for Row { name, after, want } in rows {
        assert_eq!(blast(held, after), *want, "{name}: the blast radius");
        let mut cache = QuadCache::default();
        for picture in [&held.sim, &elsewhere] {
            assert!(cache.insert(key_of(picture, held), whole()), "kept");
        }
        let anchor = match in_plane(&held.sim, &after.sim) {
            true => &held.sim,
            false => &after.sim,
        };
        let served = [anchor, &held.sim, &elsewhere].map(|p| cache.contains(&key_of(p, after)));
        let expected = match want.quads {
            Quads::Kept | Quads::Readdressed => [true, true, true],
            Quads::NewPicture => [false, true, true],
            Quads::Invalidated => [false, false, false],
        };
        assert_eq!(
            served, expected,
            "{name}: served to the view, for its old picture, for the other picture"
        );
        assert_eq!(cache.len(), 2, "{name}: an entry is dropped");
        assert!(
            cache.contains(&key_of(&held.sim, held)),
            "{name} undone: the view's quad is not found"
        );
    }
}

fn shipped(before: &View, after: &View) -> Blast {
    Blast::of(before, after).expect("the stains have a form")
}

#[test]
fn blast_radius_per_knob() {
    let held = before();
    check_rows(&held, &rows(&held), &shipped);
}

negative_control!(
    blast_radius_per_knob,
    "a rule that misses any one setting that does something",
    expected = "every part dropped fails",
    {
        let nothing = Blast {
            quads: Quads::Kept,
            recolours: false,
        };
        let held = before();
        let rows = rows(&held);
        let parts: Vec<(&'static str, usize)> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.want != nothing)
            .map(|(i, r)| (r.name, i))
            .collect();
        each_dropped(&parts, |missed| {
            let missed = &rows[missed].after;
            check_rows(&held, &rows, &|b, a| {
                let same = a.sim == missed.sim
                    && a.render == missed.render
                    && a.n == missed.n
                    && a.source == missed.source;
                if same {
                    nothing
                } else {
                    shipped(b, a)
                }
            })
        })
    }
);

#[cfg(feature = "controls")]
mod unread_setting {
    use super::*;

    negative_control!(
        blast_radius_per_knob,
        "a rule that invalidates on a setting no march reads",
        expected = "the lock: the blast radius",
        {
            let held = before();
            check_rows(
                &held,
                &rows(&held),
                &|b, a| match a.sim.lock == b.sim.lock {
                    true => shipped(b, a),
                    false => Blast {
                        quads: Quads::Invalidated,
                        recolours: false,
                    },
                },
            )
        }
    );
}

// ── The copies and the planner's settings ────────────────────────────────────────────────────────────────────────────

/// `E` from 3 to 1 and back, each view's sim config `sim_at(E)`.
fn check_copies(sim_at: &dyn Fn(u32) -> SimConfig) {
    let mut rig = Rig::new();
    let mut frame = |copies: u32, landing: u32| {
        rig.copies = copies;
        let f = rig.frame(&sim_at(copies), &look(), landing);
        let asked: Vec<u32> = f
            .resolved
            .dispatch
            .submit
            .iter()
            .map(|r| r.copy())
            .collect();
        println!(
            "E = {copies} at landing {landing}: asked for copies {asked:?}; {} from 0, {} gone on, {} kept",
            f.count.from_zero, f.count.continued, f.count.kept
        );
        (asked, f)
    };
    let (asked, first) = frame(3, 2);
    assert_eq!(asked, [0, 1, 2, 3], "E = 3");
    assert_eq!(first.count.from_zero, 4, "E = 3: the first march");
    for copies in [1, 3] {
        let (asked, f) = frame(copies, 2);
        assert_eq!(asked, [0u32; 0], "E = {copies} at a held landing");
        assert!(f.records == first.records, "E = {copies}: copy 0's records");
    }
    let _ = frame(1, 2);
    let (asked, f) = frame(1, 3);
    assert_eq!(asked, [0, 1], "E = 1 at the next landing");
    assert_eq!(
        (f.count.from_zero, f.count.continued),
        (0, 2),
        "E = 1: copies 0 and 1 begin again from t = 0"
    );
    let (asked, _) = frame(3, 3);
    assert_eq!(asked, [2, 3], "E = 3 again");
}

#[test]
fn quality_generation_unchanged() {
    check_copies(&|_| view());
}

negative_control!(
    quality_generation_unchanged,
    "E on the sim key",
    expected = "E = 1 at a held landing",
    check_copies(&|copies| {
        let mut s = view();
        s.horizon.t += f64::from(copies);
        s
    })
);

type Knob = (&'static str, fn(&mut Settings));

const SCHEDULER: [Knob; 9] = [
    ("the jobs in flight", |s| s.in_flight = 1),
    ("the budget", |s| s.budget = 1),
    ("w_v", |s| s.w_visible = 1.0),
    ("w_z", |s| s.w_zoom = 0.0),
    ("w_c", |s| s.w_complexity = 0.0),
    ("r_f", |s| s.focus_radius = 1.0),
    ("foveation", |s| {
        s.foveation = Foveation {
            on: false,
            weight: 1.0,
        }
    }),
    ("w_f", |s| s.foveation.weight = 4.0),
    ("the periphery's drop", |s| s.max_drop = 0),
];

/// The sim config a planner setting's view is planned under: `sim_of(settings)`.
fn check_scheduler(sim_of: &dyn Fn(&Settings) -> SimConfig) {
    let base = Settings {
        landing: Some(2),
        checkerboard: false,
        ..Settings::default()
    };
    let key = QuadKey::from(&view(), &Quad::root(N), Source::cpu()).at_landing(Some(2));
    let mut held = QuadCache::default();
    assert!(held.insert(key.clone(), whole()), "kept");
    for (name, edit) in &SCHEDULER {
        let mut settings = base.clone();
        edit(&mut settings);
        assert_ne!(settings, base, "{name}: the edit changes nothing");
        let asked = |cache: &QuadCache| -> Vec<QuadKey> {
            lower(&sim_of(&settings), &look(), &settings, cache)
                .unwrap_or_else(|e| panic!("{e}"))
                .dispatch
                .submit
                .into_iter()
                .map(|r| r.key)
                .collect()
        };
        assert_eq!(asked(&held), [], "{name}: a held quad is asked for again");
        assert_eq!(
            asked(&QuadCache::default()),
            std::slice::from_ref(&key),
            "{name}: the key"
        );
    }
}

#[test]
fn scheduler_knobs_invalidate_nothing() {
    check_scheduler(&|_| view());
}

negative_control!(
    scheduler_knobs_invalidate_nothing,
    "the budget on the sim key",
    expected = "the budget: a held quad is asked for again",
    check_scheduler(&|s| {
        let mut sim = view();
        sim.horizon.t += (Settings::default().budget - s.budget) as f64;
        sim
    })
);

// ── The collision radius ─────────────────────────────────────────────────────────────────────────────────────────────

/// `sim` with `r_coll` set.
fn at_radius(r_coll: f64) -> SimConfig {
    let mut sim = view();
    sim.collision.r_coll = r_coll;
    sim
}

/// `read` gives the config a march reads for the one the view holds.
fn check_r_coll(default: &Collision, read: &dyn Fn(&SimConfig) -> SimConfig) {
    assert_eq!(
        default.r_coll,
        SimUniforms::default().r_coll,
        "the default r_coll"
    );
    let mut rig = Rig::new();
    let mut held = rig.frame(&read(&view()), &look(), 2);
    // 1.5 is above the closest pair at the start, so the radius decides the records; a small one meets no pair here.
    for r_coll in [1.5, 0.0] {
        let sim = at_radius(r_coll);
        assert_ne!(
            SimKey::of(&read(&sim)),
            SimKey::of(&view()),
            "r_coll = {r_coll} is off the sim key"
        );
        let f = rig.frame(&read(&sim), &look(), 2);
        assert_eq!(
            (f.count.from_zero, f.count.continued),
            (1, 0),
            "r_coll = {r_coll} does not march again from t = 0"
        );
        assert!(
            f.records != held.records,
            "r_coll = {r_coll}: the records are the old ones"
        );
        held = f;
        // One threshold on every side: `r_coll²` rounded once to f32.
        let threshold = ((r_coll * r_coll) as f32).to_bits();
        let f32_march = uniforms_for(&sim).unwrap_or_else(|e| panic!("{e}"));
        let f64_march = engine::precision::march_key(&sim).unwrap_or_else(|e| panic!("{e:?}"));
        let gpu = survey_uniforms(&f32_march, 64).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            [
                f32_march.radius.squared().to_bits(),
                f64_march.radius.squared().to_bits(),
                gpu.slice.z
            ],
            [threshold; 3],
            "r_coll = {r_coll}: the thresholds at f32, at f64 and on the GPU"
        );
    }
}

#[test]
fn r_coll_sim_key() {
    check_r_coll(&Collision::default(), &SimConfig::clone);
}

negative_control!(
    r_coll_sim_key,
    "a march that reads the default radius whatever the config holds",
    expected = "r_coll = 1.5 is off the sim key",
    check_r_coll(&Collision::default(), &|s| SimConfig {
        collision: Collision::default(),
        ..s.clone()
    })
);

#[cfg(feature = "controls")]
mod zero_default {
    use super::*;

    negative_control!(
        r_coll_sim_key,
        "a default radius of 0, a derived `Default`'s",
        expected = "the default r_coll",
        check_r_coll(&Collision { r_coll: 0.0 }, &SimConfig::clone)
    );
}
