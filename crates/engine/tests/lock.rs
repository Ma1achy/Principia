//! The lock (chart_decoder_contract Part 4, "The lock (projective microscope)" and "The lock's construction, defined";
//! render_gui_spec §G4; R-69; TASK-M2-23): each gesture's typed `SetField` edits, applied through the real state store,
//! and every pixel read through the kernel's own chart maps and decode.
//!
//! - `lock_set` (REQ-GUI-004): on the affine chart and on two nonlinear charts, the centre pixel's IC after the lock is
//!   the clicked pixel's, bit for bit, the nonlinear chart rebuilt on the post-lock `z₀`; a lock at a point `validate`
//!   refuses sets nothing.
//! - `lock_anchor_invariance` (REQ-GUI-005): a property under `validation::prop` (`CASES` = 256, REQ-VAL-151): random
//!   tilts, zooms and chart switches leave the centre IC bitwise constant; an excursion moves it, and snap-back
//!   restores the stored anchor bitwise.
//! - `lock_sliders` (REQ-GUI-006): a slider moved while locked is an excursion along its control, re-based on the
//!   anchor; unlock leaves the free state the last locked one.
//! - `lock_setfields` (REQ-GUI-007): every lock gesture emits undoable `SetField`s on `SimConfig`'s lock group and `z₀`,
//!   and on a nonlinear chart its window.
//! - `lock_kernel_uniform_identical` (REQ-SYS-012): the kernel's uniform has no lock field, and a locked and a free
//!   view of one plane give it bitwise; the GPU half is `lock_gpu.rs`.
//! - `lock_infeasible_tilt` (REQ-CHART-010): a tilt of a locked `(L_z, E)` view past the parabola tags the pixels it
//!   carries out, and lock validation gives one notice: the switch to the latent chart, with a re-centre to the
//!   centre's own nearest feasible point only where an excursion carried the centre out (R-593).
//! - `curve_tilt_requires_lock` (REQ-CHART-007): a curve axis's tangent tilt is refused free, and locked it reads
//!   `γ′(ν₀)` pulled back to the latent controls; it is refused, naming the controls, where a link's inverse clamps.
//! - `lock_window_undo` (REQ-SYS-011; R-69, R-466; TASK-M2-21): a nonlinear chart's window is held in `SimConfig`'s
//!   chart group, and the lock's command, `z₀`, the lock group and the re-centred window sent under one history key, is
//!   one history entry: one undo restores all three, and one redo sets them again.

use crate::path_shim;

use engine::chart_authoring::charts::{nu_embed, NU_CURVE};
use engine::chart_authoring::CurvePoint;
use engine::contract::interface::EngineInterface;
use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use engine::contract::set_field::{Edit, HistoryKey, SetField, SimField};
use engine::contract::sim_config::{
    Chart, Collision, Horizon, Integrator, KernelVariant, Latent, Links, Lock, Plane, Quality,
    SimConfig, Slice, SliceFrame, Z_Q3,
};
use engine::contract::store::StateStore;
use engine::lock::{
    centre, curve_tangent, curve_tilt, kernel_chart, point, slider, validate, FrozenControls,
    LockError, Nearest, Notice, Pixel, Report, Tag, Window,
};
use engine::lookup::Tolerances;
use engine::nav::directions::hidden;
use kernel::chart::invariant::Invariant;
use kernel::chart::mixed::{Alpha, ZMu1};
use kernel::chart::{
    ChartDecode, Constraint, InvariantLE, InvariantLK, Latent as LatentChart, Mixed,
    ValidationResult,
};
use kernel::decode::descriptor::potential;
use kernel::decode::{decode, Ic};
use kernel::encode::by_kind::{feasibility, invariants, Feasibility};
use kernel::encode::SimplexClamp;
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::{
    Defaults, Link, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ, SoftmaxTanh,
    StickBreaking,
};
use kernel::stage::decode::DecodeUniforms;
use path_shim::{
    move_slider, oblique, recentre, set, set_on_chart, slice, snap_back, unlock, zoom,
    ChartConstructor, ChartLock,
};
use proptest::prelude::*;
use validation::negative_control;
use validation::prop::{check_with_seed, run};
use validation::roundtrip::phys;

type Sticks =
    Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

fn sim(plane: Plane) -> SimConfig {
    SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            id: Default::default(),
            mapping: Default::default(),
            lz_star: None,
        },
        plane,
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
        horizon: Horizon::at(100.0),
        collision: Collision::default(),
        escape: Default::default(),
        quality: Quality::default(),
    }
}

fn store(sim: SimConfig) -> StateStore {
    StateStore::new(
        sim,
        RenderState {
            stain_graph: StainGraph::new(),
            overlays: Overlays::default(),
            hover: Hover::default(),
            palette: Palette {},
            playhead: Playhead { t: 0.0 },
            debug_view: false,
            time_axis: None,
        },
    )
}

/// The `SimConfig` the store holds.
fn now(s: &mut StateStore) -> SimConfig {
    s.snapshot().sim
}

/// Applies `edits` through the store.
fn apply(s: &mut StateStore, edits: impl IntoIterator<Item = SetField>) {
    for e in edits {
        s.set_field(e);
    }
}

fn scale(a: &Latent, k: f64) -> Latent {
    a.map(|x| k * x)
}

/// An oblique, zoomed plane through an off-origin centre.
fn oblique_plane() -> Plane {
    let a = [0.3, -1.1, 0.4, 0.2, -0.7, 0.9, 0.05, -0.3];
    let b = [-0.6, 0.2, 1.3, -0.4, 0.1, 0.5, -0.8, 0.25];
    let z0 = [0.4, -0.2, 0.1, -0.3, 0.2, 0.05, 0.6, -0.5];
    let p = oblique(z0, &a, &b).expect("independent draws span a plane");
    Plane {
        z0: p.z0,
        q1: scale(&p.q1, 0.3),
        q2: scale(&p.q2, 0.3),
    }
}

/// The free decode of the latent `z` under the default links.
fn ic_of(z: &Latent) -> Ic<f64> {
    decode::<Defaults, f64>(&kernel::decode::latent::Latent::new(*z)).ic
}

/// The bits of every value of `x`, so an IC compares bit for bit.
fn bits(x: &Ic<f64>) -> Vec<u64> {
    x.m.iter()
        .chain(x.r.iter().flatten())
        .chain(x.p.iter().flatten())
        .map(|v| v.to_bits())
        .collect()
}

fn same_bits(a: &Latent, b: &Latent) -> bool {
    a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

/// The pixels the checks lock at, inside `[0,1]²` and past it.
const PIXELS: [(f64, f64); 6] = [
    (0.3, 0.8),
    (0.0, 1.0),
    (0.9, 0.15),
    (0.5, 0.5),
    (-0.4, 1.3),
    (0.62, 0.07),
];

fn tol() -> Tolerances {
    Tolerances::register(128.0 * f64::EPSILON)
}

// ---- lock_set (REQ-GUI-004) ----

/// Locks the affine `plane` at `(s, t)` through the store with `lock`, and checks that the centre pixel's IC is the
/// clicked pixel's, bit for bit, and the lock group's anchor is `z(s, t)`.
fn check_affine_lock(plane: &Plane, s: f64, t: f64, lock: fn(&Plane, f64, f64) -> [SetField; 2]) {
    let clicked = point(plane, s, t);
    let mut st = store(sim(plane.clone()));
    apply(&mut st, lock(plane, s, t));
    let after = now(&mut st);
    assert!(
        bits(&ic_of(&centre(&after.plane))) == bits(&ic_of(&clicked)),
        "the centre pixel's IC after the lock at ({s}, {t}) is not the clicked pixel's"
    );
    assert!(after.lock.locked, "the lock flag is not set");
    assert!(
        same_bits(&after.lock.z_locked, &clicked),
        "the anchor {:?} is not z(s, t) = {clicked:?}",
        after.lock.z_locked
    );
    assert_eq!(
        (after.plane.q1, after.plane.q2),
        (plane.q1, plane.q2),
        "the lock edited the basis"
    );
}

#[test]
fn lock_set_affine_centre_is_the_clicked_pixel() {
    let plane = oblique_plane();
    for (s, t) in PIXELS {
        check_affine_lock(&plane, s, t, |p, s, t| set(p, s, t).expect("a lock"));
    }
    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(set(&plane, bad, 0.5), Err(LockError::NonFinite));
        assert_eq!(set(&plane, 0.5, bad), Err(LockError::NonFinite));
    }
    let huge = Plane {
        q1: [f64::MAX; 8],
        ..plane.clone()
    };
    assert_eq!(
        set(&huge, 1.5, 0.5),
        Err(LockError::NonFinite),
        "a point past f64's range is not locked"
    );
}

negative_control!(
    lock_set_affine_centre_is_the_clicked_pixel,
    "a lock at z₀ + s·q₁ + t·q₂, the unsigned offsets, is not the clicked pixel",
    expected = "is not the clicked pixel's",
    check_affine_lock(&oblique_plane(), 0.3, 0.8, |p, s, t| {
        let z: Latent = std::array::from_fn(|i| p.z0[i] + s * p.q1[i] + t * p.q2[i]);
        [
            SetField {
                edit: Edit::Sim(SimField::Z0(z)),
                no_history: false,
            },
            SetField {
                edit: Edit::Sim(SimField::Lock(Lock {
                    locked: true,
                    z_locked: z,
                })),
                no_history: false,
            },
        ]
    })
);

/// A mixed chart, `(z_μ1, α)`: `α` a derived quantity, so `Φ` is nonlinear.
fn mixed() -> Mixed<ZMu1, Alpha, f64> {
    Mixed::new(
        [0.4, -0.3, 0.2, -0.1, 0.3, 0.15, 0.0, -0.4],
        [-1.0, 1.0],
        [0.25, 1.3],
    )
}

/// The `(L_z, E)` chart at a frozen configuration and masses.
fn invariant_le() -> InvariantLE<f64> {
    InvariantLE(Invariant {
        z_cfg: [0.4, -0.3],
        z_mass: [0.2, -0.35],
        k_max: 1.5,
        gamma_k: 2.0,
    })
}

/// The window over the whole square.
const SQUARE: Window = Window {
    centre: [0.5, 0.5],
    half: [0.5, 0.5],
};

/// A nonlinear chart rebuilt on `z₀`: its hidden coordinates are `z₀`'s (chart_reference §2.1), its other parameters
/// kept.
trait Rebuild: Sized {
    fn on(&self, z0: &Latent) -> Self;
}

impl Rebuild for Mixed<ZMu1, Alpha, f64> {
    fn on(&self, z0: &Latent) -> Self {
        Mixed::new(*z0, self.h_range, self.v_range)
    }
}

impl Rebuild for InvariantLE<f64> {
    fn on(&self, z0: &Latent) -> Self {
        InvariantLE(Invariant {
            z_cfg: [z0[0], z0[1]],
            z_mass: [z0[6], z0[7]],
            ..self.0
        })
    }
}

/// The lock's own edits.
fn own_edits(lock: &ChartLock) -> Vec<SetField> {
    lock.edits.to_vec()
}

/// Locks `chart` at the pixel `(s, t)` of `window`, applies the edits `edits` gives through the store, and checks that
/// the chart rebuilt on the post-lock `z₀` decodes the clicked pixel's state bit for bit at the re-centred window's
/// centre, that `z_locked` keeps the chart's frozen controls bit for bit and decodes to the clicked state within the
/// encode's tolerance, and that the edits are the recentring on `z₀ = z_locked`, the lock group's and the window's.
/// `centred` is the window the check reads the centre in, given the window before the lock and the store's after it.
fn check_chart_lock<C>(
    chart: &C,
    window: &Window,
    s: f64,
    t: f64,
    centred: fn(&Window, &Window) -> Window,
    edits: fn(&ChartLock) -> Vec<SetField>,
) where
    C: engine::lookup::Fill<Param = f64> + FrozenControls + Rebuild + Clone + 'static,
{
    let [u, v] = window.at(s, t);
    let clicked = chart.decode_at::<Defaults, f64>(u, v).ic;
    let lock = set_on_chart(chart, window, s, t, &tol()).expect("a lock");
    let mut before = sim(oblique_plane());
    before.chart.window = *window;
    let mut st = store(before);
    apply(&mut st, edits(&lock));
    let after = now(&mut st);
    let rebuilt = chart.on(&after.plane.z0);
    let w = centred(window, &after.chart.window);
    let [cu, cv] = w.at(0.5, 0.5);
    let centre_ic = rebuilt.decode_at::<Defaults, f64>(cu, cv).ic;
    assert!(
        bits(&centre_ic) == bits(&clicked),
        "the centre pixel's IC after the lock at ({s}, {t}) on {} is not the clicked pixel's",
        chart.name()
    );
    assert!(
        bits(&lock.ic) == bits(&clicked),
        "the lock's state is not the clicked one"
    );
    assert_eq!(lock.window.half, window.half, "the lock changed the zoom");
    let [z0, l, re] = &lock.edits;
    let z_locked = match (&z0.edit, &l.edit, &re.edit) {
        (
            Edit::Sim(SimField::Z0(z)),
            Edit::Sim(SimField::Lock(k)),
            Edit::Sim(SimField::Window(w)),
        ) => {
            assert!(
                k.locked && same_bits(&k.z_locked, z),
                "the lock's anchor is not z₀"
            );
            assert_eq!(
                *w, lock.window,
                "the window edit is not the re-centred window"
            );
            *z
        }
        other => panic!("the lock's edits are {other:?}"),
    };
    let (frozen, set_by) = (chart.frozen(), chart.set_by_axes());
    for k in (0..8).filter(|&k| !set_by[k]) {
        assert_eq!(
            z_locked[k].to_bits(),
            frozen[k].to_bits(),
            "z_locked's hidden control {k} is not the chart's frozen one on {}",
            chart.name()
        );
    }
    let d = phys(&clicked, &ic_of(&z_locked));
    assert!(
        d <= 1e-12,
        "z_locked decodes {d} from the clicked state on {}",
        chart.name()
    );
}

#[test]
fn lock_set_nonlinear_centre_is_the_clicked_pixel() {
    let zoomed = Window {
        centre: [0.375, 0.625],
        half: [0.125, 0.25],
    };
    for (s, t) in [(0.3, 0.8), (0.9, 0.15), (0.5, 0.5), (0.0, 1.0), (0.1, 0.2)] {
        for window in [SQUARE, zoomed] {
            check_chart_lock(&mixed(), &window, s, t, |_, re| *re, own_edits);
            check_chart_lock(&invariant_le(), &window, s, t, |_, re| *re, own_edits);
        }
    }
    // The controls each chart's axes set: the mixed chart's `z_μ1` and `z_α`, the invariant chart's momenta.
    let axes = |set: [bool; 8]| (0..8).filter(|&k| set[k]).collect::<Vec<_>>();
    assert_eq!(axes(mixed().set_by_axes()), [0, 6]);
    assert_eq!(axes(invariant_le().set_by_axes()), [2, 3, 4, 5]);
    assert_eq!(axes(lk().set_by_axes()), [2, 3, 4, 5]);
    assert_eq!(lk().frozen(), lk().0.frozen::<f64>().z);
    // The window's placement, `c + ((2s−1)·h_u, (2t−1)·h_v)`, at its corners and centre.
    assert_eq!(zoomed.at(0.0, 1.0), [0.25, 0.875]);
    assert_eq!(zoomed.at(1.0, 0.0), [0.5, 0.375]);
    assert_eq!(zoomed.at(0.75, 0.25), [0.4375, 0.5]);
    assert_eq!(zoomed.at(0.5, 0.5), zoomed.centre);
}

negative_control!(
    lock_set_nonlinear_centre_is_the_clicked_pixel,
    "a window left where it was is not centred on the lock",
    expected = "is not the clicked pixel's",
    check_chart_lock(&mixed(), &SQUARE, 0.3, 0.8, |old, _| *old, own_edits)
);

negative_control!(
    lock_set_nonlinear_frozen_controls,
    "z_locked taken whole from the ladder's round trip does not keep the frozen controls, so the rebuilt chart moves",
    expected = "is not the clicked pixel's",
    // At `(0.1, 0.2)`, where the round trip's few last-place steps in the frozen controls reach the decoded state. At
    // `(0.3, 0.8)`, this control's first pixel, they no longer do: the periodic `β` adds `π/2` to `z_β`, which
    // absorbs a last-place step of it, and the momentum links' `σ` absorbs theirs there, so the rebuilt chart decodes
    // the clicked bits by chance and the control would not fail.
    check_chart_lock(&mixed(), &SQUARE, 0.1, 0.2, |_, re| *re, |lock| {
        let z = engine::lookup::lookup::<Defaults, _, _>(
            &mixed(),
            &engine::lookup::Exact::Physical(lock.ic),
            phys,
            &tol(),
        )
        .expect("a lookup")
        .z;
        vec![
            SetField {
                edit: Edit::Sim(SimField::Z0(z)),
                no_history: false,
            },
            SetField {
                edit: Edit::Sim(SimField::Lock(Lock {
                    locked: true,
                    z_locked: z,
                })),
                no_history: false,
            },
            lock.edits[2].clone(),
        ]
    })
);

/// The `(L_z, K)` chart, whose frozen controls the trait reads as `(L_z, E)`'s.
fn lk() -> InvariantLK<f64> {
    InvariantLK(Invariant {
        z_cfg: [-0.2, 0.5],
        z_mass: [0.1, 0.3],
        k_max: 2.0,
        gamma_k: 1.5,
    })
}

/// A lock at a chart point `validate` refuses sets nothing (R-469): the `(L_z, E)` chart's edge `s = 1` is a system,
/// one float past it is not.
#[test]
fn lock_set_refuses_a_point_that_is_not_a_system() {
    let chart = invariant_le();
    let at = |u: f64| Window {
        centre: [u, 0.5],
        half: [0.5, 0.5],
    };
    let edge = set_on_chart(&chart, &at(1.0), 0.5, 0.5, &tol());
    assert!(edge.is_ok(), "the parabola's edge is refused: {edge:?}");
    let past = set_on_chart(&chart, &at(1.0f64.next_up()), 0.5, 0.5, &tol());
    assert!(
        matches!(
            past,
            Err(LockError::NotASystem(ValidationResult::Project {
                failed: Constraint::LzEParabola,
                ..
            }))
        ),
        "a point past the parabola is locked: {past:?}"
    );
    assert_eq!(
        set_on_chart(&chart, &SQUARE, f64::NAN, 0.5, &tol()),
        Err(LockError::NonFinite)
    );
    let wide = Window {
        centre: [f64::MAX, 0.5],
        half: [f64::MAX, 0.5],
    };
    assert_eq!(
        set_on_chart(&chart, &wide, 1.0, 0.5, &tol()),
        Err(LockError::NonFinite),
        "a chart point past f64's range is not locked"
    );
    let strict = Tolerances {
        sanity: -1.0,
        ..tol()
    };
    assert!(
        matches!(
            set_on_chart(&mixed(), &SQUARE, 0.3, 0.8, &strict),
            Err(LockError::Refused(_))
        ),
        "a state the ladder refuses is locked"
    );
}

negative_control!(
    lock_set_refuses_a_point_that_is_not_a_system,
    "the parabola's edge itself is no refusal",
    expected = "the edge is refused",
    {
        let at = Window {
            centre: [1.0, 0.5],
            half: [0.5, 0.5],
        };
        let r = set_on_chart(&invariant_le(), &at, 0.5, 0.5, &tol());
        assert!(r.is_err(), "the edge is refused");
    }
);

// ---- lock_anchor_invariance (REQ-GUI-005) ----

/// `ê_k`.
fn e(k: usize) -> Latent {
    let mut v = [0.0; 8];
    v[k] = 1.0;
    v
}

/// One anchor-preserving edit of a locked view's basis, drawn by [`gestures`].
#[derive(Clone, Debug)]
enum Gesture {
    /// A raw tilt pair toward two distinct hidden directions, the `first` and the `(first + 1 + gap) mod 6`-th, by
    /// `tau` degrees each.
    Tilt {
        first: usize,
        gap: usize,
        tau: (f64, f64),
    },
    /// A zoom by `octaves`.
    Zoom(f64),
    /// A chart switch to the axis pair `(ê_a, ê_(a + 1 + gap) mod 8)` at scale `k`.
    Switch { a: usize, gap: usize, k: f64 },
}

/// Sequences of 1 to 24 gestures.
fn gestures() -> impl Strategy<Value = Vec<Gesture>> {
    let gesture = prop_oneof![
        (0..6usize, 0..5usize, -89.0..89.0f64, -89.0..89.0f64).prop_map(|(first, gap, t1, t2)| {
            Gesture::Tilt {
                first,
                gap,
                tau: (t1, t2),
            }
        }),
        (-3.0..3.0f64).prop_map(Gesture::Zoom),
        (0..8usize, 0..7usize, 0.05..2.0f64).prop_map(|(a, gap, k)| Gesture::Switch { a, gap, k }),
    ];
    prop::collection::vec(gesture, 1..=24)
}

/// The basis edit of `gesture` on `sim`'s plane. Two distinct hidden directions, each orthogonal to the plane and to
/// each other, tilted by less than 90° always span a plane, so a tilt pair that gives no edit fails the case.
fn anchor_preserving(sim: &SimConfig, gesture: &Gesture) -> SetField {
    let plane = &sim.plane;
    match *gesture {
        Gesture::Tilt { first, gap, tau } => {
            let targets = hidden(plane).expect("a plane");
            let d1 = targets[first].direction;
            let d2 = targets[(first + 1 + gap) % 6].direction;
            ChartConstructor::new(plane.clone())
                .tilt_pair(plane, (tau.0, &d1), (tau.1, &d2))
                .expect("a tilt pair toward two distinct hidden directions")
        }
        Gesture::Zoom(octaves) => zoom(plane, octaves).expect("a zoom"),
        Gesture::Switch { a, gap, k } => SetField {
            edit: Edit::Sim(SimField::Basis {
                q1: scale(&e(a), k),
                q2: scale(&e((a + 1 + gap) % 8), k),
            }),
            no_history: false,
        },
    }
}

/// Locks at a pixel, then applies `gestures` through `edit`, checking after each that `z₀` and the centre pixel's IC
/// are the anchor's bit for bit; then an excursion, which moves them, and snap-back by `home`, which restores both bit
/// for bit.
fn check_anchor_invariance(
    gestures: &[Gesture],
    edit: fn(&SimConfig, &Gesture) -> SetField,
    home: fn(&SimConfig) -> SetField,
) -> Result<(), TestCaseError> {
    let plane = oblique_plane();
    let mut st = store(sim(plane.clone()));
    apply(&mut st, set(&plane, 0.71, 0.33).expect("a lock"));
    let anchor = now(&mut st).lock.z_locked;
    let anchor_ic = bits(&ic_of(&anchor));
    for (step, g) in gestures.iter().enumerate() {
        let e = edit(&now(&mut st), g);
        apply(&mut st, [e]);
        let s = now(&mut st);
        prop_assert!(
            same_bits(&s.plane.z0, &anchor) && bits(&ic_of(&centre(&s.plane))) == anchor_ic,
            "step {step}, {g:?}: the centre IC moved"
        );
        prop_assert!(
            same_bits(&s.lock.z_locked, &anchor),
            "step {step}, {g:?}: the anchor moved"
        );
    }
    let s = now(&mut st);
    let d = hidden(&s.plane).expect("a plane")[1].direction;
    apply(&mut st, [slice(&s.plane, &d, 0.3).expect("a slice")]);
    let moved = move_slider(&now(&mut st), 6, 0.123).expect("a slider");
    apply(&mut st, [moved]);
    let away = now(&mut st);
    prop_assert!(
        !same_bits(&away.plane.z0, &anchor),
        "the excursion did not move the centre"
    );
    let delta = away.lock.excursion(&away.plane.z0).expect("locked");
    prop_assert!(
        delta.iter().any(|&x| x != 0.0),
        "δ is 0 after the excursion"
    );
    apply(&mut st, [home(&away)]);
    let back = now(&mut st);
    prop_assert!(
        same_bits(&back.plane.z0, &anchor),
        "snap-back did not restore the stored anchor bitwise"
    );
    prop_assert!(
        bits(&ic_of(&centre(&back.plane))) == anchor_ic,
        "snap-back's centre IC is not the anchor's"
    );
    prop_assert_eq!(
        back.lock.excursion(&back.plane.z0),
        Some([0.0; 8]),
        "δ is not 0 after snap-back"
    );
    Ok(())
}

/// Snap-back, the home a locked view returns by.
fn snap(s: &SimConfig) -> SetField {
    snap_back(s).expect("locked")
}

/// The property at a fixed seed, which the test runs beside `run`'s and each control runs broken: its failure, printed,
/// as the panic.
fn at_seed(edit: fn(&SimConfig, &Gesture) -> SetField, home: fn(&SimConfig) -> SetField) {
    if let Err(failure) = check_with_seed(0x23_23, &gestures(), |g| {
        check_anchor_invariance(&g, edit, home)
    }) {
        panic!("{failure}");
    }
}

#[test]
fn lock_anchor_invariance() {
    run(&gestures(), |g| {
        check_anchor_invariance(&g, anchor_preserving, snap)
    });
    at_seed(anchor_preserving, snap);
    let free = sim(oblique_plane());
    assert_eq!(snap_back(&free), Err(LockError::NotLocked));
}

negative_control!(
    lock_anchor_invariance,
    "a pan in place of each basis edit moves the centre",
    expected = "the centre IC moved",
    at_seed(
        |s, _| path_shim::pan(&s.plane, 0.1, 0.0).expect("a pan"),
        snap
    )
);

negative_control!(
    lock_anchor_invariance_snap_back,
    "unlock in place of snap-back leaves the excursion",
    expected = "snap-back did not restore",
    at_seed(anchor_preserving, |s| unlock(s).expect("locked"))
);

// ---- lock_sliders (REQ-GUI-006) ----

/// Locks, moves each slider in `moves` through `mover`, checking each is an excursion along its control from the
/// anchor, re-based on it; then unlocks and checks the free state is the last locked one.
fn check_sliders(moves: &[(usize, f64)], mover: fn(&SimConfig, usize, f64) -> SetField) {
    let plane = oblique_plane();
    let mut st = store(sim(plane.clone()));
    apply(&mut st, set(&plane, 0.2, 0.9).expect("a lock"));
    let anchor = now(&mut st).lock.z_locked;
    for &(k, value) in moves {
        let before = now(&mut st);
        apply(&mut st, [mover(&before, k, value)]);
        let after = now(&mut st);
        for i in 0..8 {
            let want = if i == k { value } else { before.plane.z0[i] };
            assert!(
                after.plane.z0[i].to_bits() == want.to_bits(),
                "the slider {k} did not move along its control: z₀[{i}] = {} (want {want})",
                after.plane.z0[i]
            );
        }
        assert!(
            same_bits(&after.lock.z_locked, &anchor),
            "the slider moved the anchor"
        );
        let shown = slider(&after, k).expect("a control");
        assert_eq!(
            shown.value, value,
            "the slider shows {} not z₀",
            shown.value
        );
        assert_eq!(
            shown.anchor,
            Some(anchor[k]),
            "the anchor is not ghost-marked"
        );
        assert_eq!(shown.offset, Some(value - anchor[k]), "the offset is not δ");
    }
    let last = now(&mut st);
    apply(&mut st, [unlock(&last).expect("locked")]);
    let free = now(&mut st);
    assert!(!free.lock.locked, "unlock left the flag set");
    assert_eq!(free.lock.z_locked, [0.0; 8], "unlock left the anchor");
    assert_eq!(
        free.plane, last.plane,
        "unlock did not keep the last locked (z₀, q₁, q₂)"
    );
    let shown = slider(&free, 0).expect("a control");
    assert_eq!(
        (shown.anchor, shown.offset),
        (None, None),
        "a free slider is re-based"
    );
    assert_eq!(unlock(&free), Err(LockError::NotLocked));
}

#[test]
fn lock_sliders() {
    check_sliders(
        &[(0, 0.75), (6, -1.2), (0, 0.5), (7, 2.5), (3, 0.0)],
        |s, k, v| move_slider(s, k, v).expect("a slider"),
    );
    let s = sim(oblique_plane());
    assert!(
        move_slider(&s, 7, 1.0).is_ok(),
        "the last control is refused"
    );
    assert_eq!(move_slider(&s, 8, 1.0), Err(LockError::NoSuchControl(8)));
    assert_eq!(slider(&s, 8), Err(LockError::NoSuchControl(8)));
    assert_eq!(move_slider(&s, 2, f64::NAN), Err(LockError::NonFinite));
    assert_eq!(slider(&s, 7).expect("a control").value, s.plane.z0[7]);
}

negative_control!(
    lock_sliders,
    "a frozen slider, which ignores the move, is no excursion",
    expected = "did not move along its control",
    check_sliders(&[(0, 0.75)], |s, _, _| SetField {
        edit: Edit::Sim(SimField::Z0(s.plane.z0)),
        no_history: false,
    })
);

// ---- lock_setfields (REQ-GUI-007) ----

/// Each edit is an undoable `SimConfig` edit of `z₀`, the lock group or, on a nonlinear chart, the window, and the
/// store records it.
fn check_setfields(edits: &[SetField]) {
    for e in edits {
        assert!(
            !e.no_history,
            "the lock edit {e:?} is marked no history: not undoable"
        );
        assert!(
            matches!(
                e.edit,
                Edit::Sim(SimField::Z0(_) | SimField::Lock(_) | SimField::Window(_))
            ),
            "the lock edit {e:?} is not on z₀, the lock group or the window"
        );
    }
}

#[test]
fn lock_setfields() {
    let plane = oblique_plane();
    let free = sim(plane.clone());
    let mut st = store(free.clone());
    let lock = set(&plane, 0.3, 0.6).expect("a lock");
    check_setfields(&lock);
    assert!(
        matches!(lock[0].edit, Edit::Sim(SimField::Z0(_)))
            && matches!(lock[1].edit, Edit::Sim(SimField::Lock(_))),
        "the recentring is not a SetField on z₀ before the lock group's"
    );
    apply(&mut st, lock);
    let locked = now(&mut st);
    let more = [
        move_slider(&locked, 1, 0.4).expect("a slider"),
        snap_back(&locked).expect("locked"),
        unlock(&locked).expect("locked"),
    ];
    check_setfields(&more);
    let chart = set_on_chart(&mixed(), &SQUARE, 0.4, 0.3, &tol()).expect("a lock");
    check_setfields(&chart.edits);
    let nearest = Nearest {
        lz: 0.0,
        k: 0.0,
        z: [0.1; 8],
    };
    check_setfields(&recentre(&nearest));
    // Undoable (R-69). The lock is one command, sent under one history key as one undo entry (gui_state_contract §2,
    // R-466; `lock_window_undo`); sent here under none, it undoes edit by edit, and under a key the second undo finds
    // nothing left of the lock.
    st.undo();
    st.undo();
    assert_eq!(now(&mut st), free, "undo did not restore the free state");
    st.redo();
    st.redo();
    assert_eq!(now(&mut st), locked, "redo did not restore the lock");
}

negative_control!(
    lock_setfields,
    "a lock sent as a no-history edit is not undoable",
    expected = "not undoable",
    check_setfields(&[SetField {
        edit: Edit::Sim(SimField::Lock(Lock {
            locked: true,
            z_locked: [0.0; 8],
        })),
        no_history: true,
    }])
);

negative_control!(
    lock_setfields_basis,
    "a lock that edits the basis is not a lock edit",
    expected = "is not on z₀, the lock group or the window",
    check_setfields(&[SetField {
        edit: Edit::Sim(SimField::Basis { q1: e(0), q2: e(1) }),
        no_history: false,
    }])
);

// ---- lock_kernel_uniform_identical (REQ-SYS-012) ----

/// The decode uniform's words for `chart`.
fn uniform_bits(chart: &LatentChart<f32>) -> Vec<u32> {
    use kernel::stage::decode::UniformChart;
    chart
        .uniform()
        .iter()
        .flat_map(|r| r.to_array())
        .map(f32::to_bits)
        .collect()
}

/// The kernel's uniform for `a` and for `b`, the same plane, is one, bit for bit.
fn check_uniform(a: &SimConfig, b: &SimConfig, kernel: fn(&SimConfig) -> LatentChart<f32>) {
    assert!(
        uniform_bits(&kernel(a)) == uniform_bits(&kernel(b)),
        "the lock reached the kernel's uniform"
    );
}

#[test]
fn lock_kernel_uniform_identical() {
    // The uniform's fields: the chart's rows, the flags word and the energy row; a field added fails to compile here.
    let DecodeUniforms {
        chart,
        flags,
        energy,
    } = DecodeUniforms::default();
    let _ = (chart, flags, energy);
    assert_eq!(std::mem::size_of::<DecodeUniforms>(), 6 * 16 + 16 + 16);
    let free = sim(oblique_plane());
    let mut locked = free.clone();
    locked.lock = Lock {
        locked: true,
        z_locked: [0.9, -0.1, 0.3, 0.2, -0.6, 0.4, 0.05, 0.7],
    };
    check_uniform(&free, &locked, kernel_chart);
    let other = Lock {
        z_locked: free.plane.z0,
        ..locked.lock.clone()
    };
    check_uniform(
        &locked,
        &SimConfig {
            lock: other,
            ..locked.clone()
        },
        kernel_chart,
    );
    let c = kernel_chart(&free);
    assert_eq!(
        c.z0,
        free.plane.z0.map(|x| x as f32),
        "z₀ is not the kernel's"
    );
    assert_eq!(
        c.q1,
        free.plane.q1.map(|x| x as f32),
        "q₁ is not the kernel's"
    );
    assert_eq!(
        c.q2,
        free.plane.q2.map(|x| x as f32),
        "q₂ is not the kernel's"
    );
}

negative_control!(
    lock_kernel_uniform_identical,
    "a kernel chart that carries the lock flag in z₀ differs locked and free",
    expected = "the lock reached the kernel's uniform",
    {
        let free = sim(oblique_plane());
        let mut locked = free.clone();
        locked.lock.locked = true;
        check_uniform(&free, &locked, |s| {
            let mut c = kernel_chart(s);
            c.z0[0] += f32::from(u8::from(s.lock.locked));
            c
        });
    }
);

// ---- lock_infeasible_tilt (REQ-CHART-010) ----

/// The `(L_z, E)` chart frozen at the hidden coordinate `z_α`, the rest of [`invariant_le`]'s.
fn le_at(z_alpha: f64) -> InvariantLE<f64> {
    let mut c = invariant_le();
    c.0.z_cfg[0] = z_alpha;
    c
}

/// The locked `(L_z, E)` view's pixels, its range mapped linearly: the anchor `(L₀, E₀)`, `n × n` pixels at window
/// offsets `x, y ∈ [−1, 1]`, half-widths `(h_l, h_e)`, the horizontal axis tilted by `tau` degrees into the hidden
/// `z_α`, `span` its units (R-473's single-angle rotation: `(a, d) = (cos τ·x, sin τ·x)`), and the centre moved by an
/// excursion `ex` along `z_α`. `own` reads each pixel at its own `z_α`, as lock validation must; otherwise at the
/// anchor's. Returns the pixels and the centre pixel's index.
fn tilted_view(tau: f64, ex: f64, own: bool) -> (Vec<Pixel<InvariantLE<f64>>>, usize) {
    let anchor = invariant_le();
    let x0 = anchor.decode_at::<Defaults, f64>(0.98, 0.45).ic;
    let inv = invariants(&x0);
    let (l0, e0) = (inv.lz, inv.e);
    let (h_l, h_e, span, n) = (0.01 * l0.abs(), 0.01 * inv.k, 1.5, 9);
    let (sin, cos) = tau.to_radians().sin_cos();
    let mut pixels = Vec::new();
    for j in 0..n {
        for i in 0..n {
            let x = -1.0 + 2.0 * i as f64 / (n - 1) as f64;
            let y = -1.0 + 2.0 * j as f64 / (n - 1) as f64;
            let z_alpha = anchor.0.z_cfg[0] + if own { sin * x * span + ex } else { 0.0 };
            pixels.push(Pixel {
                chart: le_at(z_alpha),
                lz: l0 + cos * x * h_l,
                y: e0 + y * h_e,
            });
        }
    }
    (pixels, n * n / 2)
}

/// The tilt, in degrees, that carries part of the view past the parabola.
const TILT: f64 = 60.0;

/// The excursion along `z_α` that carries the centre out: to the tilted view's edge, `x = ±1`, on the side the tilt
/// tags.
fn excursion() -> f64 {
    let span = 1.5;
    let (pixels, c) = tilted_view(TILT, 0.0, true);
    let right = validate::<Defaults, _>(&pixels[c + 4..c + 5], &pixels[c]).infeasible();
    TILT.to_radians().sin() * span * if right == 1 { 1.0 } else { -1.0 }
}

/// Checks lock validation's tags of a locked view: untilted every pixel feasible; tilted, pixels tagged past the
/// parabola, none dropped, each tag's nearest point feasible on `L_z`'s side, and the centre kept.
fn check_infeasible_tilt(own: bool) {
    let (flat, c) = tilted_view(0.0, 0.0, own);
    let untilted = validate::<Defaults, _>(&flat, &flat[c]);
    assert_eq!(untilted.infeasible(), 0, "the untilted view is infeasible");
    let (pixels, c) = tilted_view(TILT, 0.0, own);
    let report = validate::<Defaults, _>(&pixels, &pixels[c]);
    assert_eq!(report.tags.len(), pixels.len(), "a pixel was dropped");
    assert!(report.infeasible() > 0, "no pixel tagged past the parabola");
    assert_eq!(
        report.centre,
        Tag::Feasible,
        "the tilt moved the lock off its fibre"
    );
    let mut nearest = 0;
    for (i, tag) in report.tags.iter().enumerate() {
        let Tag::Infeasible { failed, nearest: n } = tag else {
            continue;
        };
        assert_eq!(
            *failed,
            Constraint::LzEParabola,
            "pixel {i} failed {failed:?}"
        );
        let Some(n) = n else { continue };
        nearest += 1;
        assert_eq!(
            feasibility(n.lz, n.k, Constraint::LzEParabola, Constraint::LzEParabola),
            Feasibility::Valid,
            "pixel {i}'s nearest feasible point is not feasible"
        );
        assert_eq!(
            n.lz.signum(),
            pixels[i].lz.signum(),
            "pixel {i}'s nearest point changed L_z's sign"
        );
    }
    assert!(
        nearest > 1,
        "fewer than two tagged pixels have a nearest point"
    );
}

#[test]
fn lock_infeasible_tilt() {
    check_infeasible_tilt(true);
}

negative_control!(
    lock_infeasible_tilt,
    "pixels read at the anchor's configuration, not their own, are never carried past the parabola",
    expected = "no pixel tagged past the parabola",
    check_infeasible_tilt(false)
);

/// Checks the offer, `offer`, of a locked view (R-593): untilted, no notice; tilted, many pixels tagged and the centre
/// the anchor, one notice offering only the switch to the latent chart; tilted with an excursion that carries the
/// centre out, one notice offering the re-centre to the centre's own nearest feasible point, a lock there.
fn check_offer(offer: fn(&Report) -> Option<Notice>) {
    let (flat, c) = tilted_view(0.0, 0.0, true);
    assert_eq!(
        offer(&validate::<Defaults, _>(&flat, &flat[c])),
        None,
        "a feasible view is given a notice"
    );
    let (pixels, c) = tilted_view(TILT, 0.0, true);
    let report = validate::<Defaults, _>(&pixels, &pixels[c]);
    assert!(
        report.infeasible() > 1,
        "the tilt tagged fewer than two pixels"
    );
    assert_eq!(
        offer(&report),
        Some(Notice { recentre: None }),
        "a tilt alone, the centre the anchor, is not offered only the switch to the latent chart"
    );
    let (out, c) = tilted_view(TILT, excursion(), true);
    let carried = validate::<Defaults, _>(&out, &out[c]);
    let Tag::Infeasible {
        failed: Constraint::LzEParabola,
        nearest: Some(n),
    } = carried.centre
    else {
        panic!(
            "the excursion did not carry the centre out: {:?}",
            carried.centre
        );
    };
    assert_eq!(
        carried.tags[c], carried.centre,
        "the centre pixel's tag is not the centre's"
    );
    assert!(
        carried.infeasible() > 1,
        "the excursion's view has no tagged pixel but the centre"
    );
    assert_eq!(
        offer(&carried),
        Some(Notice { recentre: Some(n) }),
        "the centre carried out is not offered its own nearest feasible point"
    );
    assert_eq!(
        feasibility(n.lz, n.k, Constraint::LzEParabola, Constraint::LzEParabola),
        Feasibility::Valid,
        "the centre's nearest feasible point is not feasible"
    );
    let [z0, _] = recentre(&n);
    assert!(matches!(z0.edit, Edit::Sim(SimField::Z0(z)) if same_bits(&z, &n.z)));
}

#[test]
fn lock_infeasible_tilt_offer() {
    check_offer(Report::offer);
}

negative_control!(
    lock_infeasible_tilt_offer,
    "an offer of a tagged pixel's nearest point, not the centre's, re-centres a tilt whose centre is the anchor",
    expected = "a tilt alone, the centre the anchor, is not offered only the switch",
    {
        /// The per-pixel offer R-593 refuses, as one notice: the first tagged pixel's nearest feasible point.
        fn first_tagged(report: &Report) -> Option<Notice> {
            let first = report.tags.iter().find_map(|t| match t {
                Tag::Infeasible { nearest, .. } => Some(*nearest),
                _ => None,
            })?;
            Some(Notice { recentre: first })
        }
        check_offer(first_tagged)
    }
);

/// The tags' arms, and the offer's: a pair below the apex has no nearest point that keeps `L_z`'s class; a notice
/// wherever a pixel or the centre is tagged infeasible, none where neither is, a degenerate pixel counted neither; a
/// re-centre only to the centre's own nearest point.
#[test]
fn lock_infeasible_tilt_tags() {
    let chart = invariant_le();
    let u = potential(&chart.decode_at::<Defaults, f64>(0.5, 0.0).ic);
    let feasible = Pixel {
        chart,
        lz: 0.0,
        y: u + 0.5,
    };
    let report = validate::<Defaults, _>(
        &[
            feasible,
            Pixel {
                chart,
                lz: 0.3,
                y: u - 0.1,
            },
            Pixel {
                chart,
                lz: 2.0,
                y: u + 0.5,
            },
            Pixel {
                chart,
                lz: f64::NAN,
                y: u,
            },
        ],
        &feasible,
    );
    assert_eq!(report.tags[0], Tag::Feasible);
    assert_eq!(
        report.centre,
        Tag::Feasible,
        "the centre is not read like a pixel"
    );
    assert_eq!(
        report.tags[1],
        Tag::Infeasible {
            failed: Constraint::LzEParabola,
            nearest: None
        },
        "a pair below the apex with L_z ≠ 0 has a nearest point"
    );
    let Tag::Infeasible {
        nearest: Some(near),
        ..
    } = report.tags[2]
    else {
        panic!(
            "a pair past the parabola has no nearest point: {:?}",
            report.tags[2]
        );
    };
    assert!(matches!(
        report.tags[3],
        Tag::Infeasible { nearest: None, .. }
    ));
    assert_eq!(report.infeasible(), 3);
    assert_eq!(
        report.offer(),
        Some(Notice { recentre: None }),
        "a feasible centre is offered a tagged pixel's re-centre"
    );
    let offer = |tags: Vec<Tag>, centre: Tag| Report { tags, centre }.offer();
    let (with, without) = (report.tags[2], report.tags[1]);
    // One tagged pixel, the fewest that gives a notice; none, no notice, the centre feasible or degenerate.
    assert_eq!(
        Report {
            tags: vec![Tag::Feasible, with, Tag::Degenerate],
            centre: Tag::Feasible
        }
        .infeasible(),
        1,
        "a degenerate pixel is counted infeasible"
    );
    for centre in [Tag::Feasible, Tag::Degenerate] {
        assert_eq!(
            offer(vec![Tag::Feasible, with], centre),
            Some(Notice { recentre: None }),
            "one tagged pixel, the centre {centre:?}, is not one notice of the switch alone"
        );
        assert_eq!(
            offer(vec![Tag::Feasible, Tag::Degenerate], centre),
            None,
            "an untagged view, the centre {centre:?}, is given a notice"
        );
    }
    // The centre tagged: its own nearest point, or none, whatever the other pixels are.
    assert_eq!(
        offer(vec![Tag::Feasible, without], with),
        Some(Notice {
            recentre: Some(near)
        }),
        "the centre carried out is not offered its own nearest point"
    );
    assert_eq!(
        offer(vec![Tag::Feasible], with),
        Some(Notice {
            recentre: Some(near)
        }),
        "a tagged centre alone is given no notice"
    );
    assert_eq!(
        offer(vec![with], without),
        Some(Notice { recentre: None }),
        "a centre with no nearest point is offered a tagged pixel's"
    );
}

negative_control!(
    lock_infeasible_tilt_tags,
    "a feasible pair is not tagged",
    expected = "has a nearest point",
    {
        let chart = invariant_le();
        let u = potential(&chart.decode_at::<Defaults, f64>(0.5, 0.0).ic);
        let p = Pixel {
            chart,
            lz: 0.0,
            y: u + 0.5,
        };
        let report = validate::<Defaults, _>(&[p], &p);
        assert_eq!(
            report.tags[0],
            Tag::Infeasible {
                failed: Constraint::LzEParabola,
                nearest: None
            },
            "a pair below the apex with L_z ≠ 0 has a nearest point"
        );
    }
);

// ---- curve_tilt_requires_lock (REQ-CHART-007) ----

/// `softmax(0, μ₁, μ₂)`, through the chart path's correctly rounded `exp`, as the engine's.
fn softmax(mu1: f64, mu2: f64) -> [f64; 3] {
    let e = [1.0, engine::exact::exp(mu1), engine::exact::exp(mu2)];
    let s = e[0] + e[1] + e[2];
    e.map(|x| x / s)
}

/// The latent embed of the Burrau curve under `S`: each control its link's inverse at `γ(ν)`.
fn latent_embed<S: Selection>(nu: f64) -> Latent {
    let CurvePoint {
        alpha,
        beta,
        mu1,
        mu2,
    } = nu_embed(nu);
    let [za] = <S::AlphaLink as Link<1, 1>>::inverse([alpha]);
    let [zb] = <S::BetaLink as Link<1, 1>>::inverse([beta]);
    let [z6, z7] = <S::MassLink as Link<2, 3>>::inverse(softmax(mu1, mu2));
    [za, zb, 0.0, 0.0, 0.0, 0.0, z6, z7]
}

fn unit(a: &Latent) -> Latent {
    let n = a.iter().map(|x| x * x).sum::<f64>().sqrt();
    a.map(|x| x / n)
}

/// Checks the tangent tilt at `nu0` under `S`: refused free; locked, `τ = 0` is the latent embed's tangent at `nu0`,
/// by an independent central difference, and `τ = 90°` the target.
fn check_curve_tilt<S>(nu0: f64, at: f64)
where
    S: Selection,
    S::MassLink: SimplexClamp,
{
    let free = Lock {
        locked: false,
        z_locked: [0.0; 8],
    };
    let target = e(3);
    assert_eq!(
        curve_tilt::<S>(&free, &NU_CURVE, nu0, 1.0, 30.0, &target),
        Err(LockError::NotLocked),
        "a free curve-axis tilt is not refused"
    );
    let locked = Lock {
        locked: true,
        z_locked: latent_embed::<S>(nu0),
    };
    let h = 1e-6;
    let want = unit(&std::array::from_fn(|i| {
        latent_embed::<S>(at + h)[i] - latent_embed::<S>(at - h)[i]
    }));
    let got = curve_tilt::<S>(&locked, &NU_CURVE, nu0, 0.7, 0.0, &target).expect("a tilt");
    let got = unit(&got);
    let d: f64 = got
        .iter()
        .zip(&want)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(
        d <= 1e-7,
        "the tilt at τ = 0 is not γ′(ν₀) at ν₀ = {nu0}: {got:?} against {want:?}"
    );
    let raw = curve_tangent::<S>(&NU_CURVE, nu0).expect("a tangent");
    assert!(
        raw[2..6].iter().all(|&x| x == 0.0),
        "a rest curve's tangent has momenta"
    );
    let full = curve_tilt::<S>(&locked, &NU_CURVE, nu0, 0.7, 90.0, &target).expect("a tilt");
    let d: f64 = full
        .iter()
        .zip(&scale(&target, 0.7))
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(
        d <= 1e-12,
        "the tilt at τ = 90° is not the target: {full:?}"
    );
}

#[test]
fn curve_tilt_requires_lock() {
    for nu0 in [0.2, 0.5, 0.83] {
        check_curve_tilt::<Defaults>(nu0, nu0);
        check_curve_tilt::<Sticks>(nu0, nu0);
    }
    assert_eq!(
        curve_tangent::<Defaults>(&NU_CURVE, f64::NAN),
        Err(LockError::NonFinite)
    );
    let locked = Lock {
        locked: true,
        z_locked: [0.0; 8],
    };
    assert!(
        matches!(
            curve_tilt::<Defaults>(&locked, &NU_CURVE, 0.5, 1.0, 120.0, &e(3)),
            Err(LockError::Nav(_))
        ),
        "a tilt past 90° is not refused"
    );
    // A curve point that moves no mass: its mass tangent is 0, not a difference of nothing.
    let still = engine::chart_authoring::CurveMeta {
        parameter: "s",
        embed: |s| CurvePoint {
            alpha: 0.3 + 0.1 * s,
            beta: 1.0,
            mu1: 0.2,
            mu2: -0.1,
        },
        tangent: |_| CurvePoint {
            alpha: 0.1,
            beta: 0.0,
            mu1: 0.0,
            mu2: 0.0,
        },
    };
    let t = curve_tangent::<Defaults>(&still, 0.5).expect("a tangent");
    assert_eq!(
        &t[6..],
        &[0.0, 0.0],
        "a curve that moves no mass has a mass tangent"
    );
    assert!(t[0] > 0.0 && t[1] == 0.0);
    check_mass_step();
}

/// The mass controls' tangent is the mass link's inverse differenced along `(dμ₁, dμ₂)` at the contract's step
/// `h = ε^{1/3}·(1 + ‖μ‖)/‖dμ‖`, to rounding; and at positive logits, where the softmax's shift acts, it is the
/// derivative of the mass link's inverse.
fn check_mass_step() {
    let nu = 0.37;
    let (p, d) = (nu_embed(nu), (NU_CURVE.tangent)(nu));
    let h = engine::exact::cbrt(f64::EPSILON) * (1.0 + engine::exact::hypot(p.mu1, p.mu2))
        / engine::exact::hypot(d.mu1, d.mu2);
    let at = |k: f64| {
        let m = softmax(p.mu1 + k * d.mu1, p.mu2 + k * d.mu2);
        <SoftmaxTanh as Link<2, 3>>::inverse(m)
    };
    let (hi, lo) = (at(h), at(-h));
    let want = [(hi[0] - lo[0]) / (2.0 * h), (hi[1] - lo[1]) / (2.0 * h)];
    let got = curve_tangent::<Defaults>(&NU_CURVE, nu).expect("a tangent");
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-13 * b.abs().max(1.0);
    assert!(
        close(got[6], want[0]) && close(got[7], want[1]),
        "the mass tangent {:?} is not the step's {want:?}",
        &got[6..]
    );
    let heavy = engine::chart_authoring::CurveMeta {
        parameter: "s",
        embed: |s| CurvePoint {
            alpha: 0.6,
            beta: 1.2,
            mu1: 1.3 + 0.5 * s,
            mu2: 0.4 - 0.2 * s,
        },
        tangent: |_| CurvePoint {
            alpha: 0.0,
            beta: 0.0,
            mu1: 0.5,
            mu2: -0.2,
        },
    };
    let z = |s: f64| <SoftmaxTanh as Link<2, 3>>::inverse(softmax(1.3 + 0.5 * s, 0.4 - 0.2 * s));
    let (hi, lo) = (z(1e-5), z(-1e-5));
    let got = curve_tangent::<Defaults>(&heavy, 0.0).expect("a tangent");
    for k in 0..2 {
        let want = (hi[k] - lo[k]) / 2e-5;
        assert!(
            (got[6 + k] - want).abs() <= 1e-8 * want.abs().max(1.0),
            "the mass tangent {:?} at positive logits is not the inverse's derivative",
            &got[6..]
        );
    }
}

negative_control!(
    curve_tilt_requires_lock,
    "the tangent at another point of the curve is not γ′(ν₀)",
    expected = "is not γ′(ν₀)",
    check_curve_tilt::<Defaults>(0.2, 0.6)
);

/// The controls named, by index.
fn named(controls: [bool; 8]) -> Vec<usize> {
    (0..8).filter(|&k| controls[k]).collect()
}

/// A curve at one point, `p`, moving along `d`.
macro_rules! at_point {
    ($p:expr, $d:expr) => {
        engine::chart_authoring::CurveMeta {
            parameter: "s",
            embed: |_| $p,
            tangent: |_| $d,
        }
    };
}

/// The tangent tilt at `nu0` on the Burrau curve under `S` is refused, naming exactly the controls `want`, both bare and
/// locked; `want` empty, it is a tangent.
fn check_saturated<S>(nu0: f64, want: &[usize])
where
    S: Selection,
    S::MassLink: SimplexClamp,
{
    let got = curve_tangent::<S>(&NU_CURVE, nu0);
    match got {
        Err(LockError::Saturated { controls }) => assert_eq!(
            named(controls),
            want,
            "the tangent at ν₀ = {nu0} names the wrong controls"
        ),
        Ok(_) => assert!(
            want.is_empty(),
            "the tangent at ν₀ = {nu0}, where {want:?} clamp, is not refused"
        ),
        other => panic!("the tangent at ν₀ = {nu0} gives {other:?}"),
    }
    let locked = Lock {
        locked: true,
        z_locked: [0.0; 8],
    };
    assert_eq!(
        curve_tilt::<S>(&locked, &NU_CURVE, nu0, 1.0, 10.0, &e(3)).err(),
        got.err(),
        "the locked tilt does not refuse as the tangent does"
    );
}

#[test]
fn curve_tilt_requires_lock_refuses_a_saturated_control() {
    // Near ν = 1 the mass link's inverse clamps `μ₂`, and near ν = 0 `μ₁` (physics review 5640537524 of PR #290, P2).
    check_saturated::<Defaults>(0.995, &[7]);
    check_saturated::<Defaults>(0.999, &[7]);
    check_saturated::<Defaults>(0.003, &[6]);
    check_saturated::<Defaults>(0.5, &[]);
    let cap = (1.0 - <f64 as ChartConstants>::EPS_MU) * <f64 as ChartConstants>::MU_MAX;
    // The curve point 1e-5 inside the clamp, and the step `h·‖dμ‖ = ε^{1/3}·(1 + ‖μ‖)`, about 3.6e-5, past it: refused
    // at a difference point.
    let edge = at_point!(
        CurvePoint {
            alpha: 0.6,
            beta: 1.2,
            mu1: 0.0,
            mu2: 1e-5 - (1.0 - <f64 as ChartConstants>::EPS_MU) * <f64 as ChartConstants>::MU_MAX,
        },
        CurvePoint {
            alpha: 0.0,
            beta: 0.0,
            mu1: 0.0,
            mu2: -1.0,
        }
    );
    let p = (edge.embed)(0.0);
    assert!(
        p.mu2 > -cap,
        "the edge curve's point is past the clamp: the case does not straddle"
    );
    assert_eq!(
        <SoftmaxTanh as SimplexClamp>::clamps(softmax(p.mu1, p.mu2)),
        0,
        "the edge curve's point clamps: the case does not straddle"
    );
    assert_eq!(
        curve_tangent::<Defaults>(&edge, 0.0),
        Err(LockError::Saturated {
            controls: [false, false, false, false, false, false, false, true],
        }),
        "a step past the clamp is not refused"
    );
    // The configuration's links: `α` at 0 clamps; `β` at `π` does not, `periodic_beta` having no edge on the circle.
    let flat = at_point!(
        CurvePoint {
            alpha: 0.0,
            beta: 1.2,
            mu1: 0.0,
            mu2: 0.0,
        },
        CurvePoint {
            alpha: 0.1,
            beta: 0.1,
            mu1: 0.0,
            mu2: 0.0,
        }
    );
    assert_eq!(
        curve_tangent::<Defaults>(&flat, 0.0).map_err(|e| match e {
            LockError::Saturated { controls } => named(controls),
            other => panic!("{other:?}"),
        }),
        Err(vec![0])
    );
    let collinear = at_point!(
        CurvePoint {
            alpha: 0.6,
            beta: std::f64::consts::PI,
            mu1: 0.0,
            mu2: 0.0,
        },
        CurvePoint {
            alpha: 0.1,
            beta: 0.1,
            mu1: 0.0,
            mu2: 0.0,
        }
    );
    assert!(
        curve_tangent::<Defaults>(&collinear, 0.0).is_ok(),
        "β at π, on the circle, is refused as saturated"
    );
    check_both_steps_clamp(<StickBreaking as SimplexClamp>::clamps::<f64>, |mu| {
        curve_tangent::<Sticks>(&ACROSS, mu)
    });
}

/// The curve `μ₁ = μ₂ = s`, moving along `(dμ₁, dμ₂) = (1, −1)`, the configuration held inside its clamps.
const ACROSS: engine::chart_authoring::CurveMeta = engine::chart_authoring::CurveMeta {
    parameter: "s",
    embed: |s| CurvePoint {
        alpha: 0.6,
        beta: 1.2,
        mu1: s,
        mu2: s,
    },
    tangent: |_| CurvePoint {
        alpha: 0.0,
        beta: 0.0,
        mu1: 1.0,
        mu2: -1.0,
    },
};

/// Under the stick-breaking link, `z_μ1`'s inverse clamps where `m₀ = 1/(1 + e^μ₁ + e^μ₂)` falls below
/// `T = (1 − (1 − ε_μ)²)/2`. Along `(1, −1)` from `μ₁ = μ₂ = μ`, `m₀` is largest at the curve point, so with `μ` placed
/// a quarter of the step's drop, `h²/4`, above the clamp's edge, the curve point stays inside and both difference
/// points `μ ± h·dμ` fall past it: the step clamps at both ends and not between. `clamps` is the link's clamp test and
/// `tangent` the tangent of [`ACROSS`] at `μ`, which must be refused naming `z_μ1` alone.
fn check_both_steps_clamp(
    clamps: fn([f64; 3]) -> u32,
    tangent: fn(f64) -> Result<Latent, LockError>,
) {
    let keep = 1.0 - <f64 as ChartConstants>::EPS_MU;
    let edge = (1.0 - keep * keep) / 2.0;
    let mu_edge = ((1.0 / edge - 1.0) / 2.0).ln();
    // The contract's step, `ε^{1/3}·(1 + ‖μ‖)/‖dμ‖`, at `‖μ‖ = √2·μ` and `‖dμ‖ = √2`.
    let h =
        f64::EPSILON.cbrt() * (1.0 + std::f64::consts::SQRT_2 * mu_edge) / std::f64::consts::SQRT_2;
    let mu = ((1.0 - h * h / 4.0) / edge - 1.0).ln() - std::f64::consts::LN_2;
    let at = |k: f64| softmax(mu + k, mu - k);
    assert_eq!(
        (clamps(at(0.0)), clamps(at(h)), clamps(at(-h))),
        (0, 1, 1),
        "the case does not clamp at both difference points and not at the curve point (μ = {mu}, h = {h})"
    );
    assert_eq!(
        tangent(mu),
        Err(LockError::Saturated {
            controls: [false, false, false, false, false, false, true, false],
        }),
        "a step that clamps at both ends is not refused"
    );
}

negative_control!(
    curve_tilt_requires_lock_refuses_a_saturated_control,
    "the tangent at ν₀ = 0.5, inside every clamp, is no refusal",
    expected = "is not refused",
    check_saturated::<Defaults>(0.5, &[7])
);

negative_control!(
    curve_tilt_requires_lock_refuses_a_saturated_control_both_ends,
    "the curve a unit inside the clamp, where no difference point reaches it, is no refusal",
    expected = "is not refused",
    check_both_steps_clamp(<StickBreaking as SimplexClamp>::clamps::<f64>, |mu| {
        curve_tangent::<Sticks>(&ACROSS, mu - 1.0)
    })
);

// ---- lock_window_undo (REQ-SYS-011; TASK-M2-21) ----

/// How a lock's command reaches the store.
type Send = fn(&mut StateStore, [SetField; 3]);

/// The command as the binding sends it: every edit in one frame under one fresh history key (gui_state_contract §2,
/// R-466).
fn one_key(st: &mut StateStore, edits: [SetField; 3]) {
    for e in edits {
        st.set_field_under(e, HistoryKey(1));
    }
}

/// Locks the mixed chart at `(0.3, 0.8)` of a zoomed window held in the store, sends the lock's command with `send`, and
/// checks: the store's window is the re-centred one; one undo restores `z₀`, the lock group and the window, leaving no
/// entry; one redo sets all three again.
fn check_window_undo(send: Send) {
    let window = Window {
        centre: [0.375, 0.625],
        half: [0.125, 0.25],
    };
    let mut free = sim(oblique_plane());
    free.chart.window = window;
    let mut st = store(free.clone());
    let lock = set_on_chart(&mixed(), &window, 0.3, 0.8, &tol()).expect("a lock");
    assert_ne!(lock.window, window, "the lock did not move the window");
    send(&mut st, lock.edits.clone());
    let locked = now(&mut st);
    assert_eq!(
        locked.chart.window, lock.window,
        "the store's window is not the re-centred one"
    );
    assert!(locked.lock.locked, "the store is not locked");
    st.undo();
    let undone = st.snapshot();
    assert_eq!(
        undone.sim.chart.window, free.chart.window,
        "one undo did not restore the window"
    );
    assert!(
        same_bits(&undone.sim.plane.z0, &free.plane.z0),
        "one undo did not restore z₀"
    );
    assert_eq!(
        undone.sim.lock, free.lock,
        "one undo did not restore the lock group"
    );
    assert_eq!(
        undone.history.undo_depth, 0,
        "the lock's command is not one history entry"
    );
    st.redo();
    assert_eq!(now(&mut st), locked, "one redo did not set the lock again");
}

#[test]
fn lock_window_undo() {
    check_window_undo(one_key);
}

negative_control!(
    lock_window_undo,
    "the window edit sent under a second key is a second history entry, so one undo leaves z₀ and the lock set",
    expected = "one undo did not restore z₀",
    check_window_undo(|st, [z0, lock, window]| {
        st.set_field_under(z0, HistoryKey(1));
        st.set_field_under(lock, HistoryKey(1));
        st.set_field_under(window, HistoryKey(2));
    })
);

negative_control!(
    lock_window_undo_left_out,
    "the window edit left out of the command, sent alone after it, is undone alone",
    expected = "one undo did not restore z₀",
    check_window_undo(|st, [z0, lock, window]| {
        st.set_field_under(z0, HistoryKey(1));
        st.set_field_under(lock, HistoryKey(1));
        st.set_field(window);
    })
);

negative_control!(
    lock_window_undo_dropped,
    "a lock whose command drops the window edit leaves the window where it was",
    expected = "the store's window is not the re-centred one",
    check_window_undo(|st, [z0, lock, _]| {
        st.set_field_under(z0, HistoryKey(1));
        st.set_field_under(lock, HistoryKey(1));
    })
);

/// The lock: set, sliders, anchors and refusals.
/// The anchor's invariance (a property) runs under `validation::prop::run`, `CASES` cases,
/// its control through `check_with_seed` at a fixed seed; the other random draws are a fixed-seed SplitMix64 over
/// `CASES`-scaled cases.
mod lock_checks {
    #[cfg(feature = "controls")]
    use super::path_shim;

    use super::path_shim::{
        move_slider, oblique, recentre, set, set_on_chart, slice, snap_back, unlock, zoom,
        ChartConstructor,
    };
    use engine::chart_authoring::charts::NU_CURVE;
    use engine::chart_authoring::{CurveMeta, CurvePoint};
    use engine::contract::interface::EngineInterface;
    use engine::contract::render_state::{
        Hover, Overlays, Palette, Playhead, RenderState, StainGraph,
    };
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Latent, Links, Lock, Plane, Quality,
        SimConfig, Slice,
    };
    use engine::contract::store::StateStore;
    use engine::lock::{
        curve_tangent, curve_tilt, kernel_chart, slider, validate, FrozenControls, LockError,
        Notice, Pixel, Report, Tag, Window,
    };
    use engine::lookup::Tolerances;
    use engine::nav::directions::hidden;
    use engine::nav::BasisVector;
    use kernel::chart::invariant::Invariant;
    use kernel::chart::mixed::{Beta, ZQ1};
    use kernel::chart::{
        Chart as KernelChart, ChartDecode, Constraint, InvariantLE, InvariantLK,
        Latent as LatentChart, Mixed, ValidationResult,
    };
    use kernel::decode::descriptor::potential;
    use kernel::decode::{decode, Ic};
    use kernel::encode::blocks::clamps;
    use kernel::encode::SimplexClamp;
    use kernel::generated::links::{
        Defaults, Link, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ, StickBreaking,
    };
    use proptest::prelude::*;
    use validation::negative_control;
    use validation::prop::{check_with_seed, run, CASES};
    use validation::roundtrip::phys;

    type Sticks =
        Select<StickBreaking, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

    // ---- shared ----

    /// SplitMix64, uniform in `[0, 1)`.
    struct Rng(u64);

    impl Rng {
        fn u(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            (z >> 11) as f64 / (1u64 << 53) as f64
        }

        fn in_(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.u()
        }

        fn below(&mut self, n: usize) -> usize {
            ((self.u() * n as f64) as usize).min(n - 1)
        }

        fn latent(&mut self, r: f64) -> Latent {
            std::array::from_fn(|_| self.in_(-r, r))
        }
    }

    fn sim(plane: Plane) -> SimConfig {
        SimConfig {
            chart: Chart {
                window: engine::contract::sim_config::Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane,
            slice: Slice {
                // The slice frame, at its defaults: the normal and both targets z_q3.
                frame: engine::contract::sim_config::SliceFrame::along(
                    engine::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(100.0),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        }
    }

    fn store(s: SimConfig) -> StateStore {
        StateStore::new(
            s,
            RenderState {
                stain_graph: StainGraph::new(),
                overlays: Overlays::default(),
                hover: Hover::default(),
                palette: Palette {},
                playhead: Playhead { t: 0.0 },
                debug_view: false,
                time_axis: None,
            },
        )
    }

    fn apply(st: &mut StateStore, edits: impl IntoIterator<Item = SetField>) {
        for e in edits {
            st.set_field(e);
        }
    }

    fn sim_of(st: &mut StateStore) -> SimConfig {
        st.snapshot().sim
    }

    /// A random oblique plane: a random centre, an orthonormal pair from two random draws, scaled.
    fn random_plane(rng: &mut Rng) -> Plane {
        let z0 = rng.latent(1.5);
        let (a, b) = (rng.latent(1.0), rng.latent(1.0));
        let p = oblique(z0, &a, &b).expect("two random draws span a plane");
        let k = rng.in_(0.05, 1.0);
        Plane {
            z0: p.z0,
            q1: p.q1.map(|x| k * x),
            q2: p.q2.map(|x| k * x),
        }
    }

    /// The view's pixel `(s, t)` as the affine chart shows it: the kernel's latent chart `Φ` and decode, read here
    /// through the chart, not through `engine::lock`.
    fn pixel_ic(plane: &Plane, s: f64, t: f64) -> Ic<f64> {
        LatentChart {
            z0: plane.z0,
            q1: plane.q1,
            q2: plane.q2,
        }
        .decode_at::<Defaults, f64>(s, t)
        .ic
    }

    /// The free decode of the latent `z`.
    fn latent_ic(z: &Latent) -> Ic<f64> {
        decode::<Defaults, f64>(&kernel::decode::latent::Latent::new(*z)).ic
    }

    fn ic_bits(x: &Ic<f64>) -> Vec<u64> {
        x.m.iter()
            .chain(x.r.iter().flatten())
            .chain(x.p.iter().flatten())
            .map(|v| v.to_bits())
            .collect()
    }

    fn latent_bits(z: &Latent) -> [u64; 8] {
        z.map(f64::to_bits)
    }

    /// The lock's edits as `(z₀, lock group)`, asserting they are those two `SimConfig` edits in that order.
    fn lock_pair(edits: &[SetField; 2]) -> (Latent, Lock) {
        match (&edits[0].edit, &edits[1].edit) {
            (Edit::Sim(SimField::Z0(z)), Edit::Sim(SimField::Lock(l))) => (*z, l.clone()),
            other => {
                panic!(
                    "the lock's edits are not the recentring on z₀ then the lock group: {other:?}"
                )
            }
        }
    }

    /// A nonlinear chart's lock command as `(z₀, lock group, window)`, asserting it is the recentring on `z₀`, the lock
    /// group's edit, then the `SetField` on `Chart.window` (the window is chart construction in `SimConfig`'s
    /// chart group, and joins the lock's one command).
    fn chart_command(edits: &[SetField; 3]) -> (Latent, Lock, Window) {
        let (z0, group) = lock_pair(&[edits[0].clone(), edits[1].clone()]);
        match &edits[2].edit {
            Edit::Sim(SimField::Window(w)) => (z0, group, *w),
            other => panic!("the lock's third edit is not the window's: {other:?}"),
        }
    }

    /// The register's tolerances ('s `ε_phys`'s sanity's zero band).
    fn tol() -> Tolerances {
        Tolerances::register(f64::EPSILON)
    }

    // ---- setting the lock ----

    /// Locks `plane` at `(s, t)` with `lock`, and checks: `z_locked` is `z₀ + (2s−1)q₁ + (2t−1)q₂` to the rounding of its
    /// three products and two sums; the recentring is a `SetField` on `z₀ = z_locked`; after it the centre pixel's IC is
    /// the clicked pixel's, bit for bit; the basis is untouched.
    fn check_affine(plane: &Plane, s: f64, t: f64, lock: fn(&Plane, f64, f64) -> [SetField; 2]) {
        let clicked = pixel_ic(plane, s, t);
        let edits = lock(plane, s, t);
        let (z0, group) = lock_pair(&edits);
        assert!(group.locked, "the lock group's flag is not set");
        assert_eq!(
            latent_bits(&z0),
            latent_bits(&group.z_locked),
            "z₀ is not recentred on z_locked"
        );
        let (a, b) = (2.0 * s - 1.0, 2.0 * t - 1.0);
        for i in 0..8 {
            let want = plane.z0[i] + a * plane.q1[i] + b * plane.q2[i];
            let scale = plane.z0[i].abs() + (a * plane.q1[i]).abs() + (b * plane.q2[i]).abs();
            assert!(
                (group.z_locked[i] - want).abs() <= 4.0 * f64::EPSILON * scale,
                "z_locked[{i}] = {} is not z₀ + (2s−1)q₁ + (2t−1)q₂ = {want} at ({s}, {t})",
                group.z_locked[i]
            );
        }
        let mut st = store(sim(plane.clone()));
        apply(&mut st, edits);
        let after = sim_of(&mut st);
        assert!(
            ic_bits(&pixel_ic(&after.plane, 0.5, 0.5)) == ic_bits(&clicked),
            "after the lock at ({s}, {t}) the centre pixel's IC is not the clicked pixel's"
        );
        assert_eq!(
            (after.plane.q1, after.plane.q2),
            (plane.q1, plane.q2),
            "the lock moved the basis"
        );
    }

    #[test]
    fn lock_set_affine() {
        let mut rng = Rng(0x51_23_00_04);
        for _ in 0..CASES {
            let plane = random_plane(&mut rng);
            let (s, t) = (rng.in_(-0.5, 1.5), rng.in_(-0.5, 1.5));
            check_affine(&plane, s, t, |p, s, t| set(p, s, t).expect("a lock"));
        }
        // The corners and the centre, exactly.
        let plane = random_plane(&mut rng);
        for (s, t) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
            check_affine(&plane, s, t, |p, s, t| set(p, s, t).expect("a lock"));
        }
    }

    negative_control!(
        lock_set_affine,
        "a lock at the pixel mirrored through the centre is not the clicked pixel",
        expected = "is not z₀ + (2s−1)q₁ + (2t−1)q₂",
        check_affine(&random_plane(&mut Rng(9)), 0.2, 0.7, |p, s, t| set(
            p,
            1.0 - s,
            1.0 - t
        )
        .expect("a lock"))
    );

    /// Locks the nonlinear `chart` at the pixel `(s, t)` of `window` and checks: `Φ` and `D` replayed on the CPU, so the
    /// lock's state is the chart's own decode at the clicked chart point; the window is re-centred there, its zoom kept,
    /// so the centre pixel decodes the clicked state; `z_locked` is the inverse-encode of that state, decoding back to it
    /// within `ε_phys`; the edits are `z₀ = z_locked` then the lock group; through the store the free
    /// latent centre `z(½,½)` is `z_locked` bit for bit; and the chart rebuilt on that post-lock `z₀` by `rebuild` (its
    /// hidden coordinates `z₀`'s, chart_reference §2.1) decodes the clicked state bit for bit at the re-centred window's
    /// centre (the contract: "the rebuilt chart's centre pixel decodes the clicked state bit for bit").
    fn check_chart<C>(
        chart: &C,
        window: &Window,
        s: f64,
        t: f64,
        read_at: fn(f64, f64) -> (f64, f64),
        rebuild: fn(&C, &Latent) -> C,
    ) where
        C: engine::lookup::Fill<Param = f64> + ChartDecode + FrozenControls + Clone + 'static,
    {
        let (ps, pt) = read_at(s, t);
        let u = window.centre[0] + (2.0 * ps - 1.0) * window.half[0];
        let v = window.centre[1] + (2.0 * pt - 1.0) * window.half[1];
        let clicked = chart.decode_at::<Defaults, f64>(u, v).ic;
        let lock = set_on_chart(chart, window, s, t, &tol()).expect("a lock");
        assert_eq!(lock.window.half, window.half, "the lock changed the zoom");
        let c = lock.window.at(0.5, 0.5);
        assert!(
            ic_bits(&chart.decode_at::<Defaults, f64>(c[0], c[1]).ic) == ic_bits(&clicked),
            "the re-centred window's centre pixel is not the clicked pixel on {} at ({s}, {t})",
            chart.name()
        );
        assert!(
            ic_bits(&lock.ic) == ic_bits(&clicked),
            "the lock's state is not the clicked one"
        );
        let (z0, group, recentred) = chart_command(&lock.edits);
        assert!(group.locked && latent_bits(&z0) == latent_bits(&group.z_locked));
        assert_eq!(
            recentred, lock.window,
            "the lock's window edit is not the re-centred window"
        );
        let d = phys(&clicked, &latent_ic(&group.z_locked));
        assert!(
            d <= tol().eps_phys,
            "z_locked decodes {d} from the clicked state on {} (ε_phys {})",
            chart.name(),
            tol().eps_phys
        );
        let mut st = store(sim(Plane {
            z0: [0.0; 8],
            q1: unit_e(0),
            q2: unit_e(1),
        }));
        apply(&mut st, lock.edits);
        let after = sim_of(&mut st);
        assert_eq!(
            after.chart.window, lock.window,
            "the store's window after the lock is not the re-centred one"
        );
        let centre = LatentChart {
            z0: after.plane.z0,
            q1: after.plane.q1,
            q2: after.plane.q2,
        }
        .map::<f64>(0.5, 0.5)
        .z
        .z;
        assert_eq!(
            latent_bits(&centre),
            latent_bits(&group.z_locked),
            "the free centre is not z_locked"
        );
        let rebuilt = rebuild(chart, &after.plane.z0);
        assert!(
        ic_bits(&rebuilt.decode_at::<Defaults, f64>(c[0], c[1]).ic) == ic_bits(&clicked),
        "the chart rebuilt on the post-lock z₀ does not decode the clicked pixel at its centre on {} at ({s}, {t})",
        chart.name()
    );
    }

    /// `(L_z, K)` rebuilt on `z₀`: its configuration and mass controls `z₀`'s, its `K_max` and `γ_K` kept.
    fn rebuild_lk(c: &InvariantLK<f64>, z0: &Latent) -> InvariantLK<f64> {
        InvariantLK(Invariant {
            z_cfg: [z0[0], z0[1]],
            z_mass: [z0[6], z0[7]],
            ..c.0
        })
    }

    /// The mixed `(β, z_q1)` chart rebuilt on `z₀`: its frozen controls `z₀`, its ranges kept.
    fn rebuild_mixed(c: &Mixed<Beta, ZQ1, f64>, z0: &Latent) -> Mixed<Beta, ZQ1, f64> {
        Mixed::new(*z0, c.h_range, c.v_range)
    }

    fn unit_e(k: usize) -> Latent {
        let mut v = [0.0; 8];
        v[k] = 1.0;
        v
    }

    fn lk() -> InvariantLK<f64> {
        InvariantLK(Invariant {
            z_cfg: [-0.2, 0.5],
            z_mass: [0.1, 0.3],
            k_max: 2.0,
            gamma_k: 1.5,
        })
    }

    fn beta_q1() -> Mixed<Beta, ZQ1, f64> {
        Mixed::new(
            [0.2, 0.1, -0.3, 0.0, 0.25, -0.15, 0.3, -0.2],
            [0.4, 1.1],
            [-0.8, 0.6],
        )
    }

    /// Pixels whose chart point passes `validate` on `chart`, drawn over `window`.
    fn valid_pixels<C: KernelChart>(
        chart: &C,
        window: &Window,
        rng: &mut Rng,
        n: usize,
    ) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for _ in 0..64 * n {
            let (s, t) = (rng.u(), rng.u());
            let [u, v] = window.at(s, t);
            if chart.validate(u, v) == ValidationResult::Valid {
                out.push((s, t));
            }
            if out.len() == n {
                break;
            }
        }
        assert_eq!(out.len(), n, "too few valid pixels on {}", chart.name());
        out
    }

    #[test]
    fn lock_set_nonlinear() {
        let mut rng = Rng(0x51_23_00_04_02);
        let windows = [
            Window {
                centre: [0.5, 0.5],
                half: [0.5, 0.5],
            },
            Window {
                centre: [0.6, 0.4],
                half: [0.07, 0.11],
            },
        ];
        for w in &windows {
            for (s, t) in valid_pixels(&lk(), w, &mut rng, 16) {
                check_chart(&lk(), w, s, t, |s, t| (s, t), rebuild_lk);
            }
            for (s, t) in valid_pixels(&beta_q1(), w, &mut rng, 16) {
                check_chart(&beta_q1(), w, s, t, |s, t| (s, t), rebuild_mixed);
            }
        }
    }

    negative_control!(
        lock_set_nonlinear,
        "the state of another pixel is not the clicked one",
        expected = "is not the clicked pixel",
        check_chart(
            &beta_q1(),
            &Window {
                centre: [0.5, 0.5],
                half: [0.5, 0.5]
            },
            0.3,
            0.6,
            |s, t| (t, s),
            rebuild_mixed
        )
    );

    negative_control!(
    lock_set_nonlinear_rebuilt,
    "a chart rebuilt on z₀ moved 1e-9 in a hidden control, z_α, is not the chart the lock froze",
    expected = "the chart rebuilt on the post-lock z₀",
    check_chart(
        &beta_q1(),
        &Window {
            centre: [0.5, 0.5],
            half: [0.5, 0.5]
        },
        0.3,
        0.6,
        |s, t| (s, t),
        |c, z0| {
            let mut z = *z0;
            z[0] += 1e-9;
            rebuild_mixed(c, &z)
        }
    )
);

    /// A lock at a chart point the chart's `validate` refuses sets nothing, and one at a point it passes is set, on
    /// `(L_z, K)`; `verdict` is the domain the expectation is read from.
    fn check_refusals(verdict: fn(f64, f64) -> ValidationResult) {
        let chart = lk();
        // The window reaches past the chart's square, where the fan's edge refuses points.
        let square = Window {
            centre: [0.5, 0.5],
            half: [0.75, 0.75],
        };
        let mut refused = 0;
        for j in 0..=20 {
            for i in 0..=20 {
                let (s, t) = (i as f64 / 20.0, j as f64 / 20.0);
                let [u, v] = square.at(s, t);
                let got = set_on_chart(&chart, &square, s, t, &tol());
                match verdict(u, v) {
                    ValidationResult::Valid => {
                        assert!(
                            got.is_ok(),
                            "a lock at the system ({u}, {v}) is refused: {got:?}"
                        )
                    }
                    bad => {
                        refused += 1;
                        assert_eq!(
                            got,
                            Err(LockError::NotASystem(bad)),
                            "a lock at ({u}, {v}) is set"
                        );
                    }
                }
            }
        }
        assert!(
            refused > 0,
            "no chart point of (L_z, K) is refused: the check is vacuous"
        );
    }

    #[test]
    fn lock_set_refuses_infeasible_chart_point() {
        check_refusals(|u, v| lk().validate(u, v));
    }

    negative_control!(
        lock_set_refuses_infeasible_chart_point,
        "the domain read a step higher in K is not the chart's",
        expected = "a lock at",
        check_refusals(|u, v| lk().validate(u, v - 0.3))
    );

    // ---- tilt, zoom, chart switch keep the anchor; the excursion; snap-back ----

    /// One random anchor-preserving gesture: a raw tilt of one basis vector, a tilt pair, a zoom, or a chart switch
    /// (to an axis-aligned pair or to an oblique plane through the centre).
    fn basis_gesture(s: &SimConfig, rng: &mut Rng) -> Option<SetField> {
        let p = &s.plane;
        let h = hidden(p).ok()?;
        match rng.below(5) {
            0 => {
                let which = if rng.u() < 0.5 {
                    BasisVector::Q1
                } else {
                    BasisVector::Q2
                };
                ChartConstructor::new(p.clone())
                    .tilt(p, which, rng.in_(-90.0, 90.0), &h[rng.below(6)].direction)
                    .ok()
            }
            1 => ChartConstructor::new(p.clone())
                .tilt_pair(
                    p,
                    (rng.in_(-90.0, 90.0), &h[rng.below(6)].direction),
                    (rng.in_(-90.0, 90.0), &h[rng.below(6)].direction),
                )
                .ok(),
            2 => zoom(p, rng.in_(-2.0, 2.0)).ok(),
            3 => {
                let a = rng.below(8);
                let b = (a + 1 + rng.below(7)) % 8;
                let k = rng.in_(0.1, 3.0);
                Some(SetField {
                    edit: Edit::Sim(SimField::Basis {
                        q1: unit_e(a).map(|x| k * x),
                        q2: unit_e(b).map(|x| k * x),
                    }),
                    no_history: false,
                })
            }
            _ => {
                let o = oblique(p.z0, &rng.latent(1.0), &rng.latent(1.0)).ok()?;
                Some(SetField {
                    edit: Edit::Sim(SimField::Basis { q1: o.q1, q2: o.q2 }),
                    no_history: false,
                })
            }
        }
    }

    /// One case: lock at a random pixel, then `n` gestures from `gesture`, the centre's IC and `z₀` the anchor's bit for
    /// bit after each; then an excursion (a slice and a slider move), `δ = z₀ − z_locked` nonzero and ghost-marked, the
    /// basis gestures keeping it; then snap-back, `δ → 0` exactly and the centre the anchor's bit for bit. A failure is the
    /// property's (`validation::prop`), so the runner names the seed that reproduces it.
    fn check_anchor(
        seed: u64,
        n: usize,
        gesture: fn(&SimConfig, &mut Rng) -> Option<SetField>,
    ) -> Result<(), TestCaseError> {
        let mut rng = Rng(seed);
        let plane = random_plane(&mut rng);
        let mut st = store(sim(plane.clone()));
        apply(&mut st, set(&plane, rng.u(), rng.u()).expect("a lock"));
        let anchor = sim_of(&mut st).lock.z_locked;
        let anchor_ic = ic_bits(&latent_ic(&anchor));
        let mut applied = 0;
        for _ in 0..n {
            let s = sim_of(&mut st);
            let Some(g) = gesture(&s, &mut rng) else {
                continue;
            };
            apply(&mut st, [g]);
            applied += 1;
            let s = sim_of(&mut st);
            prop_assert!(
                latent_bits(&s.plane.z0) == latent_bits(&anchor)
                    && ic_bits(&pixel_ic(&s.plane, 0.5, 0.5)) == anchor_ic,
                "the centre IC moved off the anchor (seed {})",
                seed
            );
            prop_assert_eq!(
                latent_bits(&s.lock.z_locked),
                latent_bits(&anchor),
                "the stored anchor moved"
            );
        }
        prop_assert!(applied > 0, "no gesture applied (seed {})", seed);
        // The excursion.
        let s = sim_of(&mut st);
        let d = hidden(&s.plane).expect("a plane")[rng.below(6)].direction;
        apply(
            &mut st,
            [slice(&s.plane, &d, rng.in_(0.1, 0.5)).expect("a slice")],
        );
        let k = rng.below(8);
        let s = sim_of(&mut st);
        let value = s.plane.z0[k] + rng.in_(0.1, 0.5);
        apply(&mut st, [move_slider(&s, k, value).expect("a slider")]);
        let away = sim_of(&mut st);
        let delta = away
            .lock
            .excursion(&away.plane.z0)
            .expect("locked: δ exists");
        for i in 0..8 {
            prop_assert_eq!(
                delta[i].to_bits(),
                (away.plane.z0[i] - anchor[i]).to_bits(),
                "δ[{}] is not z₀ − z_locked",
                i
            );
        }
        prop_assert!(delta.iter().any(|&x| x != 0.0), "the excursion left δ = 0");
        let ghost = slider(&away, k).expect("a control");
        prop_assert_eq!(
            ghost.anchor.map(f64::to_bits),
            Some(anchor[k].to_bits()),
            "the anchor is not ghost-marked"
        );
        // A basis gesture's own SetField during the excursion edits the basis alone, so it keeps the excursion; the turn
        // about an off-centre pin is a separate SetField on z₀ (chart_decoder_contract Part 4, §G4), not this edit's.
        if let Some(g) = basis_gesture(&away, &mut rng) {
            apply(&mut st, [g]);
            let s = sim_of(&mut st);
            prop_assert_eq!(
                latent_bits(&s.plane.z0),
                latent_bits(&away.plane.z0),
                "a tilt moved the excursion"
            );
        }
        // Snap-back.
        let s = sim_of(&mut st);
        apply(&mut st, [snap_back(&s).expect("locked")]);
        let back = sim_of(&mut st);
        prop_assert_eq!(
            latent_bits(&back.plane.z0),
            latent_bits(&anchor),
            "snap-back did not restore the anchor bitwise"
        );
        prop_assert!(
            ic_bits(&pixel_ic(&back.plane, 0.5, 0.5)) == anchor_ic,
            "snap-back's centre IC is not the anchor's"
        );
        let zero = back.lock.excursion(&back.plane.z0).expect("still locked");
        prop_assert!(
            zero.iter().all(|&x| x == 0.0),
            "δ is {:?} after snap-back, not 0",
            zero
        );
        prop_assert!(back.lock.locked, "snap-back unlocked");
        Ok(())
    }

    /// The property over `validation::prop`'s `CASES` cases, each case's draws seeded by the runner's `u64`.
    fn anchor_property(seed: Option<u64>, gesture: fn(&SimConfig, &mut Rng) -> Option<SetField>) {
        let case = |draws: u64| check_anchor(draws, 24, gesture);
        match seed {
            None => run(&any::<u64>(), case),
            Some(seed) => {
                if let Err(failure) = check_with_seed(seed, &any::<u64>(), case) {
                    panic!("{failure}");
                }
            }
        }
    }

    #[test]
    fn lock_anchor_property() {
        anchor_property(None, basis_gesture);
    }

    negative_control!(
        lock_anchor_property,
        "a pan is not anchor-preserving",
        expected = "the centre IC moved off the anchor",
        anchor_property(Some(17), |s, rng| path_shim::pan(
            &s.plane,
            rng.in_(0.05, 0.3),
            rng.in_(0.05, 0.3)
        )
        .ok())
    );

    // ---- re-based sliders; unlock keeps the state ----

    /// Locks, then moves random sliders with `mover`: each move changes `z₀[k]` alone, to the value moved to, so `δ`
    /// changes along `ê_k` alone; the slider shows that value live, re-based as anchor + δ, with the anchor marked; then
    /// unlock emits the lock group alone and leaves `(z₀, q₁, q₂)` the last locked one bit for bit.
    fn check_rebased(seed: u64, mover: fn(&SimConfig, usize, f64) -> SetField) {
        let mut rng = Rng(seed);
        let plane = random_plane(&mut rng);
        let mut st = store(sim(plane.clone()));
        apply(&mut st, set(&plane, rng.u(), rng.u()).expect("a lock"));
        let anchor = sim_of(&mut st).lock.z_locked;
        for _ in 0..6 {
            let before = sim_of(&mut st);
            let d_before = before.lock.excursion(&before.plane.z0).expect("locked");
            let k = rng.below(8);
            let value = rng.in_(-3.0, 3.0);
            apply(&mut st, [mover(&before, k, value)]);
            let after = sim_of(&mut st);
            let d = after.lock.excursion(&after.plane.z0).expect("locked");
            for i in 0..8 {
                if i == k {
                    assert_eq!(
                        after.plane.z0[i].to_bits(),
                        value.to_bits(),
                        "the slider {k} is frozen, not live"
                    );
                } else {
                    assert_eq!(
                        d[i].to_bits(),
                        d_before[i].to_bits(),
                        "a move of slider {k} moved δ[{i}]"
                    );
                }
            }
            let shown = slider(&after, k).expect("a control");
            assert_eq!(
                shown.value.to_bits(),
                value.to_bits(),
                "the slider does not show z₀ live"
            );
            assert_eq!(
                shown.anchor.map(f64::to_bits),
                Some(anchor[k].to_bits()),
                "the slider is not re-based on the anchor"
            );
            let off = shown.offset.expect("locked: an offset");
            assert!(
                (anchor[k] + off - value).abs() <= f64::EPSILON * value.abs().max(anchor[k].abs()),
                "the slider's anchor + δ is not its value"
            );
        }
        let last = sim_of(&mut st);
        let un = unlock(&last).expect("locked");
        assert!(
            matches!(
                un.edit,
                Edit::Sim(SimField::Lock(Lock { locked: false, .. }))
            ),
            "unlock is {un:?}"
        );
        apply(&mut st, [un]);
        let free = sim_of(&mut st);
        assert!(!free.lock.locked);
        for (a, b) in [
            (free.plane.z0, last.plane.z0),
            (free.plane.q1, last.plane.q1),
            (free.plane.q2, last.plane.q2),
        ] {
            assert_eq!(
                latent_bits(&a),
                latent_bits(&b),
                "unlock did not keep (z₀, q₁, q₂)"
            );
        }
        assert_eq!(
            free.lock.excursion(&free.plane.z0),
            None,
            "a free view has an excursion"
        );
        let s = slider(&free, 3).expect("a control");
        assert_eq!(
            (s.anchor, s.offset),
            (None, None),
            "a free slider is ghost-marked"
        );
    }

    #[test]
    fn lock_sliders_rebased() {
        for case in 0..CASES as u64 {
            check_rebased(0x5_11DE_0000 + case, |s, k, v| {
                move_slider(s, k, v).expect("a slider")
            });
        }
        let s = sim(random_plane(&mut Rng(1)));
        assert_eq!(move_slider(&s, 8, 0.0), Err(LockError::NoSuchControl(8)));
    }

    negative_control!(
        lock_sliders_rebased,
        "a slider frozen at the anchor while locked is not live",
        expected = "is frozen, not live",
        check_rebased(3, |s, k, _| move_slider(s, k, s.lock.z_locked[k])
            .expect("a slider"))
    );

    // ---- SimConfig fields and SetFields, never ViewUI ----

    /// Each edit is an undoable `SimConfig` edit of `z₀`, the lock group or, on a nonlinear chart, the chart group's window
    /// : none is a render-state (ViewUI) edit.
    fn check_sim_only(edits: &[SetField]) {
        for e in edits {
            assert!(!e.no_history, "{e:?} skips the history");
            match &e.edit {
                Edit::Sim(SimField::Z0(_))
                | Edit::Sim(SimField::Lock(_))
                | Edit::Sim(SimField::Window(_)) => {}
                other => panic!("the lock edit {other:?} is not a SimConfig z₀ or lock edit"),
            }
        }
    }

    #[test]
    fn lock_setfields_sim_only() {
        let mut rng = Rng(77);
        let plane = random_plane(&mut rng);
        let mut st = store(sim(plane.clone()));
        let render_before = st.snapshot().render;
        let lock = set(&plane, 0.25, 0.75).expect("a lock");
        check_sim_only(&lock);
        apply(&mut st, lock);
        let locked = sim_of(&mut st);
        let gestures = [
            move_slider(&locked, 2, 0.9).expect("a slider"),
            snap_back(&locked).expect("locked"),
            unlock(&locked).expect("locked"),
        ];
        check_sim_only(&gestures);
        apply(&mut st, gestures);
        check_sim_only(
            &set_on_chart(
                &lk(),
                &Window {
                    centre: [0.5, 0.5],
                    half: [0.5, 0.5],
                },
                0.5,
                0.9,
                &tol(),
            )
            .expect("a lock")
            .edits,
        );
        assert_eq!(
            st.snapshot().render,
            render_before,
            "a lock gesture edited the render state"
        );
        // The lock flag and the anchor are SimConfig's own serialised fields; δ is z₀ − z_locked of them.
        let json = serde_json::to_value(&locked).expect("SimConfig serialises");
        assert_eq!(
            json["lock"]["locked"],
            serde_json::json!(true),
            "no lock flag in SimConfig: {json}"
        );
        assert!(
            json["lock"]["z_locked"].is_array(),
            "no anchor in SimConfig: {json}"
        );
        assert!(json["plane"]["z0"].is_array(), "no z₀ in SimConfig: {json}");
    }

    negative_control!(
        lock_setfields_sim_only,
        "a basis edit is not a lock edit",
        expected = "is not a SimConfig z₀ or lock edit",
        check_sim_only(&[SetField {
            edit: Edit::Sim(SimField::Basis {
                q1: unit_e(0),
                q2: unit_e(1)
            }),
            no_history: false
        }])
    );

    // ---- the kernel's chart is the plane's, whatever the lock ----

    fn plane_chart_bits(p: &Plane) -> Vec<u32> {
        p.z0.iter()
            .chain(&p.q1)
            .chain(&p.q2)
            .map(|&x| (x as f32).to_bits())
            .collect()
    }

    fn kernel_bits(s: &SimConfig, kernel: fn(&SimConfig) -> LatentChart<f32>) -> Vec<u32> {
        let c = kernel(s);
        c.z0.iter()
            .chain(&c.q1)
            .chain(&c.q2)
            .map(|x| x.to_bits())
            .collect()
    }

    /// For random planes and random lock states, through lock, excursion, snap-back and unlock, the kernel's chart is
    /// the plane's `(z₀, q₁, q₂)` narrowed to f32, bit for bit, and nothing of the lock.
    fn check_kernel_blind(seed: u64, kernel: fn(&SimConfig) -> LatentChart<f32>) {
        let mut rng = Rng(seed);
        let plane = random_plane(&mut rng);
        let mut st = store(sim(plane.clone()));
        let mut seen = Vec::new();
        seen.push(sim_of(&mut st));
        apply(&mut st, set(&plane, rng.u(), rng.u()).expect("a lock"));
        seen.push(sim_of(&mut st));
        let s = sim_of(&mut st);
        apply(
            &mut st,
            [move_slider(&s, rng.below(8), rng.in_(-2.0, 2.0)).expect("a slider")],
        );
        seen.push(sim_of(&mut st));
        let s = sim_of(&mut st);
        apply(&mut st, [snap_back(&s).expect("locked")]);
        seen.push(sim_of(&mut st));
        let s = sim_of(&mut st);
        apply(&mut st, [unlock(&s).expect("locked")]);
        seen.push(sim_of(&mut st));
        for s in &seen {
            assert_eq!(
                kernel_bits(s, kernel),
                plane_chart_bits(&s.plane),
                "the kernel's chart is not the plane's alone"
            );
            let mut other = s.clone();
            other.lock = Lock {
                locked: !s.lock.locked,
                z_locked: rng.latent(5.0),
            };
            assert_eq!(
                kernel_bits(&other, kernel),
                kernel_bits(s, kernel),
                "the lock reached the kernel's chart"
            );
        }
    }

    #[test]
    fn kernel_chart_lock_blind() {
        for case in 0..CASES as u64 {
            check_kernel_blind(0x5E5_0120_0000 + case, kernel_chart);
        }
    }

    negative_control!(
        kernel_chart_lock_blind,
        "a kernel chart centred on the anchor while locked carries the lock",
        expected = "the lock reached the kernel's chart",
        check_kernel_blind(5, |s| {
            let mut c = kernel_chart(s);
            if s.lock.locked {
                c.z0 = s.lock.z_locked.map(|x| x as f32);
            }
            c
        })
    );

    // ---- lock validation on a tilted (L_z, E) view ----

    fn le(z_cfg: [f64; 2]) -> InvariantLE<f64> {
        InvariantLE(Invariant {
            z_cfg,
            z_mass: [-0.25, 0.4],
            k_max: 1.2,
            gamma_k: 1.0,
        })
    }

    /// The configuration and masses the frozen controls decode to (the latent decode, momenta's controls 0).
    fn frozen_ic(z_cfg: [f64; 2], z_mass: [f64; 2]) -> Ic<f64> {
        latent_ic(&[z_cfg[0], z_cfg[1], 0.0, 0.0, 0.0, 0.0, z_mass[0], z_mass[1]])
    }

    /// `I`, the moment of inertia about the centre of mass.
    fn inertia(ic: &Ic<f64>) -> f64 {
        let m: f64 = ic.m.iter().sum();
        let c = [0, 1].map(|a| (0..3).map(|i| ic.m[i] * ic.r[i][a]).sum::<f64>() / m);
        (0..3)
            .map(|i| ic.m[i] * ((ic.r[i][0] - c[0]).powi(2) + (ic.r[i][1] - c[1]).powi(2)))
            .sum()
    }

    fn lz_of(ic: &Ic<f64>) -> f64 {
        (0..3)
            .map(|i| ic.r[i][0] * ic.p[i][1] - ic.r[i][1] * ic.p[i][0])
            .sum()
    }

    fn k_of(ic: &Ic<f64>) -> f64 {
        (0..3)
            .map(|i| (ic.p[i][0].powi(2) + ic.p[i][1].powi(2)) / (2.0 * ic.m[i]))
            .sum()
    }

    /// `K* = E − U` and `I` at the pixel's own configuration and masses, computed here.
    fn kstar_inertia(p: &Pixel<InvariantLE<f64>>) -> (f64, f64) {
        let ic = frozen_ic(p.chart.0.z_cfg, p.chart.0.z_mass);
        (p.y - potential(&ic), inertia(&ic))
    }

    /// The parabola's verdict, computed here: `Some(true)` where `E − U ≥ L_z²/2I` at the pixel's own configuration,
    /// `Some(false)` where not, `None` within the rounding band of the comparison (1024 ε of its largest term).
    fn feasible_here(p: &Pixel<InvariantLE<f64>>) -> Option<bool> {
        let (k, i) = kstar_inertia(p);
        let bound = p.lz * p.lz / (2.0 * i);
        let band = 1024.0 * f64::EPSILON * k.abs().max(bound).max(p.y.abs()).max(1.0);
        match k - bound {
            x if x > band => Some(true),
            x if x < -band => Some(false),
            _ => None,
        }
    }

    /// One pixel of a locked `(L_z, E)` view near the parabola's edge, at `(x, y) = (2s − 1, 2t − 1)`, tilted by `tau`
    /// degrees so its horizontal axis carries `z_α`, after an excursion `δ` of `dza` along `z_α` and `de` along `E`.
    /// The anchor is `K = 1.002` times the parabola's bound, so the untilted window at `δ = 0` is inside it; the potential
    /// rises along `+z_α`. The anchor's `z_β` is −0.3100364280092456, so the view keeps its place against the parabola.
    fn view_pixel(tau: f64, dza: f64, de: f64, x: f64, y: f64) -> Pixel<InvariantLE<f64>> {
        let anchor_cfg = [0.3, -0.3100364280092456];
        let base = frozen_ic(anchor_cfg, le(anchor_cfg).0.z_mass);
        let lz0 = 0.6;
        let e0 = potential(&base) + 1.002 * lz0 * lz0 / (2.0 * inertia(&base));
        let (sin, cos) = tau.to_radians().sin_cos();
        Pixel {
            chart: le([anchor_cfg[0] + dza + sin * x, anchor_cfg[1]]),
            lz: lz0 + 1e-4 * cos * x,
            y: e0 + de + 1e-4 * y,
        }
    }

    /// The view's `n × n` pixels, `n = 11`, in order, and its centre pixel `(s, t) = (½, ½)`, the lock's own centre.
    fn view(
        tau: f64,
        dza: f64,
        de: f64,
    ) -> (Vec<Pixel<InvariantLE<f64>>>, Pixel<InvariantLE<f64>>) {
        let n = 11;
        let at = |k: usize| -1.0 + 2.0 * k as f64 / (n - 1) as f64;
        let pixels = (0..n)
            .flat_map(|j| (0..n).map(move |i| (i, j)))
            .map(|(i, j)| view_pixel(tau, dza, de, at(i), at(j)))
            .collect();
        (pixels, view_pixel(tau, dza, de, 0.0, 0.0))
    }

    type Validator = fn(&[Pixel<InvariantLE<f64>>], &Pixel<InvariantLE<f64>>) -> Report;
    type Offer = fn(&Report) -> Option<Notice>;

    /// Checks one tag against the parabola computed here: feasible pixels `Feasible`, infeasible ones tagged with the
    /// parabola; a nearest point keeps the pixel's frozen controls, decodes to a feasible `(L_z, K)` with `L_z`'s sign,
    /// and its re-centre's edits lock there. Returns whether the pixel was tagged infeasible.
    fn check_tag(what: &str, p: &Pixel<InvariantLE<f64>>, tag: &Tag) -> bool {
        match (feasible_here(p), tag) {
            (None, Tag::Infeasible { .. }) => true,
            (None, _) | (Some(true), Tag::Feasible) => false,
            (Some(false), Tag::Infeasible { failed, nearest }) => {
                assert_eq!(
                    *failed,
                    Constraint::LzEParabola,
                    "{what} tagged with {failed:?}"
                );
                if let Some(n) = nearest {
                    assert_eq!(
                        [n.z[0], n.z[1], n.z[6], n.z[7]].map(f64::to_bits),
                        [
                            p.chart.0.z_cfg[0],
                            p.chart.0.z_cfg[1],
                            p.chart.0.z_mass[0],
                            p.chart.0.z_mass[1]
                        ]
                        .map(f64::to_bits),
                        "{what}'s nearest point left its configuration or masses"
                    );
                    let ic = latent_ic(&n.z);
                    let (lz, k) = (lz_of(&ic), k_of(&ic));
                    let bound = lz * lz / (2.0 * inertia(&ic));
                    assert!(
                    k >= bound - 1024.0 * f64::EPSILON * bound.max(1.0),
                    "{what}'s nearest point decodes outside the parabola: K {k} < L_z²/2I {bound}"
                );
                    assert_eq!(
                        lz.signum(),
                        p.lz.signum(),
                        "{what}'s nearest point changed L_z's sign"
                    );
                    let (z0, group) = lock_pair(&recentre(n));
                    assert!(
                        group.locked && latent_bits(&z0) == latent_bits(&n.z),
                        "the re-centre does not lock at {what}'s nearest point"
                    );
                }
                true
            }
            (want, got) => {
                panic!(
                    "{what}: the parabola says feasible = {want:?}, lock validation says {got:?}"
                )
            }
        }
    }

    /// Checks `validator`'s report on `pixels` with the lock's own `centre`, and `offer`'s notice on it, against the
    /// parabola and the nearest valid point computed here (inverse_encode_contract § "The nearest valid point"):
    /// one tag per pixel in order, none dropped, each checked by [`check_tag`], and the centre's likewise; no notice where
    /// nothing is tagged infeasible, else one notice for the view; its re-centre present exactly where the centre is
    /// infeasible at `K* > 0`, and then the centre's own nearest point, `L_z ← sign(L_z)√(2IK*)` at the centre's `K*`,
    /// within lookup's `ε_phys` of `max(1, ·)`, never another tagged pixel's. Returns the number of pixels
    /// tagged and the notice.
    fn check_validation(
        pixels: &[Pixel<InvariantLE<f64>>],
        centre: &Pixel<InvariantLE<f64>>,
        validator: Validator,
        offer: Offer,
    ) -> (usize, Option<Notice>) {
        let report = validator(pixels, centre);
        assert_eq!(report.tags.len(), pixels.len(), "a pixel was dropped");
        let tagged = pixels
            .iter()
            .zip(&report.tags)
            .enumerate()
            .filter(|(i, (p, tag))| check_tag(&format!("pixel {i}"), p, tag))
            .count();
        let centre_out = check_tag("the lock's centre", centre, &report.centre);
        let notice = offer(&report);
        if tagged == 0 && !centre_out {
            assert_eq!(notice, None, "a feasible view is given a notice");
            return (tagged, notice);
        }
        let Some(Notice { recentre: got }) = notice else {
            panic!("a view with {tagged} tagged pixels is given no notice");
        };
        let (kstar, i) = kstar_inertia(centre);
        match (feasible_here(centre), got) {
        (Some(true), Some(n)) => {
            panic!("a re-centre, to {n:?}, is offered though the lock's centre is feasible")
        }
        (Some(false), Some(n)) if kstar <= 0.0 => panic!(
            "a re-centre, to {n:?}, is offered though the lock's centre, at K* = {kstar}, has no nearest feasible point"
        ),
        (Some(false), None) if kstar > 0.0 => {
            panic!("the lock's own centre is infeasible at K* = {kstar} and its re-centre is not offered")
        }
        (_, Some(n)) => {
            let eps = tol().eps_phys;
            let want_lz = centre.lz.signum() * (2.0 * i * kstar).sqrt();
            let ic = latent_ic(&n.z);
            let (lz, k) = (lz_of(&ic), k_of(&ic));
            assert!(
                (lz - want_lz).abs() <= eps * want_lz.abs().max(1.0)
                    && (k - kstar).abs() <= eps * kstar.max(1.0)
                    && [n.z[0], n.z[1], n.z[6], n.z[7]].map(f64::to_bits)
                        == [
                            centre.chart.0.z_cfg[0],
                            centre.chart.0.z_cfg[1],
                            centre.chart.0.z_mass[0],
                            centre.chart.0.z_mass[1],
                        ]
                        .map(f64::to_bits),
                "the re-centre offered is not the centre's nearest point: (L_z, K) = ({lz}, {k}), want ({want_lz}, {kstar}) at the centre's configuration"
            );
            let others = report
                .tags
                .iter()
                .filter_map(|t| match t {
                    Tag::Infeasible {
                        nearest: Some(m), ..
                    } => Some(m),
                    _ => None,
                })
                .filter(|m| latent_bits(&m.z) != latent_bits(&n.z))
                .count();
            assert!(
                others > 0,
                "every tagged pixel's nearest point is the centre's: the check cannot tell them apart"
            );
        }
        (_, None) => {}
    }
        (tagged, notice)
    }

    /// A first tagged pixel's nearest point, offered as the re-centre whatever the centre: the option (b)-like
    /// offer, which does not take.
    #[cfg(feature = "controls")]
    fn first_tagged(report: &Report) -> Option<Notice> {
        report.offer().map(|_| Notice {
            recentre: report.tags.iter().find_map(|t| match t {
                Tag::Infeasible { nearest, .. } => *nearest,
                _ => None,
            }),
        })
    }

    #[test]
    fn lock_validation_parabola() {
        let (flat, c0) = view(0.0, 0.0, 0.0);
        assert_eq!(
            check_validation(&flat, &c0, validate::<Defaults, _>, Report::offer).0,
            0,
            "the untilted view has a tagged pixel"
        );
        let (view50, c50) = view(50.0, 0.0, 0.0);
        let (tagged, _) = check_validation(&view50, &c50, validate::<Defaults, _>, Report::offer);
        assert!(
            tagged > 0,
            "no pixel was carried past the parabola by the tilt"
        );
        assert!(
            tagged < view50.len(),
            "every pixel was tagged: the view has no feasible part"
        );
        assert!(
            validate::<Defaults, _>(&view50, &c50)
                .tags
                .iter()
                .any(|t| matches!(
                    t,
                    Tag::Infeasible {
                        nearest: Some(_),
                        ..
                    }
                )),
            "no tagged pixel has a nearest point: the nearest-point checks are vacuous"
        );
        // In order: reversing the pixels reverses the tags.
        let mut rev = view50.clone();
        rev.reverse();
        let mut a = validate::<Defaults, _>(&view50, &c50).tags;
        a.reverse();
        assert_eq!(
            validate::<Defaults, _>(&rev, &c50).tags,
            a,
            "the tags are not in pixel order"
        );
    }

    negative_control!(
        lock_validation_parabola,
        "a validation that reads every pixel at the anchor's configuration misses the tilt",
        expected = "lock validation says",
        {
            let (px, c) = view(50.0, 0.0, 0.0);
            check_validation(
                &px,
                &c,
                |px, c| {
                    let moved: Vec<_> = px
                        .iter()
                        .map(|p| Pixel {
                            chart: c.chart,
                            ..*p
                        })
                        .collect();
                    validate::<Defaults, _>(&moved, c)
                },
                Report::offer,
            );
        }
    );

    /// an untilted, feasible view at `δ = 0` is given no notice.
    #[test]
    fn lock_validation_feasible_view_no_notice() {
        let (flat, c) = view(0.0, 0.0, 0.0);
        let (tagged, notice) = check_validation(&flat, &c, validate::<Defaults, _>, Report::offer);
        assert_eq!((tagged, notice), (0, None), "the feasible view");
    }

    negative_control!(
        lock_validation_feasible_view_no_notice,
        "an offer that always gives a notice gives one to a feasible view",
        expected = "a feasible view is given a notice",
        {
            let (flat, c) = view(0.0, 0.0, 0.0);
            check_validation(&flat, &c, validate::<Defaults, _>, |_| {
                Some(Notice { recentre: None })
            });
        }
    );

    /// a tilt alone at `δ = 0` tags pixels but leaves the centre, the anchor, feasible: one notice, the switch to
    /// the latent chart, and no re-centre, though the tagged pixels have nearest points.
    #[test]
    fn lock_validation_tilt_offers_only_the_switch() {
        let (px, c) = view(50.0, 0.0, 0.0);
        assert_eq!(feasible_here(&c), Some(true), "the anchor is not feasible");
        let (tagged, notice) = check_validation(&px, &c, validate::<Defaults, _>, Report::offer);
        assert!(tagged > 0, "the tilt tagged no pixel");
        assert_eq!(notice, Some(Notice { recentre: None }), "the tilt's notice");
    }

    negative_control!(
        lock_validation_tilt_offers_only_the_switch,
        "an offer of a tagged pixel's nearest point re-centres a lock whose centre is feasible",
        expected = "is offered though the lock's centre is feasible",
        {
            let (px, c) = view(50.0, 0.0, 0.0);
            check_validation(&px, &c, validate::<Defaults, _>, first_tagged);
        }
    );

    /// an excursion along `+z_α` carries the centre past the parabola at `K* > 0`: one notice, its re-centre the
    /// centre's own nearest feasible point, not another tagged pixel's.
    #[test]
    fn lock_validation_excursion_recentres_the_centre() {
        let (px, c) = view(50.0, 0.3, 0.0);
        assert_eq!(
            feasible_here(&c),
            Some(false),
            "the excursion did not carry the centre out"
        );
        assert!(kstar_inertia(&c).0 > 0.0, "the centre's K* is not positive");
        let (tagged, notice) = check_validation(&px, &c, validate::<Defaults, _>, Report::offer);
        assert!(tagged < px.len(), "every pixel was tagged");
        assert!(
            matches!(notice, Some(Notice { recentre: Some(_) })),
            "no re-centre is offered: {notice:?}"
        );
    }

    negative_control!(
        lock_validation_excursion_recentres_the_centre,
        "an offer of the first tagged pixel's nearest point is not the centre's",
        expected = "is not the centre's nearest point",
        {
            let (px, c) = view(50.0, 0.3, 0.0);
            check_validation(&px, &c, validate::<Defaults, _>, first_tagged);
        }
    );

    /// an excursion along `−E` to just below the centre's potential, `K* < 0` at `L_z ≠ 0`, leaves the centre tagged
    /// with no nearest point (inverse_encode_contract § "A qualitatively different IC"), while pixels on the tilt's
    /// low-potential side keep one: one notice, only the switch.
    #[test]
    fn lock_validation_rejected_centre_offers_only_the_switch() {
        let (_, c0) = view(50.0, 0.0, 0.0);
        let de = -1.01 * kstar_inertia(&c0).0;
        let (px, c) = view(50.0, 0.0, de);
        assert!(kstar_inertia(&c).0 < 0.0, "the centre's K* is not negative");
        let (tagged, notice) = check_validation(&px, &c, validate::<Defaults, _>, Report::offer);
        assert!(tagged > 0, "no pixel was tagged");
        assert!(
            validate::<Defaults, _>(&px, &c)
                .tags
                .iter()
                .any(|t| matches!(
                    t,
                    Tag::Infeasible {
                        nearest: Some(_),
                        ..
                    }
                )),
            "no tagged pixel has a nearest point: a re-centre to one could not be offered"
        );
        assert_eq!(
            notice,
            Some(Notice { recentre: None }),
            "the rejected centre's notice"
        );
    }

    negative_control!(
        lock_validation_rejected_centre_offers_only_the_switch,
        "an offer that falls back to a tagged pixel's nearest point re-centres a centre with none",
        expected = "has no nearest feasible point",
        {
            let (_, c0) = view(50.0, 0.0, 0.0);
            let de = -1.01 * kstar_inertia(&c0).0;
            let (px, c) = view(50.0, 0.0, de);
            check_validation(&px, &c, validate::<Defaults, _>, |r| {
                r.offer().map(|_| Notice {
                    recentre: r.tags.iter().find_map(|t| match t {
                        Tag::Infeasible { nearest, .. } => *nearest,
                        _ => None,
                    }),
                })
            });
        }
    );

    // ---- the curve's tangent tilt needs a lock and reads γ′(ν₀) ----

    fn softmax(mu: [f64; 2]) -> [f64; 3] {
        let e = [1.0, mu[0].exp(), mu[1].exp()];
        let s: f64 = e.iter().sum();
        e.map(|x| x / s)
    }

    /// The analytic derivative of `softmax(0, μ₁, μ₂)` along `(dμ₁, dμ₂)`: `dmᵢ = mᵢ(dμᵢ − Σⱼ mⱼdμⱼ)`, `dμ₀ = 0`.
    fn dsoftmax(mu: [f64; 2], dmu: [f64; 2]) -> [f64; 3] {
        let m = softmax(mu);
        let d = [0.0, dmu[0], dmu[1]];
        let mean: f64 = (0..3).map(|i| m[i] * d[i]).sum();
        std::array::from_fn(|i| m[i] * (d[i] - mean))
    }

    /// The tangent `dz` at `z(ν₀)` pushed forward through the links' `forward` by a central difference: it must be `γ′(ν₀)`
    /// (`dα`, `dβ`, and the softmax's derivative along `(dμ₁, dμ₂)`) to the difference's error, the contract's `ε^{2/3}`
    /// order, bounded here by `√ε`; the momenta's tangent 0, the curve a rest start.
    fn check_pushforward<S>(curve: &CurveMeta, nu0: f64, tangent_at: f64)
    where
        S: Selection,
        S::MassLink: SimplexClamp,
    {
        let p: CurvePoint = (curve.embed)(nu0);
        let g: CurvePoint = (curve.tangent)(nu0);
        let dz = curve_tangent::<S>(curve, tangent_at).expect("a tangent");
        assert!(
            dz[2..6].iter().all(|&x| x == 0.0),
            "a rest curve's tangent moves the momenta: {dz:?}"
        );
        let [za] = <S::AlphaLink as Link<1, 1>>::inverse([p.alpha]);
        let [zb] = <S::BetaLink as Link<1, 1>>::inverse([p.beta]);
        let zm = <S::MassLink as Link<2, 3>>::inverse(softmax([p.mu1, p.mu2]));
        let norm = dz.iter().map(|x| x * x).sum::<f64>().sqrt();
        let h = f64::EPSILON.cbrt() / norm.max(1.0);
        let fa = |k: f64| <S::AlphaLink as Link<1, 1>>::forward([za + k * dz[0]])[0];
        let fb = |k: f64| <S::BetaLink as Link<1, 1>>::forward([zb + k * dz[1]])[0];
        let fm =
            |k: f64| <S::MassLink as Link<2, 3>>::forward([zm[0] + k * dz[6], zm[1] + k * dz[7]]);
        let tol = f64::EPSILON.sqrt();
        let close = |got: f64, want: f64, what: &str| {
            assert!(
            (got - want).abs() <= tol * want.abs().max(1.0),
            "the tangent tilt's {what} pushes forward to {got}, not γ′(ν₀)'s {want} at ν₀ = {nu0}"
        )
        };
        close((fa(h) - fa(-h)) / (2.0 * h), g.alpha, "α");
        close((fb(h) - fb(-h)) / (2.0 * h), g.beta, "β");
        let (hi, lo) = (fm(h), fm(-h));
        let dm = dsoftmax([p.mu1, p.mu2], [g.mu1, g.mu2]);
        for i in 0..3 {
            close((hi[i] - lo[i]) / (2.0 * h), dm[i], "mass");
        }
    }

    #[test]
    fn curve_tilt_needs_lock_and_reads_the_centre() {
        let free = Lock {
            locked: false,
            z_locked: [0.0; 8],
        };
        let mut rng = Rng(0xC0_7E);
        for _ in 0..CASES {
            let nu0 = rng.in_(0.1, 0.9);
            let tau = rng.in_(-90.0, 90.0);
            let target = unit_e(2 + rng.below(4));
            assert_eq!(
                curve_tilt::<Defaults>(&free, &NU_CURVE, nu0, 1.0, tau, &target),
                Err(LockError::NotLocked),
                "a free tangent tilt at ν₀ = {nu0}, τ = {tau} is not refused"
            );
            let locked = Lock {
                locked: true,
                z_locked: rng.latent(1.0),
            };
            let q = curve_tilt::<Defaults>(&locked, &NU_CURVE, nu0, 0.8, tau, &target)
                .expect("a locked tilt");
            let len = q.iter().map(|x| x * x).sum::<f64>().sqrt();
            assert!(
                (len - 0.8).abs() <= 8.0 * f64::EPSILON,
                "the tilt's length {len} is not the one asked"
            );
            check_pushforward::<Defaults>(&NU_CURVE, nu0, nu0);
            check_pushforward::<Sticks>(&NU_CURVE, nu0, nu0);
        }
        // At τ = 0 the locked tilt is γ′(ν₀)'s direction.
        let locked = Lock {
            locked: true,
            z_locked: [0.0; 8],
        };
        let nu0 = 0.4;
        let dz = curve_tangent::<Defaults>(&NU_CURVE, nu0).expect("a tangent");
        let n = dz.iter().map(|x| x * x).sum::<f64>().sqrt();
        let q =
            curve_tilt::<Defaults>(&locked, &NU_CURVE, nu0, 1.0, 0.0, &unit_e(3)).expect("a tilt");
        for i in 0..8 {
            assert!(
                (q[i] - dz[i] / n).abs() <= 8.0 * f64::EPSILON,
                "τ = 0 is not γ′(ν₀)'s direction"
            );
        }
        // The control the requirement names: the tangent at a pixel's ν, not the centre's, drifts.
        let at_pixel = curve_tangent::<Defaults>(&NU_CURVE, 0.55).expect("a tangent");
        let m = at_pixel.iter().map(|x| x * x).sum::<f64>().sqrt();
        let cos: f64 = (0..8).map(|i| dz[i] / n * at_pixel[i] / m).sum();
        assert!(
            cos < 1.0 - f64::EPSILON.sqrt(),
            "the tangent at the pixel is the centre's: no drift, cos {cos}"
        );
    }

    negative_control!(
        curve_tilt_needs_lock_and_reads_the_centre,
        "the tangent read at a pixel's ν rather than the centre's is not γ′(ν₀)",
        expected = "not γ′(ν₀)'s",
        check_pushforward::<Defaults>(&NU_CURVE, 0.3, 0.55)
    );

    /// A curve whose mass logits do not move has a mass tangent of exactly +0, under either mass link (the contract's
    /// "a curve that moves no mass"), and its other components are still the pullback.
    fn check_still(curve: &CurveMeta) {
        for t in [
            curve_tangent::<Defaults>(curve, 0.3).expect("a tangent"),
            curve_tangent::<Sticks>(curve, 0.3).expect("a tangent"),
        ] {
            assert_eq!(
                [t[6].to_bits(), t[7].to_bits()],
                [0u64, 0u64],
                "a still mass has tangent {:?}",
                &t[6..]
            );
            assert!(
                t[0] != 0.0 && t[1] != 0.0,
                "the configuration's tangent is lost: {t:?}"
            );
        }
        check_pushforward::<Defaults>(curve, 0.3, 0.3);
        check_pushforward::<Sticks>(curve, 0.3, 0.3);
    }

    const STILL: CurveMeta = CurveMeta {
        parameter: "s",
        embed: |s| CurvePoint {
            alpha: 0.4 + 0.05 * s,
            beta: 0.9 - 0.1 * s,
            mu1: -0.3,
            mu2: 0.45,
        },
        tangent: |_| CurvePoint {
            alpha: 0.05,
            beta: -0.1,
            mu1: 0.0,
            mu2: 0.0,
        },
    };

    #[test]
    fn curve_tangent_still_masses() {
        check_still(&STILL);
    }

    negative_control!(
        curve_tangent_still_masses,
        "the Burrau curve moves its mass, so its mass tangent is not 0",
        expected = "a still mass has tangent",
        check_still(&NU_CURVE)
    );

    // ---- the tangent is refused, naming the controls, where a link's inverse clamps ----

    thread_local! {
        /// The point and tangent [`HELD`] holds at every `ν`.
        static HELD_AT: std::cell::Cell<(CurvePoint, CurvePoint)> = const {
            std::cell::Cell::new((
                CurvePoint {
                    alpha: 0.0,
                    beta: 0.0,
                    mu1: 0.0,
                    mu2: 0.0,
                },
                CurvePoint {
                    alpha: 0.0,
                    beta: 0.0,
                    mu1: 0.0,
                    mu2: 0.0,
                },
            ))
        };
    }

    /// A curve at one point moving along one tangent, both set per case in [`HELD_AT`].
    const HELD: CurveMeta = CurveMeta {
        parameter: "s",
        embed: |_| HELD_AT.with(|c| c.get().0),
        tangent: |_| HELD_AT.with(|c| c.get().1),
    };

    /// The controls the contract names for the tangent at `p` along `d` (chart_decoder_contract Part 4, "A curve's tangent
    /// at the lock"), under the clamp test of inverse_encode_contract Part 3: `z_α` where `α`'s inverse clamps at `z(ν₀)`,
    /// `z_β` where `β`'s does, and each mass control whose inverse clamps at `μ` or, with `ends`, at either difference point
    /// `μ ± h·dμ`, `h = ε^{1/3}·(1 + ‖μ‖)/‖dμ‖` (a curve that moves no mass takes no step). The simplex test's bit `k` is
    /// the `k`-th mass control, `z[6 + k]`.
    fn contract_saturation<S>(p: &CurvePoint, d: &CurvePoint, ends: bool) -> [bool; 8]
    where
        S: Selection,
        S::MassLink: SimplexClamp,
    {
        let mu = [p.mu1, p.mu2];
        let dmu = [d.mu1, d.mu2];
        let bits_at = |k: f64| {
            <S::MassLink as SimplexClamp>::clamps::<f64>(softmax([
                mu[0] + k * dmu[0],
                mu[1] + k * dmu[1],
            ]))
        };
        let mut mass = bits_at(0.0);
        let size = dmu[0].hypot(dmu[1]);
        if ends && size != 0.0 {
            let h = f64::EPSILON.cbrt() * (1.0 + mu[0].hypot(mu[1])) / size;
            mass |= bits_at(h) | bits_at(-h);
        }
        [
            clamps::<S::AlphaLink, f64>(p.alpha),
            clamps::<S::BetaLink, f64>(p.beta),
            false,
            false,
            false,
            false,
            mass & 1 != 0,
            mass & 2 != 0,
        ]
    }

    /// Draws curve points about the mass link's clamp edge, at random offsets along a random ray within two difference
    /// steps of it, with random tangents, and `α`, `β` now inside their range and now at or past its ends; the tangent
    /// must be a tangent where the contract names no control and [`LockError::Saturated`] naming exactly those it names
    /// (by `want`, the contract's set), the locked tilt refusing alike. Every class must be drawn: no clamp, the mass
    /// clamped at the point, at the forward difference point alone, at the backward one alone, and `α` or `β` clamped.
    fn check_saturation<S>(seed: u64, want: fn(&CurvePoint, &CurvePoint) -> [bool; 8])
    where
        S: Selection,
        S::MassLink: SimplexClamp,
    {
        let mut rng = Rng(seed);
        let mass_bits = |mu: [f64; 2]| <S::MassLink as SimplexClamp>::clamps::<f64>(softmax(mu));
        let locked = Lock {
            locked: true,
            z_locked: [0.0; 8],
        };
        // [none, at the point, forward only, backward only, α or β, both difference points and not the point]
        let mut seen = [0usize; 6];
        for case in 0..4 * CASES {
            // A ray from an interior point to the clamp's edge, by bisection on the link's own clamp test.
            let base = [rng.in_(-1.0, 1.0), rng.in_(-1.0, 1.0)];
            let angle = rng.in_(0.0, std::f64::consts::TAU);
            let dir = [angle.cos(), angle.sin()];
            let along = |r: f64| [base[0] + r * dir[0], base[1] + r * dir[1]];
            assert_eq!(mass_bits(base), 0, "the ray's base clamps");
            let (mut lo, mut hi) = (0.0, 64.0);
            assert_ne!(mass_bits(along(hi)), 0, "the ray never reaches the clamp");
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if mass_bits(along(mid)) == 0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let step = f64::EPSILON.cbrt() * (1.0 + along(lo)[0].hypot(along(lo)[1]));
            let mu = along(lo + rng.in_(-2.0, 2.0) * step);
            let turn = rng.in_(0.0, std::f64::consts::TAU);
            let speed = rng.in_(0.1, 3.0);
            let mut edge = |range: f64| match rng.below(8) {
                0 => -rng.in_(0.0, 0.05),
                1 => range + rng.in_(0.0, 0.05),
                2 => 0.0,
                3 => range,
                _ => rng.in_(0.2, range - 0.2),
            };
            let p = CurvePoint {
                alpha: edge(std::f64::consts::FRAC_PI_2),
                beta: edge(std::f64::consts::PI),
                mu1: mu[0],
                mu2: mu[1],
            };
            let d = CurvePoint {
                alpha: rng.in_(-1.0, 1.0),
                beta: rng.in_(-1.0, 1.0),
                mu1: speed * turn.cos(),
                mu2: speed * turn.sin(),
            };
            HELD_AT.with(|c| c.set((p, d)));
            let expected = want(&p, &d);
            let got = curve_tangent::<S>(&HELD, 0.0);
            let named = match &got {
                Ok(_) => [false; 8],
                Err(LockError::Saturated { controls }) => *controls,
                Err(other) => panic!("case {case}: the tangent at {p:?} gives {other:?}"),
            };
            assert_eq!(
            named, expected,
            "case {case}: the tangent at {p:?} along {d:?} names {named:?} where the contract's clamp test names \
             {expected:?}"
        );
            assert_eq!(
                curve_tilt::<S>(&locked, &HELD, 0.0, 1.0, 10.0, &unit_e(3)).err(),
                got.err(),
                "case {case}: the locked tilt does not refuse as the tangent does"
            );
            // The class of the case, from the contract's own points.
            let h = f64::EPSILON.cbrt() * (1.0 + p.mu1.hypot(p.mu2)) / speed;
            let at = |k: f64| mass_bits([p.mu1 + k * d.mu1, p.mu2 + k * d.mu2]) != 0;
            let class = match (expected[0] || expected[1], at(0.0), at(h), at(-h)) {
                (true, ..) => 4,
                (false, true, ..) => 1,
                (false, false, true, false) => 2,
                (false, false, false, true) => 3,
                (false, false, false, false) => 0,
                (false, false, true, true) => 5,
            };
            seen[class] += 1;
        }
        println!(
            "tangent saturation classes [none, point, forward, backward, α/β, both ends]: {seen:?}"
        );
        assert!(
            seen[..5].iter().all(|&n| n > 0),
            "a class of the clamp is never drawn: {seen:?}"
        );
    }

    #[test]
    fn curve_tangent_refuses_where_a_link_clamps() {
        check_saturation::<Defaults>(0x5A7_0001, |p, d| {
            contract_saturation::<Defaults>(p, d, true)
        });
        check_saturation::<Sticks>(0x5A7_0002, |p, d| contract_saturation::<Sticks>(p, d, true));
    }

    negative_control!(
        curve_tangent_refuses_where_a_link_clamps,
        "the mass link read at the curve point alone misses a step past the clamp",
        expected = "where the contract's clamp test names",
        check_saturation::<Defaults>(0x5A7_0001, |p, d| contract_saturation::<Defaults>(
            p, d, false
        ))
    );

    negative_control!(
        curve_tangent_refuses_where_a_link_clamps_sticks,
        "the stick-breaking link read at the curve point alone misses a step past the clamp",
        expected = "where the contract's clamp test names",
        check_saturation::<Sticks>(0x5A7_0002, |p, d| contract_saturation::<Sticks>(
            p, d, false
        ))
    );
}
