//! The sim key, the render key, `resolve()`, and a cached quad's identity and signature.
//!
//! Pass criteria, written before the runs. All are equalities: nothing here has a tolerance.
//!
//! - `sim_key_components`: each sim-config field a march reads, changed alone, gives another key, and the quad's next
//!   landing is then marched from `t = 0`; each edit that no march reads (the lock, the slice frame, `tau`, the add-ons,
//!   an in-plane pan and a zoom, every render edit) keeps the key, and the march goes on from the landing it stands at.
//! - `link_swap_sim_key`: another link on one block changes the key, the signature and the records, from `t = 0`.
//! - `occupant_on_sim_key`: every other pair changes the key and the signature and marches from `t = 0`, and the pair the
//!   CPU binds and the GPU's entry are the same pair.
//! - `n_max_sim_key`: another `N_max` changes the key, and the CPU's loop and the GPU's uniforms carry it alike.
//! - `render_swap_no_dispatch`: another stain mid-march asks for no quad, cancels none and leaves the records byte for
//!   byte; the fragment key alone changes.
//! - `render_key_property`: so does every library stain, every value nudge its nodes admit, every overlay and the debug
//!   view.
//! - `math_mode_sim_key`: the other math mode changes the key, the signature, the compute pipeline's key and the mode the
//!   march binds, and marches from `t = 0`; the default is the shipped mode; no render edit changes it.
//! - `sim_key_build_constants`: another `r_pole`, `δ_dep`, `η`, schema or loop parameter changes the key; the register's
//!   own values give this build's.
//! - `resolve_outputs`: the five outputs are the ones the state asks for.
//! - `keys_flip_exactly`: each edit flips the sim key, the render key or neither, exactly as its table says.
//! - `cache_identity`: one address under two charts or two planes is two entries; under a pan or a zoom it is one.
//! - `compat_signature`: each part of the signature changed alone misses; `E` changes no signature.
//! - `signature_occupant`: the stepper alone, and the regularisation alone, each change the signature and march again.
//! - `stale_schema`: one bit offset moved in the payload's layout changes its hash and the signature, and a quad kept under
//!   the old schema is not served.
//! - `signature_device`: two adapters, drivers or modules give two signatures, and none is served another's quad.
//! - `sim_key_link_params`: two views differing in one link parameter share no entry.

use engine::contract::fast_math::FastMath;
use engine::contract::keys::{Build, BuildConstants, RenderKey, SimKey};
use engine::contract::render_state::{
    Hover, Overlays, Palette, Playhead, RenderState, StainGraph, TimeAxisSpec,
};
use engine::contract::sim_config::{
    ChartId, EscapeRule, Horizon, Integrator, KernelVariant, Links, Mapping, Plane, Regularisation,
    SimConfig, Stepper, Z_Q3,
};
#[cfg(feature = "controls")]
use engine::contract::sim_uniforms::SimUniforms;
use engine::contract::stain::preset;
use engine::field::Cpu;
use engine::field_service::Body;
use engine::first_slice::{march_key, uniforms_for};
use engine::flat_grid::survey_uniforms;
use engine::quadtree::cache::{QuadCache, QuadKey, Source};
use engine::quadtree::device::{Device, Gpu, ModuleHash};
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{Camera, MarchCount, Now, QuadSource, Settings, Wanted};
use engine::quadtree::Quad;
use engine::resolve::{resolve, Quads, ResolveError, Resolved};
use kernel::generated::links::{PeriodicBeta, Select, SoftsignAlpha, StickBreaking, TanhQ};
use render::assemble::Tier;
use validation::negative_control;

use crate::path_support;

/// Texels across: the smallest quad whose records still differ from texel to texel.
pub(crate) const N: usize = 4;

pub(crate) type SimEdit = (&'static str, fn(&mut SimConfig));
pub(crate) type RenderEdit = (&'static str, fn(&mut RenderState));
type KeyOf<'a> = &'a dyn Fn(&SimConfig) -> SimKey;

fn axis(k: usize) -> [f64; 8] {
    core::array::from_fn(|i| if i == k { 1.0 } else { 0.0 })
}

/// The latent chart on its `z_α × z_β` plane, to `T = 1`: eight landings.
pub(crate) fn view() -> SimConfig {
    SimConfig {
        horizon: Horizon::at(1.0),
        ..path_support::sim(Plane {
            z0: [0.1, -0.2, 0.3, 0.0, 0.1, 0.0, 0.2, -0.1],
            q1: axis(0),
            q2: axis(1),
        })
    }
}

fn outcome_stain() -> StainGraph {
    first_stains(1).remove(0)
}

/// The library's first `n` stains.
fn first_stains(n: usize) -> Vec<StainGraph> {
    let all = preset::library().expect("the library reads");
    assert!(all.len() >= n, "the library holds {} stains", all.len());
    all.into_iter().take(n).map(|p| p.graph).collect()
}

pub(crate) fn look() -> RenderState {
    RenderState {
        stain_graph: outcome_stain(),
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    }
}

fn swapped_links() -> Links {
    Links::of::<Select<StickBreaking, SoftsignAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>>()
        .expect("one momentum link")
}

/// Every edit a march reads. Those the CPU marches from the latent view come first; [`KEY_ONLY`] have no march here.
pub(crate) const MARCHED: [SimEdit; 14] = [
    ("the chart", |s| {
        s.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("positive masses")
    }),
    ("the held L_z", |s| s.chart.lz_star = Some(0.01)),
    ("a slice out of the plane", |s| s.plane.z0[2] += 0.25),
    ("a tilt", |s| s.plane.q1[3] += 0.5),
    ("a rotation in the plane", |s| {
        (s.plane.q1, s.plane.q2) = (axis(1), core::array::from_fn(|i| -axis(0)[i]))
    }),
    ("a link", |s| s.links.alpha = swapped_links().alpha),
    ("a link parameter", |s| {
        s.links.mass.params.insert("mu_max".into(), 3.0);
    }),
    ("the stepper", |s| s.integrator.stepper = Stepper::Yoshida4),
    ("the regularisation", |s| {
        s.integrator.regularisation = Regularisation::LogH
    }),
    ("the math mode", |s| s.fast_math = FastMath::On),
    ("T", |s| s.horizon.t = 1.5),
    ("Δ_sync", |s| s.horizon.delta_sync = 0.1),
    ("the stop option", |s| s.escape.stop_on_escape = true),
    ("r_coll", |s| s.collision.r_coll = 0.25),
];

pub(crate) const KEY_ONLY: [SimEdit; 3] = [
    ("an axis's mapping", |s| {
        s.chart.mapping[0] = Mapping::Linear
    }),
    ("the kernel variant", |s| {
        s.kernel_variant = KernelVariant::BringUp
    }),
    ("the escape rule", |s| s.escape.rule = EscapeRule::Chazy),
];

/// Every edit of the sim config no march reads.
pub(crate) const UNREAD: [SimEdit; 6] = [
    ("the lock", |s| {
        s.lock.locked = true;
        s.lock.z_locked = s.plane.z0;
    }),
    ("the slice frame", |s| {
        s.slice.frame.normal = Z_Q3 - 1;
        s.slice.frame.tau1 = 20.0;
    }),
    ("tau", |s| s.quality.tau *= 0.5),
    ("the spread copy", |s| s.quality.spread_copy = true),
    ("the FTLE add-on", |s| s.quality.ftle = true),
    // How a quad is marched to its records, not what they are: a quad held whole is served under any setting.
    ("the checkerboard", |s| {
        s.quality.checkerboard = engine::contract::sim_config::Checkerboard::Off
    }),
];

/// The edits that move the view on the plane it is on.
pub(crate) const IN_PLANE: [SimEdit; 3] = [
    ("a pan", |s| {
        s.plane.z0 = core::array::from_fn(|i| s.plane.z0[i] + 0.25 * s.plane.q1[i])
    }),
    ("a zoom", |s| {
        s.plane.q1 = s.plane.q1.map(|x| 0.5 * x);
        s.plane.q2 = s.plane.q2.map(|x| 0.5 * x);
    }),
    ("a pan and a zoom", |s| {
        s.plane.z0 = core::array::from_fn(|i| s.plane.z0[i] - 0.125 * s.plane.q2[i]);
        s.plane.q1 = s.plane.q1.map(|x| 2.0 * x);
        s.plane.q2 = s.plane.q2.map(|x| 2.0 * x);
    }),
];

/// Every edit the colour pass is keyed on.
pub(crate) const COLOURED: [RenderEdit; 4] = [
    ("the stain", |r| r.stain_graph = first_stains(2).remove(1)),
    ("an overlay", |r| r.overlays.grid = !r.overlays.grid),
    ("the debug view", |r| r.debug_view = true),
    ("the time axis", |r| {
        r.time_axis = Some(TimeAxisSpec {
            time_vertical: true,
            ic_axis: "alpha".into(),
            t_lo: 0.0,
            t_hi: 1.0,
            log: false,
            rows: 8,
        })
    }),
];

/// The render state's values that are in no key.
pub(crate) const UNKEYED_RENDER: [RenderEdit; 2] = [
    ("the playhead", |r| r.playhead.t = 0.5),
    ("the hover", |r| r.hover.at = Some([0.25, 0.75])),
];

pub(crate) fn edited(edit: fn(&mut SimConfig)) -> SimConfig {
    let mut s = view();
    edit(&mut s);
    assert_ne!(s, view(), "the edit changes nothing");
    s
}

/// The anchor a front end keeps its quads on from `held`, no quad held.
pub(crate) fn anchor(held: &SimConfig, view: &SimConfig) -> SimConfig {
    engine::contract::keys::anchor(Some(held), [], view)
}

/// `key` with `component` dropped: the edited config is keyed as the base.
#[cfg(feature = "controls")]
fn dropping(edit: fn(&mut SimConfig)) -> impl Fn(&SimConfig) -> SimKey {
    let changed = edited(edit);
    move |s| match *s == changed {
        true => SimKey::of(&view()),
        false => SimKey::of(s),
    }
}

/// Runs `check` once with each of `parts` dropped. Panics with `every part dropped fails` only where each run failed
/// naming its part, so a part whose loss goes unseen fails the control.
#[cfg(feature = "controls")]
pub(crate) fn each_dropped<T: Copy>(parts: &[(&'static str, T)], check: impl Fn(T)) {
    for (name, part) in parts {
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(*part)));
        let said = run.err().and_then(|e| e.downcast::<String>().ok());
        assert!(
            said.as_ref().is_some_and(|m| m.contains(name)),
            "{name} dropped goes unseen: {said:?}"
        );
    }
    panic!("every part dropped fails");
}

/// The root quad of a view followed as a front end does: the anchor kept over a pan, the plan made by `resolve`, the
/// quads marched on the CPU and kept.
pub(crate) struct Rig {
    source: Threaded,
    cache: QuadCache,
    anchor: SimConfig,
    /// A fault: the quads held are dropped where the render state changes.
    drop_on_render: bool,
    /// A fault: the planes of the quads held are not looked at for an anchor.
    held_unread: bool,
    look: RenderState,
    /// `E`, the supersampling copies beside copy 0.
    pub(crate) copies: u32,
}

/// What one frame did.
pub(crate) struct Frame {
    pub(crate) resolved: Resolved,
    pub(crate) count: MarchCount,
    /// The records drawn, as text: copy 0's.
    pub(crate) records: String,
}

impl Rig {
    pub(crate) fn new() -> Self {
        Self {
            source: Threaded::with_workers(std::sync::Arc::new(Cpu), 1),
            cache: QuadCache::default(),
            anchor: view(),
            drop_on_render: false,
            held_unread: false,
            look: look(),
            copies: 0,
        }
    }

    #[cfg(feature = "controls")]
    pub(crate) fn reading_no_held_plane(mut self) -> Self {
        self.held_unread = true;
        self
    }

    /// One frame of `sim` and `render` at landing `k`, every quad it asks for marched to its end.
    pub(crate) fn frame(&mut self, sim: &SimConfig, render: &RenderState, k: u32) -> Frame {
        if self.drop_on_render && *render != self.look {
            self.cache = QuadCache::default();
        }
        self.look = render.clone();
        let held = self.cache.keys().map(|k| k.sim.config());
        self.anchor = engine::contract::keys::anchor(
            Some(&self.anchor),
            held.filter(|_| !self.held_unread),
            sim,
        );
        let settings = Settings {
            landing: Some(k),
            checkerboard: false,
            copies: self.copies,
            ..Settings::default()
        };
        let resolved = lower(&self.anchor, render, &settings, &self.cache)
            .unwrap_or_else(|e| panic!("the view does not resolve: {e}"));
        let mut keys: Vec<_> = resolved
            .dispatch
            .submit
            .iter()
            .map(|r| (self.source.submit(r), r.key.clone()))
            .collect();
        while !keys.is_empty() {
            for d in self.source.poll(1) {
                let at = keys.iter().position(|(j, _)| *j == d.job).expect("a job");
                let key = keys.swap_remove(at).1;
                let body = d.result.unwrap_or_else(|e| panic!("the march failed: {e}"));
                assert!(self.cache.insert(key, body), "a whole quad is kept");
            }
            std::thread::yield_now();
        }
        self.source.keep(&resolved.dispatch.keep);
        let key = QuadKey::from(&self.anchor, &Quad::root(N), Source::cpu()).at_landing(Some(k));
        let records = match self.cache.get(&key).expect("the quad is held") {
            Body::Stored(s) => format!("{:?}", s.records),
            Body::Outcomes { .. } => panic!("the CPU stores records"),
        };
        Frame {
            resolved,
            count: self.source.marched(),
            records,
        }
    }
}

/// `sim` and `render` resolved for the root quad under `settings` with `cache` held.
pub(crate) fn lower(
    sim: &SimConfig,
    render: &RenderState,
    settings: &Settings,
    cache: &QuadCache,
) -> Result<Resolved, ResolveError> {
    let camera = Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        pointer: None,
        rested: true,
    };
    let wanted = [Wanted {
        address: Quad::root(N).address,
        complexity: 0.0,
    }];
    resolve(
        sim,
        render,
        Tier {
            has_ftle: false,
            has_word: true,
        },
        &Quads {
            settings,
            n: N,
            now: Now {
                camera: &camera,
                wanted: &wanted,
                cache,
                in_flight: &[],
                failed: &|_| false,
            },
        },
    )
}

/// The march of `sim`'s root quad, stood at landing 2 under [`view`], taken to landing 3 under `sim`.
fn onward(sim: &SimConfig) -> MarchCount {
    let mut rig = Rig::new();
    let first = rig.frame(&view(), &look(), 2).count;
    assert_eq!(
        (first.from_zero, first.continued),
        (1, 0),
        "the first march"
    );
    rig.frame(sim, &look(), 3).count
}

/// Fails unless `sim`'s next landing is marched from `t = 0`.
fn check_reboots(name: &str, sim: &SimConfig) {
    let c = onward(sim);
    assert_eq!(
        (c.from_zero, c.continued),
        (1, 0),
        "{name}: the march does not start again from t = 0"
    );
}

// ── The sim key ──────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_components(key: KeyOf) {
    let base = key(&view());
    for (name, edit) in MARCHED.iter().chain(&KEY_ONLY) {
        assert_ne!(key(&edited(*edit)), base, "{name} is off the sim key");
    }
    for (name, edit) in &UNREAD {
        assert_eq!(key(&edited(*edit)), base, "{name} is on the sim key");
    }
    for (name, edit) in &IN_PLANE {
        let moved = anchor(&view(), &edited(*edit));
        assert_eq!(key(&moved), base, "{name} changes the sim key");
    }
}

#[test]
fn sim_key_components() {
    check_components(&SimKey::of);
    for (name, edit) in &MARCHED {
        check_reboots(name, &edited(*edit));
    }
    for (name, edit) in UNREAD.iter().chain(&IN_PLANE) {
        let c = onward(&edited(*edit));
        assert_eq!(
            (c.from_zero, c.continued, c.landings),
            (0, 1, 1),
            "{name}: the march does not go on from landing 2"
        );
    }
}

negative_control!(
    sim_key_components,
    "a sim key with any one component dropped",
    expected = "every part dropped fails",
    {
        let parts: Vec<SimEdit> = MARCHED.iter().chain(&KEY_ONLY).copied().collect();
        each_dropped(&parts, |edit| check_components(&dropping(edit)))
    }
);

/// Fails unless `edit` changes the key and the signature and marches again to other records.
fn check_remarched(name: &str, edit: fn(&mut SimConfig), key: KeyOf) {
    let (old, new) = (key(&view()), key(&edited(edit)));
    assert_ne!(old, new, "{name} is off the sim key");
    let quad = |sim: SimKey| QuadKey {
        sim,
        ..QuadKey::from(&view(), &Quad::root(N), Source::cpu())
    };
    assert_ne!(
        quad(old).signature(),
        quad(new).signature(),
        "{name} is off the signature"
    );
    let mut rig = Rig::new();
    let before = rig.frame(&view(), &look(), 2).records;
    let after = rig.frame(&edited(edit), &look(), 2);
    assert_eq!(
        (after.count.from_zero, after.count.continued),
        (1, 0),
        "{name}: the march does not start again from t = 0"
    );
    assert_ne!(
        before, after.records,
        "{name}: the records are the old ones"
    );
}

const LINK_SWAP: SimEdit = ("a link", |s| s.links.alpha = swapped_links().alpha);

#[test]
fn link_swap_sim_key() {
    check_remarched(LINK_SWAP.0, LINK_SWAP.1, &SimKey::of);
}

negative_control!(
    link_swap_sim_key,
    "a key without the link ids",
    expected = "a link is off the sim key",
    check_remarched(LINK_SWAP.0, LINK_SWAP.1, &dropping(LINK_SWAP.1))
);

/// Every pair but the default.
fn other_pairs() -> Vec<Integrator> {
    Regularisation::ALL
        .into_iter()
        .flat_map(|regularisation| {
            Stepper::ALL.into_iter().map(move |stepper| Integrator {
                regularisation,
                stepper,
            })
        })
        .filter(|&i| i != Integrator::default())
        .collect()
}

fn check_occupants(key: KeyOf) {
    for integrator in other_pairs() {
        let sim = SimConfig {
            integrator,
            ..view()
        };
        assert_ne!(key(&sim), key(&view()), "{integrator:?} is off the sim key");
        // The CPU binds the pair the config names, and the GPU's entry is that pair's.
        engine::field::occupant::bind(sim.integrator).unwrap_or_else(|e| panic!("{e:?}"));
        let resolved = lower(&sim, &look(), &Settings::default(), &QuadCache::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            resolved.compute_key.survey.integrator, sim.integrator,
            "the GPU's entry is another pair's"
        );
    }
}

#[test]
fn occupant_on_sim_key() {
    check_occupants(&SimKey::of);
    for integrator in other_pairs() {
        check_reboots(
            &format!("{integrator:?}"),
            &SimConfig {
                integrator,
                ..view()
            },
        );
    }
}

negative_control!(
    occupant_on_sim_key,
    "a key without the integrator",
    expected = "is off the sim key",
    check_occupants(&|s| SimKey::of(&SimConfig {
        integrator: Integrator::default(),
        ..s.clone()
    }))
);

fn check_n_max(build: &dyn Fn(&BuildConstants) -> Build) {
    let now = BuildConstants::current();
    let n_max = now.uniforms.n_max / 2;
    let uniforms = now
        .uniforms
        .with_substep_law(now.uniforms.r_sub, now.uniforms.gamma_sub, n_max)
        .expect("a smaller cap has a table");
    let other = BuildConstants { uniforms, ..now };
    assert_ne!(
        SimKey::in_build(&view(), build(&other)),
        SimKey::in_build(&view(), build(&now)),
        "N_max is off the sim key"
    );
    let march = march_key(&uniforms).unwrap_or_else(|e| panic!("{e}"));
    let gpu = survey_uniforms(&march, 64).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(march.loop_values.n_max, n_max, "the CPU's N_max");
    assert_eq!(gpu.key.z, n_max, "the GPU's N_max");
}

#[test]
fn n_max_sim_key() {
    check_n_max(&Build::of);
}

negative_control!(
    n_max_sim_key,
    "a key without N_max",
    expected = "N_max is off the sim key",
    check_n_max(&|c| Build::of(&BuildConstants {
        uniforms: SimUniforms::default(),
        ..*c
    }))
);

fn check_math_mode(key: KeyOf) {
    assert_eq!(view().fast_math, FastMath::default(), "the default mode");
    assert_eq!(
        key(&view()).config().fast_math,
        FastMath::Off,
        "the shipped mode"
    );
    let on = SimConfig {
        fast_math: FastMath::On,
        ..view()
    };
    assert_ne!(key(&on), key(&view()), "the math mode is off the sim key");
    let quad = |s: &SimConfig| QuadKey::from(s, &Quad::root(N), Source::cpu());
    assert_ne!(
        quad(&on).signature(),
        quad(&view()).signature(),
        "the math mode is off the signature"
    );
    for (sim, mode) in [(view(), FastMath::Off), (on.clone(), FastMath::On)] {
        let resolved = lower(&sim, &look(), &Settings::default(), &QuadCache::default())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(resolved.compute_key.fast_math, mode, "the pipeline's mode");
        let march = uniforms_for(&sim).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(march.fast_math, mode, "the mode the march binds");
    }
    check_reboots("the math mode", &on);
}

#[test]
fn math_mode_sim_key() {
    check_math_mode(&SimKey::of);
}

negative_control!(
    math_mode_sim_key,
    "a key without the math mode",
    expected = "the math mode is off the sim key",
    check_math_mode(&|s| SimKey::of(&SimConfig {
        fast_math: FastMath::Off,
        ..s.clone()
    }))
);

/// Each build constant changed alone, named.
fn changed_constants() -> Vec<(&'static str, BuildConstants)> {
    let c = BuildConstants::current();
    let mut out = vec![
        (
            "r_pole",
            BuildConstants {
                r_pole: 2.0 * c.r_pole,
                ..c
            },
        ),
        (
            "δ_dep",
            BuildConstants {
                delta_dep: 2.0 * c.delta_dep,
                ..c
            },
        ),
        (
            "η",
            BuildConstants {
                eta: 2.0 * c.eta,
                ..c
            },
        ),
        (
            "the level a patch is tried from",
            BuildConstants {
                patch: [c.patch[0] + 1.0, c.patch[1], c.patch[2], c.patch[3]],
                ..c
            },
        ),
        (
            "a patch's bound",
            BuildConstants {
                patch: [c.patch[0], 2.0 * c.patch[1], c.patch[2], c.patch[3]],
                ..c
            },
        ),
        (
            "a patch's rounding",
            BuildConstants {
                patch: [c.patch[0], c.patch[1], 2.0 * c.patch[2], c.patch[3]],
                ..c
            },
        ),
        (
            "a morph's miss",
            BuildConstants {
                patch: [c.patch[0], c.patch[1], c.patch[2], 2.0 * c.patch[3]],
                ..c
            },
        ),
        (
            "the schema",
            BuildConstants {
                schema: c.schema ^ 1,
                ..c
            },
        ),
    ];
    out.extend(
        crate::sim_uniforms::every_value_changed()
            .map(|(name, uniforms)| (name, BuildConstants { uniforms, ..c })),
    );
    out
}

fn check_build(key: &dyn Fn(&BuildConstants) -> SimKey) {
    let now = BuildConstants::current();
    assert_eq!(key(&now), SimKey::of(&view()), "this build's constants");
    for (name, c) in changed_constants() {
        assert_ne!(key(&c), key(&now), "{name} is off the sim key");
        assert_ne!(
            key(&c).digest().expect("a digest"),
            key(&now).digest().expect("a digest"),
            "{name} is off the digest"
        );
    }
}

#[test]
fn sim_key_build_constants() {
    check_build(&|c| SimKey::in_build(&view(), Build::of(c)));
}

negative_control!(
    sim_key_build_constants,
    "a key built without the constants' digest",
    expected = "r_pole is off the sim key",
    check_build(&|_| SimKey::of(&view()))
);

fn check_link_params(key: &dyn Fn(&SimConfig) -> QuadKey) {
    for (block, param) in [("mass", "mu_max"), ("momenta", "q_max")] {
        let mut other = view();
        let choice = match block {
            "mass" => &mut other.links.mass,
            _ => &mut other.links.momenta,
        };
        let at = choice
            .params
            .get_mut(param)
            .expect("the default's parameter");
        *at *= 0.75;
        let mut cache = QuadCache::default();
        assert!(cache.insert(key(&view()), whole()), "kept");
        assert!(cache.get(&key(&view())).is_some(), "its own key");
        assert!(
            cache.get(&key(&other)).is_none(),
            "two values of {param} share a cache entry"
        );
    }
}

/// A whole quad of outcomes.
pub(crate) fn whole() -> Body {
    let field = engine::field::Field {
        size: [N, N],
        outcomes: vec![Default::default(); N * N],
    };
    Body::Outcomes {
        field,
        why: engine::field::FieldError::Readback("no records".into()),
    }
}

fn root_key(s: &SimConfig) -> QuadKey {
    QuadKey::from(s, &Quad::root(N), Source::cpu())
}

#[test]
fn sim_key_link_params() {
    check_link_params(&root_key);
}

negative_control!(
    sim_key_link_params,
    "a key of the link ids alone",
    expected = "two values of mu_max share a cache entry",
    check_link_params(&|s| root_key(&SimConfig {
        links: Links::defaults(),
        ..s.clone()
    }))
);

// ── The render key ───────────────────────────────────────────────────────────────────────────────────────────────────

/// Fails unless each of `looks`, drawn after the quad is held at landing 2, dispatches nothing and leaves the records
/// and both compute outputs as they are.
fn check_no_dispatch(mut rig: Rig, looks: &[(String, RenderState)]) {
    let first = rig.frame(&view(), &look(), 2);
    assert_eq!(first.resolved.dispatch.submit.len(), 1, "the first frame");
    for (name, render) in looks {
        let f = rig.frame(&view(), render, 2);
        assert!(
            f.resolved.dispatch.submit.is_empty() && f.resolved.dispatch.cancel.is_empty(),
            "{name} dispatches a march"
        );
        assert_eq!(f.count.from_zero + f.count.continued, 0, "{name} marches");
        assert_eq!(f.records, first.records, "{name} changes the records");
        assert_eq!(
            (f.resolved.compute_key, f.resolved.compute_uniforms),
            (first.resolved.compute_key, first.resolved.compute_uniforms),
            "{name} changes the compute side"
        );
    }
    // The march goes on where it stood, so nothing above lost it.
    let onward = rig.frame(&view(), &look(), 3).count;
    assert_eq!((onward.from_zero, onward.continued), (0, 1), "the march");
}

fn swap() -> Vec<(String, RenderState)> {
    let mut r = look();
    r.stain_graph = first_stains(2).remove(1);
    vec![("another stain".into(), r)]
}

#[cfg(feature = "controls")]
fn faulty_rig() -> Rig {
    Rig {
        drop_on_render: true,
        ..Rig::new()
    }
}

#[test]
fn render_swap_no_dispatch() {
    check_no_dispatch(Rig::new(), &swap());
    let fragment = |r: &RenderState| {
        lower(&view(), r, &Settings::default(), &QuadCache::default())
            .unwrap_or_else(|e| panic!("{e}"))
            .fragment_key
    };
    assert_ne!(
        fragment(&look()),
        fragment(&swap()[0].1),
        "another stain is another fragment pipeline"
    );
}

negative_control!(
    render_swap_no_dispatch,
    "a view that drops its quads on a render edit",
    expected = "another stain dispatches a march",
    check_no_dispatch(faulty_rig(), &swap())
);

/// Every library stain; each with every value its nodes admit nudged; every coloured edit.
fn every_look() -> Vec<(String, RenderState)> {
    let mut out = Vec::new();
    for p in preset::library().expect("the library reads") {
        let mut r = look();
        r.stain_graph = p.graph.clone();
        out.push((p.id.to_owned(), r));
        let ids: Vec<_> = p.graph.nodes().map(|n| n.id).collect();
        for id in ids {
            for u in p.graph.uniforms(id).expect("the node's uniforms") {
                let value: Vec<f64> = u.default.iter().map(|v| v * 0.5 + 0.125).collect();
                let mut g = p.graph.clone();
                if g.set_param(id, &u.name, value).is_ok() {
                    let mut r = look();
                    r.stain_graph = g;
                    out.push((format!("{}'s {}", p.id, u.name), r));
                }
            }
        }
    }
    for (name, edit) in COLOURED.iter().chain(&UNKEYED_RENDER) {
        let mut r = look();
        edit(&mut r);
        out.push(((*name).to_owned(), r));
    }
    out
}

#[test]
fn render_key_property() {
    let looks = every_look();
    println!("{} looks", looks.len());
    let stains = preset::library().expect("the library reads").len();
    assert!(looks.len() > 2 * stains, "too few values are nudged");
    check_no_dispatch(Rig::new(), &looks);
}

negative_control!(
    render_key_property,
    "a view that drops its quads on a render edit",
    expected = "dispatches a march",
    check_no_dispatch(faulty_rig(), &every_look())
);

fn check_flips(sim_key: KeyOf, render_key: &dyn Fn(&RenderState) -> RenderKey) {
    let (s0, r0) = (sim_key(&view()), render_key(&look()));
    for (name, edit) in MARCHED.iter().chain(&KEY_ONLY) {
        let s = anchor(&view(), &edited(*edit));
        assert_ne!(sim_key(&s), s0, "{name} does not flip the sim key");
    }
    for (name, edit) in UNREAD.iter().chain(&IN_PLANE) {
        let s = anchor(&view(), &edited(*edit));
        assert_eq!(sim_key(&s), s0, "{name} flips the sim key");
    }
    for (name, edit) in &COLOURED {
        let mut r = look();
        edit(&mut r);
        assert_ne!(render_key(&r), r0, "{name} does not flip the render key");
    }
    for (name, edit) in &UNKEYED_RENDER {
        let mut r = look();
        edit(&mut r);
        assert_eq!(render_key(&r), r0, "{name} flips the render key");
    }
}

fn shipped_render_key(r: &RenderState) -> RenderKey {
    RenderKey::of(r).expect("the stain has a form")
}

#[test]
fn keys_flip_exactly() {
    check_flips(&SimKey::of, &shipped_render_key);
}

negative_control!(
    keys_flip_exactly,
    "a render key with any one component dropped",
    expected = "every part dropped fails",
    each_dropped(&COLOURED, |edit| {
        let mut changed = look();
        edit(&mut changed);
        check_flips(&SimKey::of, &|r| {
            shipped_render_key(&if *r == changed { look() } else { r.clone() })
        })
    })
);

// ── resolve() ────────────────────────────────────────────────────────────────────────────────────────────────────────

fn check_resolved(go: &dyn Fn(&SimConfig, &RenderState) -> Resolved) {
    let sim = SimConfig {
        integrator: Integrator {
            regularisation: Regularisation::LogH,
            stepper: Stepper::Yoshida4,
        },
        ..view()
    };
    let mut render = look();
    render.playhead.t = 0.5;
    let form = render.stain_graph.canonical().expect("a form");
    let r = go(&sim, &render);
    assert_eq!(r.compute_key.survey.integrator, sim.integrator, "the pair");
    assert!(!r.compute_key.bring_up, "the physics");
    assert_eq!(r.compute_uniforms.t_horizon, 1.0, "T");
    assert_eq!(
        r.compute_uniforms.delta_sync, sim.horizon.delta_sync,
        "Δ_sync"
    );
    assert_eq!(r.fragment_key.fragment, form.fragment_key(), "the stain");
    assert!(
        r.fragment_key.has_word && !r.fragment_key.has_ftle,
        "the tier"
    );
    assert_eq!(r.fragment_uniforms.t, 0.5, "the playhead");
    let params: Vec<_> = form.nodes.iter().map(|n| &n.params).collect();
    let bound: Vec<_> = r
        .fragment_uniforms
        .nodes
        .iter()
        .map(|n| &n.params)
        .collect();
    assert_eq!(bound, params, "the nodes' values");
    let asked: Vec<_> = r.dispatch.submit.iter().map(|q| &q.key).collect();
    assert_eq!(asked, [&root_key(&sim)], "the quads to march");
}

fn shipped_resolve(sim: &SimConfig, render: &RenderState) -> Resolved {
    lower(sim, render, &Settings::default(), &QuadCache::default())
        .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn resolve_outputs() {
    check_resolved(&shipped_resolve);
    // A clock dispatch refuses is refused here, not handed on.
    let mut bad = view();
    bad.horizon.t = -1.0;
    let refused = lower(&bad, &look(), &Settings::default(), &QuadCache::default());
    assert!(
        matches!(refused, Err(ResolveError::Uniforms(_))),
        "a negative horizon resolves"
    );
}

negative_control!(
    resolve_outputs,
    "a resolve that plans nothing",
    expected = "the quads to march",
    check_resolved(&|s, r| {
        let mut out = shipped_resolve(s, r);
        out.dispatch.submit.clear();
        out
    })
);

// ── A cached quad's identity and signature ───────────────────────────────────────────────────────────────────────────

fn check_identity(key: &dyn Fn(&SimConfig) -> QuadKey) {
    let base = view();
    for (name, edit) in &MARCHED[..5] {
        let s = anchor(&base, &edited(*edit));
        assert_ne!(
            key(&s).identity(),
            key(&base).identity(),
            "{name} keeps the identity"
        );
        let mut cache = QuadCache::default();
        assert!(cache.insert(key(&base), whole()) && cache.insert(key(&s), whole()));
        assert_eq!(cache.len(), 2, "{name} shares the entry");
    }
    for (name, edit) in &IN_PLANE {
        let s = anchor(&base, &edited(*edit));
        assert_eq!(
            key(&s).identity(),
            key(&base).identity(),
            "{name} changes the identity"
        );
    }
}

#[test]
fn cache_identity() {
    check_identity(&root_key);
}

negative_control!(
    cache_identity,
    "an identity with the chart or any part of the plane dropped",
    expected = "every part dropped fails",
    each_dropped(&MARCHED[..5], |edit| {
        let changed = edited(edit);
        check_identity(&|s| root_key(&if *s == changed { view() } else { s.clone() }))
    })
);

pub(crate) fn gpu(adapter: &str, driver: &str, module: &str) -> Source {
    let mut info = wgpu::AdapterInfo::new(wgpu::DeviceType::IntegratedGpu, wgpu::Backend::Vulkan);
    info.name = adapter.to_owned();
    Source::Real(Gpu::native(&info, driver, ModuleHash::of(module)).expect("a native adapter"))
}

/// The quad's key with each part of its signature changed alone, named.
fn signatures() -> Vec<(&'static str, QuadKey)> {
    let base = root_key(&view());
    let of = |s: &SimConfig| root_key(s);
    let mut out: Vec<(&'static str, QuadKey)> = MARCHED[5..]
        .iter()
        .chain(&KEY_ONLY[1..])
        .map(|(name, edit)| (*name, of(&edited(*edit))))
        .collect();
    out.push((
        "N",
        QuadKey {
            n: 2 * N,
            ..base.clone()
        },
    ));
    out.push((
        "the copy",
        QuadKey {
            copy: 1,
            ..base.clone()
        },
    ));
    out.push((
        "the source",
        QuadKey {
            source: gpu("llvmpipe", "Mesa 24.0.5", "a"),
            ..base.clone()
        },
    ));
    for (name, c) in changed_constants() {
        out.push((
            name,
            QuadKey {
                sim: SimKey::in_build(&view(), Build::of(&c)),
                ..base.clone()
            },
        ));
    }
    out
}

fn check_signatures(seen: &dyn Fn(&QuadKey) -> QuadKey) {
    let base = root_key(&view());
    let mut cache = QuadCache::default();
    assert!(cache.insert(seen(&base), whole()), "kept");
    assert!(cache.get(&seen(&base)).is_some(), "its own key");
    for (name, key) in signatures() {
        let key = seen(&key);
        assert_eq!(key.identity(), base.identity(), "{name} is not one part");
        assert_ne!(
            key.signature(),
            base.signature(),
            "{name} is off the signature"
        );
        assert!(cache.get(&key).is_none(), "{name} differing hits");
    }
}

#[test]
fn compat_signature() {
    check_signatures(&QuadKey::clone);
    // More copies ask for the copies added; the ones held keep their keys.
    let asked = |copies: u32| {
        let settings = Settings {
            copies,
            ..Settings::default()
        };
        lower(&view(), &look(), &settings, &QuadCache::default())
            .unwrap_or_else(|e| panic!("{e}"))
            .dispatch
            .submit
    };
    let (one, four) = (asked(0), asked(3));
    assert_eq!((one.len(), one[0].copy()), (1, 0), "E = 1");
    assert_eq!(
        one[0].key.signature(),
        four[0].key.signature(),
        "E is on copy 0's signature"
    );
}

negative_control!(
    compat_signature,
    "a signature with any one part dropped",
    expected = "every part dropped fails",
    {
        let parts: Vec<(&'static str, usize)> = signatures()
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (*name, i))
            .collect();
        each_dropped(&parts, |i| {
            let dropped = signatures()[i].1.clone();
            check_signatures(&|k| match *k == dropped {
                true => root_key(&view()),
                false => k.clone(),
            })
        })
    }
);

fn check_occupant_signature(key: &dyn Fn(&SimConfig) -> SimKey) {
    for (name, edit) in &MARCHED[7..9] {
        check_remarched(name, *edit, key);
    }
}

#[test]
fn signature_occupant() {
    check_occupant_signature(&SimKey::of);
}

negative_control!(
    signature_occupant,
    "a key of the stepper alone",
    expected = "the regularisation is off the sim key",
    check_occupant_signature(&|s| {
        let mut s = s.clone();
        s.integrator.regularisation = Regularisation::default();
        SimKey::of(&s)
    })
);

/// The payload schema's version with the first packed entry moved one bit where `moved`.
fn schema(moved: bool) -> u64 {
    use ledger::schema::Location;
    let layout = ledger::layout();
    let mut entries = ledger::gen::validate(&layout).expect("the layout validates");
    if moved {
        let offset = entries
            .iter_mut()
            .find_map(|e| match &mut e.location {
                Location::Packed { offset, .. } => Some(offset),
                _ => None,
            })
            .expect("a packed entry");
        *offset ^= 1;
    }
    let structs = ledger::payload::structs();
    let hashed = ledger::version::Hashed::payload(&layout.words, &entries, &structs);
    ledger::version::schema_version(&hashed).expect("a version")
}

fn check_stale(build: &dyn Fn(u64) -> Build) {
    let key = |schema: u64| QuadKey {
        sim: SimKey::in_build(&view(), build(schema)),
        ..root_key(&view())
    };
    let (now, moved) = (key(schema(false)), key(schema(true)));
    assert_eq!(now, root_key(&view()), "this build's schema");
    assert_ne!(schema(true), schema(false), "the schema's hash");
    assert_ne!(moved.signature(), now.signature(), "the signature");
    let mut cache = QuadCache::default();
    assert!(cache.insert(moved, whole()), "kept");
    assert!(cache.get(&now).is_none(), "a stale quad is served");
}

#[test]
fn stale_schema() {
    check_stale(&|schema| {
        Build::of(&BuildConstants {
            schema,
            ..BuildConstants::current()
        })
    });
}

negative_control!(
    stale_schema,
    "a signature without the schema",
    expected = "the signature",
    check_stale(&|_| Build::current())
);

fn check_device_signature(source: &dyn Fn(Source) -> Source) {
    let devices = [
        ("the CPU", Source::Real(Device::Cpu)),
        ("the device", gpu("llvmpipe", "Mesa 24.0.5", "a")),
        ("the adapter", gpu("lavapipe", "Mesa 24.0.5", "a")),
        ("the driver", gpu("llvmpipe", "Mesa 24.1.0", "a")),
        ("the module", gpu("llvmpipe", "Mesa 24.0.5", "b")),
    ];
    let key = |s: &Source| QuadKey {
        source: source(s.clone()),
        ..root_key(&view())
    };
    for (i, (_, held)) in devices.iter().enumerate() {
        let mut cache = QuadCache::default();
        assert!(cache.insert(key(held), whole()), "kept");
        for (j, (name, other)) in devices.iter().enumerate() {
            assert_eq!(
                key(other).signature() == key(held).signature(),
                i == j,
                "{name}: the signatures"
            );
            assert_eq!(
                cache.get(&key(other)).is_some(),
                i == j,
                "{name}: another device's quad is served"
            );
        }
    }
}

#[test]
fn signature_device() {
    check_device_signature(&|s| s);
}

negative_control!(
    signature_device,
    "a signature without the device's identity",
    expected = "the device: the signatures",
    check_device_signature(&|_| Source::cpu())
);
