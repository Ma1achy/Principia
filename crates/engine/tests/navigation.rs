//! Navigation as edits of the one chart: what a gesture writes, what it asks to be computed, and what it leaves held.
//!
//! Pass criteria. All are equalities but the sizes of `small_turns_are_not_pans`. All were written before the runs but
//! the slice's size there, set after a first run at 10⁻⁶ of the view at every zoom failed from 2³⁰ on.
//!
//! - `gesture_is_uniform_diff`: a pan, a zoom, a slice, a tilt, a rotation and the lock write `z₀`, the basis or the lock
//!   and nothing else, a curved chart's tilt its chart; and the uniform the kernel receives after each is, bit for bit,
//!   the one of a view opened on that plane, whose every field is named here, so that a mode flag added fails to
//!   compile.
//! - `pan_tilt_away_and_back`: a pan and a zoom, and back, march nothing; a slice, a tilt or a horizon from a panned view
//!   marches its own quad, and back marches nothing and shows the first records; the first quad is held throughout and no
//!   gesture's blast radius is `Invalidated`; the horizon's is, and its quads are found again all the same.
//! - `anchor_is_the_last_frame_of_the_plane`: the frame followed is kept where the view is on its plane, before any
//!   held; else the last held frame of the view's plane; and a chart of another kind opens on its own frame.
//! - `tilt_new_identities`: a tilt, a rotation and a slice are each held beside the first plane's quad under its own key,
//!   with its own records; a curved tilt back at 0° is the untilted chart's quad, and its records are the same.
//! - `blend_pan_keeps_its_ends`: a morph's pan and zoom, at any depth of it, are a pan and a zoom of each end: the latent
//!   end stays in the plane its quads are keyed on, the curved end moves its window alone, and the depth stays.
//! - `small_turns_are_not_pans`: at zooms to 2⁴⁰, a tilt by 10⁻⁶ of the view's size is off the plane and a pan by half a
//!   view is on it; a slice is off it by 10⁻⁶ of the view, or by 2⁻⁴¹ where that is larger, which at 2⁴⁰ is half a view:
//!   below the map's allowance for the rounding of a centre panned there, a slice is not told from a pan.

use engine::contract::invalidate::{Blast, Quads, View as Shown};
use engine::contract::keys::{anchor, in_plane, SimKey};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{ChartTilt, Horizon, Plane, SimConfig};
use engine::contract::store::write_sim;
use engine::decode_dispatch::held_uniforms;
use engine::first_slice::uniforms_for;
use engine::flat_grid::survey_uniforms;
use engine::lock::kernel_chart;
use engine::outcome_presets::Preset;
use engine::path::leaf::{self, Affine, CentreOnPin, OnLatent, Scale};
use engine::path::{stop, LatentTilt, Map, TiltMap, TiltSpec, View};
use engine::quadtree::cache::Source;
use engine::quadtree::ViewMap;
use kernel::chart::Latent;
use kernel::stage::decode::DecodeUniforms;
use kernel::stage::survey::SurveyUniforms;
use validation::negative_control;

use crate::blend_pairs;
use crate::keys::{look, view, Rig, N};

/// A gesture on the latent chart, as the edits its leaf records.
type Gesture = (&'static str, fn(&SimConfig) -> Vec<SetField>);

fn on(sim: &SimConfig) -> View {
    View::latent(sim.clone())
}

fn turned(sim: &SimConfig, to: [f64; 3]) -> Vec<SetField> {
    let from = LatentTilt {
        a: 0,
        b: 1,
        scale: sim.plane.q1[0],
        from: [0.0; 3],
    };
    let spec = TiltSpec {
        tau1: to[0],
        tau2: to[1],
        map: TiltMap::default(),
        x: 5,
        y: 5,
    };
    let turn = OnLatent { from, gamma: to[2] };
    leaf::tilt(&on(sim), &turn, &spec, &stop::affine())
        .expect("a tilt")
        .edits()
        .to_vec()
}

const PAN: Gesture = ("a pan", |s| {
    let leaf = leaf::pan(&on(s), 0.3, -0.2, &stop::affine()).expect("a pan");
    leaf.edits().to_vec()
});
const ZOOM: Gesture = ("a zoom", |s| {
    let leaf = leaf::zoom(&on(s), Scale::Octaves(1.25), &stop::affine()).expect("a zoom");
    leaf.edits().to_vec()
});
const SLICE: Gesture = ("a slice", |s| {
    let normal = std::array::from_fn(|i| if i == 5 { 1.0 } else { 0.0 });
    let leaf = leaf::slice(&on(s), &normal, 0.25, &stop::affine()).expect("a slice");
    leaf.edits().to_vec()
});
const TILT: Gesture = ("a tilt", |s| turned(s, [20.0, 0.0, 0.0]));
const ROTATION: Gesture = ("a rotation", |s| turned(s, [0.0, 0.0, 30.0]));
const LOCK: Gesture = ("the lock", |s| {
    leaf::lock(
        &on(s),
        &Affine,
        (0.25, 0.75),
        CentreOnPin::Off,
        &stop::affine(),
    )
    .expect("a lock")
    .edits()
    .to_vec()
});

const HORIZON: Gesture = ("a horizon", |s| {
    vec![SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(2.0 * s.horizon.t))),
        no_history: false,
    }]
});

fn after(sim: &SimConfig, edits: &[SetField]) -> SimConfig {
    let mut sim = sim.clone();
    for e in edits {
        let Edit::Sim(field) = &e.edit else {
            panic!("a gesture that edits the render state: {e:?}");
        };
        write_sim(&mut sim, field.clone());
    }
    sim
}

fn went(sim: &SimConfig, gesture: Gesture) -> SimConfig {
    let to = after(sim, &(gesture.1)(sim));
    assert_ne!(&to, sim, "{} moves nothing", gesture.0);
    to
}

// ── What a gesture writes ────────────────────────────────────────────────────────────────────────────────────────────

/// The words of the uniforms the kernel is given for `sim`: the decode's and the march's.
fn uniform(sim: &SimConfig) -> Vec<u32> {
    // Every field by name: a locked mode, a view mode or a camera added to one fails to compile here.
    let Latent { z0, q1, q2 } = kernel_chart(sim);
    let DecodeUniforms {
        chart,
        flags,
        energy,
    } = held_uniforms(&Latent { z0, q1, q2 }, 0, None, None);
    let mut words: Vec<u32> = chart
        .iter()
        .flat_map(|r| r.to_array())
        .map(f32::to_bits)
        .collect();
    words.extend(flags.to_array());
    words.extend(energy.to_array());
    let march = uniforms_for(sim).expect("a view the march takes");
    let SurveyUniforms {
        key,
        slice,
        chunk,
        sync,
    } = survey_uniforms(&march, 64).expect("a view the march takes");
    words.extend([key, slice, chunk, sync].iter().flat_map(|r| r.to_array()));
    words
}

fn check_diff(gestures: &[Gesture], uniform: fn(&SimConfig) -> Vec<u32>) {
    for gesture in gestures {
        let name = gesture.0;
        let to = went(&view(), *gesture);
        let moved = SimConfig {
            plane: to.plane.clone(),
            lock: to.lock.clone(),
            ..view()
        };
        assert_eq!(to, moved, "{name} writes beyond the plane and the lock");
        let opened = SimConfig {
            plane: to.plane.clone(),
            ..view()
        };
        assert_eq!(
            uniform(&to),
            uniform(&opened),
            "{name}: the kernel is told more than the plane"
        );
    }
}

fn curved() -> SimConfig {
    SimConfig {
        chart: Preset::ShapeSphere.sim().chart,
        ..view()
    }
}

/// The curved chart tilted by `tau1` degrees.
fn curved_tilt(tau1: f64) -> SimConfig {
    let mut sim = curved();
    let tilt = ChartTilt {
        tau1,
        tau2: 0.0,
        map: TiltMap::default(),
        x: 6,
        y: 6,
        pivot: sim.chart.window.centre,
    };
    // The plan is unclear here; chose the chart's own tilt for a curved chart, not the basis, because the chart reads
    // no basis.
    sim.chart.id = sim
        .chart
        .id
        .with_tilt(Some(tilt))
        .expect("a chart that tilts");
    sim
}

#[test]
fn gesture_is_uniform_diff() {
    check_diff(&[PAN, ZOOM, SLICE, TILT, ROTATION, LOCK], uniform);
}

negative_control!(
    gesture_is_uniform_diff,
    "a pan that sets the horizon too",
    expected = "writes beyond the plane and the lock",
    check_diff(
        &[("a pan", |s| {
            let mut edits = (PAN.1)(s);
            edits.push(SetField {
                edit: Edit::Sim(SimField::Horizon(Horizon::at(2.0))),
                no_history: false,
            });
            edits
        })],
        uniform
    )
);

#[cfg(feature = "controls")]
mod lock_told {
    use super::*;

    negative_control!(
        gesture_is_uniform_diff,
        "a uniform that carries the lock",
        expected = "the kernel is told more than the plane",
        check_diff(&[LOCK], |s| {
            let mut words = uniform(s);
            words.push(u32::from(s.lock.locked));
            words
        })
    );
}

// ── Away and back ────────────────────────────────────────────────────────────────────────────────────────────────────

fn blast(before: &SimConfig, after: &SimConfig) -> Quads {
    let shown = |sim: &SimConfig| Shown {
        sim: sim.clone(),
        render: look(),
        n: N,
        source: Source::cpu(),
    };
    Blast::of(&shown(before), &shown(after))
        .expect("a graph with a canonical form")
        .quads
}

/// Away by `gesture` and back from where a pan of the first view left it, on `rig`.
fn check_away_and_back(rig: &mut Rig, name: &str, away: &SimConfig, in_its_plane: bool) {
    let home = view();
    let first = rig.frame(&home, &look(), 8);
    let panned = went(&home, PAN);
    let submits = |f: &crate::keys::Frame| f.resolved.dispatch.submit.len();
    assert_eq!(submits(&rig.frame(&panned, &look(), 8)), 0, "a pan marches");
    let there = rig.frame(away, &look(), 8);
    // The horizon is on the signature: its quads are computed another way, and the held ones wait for it to come back.
    let invalidates = panned.horizon != away.horizon;
    assert_eq!(
        blast(&panned, away) == Quads::Invalidated,
        invalidates,
        "{name}: what it does to the quads held"
    );
    assert_eq!(
        submits(&there),
        usize::from(!in_its_plane),
        "{name}: the quads marched"
    );
    for back in [&panned, &home] {
        let back = rig.frame(back, &look(), 8);
        assert_eq!(submits(&back), 0, "{name} undone marches");
        assert!(back.records == first.records, "{name} undone: the records");
    }
}

fn check_all_away_and_back(rig: fn() -> Rig) {
    let panned = went(&view(), PAN);
    for gesture in [PAN, ZOOM] {
        check_away_and_back(&mut rig(), gesture.0, &went(&panned, gesture), true);
    }
    for gesture in [SLICE, TILT, ROTATION, HORIZON] {
        check_away_and_back(&mut rig(), gesture.0, &went(&panned, gesture), false);
    }
}

#[test]
fn pan_tilt_away_and_back() {
    check_all_away_and_back(Rig::new);
}

negative_control!(
    pan_tilt_away_and_back,
    "an anchor taken from the view alone, not from the planes held",
    expected = "undone marches",
    check_all_away_and_back(|| Rig::new().reading_no_held_plane())
);

type Rule = fn(Option<&SimConfig>, &[SimConfig], &SimConfig) -> SimConfig;

fn check_anchor(rule: Rule) {
    let home = view();
    let panned = went(&home, PAN);
    let zoomed = went(&panned, ZOOM);
    let tilted = went(&zoomed, TILT);
    let plane =
        |current: Option<&SimConfig>, held: &[SimConfig], view| rule(current, held, view).plane;
    let held = [home.clone(), panned.clone(), tilted.clone()];
    assert_eq!(
        plane(Some(&home), &held, &zoomed),
        home.plane,
        "a pan leaves the frame followed"
    );
    assert_eq!(
        plane(Some(&tilted), &held, &zoomed),
        panned.plane,
        "the last held frame of the plane"
    );
    assert_eq!(
        plane(Some(&home), &held[..2], &tilted),
        tilted.plane,
        "a tilt on a frame of another plane"
    );
    let sphere = SimConfig {
        plane: zoomed.plane.clone(),
        ..curved()
    };
    assert_eq!(
        plane(Some(&home), &held, &sphere),
        sphere.plane,
        "another chart opens where the last was panned to"
    );
}

#[test]
fn anchor_is_the_last_frame_of_the_plane() {
    check_anchor(|current, held, view| anchor(current, held, view));
}

negative_control!(
    anchor_is_the_last_frame_of_the_plane,
    "a rule blind to the chart",
    expected = "another chart opens where the last was panned to",
    check_anchor(|current, held, view| {
        let latent = SimConfig {
            chart: self::view().chart,
            ..view.clone()
        };
        anchor(current, held, &latent)
    })
);

// ── New identities ───────────────────────────────────────────────────────────────────────────────────────────────────

fn check_identities(key: &dyn Fn(&SimConfig) -> SimKey) {
    let home = view();
    let mut rig = Rig::new();
    let first = rig.frame(&home, &look(), 8);
    for gesture in [SLICE, TILT, ROTATION] {
        let name = gesture.0;
        let to = went(&home, gesture);
        assert_ne!(key(&to), key(&home), "{name} keeps the first plane's key");
        let there = rig.frame(&to, &look(), 8);
        assert!(
            there.records != first.records,
            "{name} shows the first plane's records"
        );
        for (sim, frame) in [(&home, &first), (&to, &there)] {
            let held = rig.frame(sim, &look(), 8);
            assert_eq!(held.resolved.dispatch.submit.len(), 0, "{name}: not held");
            assert!(held.records == frame.records, "{name}: other records");
        }
    }
    let (flat, level) = (curved(), curved_tilt(0.0));
    assert_eq!(
        key(&flat),
        key(&level),
        "a curved tilt of 0° is another chart"
    );
    assert_ne!(
        key(&flat),
        key(&curved_tilt(20.0)),
        "a curved tilt keeps the key"
    );
    let records =
        [flat, level, curved_tilt(20.0)].map(|s| Rig::new().frame(&s, &look(), 8).records);
    assert!(
        records[0] == records[1],
        "a curved tilt of 0° moves a start"
    );
    assert!(records[0] != records[2], "a curved tilt moves no start");
}

#[test]
fn tilt_new_identities() {
    check_identities(&SimKey::of);
}

negative_control!(
    tilt_new_identities,
    "a key without the basis",
    expected = "a tilt keeps the first plane's key",
    check_identities(&|s| {
        let (q1, q2) = (view().plane.q1, view().plane.q2);
        let plane = Plane {
            q1,
            q2,
            ..s.plane.clone()
        };
        SimKey::of(&SimConfig { plane, ..s.clone() })
    })
);

// ── A morph ──────────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_blend(moved: fn(&engine::path::blend::Blend) -> engine::path::blend::Blend) {
    let zero = blend_pairs::pair1().zero;
    for s in [0.0, 0.25, 0.5, 1.0] {
        let from = zero.at(s).expect("a depth");
        let to = moved(&from);
        assert_eq!(to.s().to_bits(), from.s().to_bits(), "the depth moved");
        assert!(
            matches!(to.a.map, Map::Latent) && to.a.sim.plane != from.a.sim.plane,
            "the latent end did not move"
        );
        assert!(
            in_plane(&from.a.sim, &to.a.sim),
            "the latent end left its plane"
        );
        let mut window = from.b.sim.clone();
        assert_ne!(window.chart.window, to.b.sim.chart.window);
        window.chart.window = to.b.sim.chart.window;
        assert_eq!(
            window, to.b.sim,
            "the curved end moved more than its window"
        );
    }
}

#[test]
fn blend_pan_keeps_its_ends() {
    check_blend(|b| b.pan(0.3, -0.2).expect("a pan"));
    check_blend(|b| b.zoom(0.5).expect("a zoom"));
}

negative_control!(
    blend_pan_keeps_its_ends,
    "a pan that slices the latent end",
    expected = "the latent end left its plane",
    check_blend(|b| {
        let mut to = b.pan(0.3, -0.2).expect("a pan");
        to.a.sim.plane.z0[5] += 0.1;
        to
    })
);

// ── A deep view ──────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_small_turns(between: fn(&Plane, &Plane) -> Option<ViewMap>) {
    let anchor = view().plane;
    for octaves in [0, 10, 20, 30, 40] {
        let k = 0.5f64.powi(octaves);
        let mut deep = anchor.clone();
        for i in 0..8 {
            deep.q1[i] *= k;
            deep.q2[i] *= k;
        }
        let mut pan = deep.clone();
        pan.z0[0] += k;
        assert!(
            between(&anchor, &pan).is_some(),
            "2^{octaves}: a pan is lost"
        );
        let (mut tilt, mut slice) = (deep.clone(), deep);
        tilt.q1[5] += 1e-6 * k;
        slice.z0[3] += (1e-6 * k).max(0.5f64.powi(41));
        assert!(
            between(&anchor, &tilt).is_none(),
            "2^{octaves}: a tilt pans"
        );
        assert!(
            between(&anchor, &slice).is_none(),
            "2^{octaves}: a slice pans"
        );
    }
}

#[test]
fn small_turns_are_not_pans() {
    check_small_turns(ViewMap::between);
}

#[cfg(feature = "controls")]
mod slice {
    use super::*;

    negative_control!(
        small_turns_are_not_pans,
        "a slice allowed for by the anchor's size",
        expected = "a slice pans",
        check_small_turns(|a, v| {
            let mut v = v.clone();
            if (v.z0[3] - a.z0[3]).abs() < 1e-9 {
                v.z0[3] = a.z0[3];
            }
            ViewMap::between(a, &v)
        })
    );
}

negative_control!(
    small_turns_are_not_pans,
    "a tolerance of the anchor's size in place of the view's",
    expected = "a tilt pans",
    check_small_turns(|a, v| {
        let mut v = v.clone();
        for x in [&mut v.q1, &mut v.q2] {
            x.iter_mut()
                .filter(|x| x.abs() < 1e-9)
                .for_each(|x| *x = 0.0);
        }
        ViewMap::between(a, &v)
    })
);
