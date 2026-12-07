//! The collision detector, the dispatch-time pass and the `dmin_pair` latch (`kernel::detect`; integrator_contract
//! Part 5, Part 7; dd_integrator §3.6; payload §2):
//! - `t0_detectors_*`: at dispatch, before the first step, an IC inside `r_coll` is `collision` at `t_end_step = 0`, an
//!   IC already escaping is not an escape at `t = 0`, and `decode_failed` is the decoder's failure only: a non-finite
//!   decode output (any one of its fifteen values) or a `DEGENERATE` tag.
//! - `collision_detector_*`: dd test 6, a head-on pair collides with its 0-based pair id, the side opposite the third
//!   body, for each of the three pairs; two pairs inside `r_coll` in one step is `detail = 3`, never a binary label;
//!   the test is strict at `d² = r_coll²`; the threshold is `r_coll²` rounded once to f32, and for `r_coll > 0` a square
//!   below f32's least normal raised to it, so coincident bodies collide under every positive `r_coll`.
//! - `collision_shared_separation`: the bucket reads the detector's `d²` of the step, the same bits as the substep law's
//!   own form, so one computation serves both.
//! - `collision_t0_lookup`: a decoded IC with a pair inside `r_coll` is `COLLISION_T0` with the opposite-side pair id
//!   and `t_event = 0`, and the same IC entered via lookup is not rejected and gets the same label.
//! - `lookup_t0_collision_dispatch`: a lookup fixture with bodies within the default `r_coll`, entered off the canonical
//!   gauge, reaches dispatch and is labelled `collision`, `t_end_step = 0`.
//! - `dmin_pair_latch*`: on a fly-by, `dmin_pair` is the pair of least separation over the run, neither the IC's nor
//!   the last state's closest; a run whose cadence latches nothing keeps the sentinel 3; a failed run writes 3.
//!
//! **Domain** (pitfalls §10): the detectors' decisions on the states given, which are identical on every backend given
//! identical positions; the head-on and fly-by marches are KDK at f64, short, and what they show is the detector's
//! reading of the march, not the march's accuracy.
//!
//! parity-tier: L (detector labels)

use kernel::decode::degenerate::ALL;
use kernel::decode::{decode, Degenerate, Ic};
use kernel::detect::collision::{classify, CollisionRadius, DminLatch, Separations, Verdict};
use kernel::detect::t0::{t0, T0};
use kernel::driver::advance::{Cadence, Lent};
use kernel::driver::cadence::{WordCadence, WrapperCadence};
use kernel::driver::nsub_table::{thresholds, NsubConfig};
use kernel::driver::substep::d2_quantised;
use kernel::driver::wrapper::{
    integrate, integrate_detecting, integrate_with, monitored, WrapperUniforms,
};
use kernel::encode::encode;
use kernel::generated::links::Defaults;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::{Geom, State};
use kernel::payload::{
    sd_detail, sd_dmin_pair, sd_state, tm_t_end_step, FreeGroupWord, SimStateBaseOf,
    SD_DMIN_PAIR_SENTINEL, STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE,
    STATE_RUNNING, STATE_SIM_FAILED,
};
use validation::drift::{integrate_fixture, Fixture};
use validation::negative_control;

/// Equal masses, `Σmᵢ = 1`.
const THIRD: f64 = 1.0 / 3.0;

/// The default `r_coll`, `10⁻³` (integrator_contract Part 3's table).
const R_COLL_DEFAULT: f64 = 1e-3;

/// An IC of equal masses at positions `r` and momenta `p`.
fn ic(r: [[f64; 2]; 3], p: [[f64; 2]; 3]) -> Ic<f64> {
    Ic {
        m: [THIRD; 3],
        r,
        p,
    }
}

/// The sim key's loop at `dt_macro = 10⁻³` for `h` macro-steps, the default substep law.
fn uniforms(h: u32) -> WrapperUniforms<f64> {
    let law = NsubConfig::DEFAULT;
    WrapperUniforms {
        dt_macro: 1e-3,
        horizon_steps: h,
        n_max: law.n_max,
        thresholds: thresholds(&law).expect("the default substep law generates"),
    }
}

/// The f64 distance of each pair of `r`, pair `k` the side opposite body `k` (0-based): the test's own reference.
fn distances(r: &[[f64; 2]; 3]) -> [f64; 3] {
    let d = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    [d(r[1], r[2]), d(r[2], r[0]), d(r[0], r[1])]
}

/// The third body of the pair `(a, b)`, whose index is the pair's id.
fn third(a: usize, b: usize) -> usize {
    3 - a - b
}

// ── t0_detectors ─────────────────────────────────────────────────────────────────────────────────────────────────

/// An IC with bodies 0 and 1 `5·10⁻⁴` apart, body 2 far: inside the default `r_coll`, pair 2.
fn inside() -> Ic<f64> {
    ic(
        [[-0.00025, -0.3], [0.00025, -0.3], [0.0, 0.6]],
        [[0.1, 0.0], [-0.1, 0.0], [0.0, 0.0]],
    )
}

/// An IC already escaping: body 2 far from the bound pair 0–1 and leaving fast.
fn escaping() -> Ic<f64> {
    ic(
        [[-0.1, -2.0], [0.1, -2.0], [0.0, 4.0]],
        [[0.0, -1.0], [0.0, -1.0], [0.0, 2.0]],
    )
}

/// The dispatch-time label `label` gives, under the default `r_coll`: inside `r_coll` is `collision` with pair 2 and
/// the march takes no step, `t_end_step` 0; already escaping is `running`, never `escape`; a non-finite value in any of
/// the fifteen slots, alone and beside a tag, is `decode_failed` 0; each `DEGENERATE` reason is `decode_failed` with its
/// code, inside `r_coll` too.
fn check_t0(label: fn(&Ic<f64>, Option<Degenerate>, &CollisionRadius) -> T0) {
    let radius = CollisionRadius::from_r_coll(R_COLL_DEFAULT);
    let at = label(&inside(), None, &radius);
    assert_eq!(
        (at.state, at.detail),
        (STATE_COLLISION, 2),
        "an IC inside r_coll is not collision with pair 2 at t = 0"
    );
    assert!(at.terminal(), "a t = 0 collision is not terminal");
    let run = integrate_detecting::<Kdk, f64>(&inside(), &uniforms(50), radius);
    assert_eq!(
        (sd_state(run.packed_a), sd_detail(run.packed_a)),
        (STATE_COLLISION, 2),
        "the march from an IC inside r_coll is not collision with pair 2"
    );
    assert_eq!(
        (tm_t_end_step(run.times), run.total_substeps),
        (0, 0),
        "the march from an IC inside r_coll stepped"
    );
    assert_eq!(
        (run.r, run.p),
        (inside().r, inside().p),
        "the march from an IC inside r_coll moved it"
    );

    let esc = label(&escaping(), None, &radius);
    assert_ne!(esc.state, STATE_ESCAPE, "an escaping IC is escape at t = 0");
    assert_eq!(
        esc,
        T0 {
            state: STATE_RUNNING,
            detail: 0
        },
        "an escaping IC does not proceed to the march"
    );
    assert!(!esc.terminal(), "a running label is terminal");
    let run = integrate_detecting::<Kdk, f64>(&escaping(), &uniforms(1), radius);
    assert_eq!(
        sd_state(run.packed_a),
        STATE_BOUNDED,
        "an escaping IC's first step is labelled other than bounded"
    );

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for i in 0..3 {
            let mut slots: Vec<(String, Ic<f64>)> = Vec::new();
            let mut m = escaping();
            m.m[i] = bad;
            slots.push((format!("m[{i}]"), m));
            for j in 0..2 {
                let mut r = escaping();
                r.r[i][j] = bad;
                slots.push((format!("r[{i}][{j}]"), r));
                let mut p = escaping();
                p.p[i][j] = bad;
                slots.push((format!("p[{i}][{j}]"), p));
            }
            for (slot, x) in slots {
                for tag in [None, Some(Degenerate::M01Tiny)] {
                    let got = label(&x, tag, &radius);
                    assert_eq!(
                        (got.state, got.detail),
                        (STATE_DECODE_FAILED, 0),
                        "{bad} in {slot}, tag {tag:?}: not decode_failed with a non-finite decode output"
                    );
                }
            }
        }
    }
    for reason in ALL {
        for x in [escaping(), inside()] {
            let got = label(&x, Some(reason), &radius);
            assert_eq!(
                (got.state, got.detail),
                (STATE_DECODE_FAILED, reason.detail()),
                "{}: not decode_failed with its code",
                reason.name()
            );
        }
    }
}

#[test]
fn t0_detectors() {
    check_t0(t0);
}

negative_control!(
    t0_detectors,
    "a t = 0 pass folding a collision at t = 0 into decode_failed",
    expected = "is not collision with pair 2 at t = 0",
    check_t0(|x, tag, radius| {
        let got = t0(x, tag, radius);
        if got.state == STATE_COLLISION {
            T0 {
                state: STATE_DECODE_FAILED,
                detail: 1,
            }
        } else {
            got
        }
    })
);

/// `T0::packed_a` writes `state` and `detail` and keeps every other bit.
#[test]
fn t0_detectors_packed_a() {
    let label = T0 {
        state: STATE_COLLISION,
        detail: 3,
    };
    let w = label.packed_a(0xffff_ffc0);
    assert_eq!(
        (sd_state(w), sd_detail(w), w & !0x1f),
        (STATE_COLLISION, 3, 0xffff_ffc0),
        "packed_a did not write state and detail alone"
    );
}

negative_control!(
    t0_detectors_packed_a,
    "a label written over the other bits",
    expected = "packed_a did not write state and detail alone",
    {
        let w = T0 {
            state: STATE_COLLISION,
            detail: 3,
        }
        .packed_a(0);
        assert_eq!(
            (sd_state(w), sd_detail(w), w & !0x1f),
            (STATE_COLLISION, 3, 0xffff_ffc0),
            "packed_a did not write state and detail alone"
        );
    }
);

// ── collision_detector ───────────────────────────────────────────────────────────────────────────────────────────

/// dd test 6's head-on pair: bodies `a` and `b` `0.1` apart on one line, closing at `0.6`, the third far off it.
fn head_on(a: usize, b: usize) -> Ic<f64> {
    let c = third(a, b);
    let mut r = [[0.0; 2]; 3];
    let mut p = [[0.0; 2]; 3];
    r[a] = [-0.05, -0.3];
    r[b] = [0.05, -0.3];
    r[c] = [0.0, 0.6];
    p[a] = [0.1, 0.0];
    p[b] = [-0.1, 0.0];
    ic(r, p)
}

/// The head-on pair `(a, b)` marched under the default `r_coll` collides mid-run with `expected` as its `detail`.
fn check_head_on(a: usize, b: usize, expected: u32) {
    let h = 2000;
    let out = integrate_detecting::<Kdk, f64>(
        &head_on(a, b),
        &uniforms(h),
        CollisionRadius::from_r_coll(R_COLL_DEFAULT),
    );
    assert_eq!(
        sd_state(out.packed_a),
        STATE_COLLISION,
        "head-on ({a}, {b}) is not a collision"
    );
    assert_eq!(
        sd_detail(out.packed_a),
        expected,
        "head-on ({a}, {b}): collision detail is not pair {expected}"
    );
    let t = tm_t_end_step(out.times);
    assert!(
        t > 0 && t < h,
        "head-on ({a}, {b}) stopped at step {t}, not mid-run"
    );
    let d = distances(&out.r);
    assert!(
        d[expected as usize] < R_COLL_DEFAULT,
        "head-on ({a}, {b}): the pair stopped at {} is not inside r_coll",
        d[expected as usize]
    );
}

#[test]
fn collision_detector_head_on() {
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        check_head_on(a, b, third(a, b) as u32);
    }
}

negative_control!(
    collision_detector_head_on,
    "a pair named by its first body instead of the side opposite the third",
    expected = "collision detail is not pair",
    check_head_on(0, 1, 0)
);

/// The positions of three bodies on a line `s` apart, body 1 in the middle: pairs 0 and 2 at `s`, pair 1 at `2s`.
fn collinear(s: f64) -> [[f64; 2]; 3] {
    [[0.0, 0.0], [s, 0.0], [2.0 * s, 0.0]]
}

/// `verdict` on the counting cases under `r_coll = 0.01`: none inside, each single pair, two pairs (a near-triple)
/// and all three, by the positions' separations and through the wrapper's cadence after one step.
fn check_count(verdict: fn(&Separations, &CollisionRadius) -> Verdict) {
    let r_coll = 0.01;
    let radius = CollisionRadius::from_r_coll(r_coll);
    let far = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    assert!(
        !verdict(&Separations::of(&far), &radius).fired,
        "no pair inside r_coll fired"
    );
    for k in 0..3 {
        // Bodies k + 1 and k + 2 (mod 3) close, body k far: pair k.
        let mut r = [[0.0; 2]; 3];
        r[(k + 1) % 3] = [0.5, 0.5];
        r[(k + 2) % 3] = [0.5 + 0.5 * r_coll, 0.5];
        r[k] = [-0.5, -0.5];
        let v = verdict(&Separations::of(&r), &radius);
        assert_eq!(
            (v.fired, v.detail),
            (true, k as u32),
            "one pair, pair {k}, inside r_coll"
        );
    }
    let two = collinear(0.6 * r_coll);
    let v = verdict(&Separations::of(&two), &radius);
    assert_eq!(
        (v.fired, v.detail),
        (true, 3),
        "two pairs inside r_coll: never a binary label"
    );
    let all = [
        [0.0, 0.0],
        [0.5 * r_coll, 0.0],
        [0.25 * r_coll, 0.4 * r_coll],
    ];
    let v = verdict(&Separations::of(&all), &radius);
    assert_eq!(
        (v.fired, v.detail),
        (true, 3),
        "three pairs inside r_coll: never a binary label"
    );
}

#[test]
fn collision_detector_count() {
    check_count(classify);
}

negative_control!(
    collision_detector_count,
    "a test of 'any pair below r_coll' first, which steals the triple into the binary arm",
    expected = "never a binary label",
    check_count(|s, radius| {
        let k = s.d2.iter().position(|&d| d < radius.squared());
        Verdict {
            fired: k.is_some(),
            detail: k.unwrap_or(0) as u32,
        }
    })
);

/// Two pairs entering `r_coll` in one step, through the wrapper's cadence: the step's label is `detail = 3`, written as
/// `collision` over `running`, and the cadence is done.
#[test]
fn collision_detector_two_pairs_in_one_step() {
    let r_coll = 0.01;
    let start = ic(collinear(0.1), [[0.0; 2]; 3]);
    let mut cadence = WrapperCadence::with_radius(
        &start.m,
        &start.r,
        &start.p,
        CollisionRadius::from_r_coll(r_coll),
    );
    assert!(!cadence.done(), "the cadence is done before the step");
    let mut s = State {
        m: start.m,
        r: collinear(0.6 * r_coll),
        p: start.p,
    };
    let mut g = Geom::new(&s.m, &s.r);
    cadence.after_step(&mut s, &mut g);
    assert!(
        cadence.done(),
        "two pairs inside r_coll did not end the run"
    );
    let out = cadence.finish(SimStateBaseOf::<f64>::default());
    assert_eq!(
        (sd_state(out.packed_a), sd_detail(out.packed_a)),
        (STATE_COLLISION, 3),
        "two pairs inside r_coll in one step: never a binary label"
    );
}

negative_control!(
    collision_detector_two_pairs_in_one_step,
    "the same step read at r_coll = 0, where nothing collides",
    expected = "did not end the run",
    {
        let start = ic(collinear(0.1), [[0.0; 2]; 3]);
        let mut cadence = WrapperCadence::new(&start.m, &start.r, &start.p);
        let mut s = State {
            m: start.m,
            r: collinear(0.006),
            p: start.p,
        };
        let mut g = Geom::new(&s.m, &s.r);
        cadence.after_step(&mut s, &mut g);
        assert!(
            cadence.done(),
            "two pairs inside r_coll did not end the run"
        );
    }
);

/// A fired verdict stays: a state outside `r_coll` after the collision leaves it, its detail kept.
#[test]
fn collision_detector_stays_fired() {
    let r_coll = 0.01;
    let start = ic(collinear(0.6 * r_coll), [[0.0; 2]; 3]);
    let mut cadence = WrapperCadence::with_radius(
        &start.m,
        &start.r,
        &start.p,
        CollisionRadius::from_r_coll(r_coll),
    );
    assert_eq!(
        cadence.detector().collision(),
        Verdict {
            fired: true,
            detail: 3
        },
        "the IC's triple did not fire at t = 0"
    );
    let mut s = State {
        m: start.m,
        r: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        p: start.p,
    };
    let mut g = Geom::new(&s.m, &s.r);
    cadence.after_step(&mut s, &mut g);
    assert_eq!(
        cadence.detector().collision(),
        Verdict {
            fired: true,
            detail: 3
        },
        "a later state outside r_coll cleared the collision"
    );
    assert!(cadence.done(), "the cadence is not done after a collision");
}

negative_control!(
    collision_detector_stays_fired,
    "a collision read off the later state alone",
    expected = "cleared the collision",
    {
        let radius = CollisionRadius::from_r_coll(0.01);
        let far = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        assert_eq!(
            classify(&Separations::of(&far), &radius),
            Verdict {
                fired: true,
                detail: 3
            },
            "a later state outside r_coll cleared the collision"
        );
    }
);

/// The comparison is strict, for each pair: a pair at `d² = r_coll²` exactly does not collide, and one whose `d²` is
/// the next f32 below does; `r_coll = 0` fires on nothing, coincident bodies included.
fn check_boundary(fires: fn(f32, &[[f64; 2]; 3]) -> bool) {
    for k in 0..3 {
        // Bodies k + 1 and k + 2 (mod 3) 0.5 apart, body k far: pair k's quantised d² is 0.25 exactly.
        let mut r = [[0.0; 2]; 3];
        r[(k + 1) % 3] = [0.0, 0.0];
        r[(k + 2) % 3] = [0.5, 0.0];
        r[k] = [10.0, 10.0];
        assert_eq!(
            Separations::of(&r).d2[k],
            0.25,
            "the fixture's d² is not 0.25"
        );
        assert!(!fires(0.25, &r), "d² = r_coll² collided, pair {k}");
        assert!(
            fires(0.25f32.next_up(), &r),
            "d² < r_coll² did not collide, pair {k}"
        );
    }
    let coincident = [[0.5, 0.5], [0.5, 0.5], [10.0, 10.0]];
    assert!(!fires(0.0, &coincident), "r_coll = 0 collided");
}

#[test]
fn collision_detector_boundary() {
    check_boundary(|r2, r| classify(&Separations::of(r), &CollisionRadius::from_squared(r2)).fired);
    assert_eq!(
        CollisionRadius::none(),
        CollisionRadius::from_squared(0.0),
        "none is not r_coll = 0"
    );
    let out = integrate::<Kdk, f64>(&inside(), &uniforms(1));
    assert_ne!(
        sd_state(out.packed_a),
        STATE_COLLISION,
        "the run at r_coll = 0 collided"
    );
}

negative_control!(
    collision_detector_boundary,
    "a non-strict comparison, d² ≤ r_coll²",
    expected = "d² = r_coll² collided",
    check_boundary(|r2, r| Separations::of(r).d2.iter().any(|&d| d <= r2))
);

/// The threshold of an `r_coll`: `r_coll²` in f64 rounded once to f32; for `r_coll > 0`, a square at f32's least
/// normal kept, and one below it, subnormal or rounded to 0, raised to that least normal, never written as a subnormal
/// or 0; `r_coll = 0`, 0.
fn check_threshold(of: fn(f64) -> f32) {
    assert_eq!(of(0.5), 0.25, "r_coll 0.5");
    assert_eq!(of(R_COLL_DEFAULT), 1e-6f64 as f32, "r_coll 10⁻³");
    assert_eq!(of(0.1), (0.1f64 * 0.1) as f32, "r_coll 0.1 squared in f64");
    assert_eq!(of(0.0), 0.0, "r_coll 0");
    let least_normal = 2f64.powi(-63);
    assert_eq!(of(least_normal), f32::MIN_POSITIVE, "r_coll² = 2⁻¹²⁶ kept");
    assert_eq!(
        of(least_normal.next_up()),
        ((least_normal.next_up() * least_normal.next_up()) as f32),
        "r_coll² just above 2⁻¹²⁶ not its own square"
    );
    assert_eq!(
        of(2f64.powi(-64)),
        f32::MIN_POSITIVE,
        "r_coll² = 2⁻¹²⁸, subnormal, not raised to 2⁻¹²⁶"
    );
    assert_eq!(
        of(f64::MIN_POSITIVE),
        f32::MIN_POSITIVE,
        "r_coll² rounded to 0 not raised to 2⁻¹²⁶"
    );
}

#[test]
fn collision_detector_threshold() {
    check_threshold(|r| CollisionRadius::from_r_coll(r).squared());
}

negative_control!(
    collision_detector_threshold,
    "a threshold that keeps a subnormal square",
    expected = "subnormal, not raised",
    check_threshold(|r| (r * r) as f32)
);

/// Bodies whose f32 positions coincide (`d² = 0`) collide under every positive `r_coll`, those whose square is
/// subnormal or rounds to 0 included (integrator_contract Part 5, "t=0 terminals are real outcomes"), and not under
/// `r_coll = 0`.
fn check_coincident(radius: fn(f64) -> CollisionRadius) {
    let coincident = [[0.5, 0.5], [0.5, 0.5], [10.0, 10.0]];
    let fires = |r_coll: f64| classify(&Separations::of(&coincident), &radius(r_coll)).fired;
    for r_coll in [
        2f64.powi(-63),
        2f64.powi(-63).next_down(),
        2f64.powi(-64),
        1e-30,
        f64::MIN_POSITIVE,
    ] {
        assert!(
            fires(r_coll),
            "coincident bodies did not collide at r_coll = {r_coll:e}"
        );
    }
    assert!(!fires(0.0), "coincident bodies collided at r_coll = 0");
}

#[test]
fn collision_detector_threshold_coincident() {
    check_coincident(CollisionRadius::from_r_coll);
}

negative_control!(
    collision_detector_threshold_coincident,
    "a threshold that writes a square below f32's least normal as 0",
    expected = "coincident bodies did not collide",
    check_coincident(|r| {
        let r2 = (r * r) as f32;
        CollisionRadius::from_squared(if r2 < f32::MIN_POSITIVE { 0.0 } else { r2 })
    })
);

/// A cadence that keeps nothing: no projection, no detector, never done; its bucket `d²` is the trait's default.
struct Bare;

impl Cadence<f64> for Bare {
    fn after_step(&mut self, _state: &mut State<f64>, _geom: &mut Geom<f64>) {}
    fn done(&self) -> bool {
        false
    }
}

// ── collision_shared_separation ──────────────────────────────────────────────────────────────────────────────────

/// The wrapper's cadence hands the bucket the `d²` its detector formed for the last state, the IC's before the first
/// step: the same bits as the substep law's own `d2_quantised` of that state, whatever positions it is asked about.
fn check_shared(bucket: fn(&WrapperCadence<f64>, &[[f64; 2]; 3]) -> f32) {
    let start = head_on(0, 1);
    let mut cadence = WrapperCadence::with_radius(
        &start.m,
        &start.r,
        &start.p,
        CollisionRadius::from_r_coll(R_COLL_DEFAULT),
    );
    let elsewhere = [[0.0, 0.0], [3.0, 0.0], [0.0, 3.0]];
    assert_eq!(
        bucket(&cadence, &elsewhere).to_bits(),
        d2_quantised(&start.r).to_bits(),
        "before the first step the bucket's d² is not the IC's"
    );
    let mut s = State {
        m: start.m,
        r: [[0.125, -0.25], [0.375, 0.5], [-0.75, 0.0625]],
        p: start.p,
    };
    let mut g = Geom::new(&s.m, &s.r);
    cadence.after_step(&mut s, &mut g);
    assert_eq!(
        bucket(&cadence, &elsewhere).to_bits(),
        d2_quantised(&s.r).to_bits(),
        "after a step the bucket's d² is not the projected state's"
    );
    assert_eq!(
        cadence.detector().last(),
        Separations::of(&s.r),
        "the detector's separations are not the projected state's"
    );
    let mut bare = Bare;
    bare.after_step(&mut s, &mut g);
    assert_eq!(
        bare.bucket_d2(&elsewhere).to_bits(),
        d2_quantised(&elsewhere).to_bits(),
        "a cadence that forms no d² does not hand the bucket the positions' own"
    );
    let want = bucket(&cadence, &elsewhere);
    let mut words = [FreeGroupWord::default()];
    let word = WordCadence::new(Lent(&mut cadence), &s.r, 0, Lent(&mut words[..]));
    assert_eq!(
        word.bucket_d2(&elsewhere).to_bits(),
        want.to_bits(),
        "the word's cadence does not hand on its inner cadence's d²"
    );
}

#[test]
fn collision_shared_separation() {
    check_shared(|c, r| c.bucket_d2(r));
    for r in [
        [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        [[0.3, -0.1], [0.3, -0.1], [0.0, 0.9]],
        [[1.0, 1.0], [-1.0, 2.0], [0.25, -3.0]],
    ] {
        assert_eq!(
            Separations::of(&r).min().to_bits(),
            d2_quantised(&r).to_bits(),
            "the detector's least d² of {r:?} is not the bucket's"
        );
    }
}

negative_control!(
    collision_shared_separation,
    "a bucket that forms its own d² of the positions it is given",
    expected = "before the first step the bucket's d² is not the IC's",
    check_shared(|_, r| d2_quantised(r))
);

// ── collision_t0_lookup ──────────────────────────────────────────────────────────────────────────────────────────

/// A state with bodies 1 and 2 `0.004` apart, about `0.0056` once rescaled to `I = 1`, body 0 far: pair 0 under
/// `r_coll = 0.01`.
fn close_pair_state() -> Ic<f64> {
    ic(
        [[-1.0, 0.1], [0.5, -0.048], [0.5, -0.052]],
        [[0.0, 0.2], [0.1, -0.1], [-0.1, -0.1]],
    )
}

/// The label of the IC decoded from a state's `z` and of the same IC entered via lookup, by `label`: both
/// `COLLISION_T0` with pair 0, the side opposite body 0, at `t_event = 0`; lookup does not reject it.
fn check_lookup(label: fn(&Ic<f64>, Option<Degenerate>, &CollisionRadius) -> T0) {
    let r_coll = 0.01;
    let radius = CollisionRadius::from_r_coll(r_coll);
    let z = encode::<Defaults, f64>(&close_pair_state()).z;
    let decoded = decode::<Defaults, f64>(&z);
    let d = distances(&decoded.ic.r);
    assert!(
        d[0] < r_coll && d[1] > r_coll && d[2] > r_coll,
        "the decoded IC's pairs are not pair 0 alone inside r_coll: {d:?}"
    );
    let a = label(&decoded.ic, decoded.degenerate, &radius);
    assert_eq!(
        (a.state, a.detail),
        (STATE_COLLISION, 0),
        "the decoded IC is not COLLISION_T0 with pair 0"
    );
    let run = integrate_detecting::<Kdk, f64>(&decoded.ic, &uniforms(10), radius);
    assert_eq!(
        (
            sd_state(run.packed_a),
            sd_detail(run.packed_a),
            tm_t_end_step(run.times)
        ),
        (STATE_COLLISION, 0, 0),
        "the decoded IC's run is not a collision of pair 0 at t_event = 0"
    );

    let entered = encode::<Defaults, f64>(&decoded.ic);
    assert!(
        !entered.report.lookup_clamped(),
        "lookup clamped bodies within r_coll"
    );
    let looked_up = decode::<Defaults, f64>(&entered.z);
    let b = label(&looked_up.ic, looked_up.degenerate, &radius);
    assert_eq!(b, a, "the IC entered via lookup is labelled otherwise");
}

#[test]
fn collision_t0_lookup() {
    check_lookup(t0);
}

negative_control!(
    collision_t0_lookup,
    "a t = 0 pass that names the pair by the lower of its bodies",
    expected = "is not COLLISION_T0 with pair 0",
    check_lookup(|x, tag, radius| {
        let got = t0(x, tag, radius);
        if got.state == STATE_COLLISION && got.detail == 0 {
            T0 {
                state: STATE_COLLISION,
                detail: 1,
            }
        } else {
            got
        }
    })
);

// ── lookup_t0_collision_dispatch ─────────────────────────────────────────────────────────────────────────────────

/// A lookup fixture: bodies 0 and 1 `6·10⁻⁴` apart, `8.5·10⁻⁴` at `I = 1`, inside the default `r_coll`, entered off
/// the canonical gauge (offset and boosted).
fn lookup_fixture() -> Ic<f64> {
    let (offset, boost) = ([3.0, -2.0], [0.5, 0.25]);
    let base = ic(
        [[-0.5, 0.0003], [-0.5, -0.0003], [1.0, 0.0]],
        [[0.05, 0.1], [-0.05, 0.1], [0.0, -0.2]],
    );
    Ic {
        m: base.m,
        r: base.r.map(|q| [q[0] + offset[0], q[1] + offset[1]]),
        p: base
            .p
            .map(|q| [q[0] + THIRD * boost[0], q[1] + THIRD * boost[1]]),
    }
}

/// The lookup fixture, encoded (not rejected), decoded and dispatched through `dispatch`: labelled `collision` with pair
/// 2 at `t_end_step = 0`, having taken no step.
fn check_dispatch(dispatch: fn(&Ic<f64>) -> SimStateBaseOf<f64>) {
    let entered = encode::<Defaults, f64>(&lookup_fixture());
    assert!(
        !entered.report.lookup_clamped(),
        "lookup rejected bodies within r_coll"
    );
    let decoded = decode::<Defaults, f64>(&entered.z);
    let radius = CollisionRadius::from_r_coll(R_COLL_DEFAULT);
    let label = t0(&decoded.ic, decoded.degenerate, &radius);
    assert_eq!(
        (label.state, label.detail),
        (STATE_COLLISION, 2),
        "the looked-up IC does not reach dispatch as a t = 0 collision"
    );
    let out = dispatch(&decoded.ic);
    assert_eq!(
        sd_state(out.packed_a),
        STATE_COLLISION,
        "the dispatched lookup is not labelled collision"
    );
    assert_eq!(
        (
            sd_detail(out.packed_a),
            tm_t_end_step(out.times),
            out.total_substeps
        ),
        (2, 0, 0),
        "the dispatched lookup is not pair 2 at t_end_step = 0"
    );
}

#[test]
fn lookup_t0_collision_dispatch() {
    check_dispatch(|x| {
        integrate_detecting::<Kdk, f64>(
            x,
            &uniforms(100),
            CollisionRadius::from_r_coll(R_COLL_DEFAULT),
        )
    });
}

negative_control!(
    lookup_t0_collision_dispatch,
    "a dispatch that marches without the t = 0 pass (r_coll = 0)",
    expected = "is not labelled collision",
    check_dispatch(|x| integrate::<Kdk, f64>(x, &uniforms(100)))
);

// ── dmin_pair_latch ──────────────────────────────────────────────────────────────────────────────────────────────

/// A fly-by: body 2 leaves body 1, `0.3` away, fast, and passes body 0 about `0.03` off. The closest pair at the start
/// is pair 0, bodies 1 and 2; at the pass pair 1, bodies 2 and 0; and at the end, body 2 far off, pair 2.
fn fly_by() -> Ic<f64> {
    ic(
        [[0.0, 0.0], [-1.5, 0.0], [-1.2, 0.03]],
        [[-0.5, 0.0], [-0.5, 0.0], [1.0, 0.0]],
    )
}

/// A run of the fly-by at `r_coll = 0` (nothing collides), with every state the march passed through.
struct Run {
    out: SimStateBaseOf<f64>,
    states: Vec<[[f64; 2]; 3]>,
}

/// The wrapper's cadence, recording each state it leaves.
struct Recording {
    inner: WrapperCadence<f64>,
    states: Vec<[[f64; 2]; 3]>,
}

impl Cadence<f64> for Recording {
    fn after_step(&mut self, state: &mut State<f64>, geom: &mut Geom<f64>) {
        self.inner.after_step(state, geom);
        self.states.push(state.r);
    }

    fn done(&self) -> bool {
        self.inner.done()
    }

    fn bucket_d2(&self, r: &[[f64; 2]; 3]) -> f32 {
        self.inner.bucket_d2(r)
    }
}

/// The fly-by, marched for `1.5` time units.
fn run_fly_by() -> Run {
    let x = fly_by();
    let mut rec = Recording {
        inner: WrapperCadence::new(&x.m, &x.r, &x.p),
        states: vec![x.r],
    };
    let out = integrate_with::<Kdk, f64, _>(&x, &uniforms(1500), &mut rec);
    Run {
        out: monitored(out, &rec.inner),
        states: rec.states,
    }
}

/// The pair `pair_of` reads off the run is the pair of least f64 separation over every state of it, the IC's
/// included, which is neither the IC's closest pair nor the last state's (so the fixture tells them apart).
fn check_latch(pair_of: fn(&Run) -> u32) {
    let run = run_fly_by();
    let closest = |r: &[[f64; 2]; 3]| {
        let d = distances(r);
        (0..3).fold(0, |k, j| if d[j] < d[k] { j } else { k })
    };
    let mut best = (f64::INFINITY, 0);
    for r in &run.states {
        let k = closest(r);
        let d = distances(r)[k];
        if d < best.0 {
            best = (d, k);
        }
    }
    let first = closest(&run.states[0]);
    let last = closest(run.states.last().expect("the run stepped"));
    assert!(
        best.1 != first && best.1 != last,
        "the fixture does not tell the minimum apart: pair {} at {}, first {first}, last {last}",
        best.1,
        best.0
    );
    assert_eq!(
        sd_state(run.out.packed_a),
        STATE_BOUNDED,
        "the fly-by did not run to its horizon"
    );
    assert_eq!(
        pair_of(&run),
        best.1 as u32,
        "dmin_pair is not the pair of minimum separation"
    );
}

#[test]
fn dmin_pair_latch() {
    check_latch(|run| sd_dmin_pair(run.out.packed_a));
}

negative_control!(
    dmin_pair_latch,
    "a dmin_pair read off the last state instead of latched",
    expected = "dmin_pair is not the pair of minimum separation",
    check_latch(|run| Separations::of(run.states.last().expect("stepped"))
        .closest()
        .1)
);

/// The sentinel: a run whose cadence latches nothing keeps `dmin_pair` 3, as the wrapper writes it, and a run whose
/// monitor failed writes 3 over the latched pair, unset as `d_min` is.
#[test]
fn dmin_pair_latch_sentinel() {
    let x = fly_by();
    let out = integrate_with::<Kdk, f64, _>(&x, &uniforms(10), &mut Bare);
    assert_eq!(
        sd_dmin_pair(out.packed_a),
        SD_DMIN_PAIR_SENTINEL,
        "dmin_pair's initial value is not 3"
    );
    let (failed, _) = integrate_fixture::<Kdk, f32>(&Fixture {
        name: "momenta whose squares overflow at f32",
        ic: Ic {
            m: [0.25, 0.25, 0.5],
            r: [[-0.5, -0.25], [0.5, -0.25], [0.0, 0.25]],
            p: [[3e19, 0.0], [-3e19, 0.0], [0.0, 0.0]],
        },
        horizon: 0.002,
    });
    assert_eq!(
        sd_state(failed.packed_a),
        STATE_SIM_FAILED,
        "the run did not fail"
    );
    assert_eq!(
        sd_dmin_pair(failed.packed_a),
        SD_DMIN_PAIR_SENTINEL,
        "a failed run's dmin_pair is not unset"
    );
    let finished = run_fly_by();
    assert_ne!(
        sd_dmin_pair(finished.out.packed_a),
        SD_DMIN_PAIR_SENTINEL,
        "a finished run's dmin_pair is unset"
    );
}

negative_control!(
    dmin_pair_latch_sentinel,
    "a failed run whose latched pair is kept",
    expected = "a failed run's dmin_pair is not unset",
    {
        let finished = run_fly_by();
        assert_eq!(
            sd_dmin_pair(finished.out.packed_a),
            SD_DMIN_PAIR_SENTINEL,
            "a failed run's dmin_pair is not unset"
        );
    }
);

/// The latch's rules at their edges: the least `d²` and its pair, ties to the lowest id; a later state replaces it only
/// when strictly closer, so the first to reach the minimum keeps it; a NaN state never replaces it, and a NaN latch (a
/// NaN IC's) is replaced by the next state.
#[test]
fn dmin_pair_latch_edges() {
    let sep = |d2: [f32; 3]| Separations { d2 };
    for (d2, want) in [
        ([1.0, 1.0, 1.0], 0),
        ([2.0, 1.0, 1.0], 1),
        ([1.0, 2.0, 1.0], 0),
        ([2.0, 2.0, 1.0], 2),
        ([3.0, 2.0, 1.0], 2),
        ([1.0, 2.0, 3.0], 0),
        ([2.0, 1.0, 3.0], 1),
    ] {
        assert_eq!(
            sep(d2).closest(),
            (d2[want as usize], want),
            "closest of {d2:?}"
        );
    }
    let mut latch = DminLatch::new(&sep([4.0, 2.0, 3.0]));
    assert_eq!((latch.d2(), latch.pair()), (2.0, 1), "the latch's start");
    latch.update(&sep([9.0, 9.0, 2.0]));
    assert_eq!(
        (latch.d2(), latch.pair()),
        (2.0, 1),
        "a tie replaced the latch"
    );
    latch.update(&sep([9.0, 9.0, f32::NAN]));
    latch.update(&sep([f32::NAN, 9.0, 9.0]));
    assert_eq!(
        (latch.d2(), latch.pair()),
        (2.0, 1),
        "a NaN state replaced the latch"
    );
    latch.update(&sep([1.5, 9.0, 9.0]));
    assert_eq!(
        (latch.d2(), latch.pair()),
        (1.5, 0),
        "a closer state did not replace it"
    );
    let mut nan = DminLatch::new(&sep([f32::NAN, 1.0, 1.0]));
    assert!(nan.d2().is_nan(), "a NaN IC's latch is not NaN");
    nan.update(&sep([5.0, 4.0, 3.0]));
    assert_eq!(
        (nan.d2(), nan.pair()),
        (3.0, 2),
        "a NaN latch was not replaced"
    );
}

negative_control!(
    dmin_pair_latch_edges,
    "a latch replaced at a tie",
    expected = "a tie replaced the latch",
    {
        let latch = DminLatch::new(&Separations {
            d2: [9.0, 9.0, 2.0],
        });
        assert_eq!(
            (latch.d2(), latch.pair()),
            (2.0, 1),
            "a tie replaced the latch"
        );
    }
);

/// The collision and t = 0 terminals, written from the spec, not from the implementation
/// (integrator_contract Part 5, Part 7; dd_integrator §3.6; payload §2; chart_reference §0.7). Pair `k` is the side
/// opposite body `k`; there is no escape outcome at t = 0; lookup has no coincident-bodies rejection.
///
/// - The t = 0 pass (`t0_inside_r_coll`, `t0_no_escape`, `t0_decode_failed_decoder_only`): a pure function of
///   the decoded IC and the sim key's `r_coll`. An IC inside `r_coll` is `collision` with its pair at `t_end_step = 0`,
///   at both precisions, and the march takes no step; an IC that is already escaping by the escape criterion's own
///   `E_rel` is never `escape` at t = 0; `decode_failed` is the decoder's failure only: every one of the fifteen values
///   non-finite (NaN, `+∞`, `−∞`) is `decode_failed` 0, each `DEGENERATE` reason is the code payload §2 maps it to, and
///   a valid IC inside `r_coll` is never folded into `decode_failed`.
/// - Counting before classifying (`collision_count_before_classify`, `collision_two_pairs_one_step`,
///   `collision_head_on_march`): the classification over all eight subsets of pairs inside `r_coll²` (none, one,
///   two, three), the strict `<` at `d² = r_coll²` exactly, two pairs inside on one observed step is `detail = 3` and
///   stays, and dd test 6, a head-on pair marched into collision for each of the three pairs, labelled with its pair id
///   (the side opposite the third body), and integrated through at `r_coll = 0`.
/// - The shared `d²` (`collision_shared_d2`): the `d²` the bucket reads after a step is the closest pair's quantised
///   `d²` of the state the detector observed, by an independent f32 formation here.
/// - `COLLISION_T0` through decode and lookup (`collision_t0_lookup_each_pair`): for each pair, a decoded IC with
///   only that pair inside `r_coll` is `COLLISION_T0` with the opposite-side id and `t_event = 0`; the same IC entered
///   via lookup is not rejected and has the same label.
/// - The `dmin_pair` latch (`dmin_pair_latch`, `dmin_pair_initial`): over a fly-by whose closest pair at the IC,
///   at the encounter and at the end are three different pairs, `dmin_pair` is the encounter's; a run whose cadence
///   latches nothing keeps the initial value 3.
///
/// A looked-up IC with bodies within `r_coll` reaching dispatch as `collision` is tested in
/// `crates/engine/tests/.rs`, through dispatch's own validated sim key.
///
/// **Thresholds.** None is picked here: `r_coll` is the sim key's (the default `10⁻³`, integrator_contract Part 3's table;
/// `0.5` only where its square must be exact in f32); every fixture places its pairs a factor of two or more from it.
///
/// **Domain** (pitfalls §10): the detectors' decisions on the states given; the marches are KDK at f64, short, and show
/// the detector's reading of a march, not the march's accuracy.
mod terminals {
    use kernel::decode::degenerate::ALL;
    use kernel::decode::{decode, Degenerate, Ic};
    use kernel::detect::collision::{classify, CollisionRadius, Detector, Separations, Verdict};
    use kernel::detect::t0::{t0, T0};
    use kernel::driver::advance::Cadence;
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::nsub_table::{thresholds, NsubConfig};
    use kernel::driver::wrapper::{
        integrate_detecting, integrate_with, monitored, WrapperUniforms,
    };
    use kernel::encode::encode;
    use kernel::generated::links::Defaults;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::{Geom, State};
    use kernel::payload::{
        sd_detail, sd_dmin_pair, sd_state, tm_t_end_step, SimStateBaseOf, STATE_BOUNDED,
        STATE_COLLISION, STATE_DECODE_FAILED, STATE_ESCAPE, STATE_RUNNING,
    };
    use validation::negative_control;

    /// Equal masses, `Σm = 1`.
    const M: f64 = 1.0 / 3.0;

    /// The default `r_coll` (integrator_contract Part 3's table).
    const R_COLL: f64 = 1e-3;

    /// The type of a t = 0 pass.
    type Label = fn(&Ic<f64>, Option<Degenerate>, &CollisionRadius) -> T0;

    /// The bodies of pair `k`, the side opposite body `k`: pair 0 = (1, 2), pair 1 = (2, 0), pair 2 = (0, 1).
    fn bodies(k: usize) -> (usize, usize) {
        match k {
            0 => (1, 2),
            1 => (2, 0),
            _ => (0, 1),
        }
    }

    /// The f64 distance of each pair `k` of `r`, by [`bodies`]' map.
    fn dist(r: &[[f64; 2]; 3]) -> [f64; 3] {
        let d = |k: usize| {
            let (a, b) = bodies(k);
            (r[a][0] - r[b][0]).hypot(r[a][1] - r[b][1])
        };
        [d(0), d(1), d(2)]
    }

    /// The sim key's loop at `dt_macro = 10⁻³` for `h` macro-steps, the default substep law.
    fn uniforms(h: u32) -> WrapperUniforms<f64> {
        let law = NsubConfig::DEFAULT;
        WrapperUniforms {
            dt_macro: 1e-3,
            horizon_steps: h,
            n_max: law.n_max,
            thresholds: thresholds(&law).expect("the default substep law generates"),
        }
    }

    /// An equal-mass IC with pair `k`'s bodies `sep` apart about `(0, −0.3)`, moving apart slowly, and the third body at
    /// `(0, 0.6)` at rest.
    fn pair_ic(k: usize, sep: f64) -> Ic<f64> {
        let (a, b) = bodies(k);
        let mut r = [[0.0, 0.6]; 3];
        let mut p = [[0.0; 2]; 3];
        r[a] = [-sep / 2.0, -0.3];
        r[b] = [sep / 2.0, -0.3];
        p[a] = [-0.01, 0.0];
        p[b] = [0.01, 0.0];
        Ic { m: [M; 3], r, p }
    }

    /// `x` cast to f32.
    fn to_f32(x: &Ic<f64>) -> Ic<f32> {
        let v = |q: [f64; 2]| [q[0] as f32, q[1] as f32];
        Ic {
            m: x.m.map(|m| m as f32),
            r: x.r.map(v),
            p: x.p.map(v),
        }
    }

    // ── The t = 0 pass ──────────────────────────────────────────────────────────────────────────────────────────────

    /// For each pair, an IC with only that pair `4·10⁻⁴` apart: the pass `label` gives `collision` with that pair's id,
    /// terminal, and the same at f32; the march from it takes no step and stores `collision`, that pair, `t_end_step = 0`,
    /// the IC unmoved.
    fn check_inside(label: Label) {
        let radius = CollisionRadius::from_r_coll(R_COLL);
        for k in 0..3 {
            let x = pair_ic(k, 4e-4);
            let d = dist(&x.r);
            assert!(
                (0..3).all(|j| (d[j] < R_COLL) == (j == k)),
                "fixture: pair {k} is not the only pair inside r_coll: {d:?}"
            );
            let got = label(&x, None, &radius);
            assert_eq!(
                (got.state, got.detail),
                (STATE_COLLISION, k as u32),
                "an IC with pair {k} inside r_coll is not collision with pair {k} at t = 0"
            );
            assert!(got.terminal(), "a t = 0 collision is not terminal");
            let f = t0(&to_f32(&x), None, &radius);
            assert_eq!(f, got, "the f32 t = 0 pass labels pair {k}'s IC otherwise");
            let run = integrate_detecting::<Kdk, f64>(&x, &uniforms(40), radius);
            assert_eq!(
            (
                sd_state(run.packed_a),
                sd_detail(run.packed_a),
                tm_t_end_step(run.times),
                run.total_substeps
            ),
            (STATE_COLLISION, k as u32, 0, 0),
            "the dispatch of pair {k}'s IC inside r_coll is not collision at t_end_step = 0 without a step"
        );
            assert_eq!(
                (run.r, run.p),
                (x.r, x.p),
                "the dispatch of an IC inside r_coll moved it"
            );
        }
    }

    #[test]
    fn t0_inside_r_coll() {
        check_inside(t0);
    }

    /// A t = 0 pass naming a pair by the lower of its two bodies, `(1, 2)` → 1, `(2, 0)` → 0, `(0, 1)` → 0, not by the
    /// opposite body (the pair-id map reversed).
    #[cfg(feature = "controls")]
    fn lower_body_pass(x: &Ic<f64>, tag: Option<Degenerate>, radius: &CollisionRadius) -> T0 {
        let got = t0(x, tag, radius);
        if got.state == STATE_COLLISION && got.detail < 3 {
            T0 {
                state: got.state,
                detail: [1, 0, 0][got.detail as usize],
            }
        } else {
            got
        }
    }

    negative_control!(
        t0_inside_r_coll,
        "a t = 0 pass that names a pair by its lower body",
        expected = "is not collision with pair",
        check_inside(lower_body_pass)
    );

    /// The escape criterion's relative two-body energy of body `b` about the other two's centre of mass, with the total
    /// mass: `E_rel = ½|Δv|² − (M_pair + m_b)/d`, `G = 1`.
    fn e_rel(x: &Ic<f64>, b: usize) -> f64 {
        let (i, j) = match b {
            0 => (1, 2),
            1 => (2, 0),
            _ => (0, 1),
        };
        let mp = x.m[i] + x.m[j];
        let com = |q: &[[f64; 2]; 3], w: [f64; 2]| {
            [
                (w[0] * q[i][0] + w[1] * q[j][0]) / mp,
                (w[0] * q[i][1] + w[1] * q[j][1]) / mp,
            ]
        };
        let v: [[f64; 2]; 3] = [0, 1, 2].map(|k| [x.p[k][0] / x.m[k], x.p[k][1] / x.m[k]]);
        let rc = com(&x.r, [x.m[i], x.m[j]]);
        let vc = com(&v, [x.m[i], x.m[j]]);
        let dv = [v[b][0] - vc[0], v[b][1] - vc[1]];
        let d = (x.r[b][0] - rc[0]).hypot(x.r[b][1] - rc[1]);
        0.5 * (dv[0] * dv[0] + dv[1] * dv[1]) - (mp + x.m[b]) / d
    }

    /// An IC already escaping: bodies 0 and 1 a bound pair, body 2 three units off and leaving fast.
    fn escaping() -> Ic<f64> {
        Ic {
            m: [M; 3],
            r: [[-0.1, -1.0], [0.1, -1.0], [0.0, 2.0]],
            p: [[0.06, -0.5], [-0.06, -0.5], [0.0, 1.0]],
        }
    }

    /// The already-escaping IC (its `E_rel(2) > 0`, the outward radial velocity positive): `label` gives `running`, not
    /// `escape` (there is no escape outcome at t = 0), nor any other terminal.
    fn check_no_escape(label: Label) {
        let x = escaping();
        assert!(e_rel(&x, 2) > 0.0, "fixture: body 2 is not unbound");
        let radius = CollisionRadius::from_r_coll(R_COLL);
        let got = label(&x, None, &radius);
        assert_ne!(got.state, STATE_ESCAPE, "an escaping IC is escape at t = 0");
        assert_eq!(
            got,
            T0 {
                state: STATE_RUNNING,
                detail: got.detail
            },
            "an escaping IC is a t = 0 terminal"
        );
    }

    #[test]
    fn t0_no_escape() {
        check_no_escape(t0);
    }

    /// A t = 0 pass that classifies escape by `E_rel > 0` alone at the IC, which the spec forbids (no t = 0 escape).
    #[cfg(feature = "controls")]
    fn eager_escape_pass(x: &Ic<f64>, tag: Option<Degenerate>, radius: &CollisionRadius) -> T0 {
        let got = t0(x, tag, radius);
        match (0..3).find(|&b| e_rel(x, b) > 0.0) {
            Some(b) if !got.terminal() => T0 {
                state: STATE_ESCAPE,
                detail: b as u32,
            },
            _ => got,
        }
    }

    negative_control!(
        t0_no_escape,
        "a t = 0 pass that labels an unbound body escaped at once",
        expected = "is escape at t = 0",
        check_no_escape(eager_escape_pass)
    );

    /// The code payload §2 maps each `DEGENERATE` reason to, transcribed: `M01_TINY` → 2, `NO_QUALIFYING_SEED` → 1,
    /// `INVARIANT_INFEASIBLE`, `ENERGY_INFEASIBLE` and `ENERGY_UNSCALABLE` → 3.
    fn payload_code(d: Degenerate) -> u32 {
        match d {
            Degenerate::M01Tiny => 2,
            Degenerate::NoQualifyingSeed => 1,
            Degenerate::InvariantInfeasible
            | Degenerate::EnergyInfeasible
            | Degenerate::EnergyUnscalable => 3,
        }
    }

    /// `decode_failed` is the decoder's failure only. From the IC inside `r_coll` (pair 2): each of its fifteen values set
    /// in turn to NaN, `+∞` and `−∞` is `decode_failed` 0 (non-finite decode output), never the collision its finite
    /// positions would give; each `DEGENERATE` tag on it, and on a far IC, is `decode_failed` with payload §2's code; the
    /// valid IC itself is `collision`, never `decode_failed`; a valid far IC is `running`.
    fn check_decode_failed(label: Label) {
        let radius = CollisionRadius::from_r_coll(R_COLL);
        let inside = pair_ic(2, 4e-4);
        let far = pair_ic(2, 0.5);
        let valid = label(&inside, None, &radius);
        assert_ne!(
            valid.state, STATE_DECODE_FAILED,
            "a valid IC inside r_coll is folded into decode_failed"
        );
        assert_eq!(
            valid.state, STATE_COLLISION,
            "a valid IC inside r_coll is not collision"
        );
        assert_eq!(
            label(&far, None, &radius).state,
            STATE_RUNNING,
            "a valid IC outside r_coll does not proceed"
        );
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for slot in 0..15 {
                let mut x = inside;
                match slot {
                    0..=2 => x.m[slot] = bad,
                    3..=8 => x.r[(slot - 3) / 2][(slot - 3) % 2] = bad,
                    _ => x.p[(slot - 9) / 2][(slot - 9) % 2] = bad,
                }
                let got = label(&x, None, &radius);
                assert_eq!(
                    (got.state, got.detail),
                    (STATE_DECODE_FAILED, 0),
                    "slot {slot} = {bad} is not decode_failed 0 (non-finite decode output)"
                );
            }
        }
        for reason in ALL {
            for x in [&inside, &far] {
                let got = label(x, Some(reason), &radius);
                assert_eq!(
                    (got.state, got.detail),
                    (STATE_DECODE_FAILED, payload_code(reason)),
                    "{} is not decode_failed with payload §2's code",
                    reason.name()
                );
            }
        }
    }

    #[test]
    fn t0_decode_failed_decoder_only() {
        check_decode_failed(t0);
    }

    /// A t = 0 pass that does not test the decode output's values: only the tag and the collision test.
    #[cfg(feature = "controls")]
    fn unchecked_pass(x: &Ic<f64>, tag: Option<Degenerate>, radius: &CollisionRadius) -> T0 {
        let mut y = *x;
        for v in y.m.iter_mut() {
            if !v.is_finite() {
                *v = M;
            }
        }
        for q in y.r.iter_mut().chain(y.p.iter_mut()) {
            for v in q.iter_mut() {
                if !v.is_finite() {
                    *v = 0.0;
                }
            }
        }
        t0(&y, tag, radius)
    }

    negative_control!(
        t0_decode_failed_decoder_only,
        "a t = 0 pass blind to non-finite decode output",
        expected = "is not decode_failed 0",
        check_decode_failed(unchecked_pass)
    );

    // ── Count before classifying ─────────────────────────────────────────────────────────────────────────────────────

    /// Over every subset of the three pairs inside `r_coll²` (each `d²` a quarter of it inside, four times it outside):
    /// none is not fired; exactly one is `collision` with that pair; two or three is `detail = 3`, never a binary label. At
    /// `r_coll = 0.5`, whose square `0.25` is exact in f32, a pair at `d² = 0.25` exactly is outside (strict `<`), and one
    /// a step of f32 below it inside.
    fn check_count(verdict: fn(&Separations, &CollisionRadius) -> Verdict) {
        let radius = CollisionRadius::from_r_coll(R_COLL);
        let t = radius.squared();
        for mask in 0u32..8 {
            let d2 = [0, 1, 2].map(|k| {
                if mask >> k & 1 == 1 {
                    0.25 * t
                } else {
                    4.0 * t
                }
            });
            let v = verdict(&Separations { d2 }, &radius);
            let n = mask.count_ones();
            assert_eq!(
                v.fired,
                n > 0,
                "pairs {mask:03b} inside: fired is {}",
                v.fired
            );
            if n == 1 {
                assert_eq!(
                    v.detail,
                    mask.trailing_zeros(),
                    "one pair inside ({mask:03b}) is not its pair id"
                );
            } else if n > 1 {
                assert_eq!(
                    v.detail, 3,
                    "{n} pairs inside ({mask:03b}) is a binary label, not detail = 3"
                );
            }
        }
        let half = CollisionRadius::from_r_coll(0.5);
        assert_eq!(half.squared(), 0.25, "r_coll = 0.5's square is not 0.25");
        let at = Separations {
            d2: [0.25, 1.0, 1.0],
        };
        assert!(
            !verdict(&at, &half).fired,
            "a pair at d² = r_coll² exactly collides (the test is strict)"
        );
        let below = Separations {
            d2: [f32::from_bits(0.25f32.to_bits() - 1), 1.0, 1.0],
        };
        assert_eq!(
            verdict(&below, &half),
            Verdict {
                fired: true,
                detail: 0
            },
            "a pair just inside r_coll² does not collide"
        );
    }

    #[test]
    fn collision_count_before_classify() {
        check_count(classify);
    }

    /// The classifier Part 7 warns of: "any pair below `r_coll`" tested first, the lowest such pair taken.
    #[cfg(feature = "controls")]
    fn any_pair_first(s: &Separations, radius: &CollisionRadius) -> Verdict {
        let t = radius.squared();
        match (0..3).find(|&k| s.d2[k] < t) {
            Some(k) => Verdict {
                fired: true,
                detail: k as u32,
            },
            None => Verdict {
                fired: false,
                detail: 0,
            },
        }
    }

    negative_control!(
        collision_count_before_classify,
        "an any-pair-first classifier steals the triple into the binary arm",
        expected = "is a binary label, not detail = 3",
        check_count(any_pair_first)
    );

    /// Bodies on a line at `0`, `s`, `2s` (pairs 2 and 0 at `s`, pair 1 at `2s`).
    fn collinear(s: f64) -> [[f64; 2]; 3] {
        [[0.0, 0.1], [s, 0.1], [2.0 * s, 0.1]]
    }

    /// A detector started far apart observes one step at `then`: with pairs 0 and 2 inside `r_coll` (`s = 0.6·r_coll`,
    /// pair 1 at `1.2·r_coll` outside) it fires with `detail = 3`, and the label it writes is `collision` 3; a later far
    /// state leaves it fired, 3 (terminal).
    fn check_two_pairs(then: [[f64; 2]; 3]) {
        let radius = CollisionRadius::from_r_coll(R_COLL);
        let mut det = Detector::new(radius, &collinear(0.4));
        assert!(!det.fired(), "a detector far apart fired");
        det.observe(&then);
        assert_eq!(
            det.collision(),
            Verdict {
                fired: true,
                detail: 3
            },
            "two pairs inside r_coll on one step is not a triple collision"
        );
        let w = det.label(0);
        assert_eq!(
            (sd_state(w), sd_detail(w)),
            (STATE_COLLISION, 3),
            "the label written is not collision 3"
        );
        det.observe(&collinear(0.4));
        assert_eq!(
            det.collision(),
            Verdict {
                fired: true,
                detail: 3
            },
            "a fired collision did not stay"
        );
    }

    #[test]
    fn collision_two_pairs_one_step() {
        let s = 0.6 * R_COLL;
        let d = dist(&collinear(s));
        assert!(
            d[0] < R_COLL && d[2] < R_COLL && d[1] > R_COLL,
            "fixture: not pairs 0 and 2 alone inside: {d:?}"
        );
        check_two_pairs(collinear(s));
    }

    negative_control!(
    collision_two_pairs_one_step,
    "a known answer: one pair inside (s = 0.6·r_coll, the third body far) is not a triple collision",
    expected = "is not a triple collision",
    check_two_pairs([[0.0, 0.1], [0.6 * R_COLL, 0.1], [0.5, 0.1]])
);

    /// dd test 6's head-on pair: pair `k`'s bodies `0.2` apart on a line, closing at `0.6`, the third body `1` off at rest.
    fn head_on(k: usize) -> Ic<f64> {
        let (a, b) = bodies(k);
        let mut r = [[0.0, 1.0]; 3];
        let mut p = [[0.0; 2]; 3];
        r[a] = [-0.1, 0.0];
        r[b] = [0.1, 0.0];
        p[a] = [0.1, 0.0];
        p[b] = [-0.1, 0.0];
        Ic { m: [M; 3], r, p }
    }

    /// For each pair, the head-on march under `radius` (horizon `t = 2`): `collision` with the pair's id, after at
    /// least one step and before the horizon; and at `r_coll = 0` ("refuse to regularise") the same march is not a
    /// collision.
    fn check_head_on(radius: CollisionRadius) {
        for k in 0..3 {
            let out = integrate_detecting::<Kdk, f64>(&head_on(k), &uniforms(2000), radius);
            assert_eq!(
                (sd_state(out.packed_a), sd_detail(out.packed_a)),
                (STATE_COLLISION, k as u32),
                "the head-on pair {:?} is not collision with pair {k}",
                bodies(k)
            );
            let t = tm_t_end_step(out.times);
            assert!(
                t > 0 && t < 2000,
                "the head-on collision of pair {k} ended at step {t}"
            );
            let through = integrate_detecting::<Kdk, f64>(
                &head_on(k),
                &uniforms(400),
                CollisionRadius::none(),
            );
            assert_ne!(
                sd_state(through.packed_a),
                STATE_COLLISION,
                "at r_coll = 0 the head-on pair {k} collides"
            );
        }
    }

    #[test]
    fn collision_head_on_march() {
        check_head_on(CollisionRadius::from_r_coll(R_COLL));
    }

    negative_control!(
        collision_head_on_march,
        "a march with no threshold never collides",
        expected = "is not collision with pair",
        check_head_on(CollisionRadius::none())
    );

    // ── The shared d² ────────────────────────────────────────────────────────────────────────────────────────────────

    /// The closest pair's quantised `d²`, formed here: each position cast to f32, one subtraction and one square per axis,
    /// one addition, the least of the three.
    fn d2(r: &[[f64; 2]; 3]) -> f32 {
        let q = r.map(|v| [v[0] as f32, v[1] as f32]);
        let d2 = |a: [f32; 2], b: [f32; 2]| {
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            x * x + y * y
        };
        d2(q[1], q[2]).min(d2(q[2], q[0])).min(d2(q[0], q[1]))
    }

    /// A cadence recording the state each step leaves, the wrapper's own inside.
    struct Recording {
        inner: WrapperCadence<f64>,
        states: Vec<[[f64; 2]; 3]>,
    }

    impl Cadence<f64> for Recording {
        fn after_step(&mut self, state: &mut State<f64>, geom: &mut Geom<f64>) {
            self.inner.after_step(state, geom);
            self.states.push(state.r);
        }

        fn done(&self) -> bool {
            self.inner.done()
        }

        fn bucket_d2(&self, r: &[[f64; 2]; 3]) -> f32 {
            self.inner.bucket_d2(r)
        }
    }

    /// The run of `x` under `radius` for `h` macro-steps, every state the detector observed recorded (the IC first).
    fn record(x: &Ic<f64>, h: u32, radius: CollisionRadius) -> (SimStateBaseOf<f64>, Recording) {
        let mut rec = Recording {
            inner: WrapperCadence::with_radius(&x.m, &x.r, &x.p, radius),
            states: vec![x.r],
        };
        let out = integrate_with::<Kdk, f64, _>(x, &uniforms(h), &mut rec);
        (monitored(out, &rec.inner), rec)
    }

    /// After every step of a march, the `d²` the next bucket reads (`bucket` of the cadence, given positions that are not
    /// the state's, so it cannot form its own from them) is the closest pair's quantised `d²` of the state the step left,
    /// formed independently here; and at the IC, the IC's.
    fn check_shared(bucket: fn(&WrapperCadence<f64>, &[[f64; 2]; 3]) -> f32) {
        let x = head_on(1);
        let decoy = collinear(7.0);
        let mut cad = WrapperCadence::with_radius(&x.m, &x.r, &x.p, CollisionRadius::none());
        assert_eq!(
            bucket(&cad, &decoy).to_bits(),
            d2(&x.r).to_bits(),
            "the bucket's d² at the IC is not the IC's"
        );
        let (_, rec) = record(&x, 50, CollisionRadius::none());
        assert!(
            rec.states.len() > 50,
            "fixture: the march took too few steps"
        );
        for r in rec.states.iter().skip(1).take(50) {
            let mut state = State {
                m: x.m,
                r: *r,
                p: x.p,
            };
            let mut geom = Geom::new(&state.m, &state.r);
            cad.after_step(&mut state, &mut geom);
            assert_eq!(
                bucket(&cad, &decoy).to_bits(),
                d2(&state.r).to_bits(),
                "the bucket's d² after a step is not the observed state's"
            );
        }
    }

    #[test]
    fn collision_shared_d2() {
        check_shared(|c, r| c.bucket_d2(r));
    }

    negative_control!(
        collision_shared_d2,
        "a bucket forming its own d² of the positions handed it",
        expected = "is not the IC's",
        check_shared(|_, r| d2(r))
    );

    // ── COLLISION_T0 through decode and lookup ───────────────────────────────────────────────────────────────────────

    /// A state with pair `k`'s bodies `0.004` apart (a little under `0.006` at `I = 1`), the third body far.
    fn close_state(k: usize) -> Ic<f64> {
        let (a, b) = bodies(k);
        let c = 3 - a - b;
        let mut r = [[0.0; 2]; 3];
        let mut p = [[0.0; 2]; 3];
        r[a] = [0.5, -0.048];
        r[b] = [0.5, -0.052];
        r[c] = [-1.0, 0.1];
        p[a] = [0.1, -0.1];
        p[b] = [-0.1, -0.1];
        p[c] = [0.0, 0.2];
        Ic { m: [M; 3], r, p }
    }

    /// For each pair: the IC decoded from the state's `z`, under `r_coll = 0.01`, has that pair alone inside (by the f64
    /// distances here); the pass gives `COLLISION_T0` with the pair's id and the run stores it at `t_event = 0`; the
    /// same IC entered via lookup is not rejected (`lookup_clamped` false) and gets the same label.
    fn check_lookup(label: Label) {
        let r_coll = 0.01;
        let radius = CollisionRadius::from_r_coll(r_coll);
        for k in 0..3 {
            let z = encode::<Defaults, f64>(&close_state(k)).z;
            let dec = decode::<Defaults, f64>(&z);
            let d = dist(&dec.ic.r);
            let inside: Vec<usize> = (0..3).filter(|&j| d[j] < r_coll).collect();
            assert_eq!(
                inside.len(),
                1,
                "fixture: not one pair inside r_coll: {d:?}"
            );
            let pair = inside[0];
            let a = label(&dec.ic, dec.degenerate, &radius);
            assert_eq!(
                (a.state, a.detail),
                (STATE_COLLISION, pair as u32),
                "the decoded IC with pair {pair} inside is not COLLISION_T0({pair})"
            );
            let run = integrate_detecting::<Kdk, f64>(&dec.ic, &uniforms(10), radius);
            assert_eq!(
                (
                    sd_state(run.packed_a),
                    sd_detail(run.packed_a),
                    tm_t_end_step(run.times)
                ),
                (STATE_COLLISION, pair as u32, 0),
                "the decoded IC's run is not COLLISION_T0({pair}) at t_event = 0"
            );
            let entered = encode::<Defaults, f64>(&dec.ic);
            assert!(
                !entered.report.lookup_clamped(),
                "lookup rejected bodies within r_coll"
            );
            let looked = decode::<Defaults, f64>(&entered.z);
            let b = label(&looked.ic, looked.degenerate, &radius);
            assert_eq!(b, a, "the IC entered via lookup is labelled otherwise");
        }
    }

    #[test]
    fn collision_t0_lookup_each_pair() {
        check_lookup(t0);
    }

    negative_control!(
        collision_t0_lookup_each_pair,
        "a t = 0 pass that names a pair by its lower body",
        expected = "is not COLLISION_T0",
        check_lookup(lower_body_pass)
    );

    // ── The dmin_pair latch ──────────────────────────────────────────────────────────────────────────────────────────

    /// A fly-by: body 2 starts `0.2` from body 1 (pair 0 closest), runs past body 0 about `0.1` off (pair 1 at the
    /// encounter), and leaves; at the end bodies 0 and 1, `1` apart, are the closest (pair 2). Total momentum zero.
    fn fly_by() -> Ic<f64> {
        Ic {
            m: [M; 3],
            r: [[1.0, 0.1], [0.0, 0.0], [0.2, 0.0]],
            p: [[-0.75, 0.0], [-0.75, 0.0], [1.5, 0.0]],
        }
    }

    /// The id of the closest pair of `r` by f64 distance.
    fn closest(r: &[[f64; 2]; 3]) -> usize {
        let d = dist(r);
        (0..3).fold(0, |k, j| if d[j] < d[k] { j } else { k })
    }

    /// The fly-by marched to `t = 0.6` at `r_coll = 0`: the pair of least f64 separation over every state the detector
    /// observed, the IC's included, is a pair other than the IC's and the last state's closest, and below every other
    /// pair's least by a factor of two; the `dmin_pair` the run stores, read by `pair_of`, is that pair.
    fn check_latch(pair_of: fn(&SimStateBaseOf<f64>, &[[f64; 2]; 3]) -> u32) {
        let (out, rec) = record(&fly_by(), 600, CollisionRadius::none());
        assert_eq!(
            sd_state(out.packed_a),
            STATE_BOUNDED,
            "fixture: the fly-by did not reach its horizon"
        );
        let mut least = [f64::INFINITY; 3];
        for r in &rec.states {
            for (l, d) in least.iter_mut().zip(dist(r)) {
                *l = l.min(d);
            }
        }
        let best = (0..3).fold(0, |k, j| if least[j] < least[k] { j } else { k });
        let first = closest(&rec.states[0]);
        let last_r = *rec.states.last().expect("the run stepped");
        let last = closest(&last_r);
        assert!(
            best != first && best != last && first != last,
            "fixture: IC {first}, encounter {best}, end {last} are not three pairs ({least:?})"
        );
        assert!(
            (0..3).all(|j| j == best || least[best] * 2.0 < least[j]),
            "fixture: the least separation is not clear of the others: {least:?}"
        );
        assert_eq!(
            pair_of(&out, &last_r),
            best as u32,
            "dmin_pair is not the pair of minimum separation"
        );
    }

    #[test]
    fn dmin_pair_latch() {
        check_latch(|out, _| sd_dmin_pair(out.packed_a));
    }

    negative_control!(
        dmin_pair_latch,
        "a dmin_pair read off the last state, not latched",
        expected = "dmin_pair is not the pair of minimum separation",
        check_latch(|_, r| closest(r) as u32)
    );

    /// A cadence that keeps nothing: no latch is written.
    struct Bare;

    impl Cadence<f64> for Bare {
        fn after_step(&mut self, _state: &mut State<f64>, _geom: &mut Geom<f64>) {}

        fn done(&self) -> bool {
            false
        }
    }

    /// The `dmin_pair` the loop writes before any latch is 3, unset, for a run of `h` steps; and once the wrapper's latch is
    /// written over it, it is a pair id (0–2).
    fn check_initial(h: u32) {
        let out = integrate_with::<Kdk, f64, _>(&fly_by(), &uniforms(h), &mut Bare);
        assert_eq!(
            sd_dmin_pair(out.packed_a),
            3,
            "dmin_pair's initial value is not 3"
        );
        let (latched, _) = record(&fly_by(), 5, CollisionRadius::none());
        assert!(
            sd_dmin_pair(latched.packed_a) < 3,
            "a latched dmin_pair is unset"
        );
    }

    #[test]
    fn dmin_pair_initial() {
        check_initial(0);
        check_initial(10);
    }

    negative_control!(
        dmin_pair_initial,
        "a known answer: the wrapper's latched run is not unset",
        expected = "dmin_pair's initial value is not 3",
        {
            let (out, _) = record(&fly_by(), 5, CollisionRadius::none());
            assert_eq!(
                sd_dmin_pair(out.packed_a),
                3,
                "dmin_pair's initial value is not 3"
            );
        }
    );

    // ── The t = 0 pass and the count at the slider's small end (integrator_contract Part 7, "→0, all valid") ───────────

    /// For each pair and each tiny positive `r_coll` (its square subnormal in f32, or below f32's range), an IC with only
    /// that pair `r_coll / 4` apart, about `x = 0` and about `x = 0.5`, is within `r_coll`, so the t = 0 pass under the
    /// threshold `radius` gives `collision` with that pair, at both precisions, and the march takes no step: Part 7 calls
    /// every `r_coll > 0` valid, and an IC within it is `collision` at `t_end_step = 0`.
    fn check_tiny(radius: fn(f64) -> CollisionRadius) {
        for r_coll in [1e-20, 2f64.powi(-64), 1e-30, 1e-100] {
            let threshold = radius(r_coll);
            for k in 0..3 {
                for shift in [0.0, 0.5] {
                    let mut x = pair_ic(k, r_coll / 4.0);
                    let (a, b) = bodies(k);
                    x.r[a][0] += shift;
                    x.r[b][0] += shift;
                    let d = dist(&x.r);
                    assert!(
                        (0..3).all(|j| (d[j] < r_coll) == (j == k)),
                        "fixture: pair {k} is not the only pair inside r_coll {r_coll:e}: {d:?}"
                    );
                    let got = t0(&x, None, &threshold);
                    assert_eq!(
                    (got.state, got.detail),
                    (STATE_COLLISION, k as u32),
                    "pair {k} within r_coll = {r_coll:e} (shift {shift}) is not collision at t = 0"
                );
                    assert_eq!(
                        t0(&to_f32(&x), None, &threshold),
                        got,
                        "the f32 t = 0 pass labels pair {k} otherwise at r_coll = {r_coll:e}"
                    );
                    let run = integrate_detecting::<Kdk, f64>(&x, &uniforms(5), threshold);
                    assert_eq!(
                    (
                        sd_state(run.packed_a),
                        sd_detail(run.packed_a),
                        tm_t_end_step(run.times),
                        run.total_substeps
                    ),
                    (STATE_COLLISION, k as u32, 0, 0),
                    "the dispatch of pair {k} within r_coll = {r_coll:e} is not collision at t_end_step = 0"
                );
                }
            }
        }
    }

    #[test]
    fn t0_inside_tiny_r_coll() {
        check_tiny(CollisionRadius::from_r_coll);
    }

    negative_control!(
        t0_inside_tiny_r_coll,
        "a threshold that writes a positive r_coll's square below f32's least normal as 0",
        expected = "is not collision at t = 0",
        check_tiny(|r| {
            let r2 = (r * r) as f32;
            CollisionRadius::from_squared(if r2 < f32::MIN_POSITIVE { 0.0 } else { r2 })
        })
    );

    /// At a large `r_coll` whose square is finite in f32 (Part 7's "regularise aggressively" end), every pair of an
    /// ordinary IC is inside, so the t = 0 pass is `collision` with `detail = 3`, at both precisions; the
    /// threshold is finite.
    fn check_huge(radius: fn(f64) -> CollisionRadius) {
        for r_coll in [10.0, 1e10, 1e18, 1.8e19] {
            let threshold = radius(r_coll);
            assert!(
                threshold.squared().is_finite(),
                "the threshold of r_coll = {r_coll:e} is not finite"
            );
            let x = pair_ic(0, 0.5);
            let got = t0(&x, None, &threshold);
            assert_eq!(
                (got.state, got.detail),
                (STATE_COLLISION, 3),
                "every pair within r_coll = {r_coll:e} is not a triple collision at t = 0"
            );
            assert_eq!(
                t0(&to_f32(&x), None, &threshold),
                got,
                "the f32 t = 0 pass labels the IC otherwise at r_coll = {r_coll:e}"
            );
        }
    }

    #[test]
    fn t0_inside_huge_r_coll() {
        check_huge(CollisionRadius::from_r_coll);
    }

    negative_control!(
        t0_inside_huge_r_coll,
        "a threshold capped at 0.1, as if r_coll were clamped",
        expected = "is not a triple collision at t = 0",
        check_huge(|r| CollisionRadius::from_squared(((r * r) as f32).min(0.1)))
    );
}
