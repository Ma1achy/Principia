//! The precision events. Each test's pass criterion is written above it, before it was run.

use crate::contract::sim_config::{ChartId, Horizon, SimConfig, Window};
use crate::contract::snapshot::Precision;
use crate::deep::events::{Events, View};
use crate::deep::floor::{self, Floors};
use crate::deep::switchover::is_deep;
use crate::deep::Patched;
use crate::first_slice::Quad as SliceQuad;
use crate::outcome_presets::Preset;
use crate::quadtree::adaptive::Camera;
use crate::quadtree::grid::Grid;
use crate::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;

const N: usize = 64;
/// A figure a thousand pixels across, whose view is refined to sixteen quads, as the app's is.
const FIGURE: f64 = 1000.0;
const CAP: usize = 16;

/// The latent plane by axes `a` and `b` at `z₀`.
fn plane(z0: [f32; 8], [a, b]: [usize; 2]) -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0,
            q1: axis(a),
            q2: axis(b),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    let mut sim = SimConfig {
        horizon: Horizon::at(1.0),
        ..quad.sim_key()
    };
    sim.chart.id = ChartId::Latent;
    sim
}

fn zero_view() -> SimConfig {
    plane([0.0; 8], [0, 1])
}

/// The chart switcher's planes at a slice off the centre, and the outcome presets.
fn charts() -> Vec<(String, SimConfig)> {
    let z0 = [0.1, -0.2, 0.15, 0.3, -0.1, 0.2, 0.25, -0.15];
    let mut out: Vec<_> = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 6], [5, 6]]
        .map(|axes| (format!("{axes:?}"), plane(z0, axes)))
        .into();
    out.push(("zero view".to_owned(), zero_view()));
    out.extend(Preset::ALL.map(|p| (p.id().to_owned(), p.sim())));
    out
}

const AT: [f64; 2] = [0.37, 0.61];

/// The view `zoom` octaves into the plane about `at`.
fn view(at: [f64; 2], zoom: f64) -> View {
    let side = libm::exp2(-zoom);
    let [u, v] = at;
    View {
        camera: Camera {
            view: [
                u - 0.5 * side,
                v - 0.5 * side,
                u + 0.5 * side,
                v + 0.5 * side,
            ],
            root_px: FIGURE / side,
        },
        n: N,
        cover: zoom.round() as i32,
        cap: Some(CAP),
        max_rel_depth: 8,
    }
}

/// Follows views, and gives the events as they stand after each: what a snapshot reads.
type Follower = Box<dyn FnMut(&SimConfig, View) -> Precision>;

fn follower() -> Follower {
    let (mut events, mut floors) = (Events::default(), Floors::default());
    let mut now = Precision::default();
    Box::new(move |anchor, view| {
        floors.under(anchor, view.n);
        if let Some(next) = events.follow(anchor, view, &floors) {
            assert_ne!(next, now, "an event told twice");
            now = next;
        }
        now.clone()
    })
}

/// What every quad of the view's finest grid says, one by one.
fn by_every_quad(anchor: &SimConfig, view: &View) -> Precision {
    let level = view.finest();
    let sims = |level| {
        Grid::covering(view.camera.view, level, usize::MAX)
            .cells()
            .into_iter()
            .map(|address: QuadAddress| Quad { address, n: N }.sim(anchor))
    };
    let larger = view.camera.texel_px(level, N) > 1.0;
    let stops = if larger { level } else { level - 1 };
    Precision {
        decode_switchover: sims(level).any(|s| is_deep(&s) && Patched::of(&s).is_ok()),
        at_f32_floor: sims(stops)
            .any(|s| floor::reached(&s, N).expect("a field") && !floor::flat(&s)),
    }
}

// Pass criterion: on every chart of the switcher and every outcome preset, zoomed in from 16 octaves to 28 by an eighth
// at a time, each event stands from the first view with a quad past its place, no view before and none after; each chart
// but one flat in f32 meets both on the way or is reported here as `by_every_quad` finds it. Control: fixed depths, 18
// and 21 octaves in.
fn check_places(mut follow: impl FnMut() -> Follower) {
    let mut met = [0, 0];
    for (name, anchor) in charts() {
        let mut follow = follow();
        let mut was = Precision::default();
        for step in 0..=96 {
            let zoom = 16.0 + f64::from(step) / 8.0;
            let view = view(AT, zoom);
            let every = by_every_quad(&anchor, &view);
            let want = Precision {
                decode_switchover: was.decode_switchover || every.decode_switchover,
                at_f32_floor: was.at_f32_floor || every.at_f32_floor,
            };
            assert_eq!(
                follow(&anchor, view),
                want,
                "{name} at {zoom}: not where its quads cross"
            );
            if want != was {
                println!("{name}: {zoom} octaves: {want:?}");
            }
            was = want;
        }
        met[0] += usize::from(was.decode_switchover);
        met[1] += usize::from(was.at_f32_floor);
    }
    println!("met by {met:?} charts of {}", charts().len());
    assert!(met.iter().all(|m| *m >= charts().len() / 2), "{met:?}");
}

#[test]
fn the_events_come_where_the_quads_cross() {
    check_places(follower);
}

validation::negative_control!(
    the_events_come_where_the_quads_cross,
    "events at fixed depths must fail",
    expected = "not where its quads cross",
    check_places(|| Box::new(|_, view| Precision {
        decode_switchover: view.camera.root_px >= FIGURE * libm::exp2(18.0),
        at_f32_floor: view.camera.root_px >= FIGURE * libm::exp2(21.0),
    }))
);

// Pass criterion: from the whole plane straight to 28 octaves in, both events stand on the first view there, and none on
// the first view back. Control: a follower that reads a view only where it is within an octave of the last.
fn check_jump(mut follow: Follower) {
    let anchor = zero_view();
    let both = Precision {
        decode_switchover: true,
        at_f32_floor: true,
    };
    for _ in 0..3 {
        assert_eq!(follow(&anchor, view(AT, 0.0)), Precision::default());
        assert_eq!(follow(&anchor, view(AT, 28.0)), both, "a jump is missed");
    }
    assert_eq!(follow(&anchor, view(AT, 0.0)), Precision::default());
}

#[test]
fn a_zoom_that_jumps_past_the_places_meets_them() {
    check_jump(follower());
}

validation::negative_control!(
    a_zoom_that_jumps_past_the_places_meets_them,
    "a follower of steps must fail",
    expected = "a jump is missed",
    {
        let (mut follow, mut last) = (follower(), view(AT, 0.0));
        check_jump(Box::new(move |anchor, view| {
            let by = view.camera.root_px / last.camera.root_px;
            if (0.5..=2.0).contains(&by) {
                last = view;
            }
            follow(anchor, last)
        }))
    }
);

/// The changes of each event over `views`.
fn changes(follow: &mut Follower, anchor: &SimConfig, views: &[View]) -> [usize; 2] {
    let mut out = [0; 2];
    let mut was = follow(anchor, views[0]);
    for view in &views[1..] {
        let now = follow(anchor, *view);
        out[0] += usize::from(now.decode_switchover != was.decode_switchover);
        out[1] += usize::from(now.at_f32_floor != was.at_f32_floor);
        was = now;
    }
    out
}

// Pass criterion: a zoom that wavers 200 times by a twentieth of an octave about the place of each event, and by a
// three-hundredth of the view's side across it as a hand does, changes that event once; and carried on 28 octaves in and
// back to the whole plane it ends once. The place is found by halving. Control: a follower that forgets the last view.
fn check_steady(mut follow: impl FnMut() -> Follower) {
    let anchor = zero_view();
    for event in 0..2 {
        let read = |p: &Precision| [p.decode_switchover, p.at_f32_floor][event];
        let (mut lo, mut hi) = (10.0, 28.0);
        while hi - lo > 1e-6 {
            let mid = 0.5 * (lo + hi);
            if read(&follower()(&anchor, view(AT, mid))) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        println!("event {event} at {hi:.4} octaves");
        let mut views = vec![view(AT, 0.0)];
        views.extend((0..200).map(|k| {
            let (s, t) = (f64::from(k % 7 - 3) / 3.0, f64::from(k % 5 - 2) / 2.0);
            let shift = libm::exp2(-hi) / 300.0;
            view([AT[0] + t * shift, AT[1] - t * shift], hi + 0.05 * s)
        }));
        let mut follow = follow();
        let wavering = changes(&mut follow, &anchor, &views)[event];
        assert_eq!(wavering, 1, "event {event} flickers at its edge");
        let back: Vec<View> = (0..=28 * 8)
            .map(|k| view(AT, 28.0 - f64::from(k) / 8.0))
            .collect();
        assert_eq!(changes(&mut follow, &anchor, &back)[event], 1);
    }
}

#[test]
fn an_event_comes_once_a_crossing() {
    check_steady(follower);
}

validation::negative_control!(
    an_event_comes_once_a_crossing,
    "events with no margin must fail",
    expected = "flickers at its edge",
    check_steady(|| Box::new(|anchor, view| follower()(anchor, view)))
);

// Pass criterion: a pan of a view of exactly four quads a side, whose finest level steps back with every seam it crosses,
// changes neither event once raised. Control: a follower that forgets the last view.
fn check_pan(mut follow: Follower) {
    let anchor = zero_view();
    // Quads of level 20 on the lattice, sixteen of them; off it, the budget holds only level 19.
    let side = libm::exp2(-18.0);
    let on = AT.map(|x| (x / side).floor() * side + 0.5 * side);
    let views: Vec<View> = (0..40)
        .map(|k| view([on[0] + side * f64::from(k) / 16.0, on[1]], 18.0))
        .collect();
    assert!(follow(&anchor, views[0]).decode_switchover);
    let finest: Vec<i32> = views.iter().map(View::finest).collect();
    assert!(
        finest.contains(&19) && finest.contains(&20),
        "no seam steps the level: {finest:?}"
    );
    assert_eq!(
        changes(&mut follow, &anchor, &views),
        [0, 0],
        "a pan across a seam ends an event"
    );
}

#[test]
fn a_pan_across_seams_ends_no_event() {
    check_pan(follower());
}

validation::negative_control!(
    a_pan_across_seams_ends_no_event,
    "events with no margin must fail",
    expected = "a pan across a seam ends an event",
    check_pan(Box::new(|anchor, view| follower()(anchor, view)))
);

// Pass criterion: a view followed for 500 frames is measured once, and once more when it moves. Control: a follower told
// that its quads are gone between frames.
fn check_measured(between: fn(&mut Events)) {
    let anchor = zero_view();
    let (mut events, mut floors) = (Events::default(), Floors::default());
    floors.under(&anchor, N);
    for zoom in [24.0, 24.5] {
        for _ in 0..500 {
            events.follow(&anchor, view(AT, zoom), &floors);
            between(&mut events);
        }
    }
    assert_eq!(events.measured(), 2, "a view at rest is measured again");
}

#[test]
fn a_view_at_rest_is_measured_once() {
    check_measured(|_| ());
}

validation::negative_control!(
    a_view_at_rest_is_measured_once,
    "a check each frame must fail",
    expected = "a view at rest is measured again",
    check_measured(|e| drop(e.clear()))
);

/// `z_α` by `z_μ1`, with `z₀` at `at` along each.
fn far(at: [f32; 2]) -> SimConfig {
    let mut z0 = [0.0; 8];
    (z0[0], z0[6]) = (at[0], at[1]);
    plane(z0, [0, 6])
}

type RunsOut = fn(&SimConfig) -> bool;

// Pass criterion: at 26 octaves, quads at the floor where the field is flat along both axes, 40 and 10⁴ out, raise no
// event; one flat along `u` alone, its `v` out of starts, does, and so does the zero view there and 60 octaves in, past
// f64, where every f64 decode and sample point is alike too. Control: the floor alone.
fn check_flat(runs_out: RunsOut) {
    let at = |anchor: &SimConfig, level: i32| {
        let [i, j] = AT.map(|x| (x * crate::quadtree::pow2(level)).floor() as i32);
        let address = QuadAddress { level, i, j };
        let sim = Quad { address, n: N }.sim(anchor);
        assert!(
            floor::reached(&sim, N).expect("a field"),
            "not at the floor"
        );
        runs_out(&sim)
    };
    assert!(at(&zero_view(), 26));
    assert!(
        at(&far([40.0, 0.3]), 28),
        "one axis that ran out is not told"
    );
    for z in [40.0, 1e4] {
        assert!(
            !at(&far([z, z]), 26),
            "a flat field is told as f32 running out"
        );
    }
    // Past `i32` cells of the root, a plane of short directions about the same point.
    let mut deep = zero_view();
    (deep.plane.z0[0], deep.plane.z0[1]) = (0.26, -0.22);
    (deep.plane.q1[0], deep.plane.q2[1]) = (libm::exp2(-60.0), libm::exp2(-60.0));
    assert!(at(&deep, 0), "past f64 is told as a flat field");
}

#[test]
fn a_flat_field_is_no_precision_event() {
    check_flat(|sim| floor::reached(sim, N).expect("a field") && !floor::flat(sim));
}

validation::negative_control!(
    a_flat_field_is_no_precision_event,
    "the floor alone must fail",
    expected = "a flat field is told as f32 running out",
    check_flat(|sim| floor::reached(sim, N).expect("a field"))
);

// Pass criterion: another chart, and a view with no quads, start with no event of the last one's. Control: the events of
// the last view kept.
fn check_other_plane(follow: impl Fn(&mut Events, &SimConfig, View, &Floors) -> Precision) {
    let mut events = Events::default();
    let mut floors = Floors::default();
    floors.under(&zero_view(), N);
    // On the zero view the switchover is met here by the margin alone.
    let mut last = Precision::default();
    for zoom in [18.4, 17.85] {
        last = follow(&mut events, &zero_view(), view(AT, zoom), &floors);
    }
    assert!(last.decode_switchover, "the margin holds the event here");
    let other = plane([0.1; 8], [2, 3]);
    floors.under(&other, N);
    let now = follow(&mut events, &other, view(AT, 17.85), &floors);
    assert!(!now.decode_switchover, "an event outlives its plane");
}

#[test]
fn an_event_ends_with_its_plane() {
    let now = std::cell::RefCell::new(Precision::default());
    check_other_plane(|e, anchor, view, floors| {
        if let Some(next) = e.follow(anchor, view, floors) {
            *now.borrow_mut() = next;
        }
        now.borrow().clone()
    });
}

validation::negative_control!(
    an_event_ends_with_its_plane,
    "events carried to another plane must fail",
    expected = "an event outlives its plane",
    {
        let now = std::cell::RefCell::new(Precision::default());
        check_other_plane(|e, _, view, _| {
            let mut floors = Floors::default();
            floors.under(&zero_view(), N);
            if let Some(next) = e.follow(&zero_view(), view, &floors) {
                *now.borrow_mut() = next;
            }
            now.borrow().clone()
        })
    }
);
