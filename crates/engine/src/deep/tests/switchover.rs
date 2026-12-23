//! The decoder switchover and the f32 floor. Each test's pass criterion is written above it, before it was run.

use std::sync::Mutex;

use kernel::chart::Latent;

use crate::contract::sim_config::{ChartId, Horizon, Integrator, SimConfig, Window};
use crate::deep::floor::{self, Floors, SHARE};
use crate::deep::linearise::{linearise, Refusal};
use crate::deep::switchover::{is_deep, SWITCH_LEVEL};
use crate::deep::{delta_at, Patched, Start};
use crate::field::{ensemble, Cancel, FieldBackend, FieldError, Marcher};
use crate::first_slice::{narrow, MarchKey, Quad as SliceQuad};
use crate::flat_grid::Slots;
use crate::hover::{self, HoverKey};
use crate::outcome_presets::Preset;
use crate::quadtree::adaptive::{tree, Camera, Decision, Floor, Held, Policy};
use crate::quadtree::gpu::{KeptRun, Marched, OnCpu, SurveyField, SurveyRun};
use crate::quadtree::{pow2, Quad, QuadAddress};

const N: usize = 16;

/// The app's zero view, `z_α × z_β` with no tilt and no slice offset.
fn zero_view() -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: axis(0),
            q2: axis(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(1.0),
        ..quad.sim_key()
    }
}

/// The quad at `level` that holds `at`, of the plane `anchor`.
fn quad(anchor: &SimConfig, level: i32, at: [f64; 2]) -> SimConfig {
    let [i, j] = at.map(|x| (x * pow2(level)).floor() as i32);
    let address = QuadAddress { level, i, j };
    Quad { address, n: N }.sim(anchor)
}

const AT: [f64; 2] = [0.37, 0.61];

fn marcher(sim: &SimConfig, n: usize) -> Marcher {
    Marcher::new(sim, [n; 2], true).expect("a field")
}

/// A start's stored numbers' bits, and its tag.
fn bits((ic, degenerate, d): &Start) -> Vec<u32> {
    let mut out: Vec<u32> =
        ic.m.into_iter()
            .chain([ic.r, ic.p].into_iter().flatten().flatten())
            .map(f32::to_bits)
            .collect();
    out.extend(crate::synthetic::ic_words(d));
    out.push(degenerate.map_or(0, |d| 1 + d as u32));
    out
}

/// Every chart the field holds over its preset's plane, and the zero view.
fn charts() -> Vec<(String, SimConfig)> {
    let mut out = vec![("zero view".to_owned(), zero_view())];
    for p in Preset::ALL {
        out.push((p.id().to_owned(), p.sim()));
    }
    out
}

// Pass criterion: a quad of the zero view is tried for a patch from level 20 on and not at 19, its samples then being
// placed by it; and a plane whose directions are 2⁻¹² long is deep at level 8, not at 7. Control: a depth read from the
// window alone.
fn check_routing(deep: fn(&SimConfig) -> bool) {
    let at = |level| quad(&zero_view(), level, AT);
    assert_eq!(SWITCH_LEVEL, 20);
    for level in [0, 15, 19, 20, 21, 30] {
        assert_eq!(deep(&at(level)), level >= 20, "level {level} is misrouted");
        assert_eq!(
            marcher(&at(level), N).patch().is_some(),
            level >= 20,
            "level {level}: the march's route"
        );
    }
    let mut tiny = zero_view();
    tiny.plane.q1[0] = pow2(-12);
    tiny.plane.q2[1] = pow2(-12);
    for level in [7, 8] {
        let sim = quad(&tiny, level, AT);
        assert_eq!(deep(&sim), level >= 8, "tiny directions at {level}");
    }
}

#[test]
fn past_switch_routing() {
    check_routing(is_deep);
}

validation::negative_control!(
    past_switch_routing,
    "a depth read from the window alone must fail",
    expected = "tiny directions at 8",
    check_routing(|sim| sim.chart.window.half[0] <= pow2(-21))
);

/// The quad's samples a patch placed, of `copies` copies of every sample, and those that are not their decode's bits.
fn judged(sim: &SimConfig, patch: &Patched, copies: u32) -> [usize; 3] {
    let exact = marcher(sim, N).unpatched();
    let mut out = [0; 3];
    for copy in 0..copies {
        for i in 0..N * N {
            let d = delta_at(patch.half, [N; 2], i, ensemble::offset(copy));
            out[0] += 1;
            if let Some(start) = patch.at(d) {
                let want = exact.start(i, copy).expect("a start");
                out[1] += 1;
                out[2] += usize::from(bits(&start) != bits(&want));
            }
        }
    }
    out
}

// Pass criterion: on every chart that has a patch, at levels 20 to 30, every sample and spread copy a patch places is
// its own decode's start, bit for bit, the descriptor included; and on the zero view at least 19 in 20 are patched.
// Control: slopes a hundredth too long, let through unchecked.
fn check_bits(patch: fn(&SimConfig) -> Result<Patched, Refusal>) {
    for (name, anchor) in charts() {
        for level in [20, 21, 23, 26, 30] {
            let sim = quad(&anchor, level, AT);
            let Ok(p) = patch(&sim) else {
                assert_ne!(name, "zero view", "no patch at {level}");
                continue;
            };
            let [all, patched, wrong] = judged(&sim, &p, 4);
            assert_eq!(
                wrong, 0,
                "{name} at {level}: starts that are not the decode's"
            );
            assert!(
                name != "zero view" || 20 * patched >= 19 * all,
                "{name} at {level}: {patched} of {all} patched"
            );
        }
    }
}

#[test]
fn a_patched_start_is_the_decodes_bits() {
    check_bits(Patched::of);
}

validation::negative_control!(
    a_patched_start_is_the_decodes_bits,
    "long slopes with no bound must fail",
    expected = "starts that are not the decode's",
    check_bits(|sim| {
        let mut l = linearise(sim)?;
        l.slopes = l.slopes.map(|c| c.map(|x| 1.01 * x));
        let mut p = Patched::about(sim, &l)?;
        p.off = [0.0; 27];
        Ok(p)
    })
);

// Pass criterion: slopes a hundredth too long, checked, place no wrong start: the bound sends what they miss to the
// decode. Control: the same slopes with the bound dropped.
fn check_long(bound: bool) {
    let sim = quad(&zero_view(), 20, AT);
    let mut l = linearise(&sim).expect("a patch");
    l.slopes = l.slopes.map(|c| c.map(|x| 1.01 * x));
    let mut p = Patched::about(&sim, &l).expect("a patch");
    if !bound {
        p.off = [0.0; 27];
    }
    let [_, _, wrong] = judged(&sim, &p, 1);
    assert_eq!(wrong, 0, "a wrong patch places {wrong} samples");
}

#[test]
fn a_wrong_patch_places_nothing_wrong() {
    check_long(true);
}

validation::negative_control!(
    a_wrong_patch_places_nothing_wrong,
    "the bound dropped must fail",
    expected = "a wrong patch places",
    check_long(false)
);

/// The survey on the host that keeps the slots it was given.
#[derive(Default)]
struct Recording(Mutex<Vec<Slots>>);

impl SurveyRun for &Recording {
    fn run(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError> {
        self.0.lock().expect("the lock").push(slots.clone());
        OnCpu.run(key, integrator, slots, cancel)
    }

    fn keep(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: Slots,
    ) -> Result<Box<dyn KeptRun>, FieldError> {
        self.0.lock().expect("the lock").push(slots.clone());
        OnCpu.keep(key, integrator, slots)
    }
}

// Pass criterion: in a level-21 quad with a patch, the slots uploaded for the GPU's survey, marched whole or kept, are
// the CPU march's starts, bit for bit, and nothing past the starts. Control: the CPU's starts of the quad beside it.
fn check_uploaded(beside: i32) {
    let run: &'static Recording = Box::leak(Box::default());
    let field = SurveyField::new(run);
    let sim = quad(&zero_view(), 21, AT);
    let cancel = Cancel::new();
    let stored = field.stored_until(&sim, [N; 2], &cancel);
    stored.expect("a field").expect("not cancelled");
    let kept = field.kept(&sim, [N; 2], 0).expect("a kept march");
    kept.expect("a kept march");
    let mut other = sim.clone();
    other.chart.window.centre[0] += f64::from(beside) * 2.0 * other.chart.window.half[0];
    let cpu = marcher(&other, N);
    assert!(cpu.patch().is_some());
    let taken = run.0.lock().expect("the lock");
    assert_eq!(taken.len(), 2);
    let words = kernel::stage::survey::record_words();
    for slots in taken.iter() {
        for i in 0..N * N {
            let start = cpu.start(i, 0).expect("a start");
            let mut want = Slots::with_capacity(1);
            want.push(&start.0, start.1, marcher_radius(&other), cpu.top());
            assert_eq!(
                slots.records[i * words..(i + 1) * words],
                want.records[..],
                "sample {i}: the survey's slot is not the CPU's start"
            );
        }
    }
}

fn marcher_radius(sim: &SimConfig) -> kernel::detect::collision::CollisionRadius {
    crate::first_slice::uniforms_for(sim).expect("a key").radius
}

#[test]
fn the_survey_marches_the_cpus_patched_starts() {
    check_uploaded(0);
}

validation::negative_control!(
    the_survey_marches_the_cpus_patched_starts,
    "the quad beside it must fail",
    expected = "the survey's slot is not the CPU's start",
    check_uploaded(1)
);

// Pass criterion: in a level-21 quad with a patch, the trace a hovered pixel gets starts at the start its texel was
// marched from, and that texel's decode in f64, which the trace's line and the readouts take, narrows to it. Control: the
// texel beside it.
fn check_hovered(beside: usize) {
    let sim = quad(&zero_view(), 21, AT);
    let drawn = marcher(&sim, N);
    for i in [0, 37, 200, 254] {
        let (want, _, _) = drawn.start(i, 0).expect("a start");
        let key = HoverKey {
            sim: sim.clone(),
            size: [N; 2],
            texel: [(i + beside) % N, (i + beside) / N],
            budget: None,
            gap: 0.01,
            view: [0.0, 0.0, 1.0, 1.0],
            start: None,
        };
        let trace = hover::trace(&key, &|| false).expect("a trace");
        assert_eq!(
            narrow(&trace.ic),
            want,
            "texel {i} is traced from another start"
        );
        assert_eq!(narrow(&trace.ic64), want, "texel {i}: its f64 decode");
    }
}

#[test]
fn a_hovered_pixel_is_traced_from_its_own_start() {
    check_hovered(0);
}

validation::negative_control!(
    a_hovered_pixel_is_traced_from_its_own_start,
    "the texel beside it must fail",
    expected = "is traced from another start",
    check_hovered(1)
);

// Pass criterion: in a level-21 quad with a patch, the pixel inspector's own decode of a texel's point of the plane narrows
// to the start the texel was marched from. Control: the texel beside it.
fn check_inspected(beside: usize) {
    let sim = quad(&zero_view(), 21, AT);
    let drawn = marcher(&sim, N);
    assert!(drawn.patch().is_some(), "the quad has no patch");
    let w = sim.chart.window;
    for i in [0, 37, 200, 254] {
        let texel = [(i + beside) % N, (i + beside) / N];
        let [s, t] =
            [0, 1].map(|k| w.centre[k] + w.half[k] * ((2 * texel[k] + 1) as f64 / N as f64 - 1.0));
        let z = crate::lock::point(&zero_view().plane, s, t);
        let (ic, _) = crate::inspector::gpu_trace::Start::Latent(z)
            .decoded(&sim)
            .expect("a decode");
        let (want, _, _) = drawn.start(i, 0).expect("a start");
        assert_eq!(
            narrow(&ic),
            want,
            "texel {i} is inspected from another start"
        );
    }
}

#[test]
fn an_inspected_pixel_starts_where_it_was_marched_from() {
    check_inspected(0);
}

validation::negative_control!(
    an_inspected_pixel_starts_where_it_was_marched_from,
    "the texel beside it must fail",
    expected = "is inspected from another start",
    check_inspected(1)
);

/// A latent plane flat along `u`, `sech²` of its shape control being under f64's spacing there, and not along `v`.
fn band() -> SimConfig {
    let mut sim = zero_view();
    sim.chart.id = ChartId::Latent;
    sim.plane.z0[0] = 40.0;
    sim
}

type Reached = fn(&SimConfig) -> bool;

// Pass criterion: the zero view about (0.37, 0.61) is at the floor at level 26 and not at 12, 18 or 20; a band, flat
// along `u` and not along `v`, is not at level 20, though half its neighbours are equal; and a plane flat along both is,
// at level 22. Control: one share over both axes.
fn check_floor(reached: Reached) {
    let at = |sim: &SimConfig, level| reached(&quad(sim, level, AT));
    assert!(at(&zero_view(), 26), "level 26 has starts left");
    assert!([12, 18, 20].iter().all(|l| !at(&zero_view(), *l)));
    assert!(!at(&band(), 20), "a band stops with starts left");
    let mut flat = band();
    flat.plane.z0[6] = 40.0;
    flat.plane.q2 = [0.0; 8];
    flat.plane.q2[6] = 1.0;
    assert!(at(&flat, 22), "a flat quad goes on");
}

#[test]
fn the_f32_floor_is_every_axis_out_of_starts() {
    check_floor(|sim| floor::reached(sim, 64).expect("a field"));
}

validation::negative_control!(
    the_f32_floor_is_every_axis_out_of_starts,
    "one share over both axes must fail",
    expected = "a band stops with starts left",
    check_floor(|sim| {
        let s = floor::shares(sim, 64).expect("a field");
        is_deep(sim) && 0.5 * (s[0].unwrap_or(0.0) + s[1].unwrap_or(0.0)) >= SHARE
    })
);

// Pass criterion: no quad of levels -10 to 0 with a corner at the zero view's centre is at the floor, though at level -10
// most neighbours of two of them, in the flat far field, begin alike along both axes; and a view 256 roots across is
// covered at the level asked for. Control: the share alone, read at any level.
fn check_far_out(reached: Reached) {
    let mut alike = 0;
    for level in -10..=0 {
        for address in
            [[0, 0], [-1, 0], [0, -1], [-1, -1]].map(|[i, j]| QuadAddress { level, i, j })
        {
            let sim = Quad { address, n: 64 }.sim(&zero_view());
            let s = floor::shares(&sim, 64).expect("a field");
            alike += usize::from(s.iter().all(|s| s.is_some_and(|s| s >= SHARE)));
            assert!(
                !reached(&sim),
                "{address:?}: a quad with the home view in it stops"
            );
        }
    }
    assert!(alike > 0, "no quad here has most neighbours alike");
    let mut floors = Floors::default();
    floors.under(&zero_view(), 64);
    assert_eq!(floors.level([-128.0, -128.0, 128.0, 128.0], -6), -6);
}

#[test]
fn a_quad_with_the_far_field_in_it_is_not_at_the_floor() {
    check_far_out(|sim| floor::reached(sim, 64).expect("a field"));
}

validation::negative_control!(
    a_quad_with_the_far_field_in_it_is_not_at_the_floor,
    "the share alone must fail",
    expected = "a quad with the home view in it stops",
    check_far_out(|sim| {
        let s = floor::shares(sim, 64).expect("a field");
        s.iter().all(|s| s.is_some_and(|s| s >= SHARE))
    })
);

// Pass criterion: a view of 1000 pixels about the point at level 18 refines to the first level that is at the floor there
// and stops each quad on it as the f32 floor, asking for nothing under it, pass after pass; the quads of the levels above
// split. Control: a tree that is not told.
fn check_terminal(told: bool) {
    let anchor = zero_view();
    let [i, j] = AT.map(|x| (x * pow2(18)).floor() as i32);
    let root = QuadAddress { level: 18, i, j };
    let camera = Camera {
        view: root.rect(),
        root_px: 4096.0 * pow2(18),
    };
    let policy = Policy {
        grain: N,
        max_rel_depth: 8,
        floor: Floor::Trigger,
        budget_level: None,
        alpha_lo: Policy::alpha_lo(),
        third_scale: true,
        integration_floor: true,
        balance: true,
        grows: true,
    };
    let held = |address: QuadAddress| {
        let sim = Quad { address, n: N }.sim(&anchor);
        if told && floor::reached(&sim, N).expect("a field") {
            Held::F32Floor
        } else {
            Held::Unresolvable
        }
    };
    let first = tree(&[root], N, &held, &camera, &policy);
    assert!(
        first
            .leaves
            .iter()
            .any(|l| l.decision == Decision::F32Floor),
        "nothing stops at the f32 floor: {:?}",
        first.stops()
    );
    for leaf in first
        .leaves
        .iter()
        .filter(|l| l.decision == Decision::F32Floor)
    {
        let under = |a: QuadAddress| {
            a.level > leaf.from.level && a.parent_at(leaf.from.level) == Some(leaf.from)
        };
        assert!(!first.nodes.iter().any(|n| under(n.address)));
    }
    assert!(first.pending().is_empty(), "a quad is asked for again");
    assert_eq!(first, tree(&[root], N, &held, &camera, &policy));
}

#[test]
fn at_f32_floor_terminal() {
    check_terminal(true);
}

validation::negative_control!(
    at_f32_floor_terminal,
    "a tree that is not told must fail",
    expected = "nothing stops at the f32 floor",
    check_terminal(false)
);
