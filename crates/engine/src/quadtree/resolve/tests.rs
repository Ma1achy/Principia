//! The footprint resolve on hand-built copies. Each criterion is written before its run; each property's control is
//! the obvious-but-wrong rule, and fails.

use kernel::payload::{
    pack_budget_bits, pack_times, set_state, ReadParams, STATE_BOUNDED, STATE_COLLISION,
    STATE_DECODE_FAILED, STATE_ESCAPE, STATE_SIM_FAILED,
};
use ledger::constants::DELTA_SYNC;

use super::*;
use crate::quadtree::{
    qr_error_ratio, qr_level, qr_n_seam, qr_n_unresolved, qr_spread_event, qr_spread_shape,
    qr_spread_winner,
};

type Resolve = dyn Fn(&[CopyIn], u32, f64) -> Footprint;

const TAU: f64 = 1e-2;

/// A bounded copy at `n`, of event class `class`.
fn copy(n: [f32; 3], class: u32) -> CopyIn {
    CopyIn {
        n,
        class,
        state: STATE_BOUNDED,
        unusable_from: None,
        branch: None,
        energy: [-1.0, -1.0],
        saturated: false,
        suspect: false,
        steps: Default::default(),
    }
}

/// `n` turned by `angle` about the y axis from the north pole.
fn tilted(angle: f64) -> [f32; 3] {
    [angle.sin() as f32, 0.0, angle.cos() as f32]
}

// ---- The spreads against prin-rs's definitions. --------------------------------------------------------------------

fn check_spreads(shape: fn(&[[f32; 3]]) -> f64, event: fn(&[u32]) -> f64) {
    // Two at each pole: the centroid is the origin, every copy 1 from it, so the mean is 1 and ÷ 2 gives 0.5.
    let poles = [
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
    ];
    assert!(
        (shape(&poles) - 0.5).abs() < 1e-12,
        "spread_shape of two antipodal pairs"
    );
    // One dissenter of four: a quarter off the mode, ÷ (1 − 1/4) gives 1/3.
    assert!(
        (event(&[0, 0, 0, 1]) - 1.0 / 3.0).abs() < 1e-12,
        "spread_event of one dissenter in four"
    );
    // Four classes in four: maximally split, 1.
    assert!(
        (event(&[0, 1, 2, 3]) - 1.0).abs() < 1e-12,
        "spread_event of a maximally split footprint"
    );
}

#[test]
fn the_spreads_are_prin_rs_s() {
    check_spreads(spread_shape, spread_event);
}

validation::negative_control!(
    the_spreads_are_prin_rs_s,
    "spread_shape without the chord bound's ÷ 2",
    expected = "spread_shape of two antipodal pairs",
    check_spreads(|n| 2.0 * spread_shape(n), spread_event)
);

#[cfg(feature = "controls")]
mod spread_event_unnormalised {
    use super::*;
    validation::negative_control!(
        the_spreads_are_prin_rs_s,
        "spread_event without the modal-class normalisation",
        expected = "spread_event of one dissenter in four",
        check_spreads(spread_shape, |c| spread_event(c)
            * (1.0 - 1.0 / c.len() as f64))
    );
}

// ---- NaN through the max, and undetermined never through it. -------------------------------------------------------

fn check_nan_max(max: fn(f64, f64) -> f64) {
    assert!(
        max(f64::NAN, 1.0 / 3.0).is_nan(),
        "a NaN spread_shape reads NaN in ensemble_spread"
    );
    assert!(
        max(0.25, f64::NAN).is_nan(),
        "a NaN spread_event reads NaN in ensemble_spread"
    );
    assert_eq!(max(0.25, 0.5), 0.5);
}

#[test]
fn the_max_propagates_nan() {
    check_nan_max(nan_max);
}

validation::negative_control!(
    the_max_propagates_nan,
    "f64::max, which returns the other operand for a NaN",
    expected = "a NaN spread_shape reads NaN",
    check_nan_max(f64::max)
);

fn check_undetermined_on_shape(resolve: &Resolve) {
    // Three copies agree; the fourth's n̂ is NaN, its class the others'. The event spread is 0.25 off the mode, so a
    // max that drops the NaN reads a finite, confident 1/3.
    let mut copies = vec![copy([0.0, 0.0, 1.0], 0); 4];
    copies[3].n = [f32::NAN; 3];
    copies[3].class = 1;
    let f = resolve(&copies, 0, TAU);
    assert!(f.spread_shape.is_nan());
    assert!(f.undetermined, "a NaN spread_shape is undetermined");
    assert!(f.unresolved);
}

#[test]
fn undetermined_is_read_on_spread_shape_not_through_the_max() {
    check_undetermined_on_shape(&footprint);
}

validation::negative_control!(
    undetermined_is_read_on_spread_shape_not_through_the_max,
    "undetermined read as a non-finite ensemble_spread under f64::max",
    expected = "a NaN spread_shape is undetermined",
    check_undetermined_on_shape(&|c, l, t| {
        let mut f = footprint(c, l, t);
        f.undetermined = !f64::max(f.spread_shape, f.spread_event).is_finite();
        f
    })
);

// ---- Exhaustion is as of the landing. ------------------------------------------------------------------------------

fn check_as_of_landing(resolve: &Resolve) {
    let mut copies = vec![copy([0.0, 0.0, 1.0], 0); 4];
    copies[2].unusable_from = Some(6);
    assert!(
        !resolve(&copies, 5, TAU).exhausted,
        "a copy is usable before its first unusable landing"
    );
    assert!(
        resolve(&copies, 6, TAU).exhausted,
        "a copy is unusable at its first unusable landing"
    );
    assert!(
        resolve(&copies, 9, TAU).exhausted,
        "a copy is unusable past its first unusable landing"
    );
}

#[test]
fn a_copy_is_exhausted_only_from_its_first_unusable_landing() {
    check_as_of_landing(&footprint);
}

validation::negative_control!(
    a_copy_is_exhausted_only_from_its_first_unusable_landing,
    "exhaustion read from the run, any copy that ever ran out",
    expected = "a copy is usable before its first unusable landing",
    check_as_of_landing(&|c, l, t| {
        let mut f = footprint(c, l, t);
        f.exhausted = c.iter().any(|c| c.unusable_from.is_some());
        f
    })
);

fn check_exhausted_is_not_split(resolve: &Resolve) {
    // Copies spread over the sphere, one exhausted at landing 3: the footprint reads both its spread and its
    // exhaustion, so the decision, which reads `exhausted` before any split clause, can tell a finer step from finer
    // cells.
    let mut copies = vec![
        copy([0.0, 0.0, 1.0], 0),
        copy([1.0, 0.0, 0.0], 0),
        copy([0.0, 1.0, 0.0], 0),
        copy([0.0, 0.0, -1.0], 0),
    ];
    copies[1].unusable_from = Some(3);
    let f = resolve(&copies, 3, TAU);
    assert!(
        f.exhausted && f.undetermined && f.unresolved,
        "an exhausted footprint is undetermined and unresolved"
    );
    assert!(
        f.over_tau,
        "an exhausted footprint's spread is not read: {f:?}"
    );
}

#[test]
fn a_budget_exhausted_copy_is_undetermined_and_exhausted() {
    check_exhausted_is_not_split(&footprint);
}

validation::negative_control!(
    a_budget_exhausted_copy_is_undetermined_and_exhausted,
    "an exhausted copy left out of undetermined",
    expected = "an exhausted footprint is undetermined and unresolved",
    check_exhausted_is_not_split(&|c, l, t| {
        let mut f = footprint(c, l, t);
        f.undetermined = !f.exhausted && f.undetermined;
        f
    })
);

// ---- The event-class clause is its own. ---------------------------------------------------------------------------

fn check_disagree(resolve: &Resolve) {
    // E = 1, the two copies on different classes: spread_event = 1, which is not over a tau of 1.
    let copies = [copy([0.0, 0.0, 1.0], 0), copy([0.0, 0.0, 1.0], 1)];
    let f = resolve(&copies, 0, 1.0);
    assert!(!f.over_tau, "a spread of 1 is over a tau of 1");
    assert!(
        f.disagree && f.unresolved,
        "copies that disagree on event class are unresolved whatever tau is"
    );
    let same = [copy([0.0, 0.0, 1.0], 1), copy([0.0, 0.0, 1.0], 1)];
    assert!(!resolve(&same, 0, 1.0).disagree, "agreeing copies disagree");
}

#[test]
fn copies_that_disagree_on_event_class_are_unresolved_whatever_tau() {
    check_disagree(&footprint);
}

validation::negative_control!(
    copies_that_disagree_on_event_class_are_unresolved_whatever_tau,
    "disagreement read only through tau",
    expected = "copies that disagree on event class are unresolved whatever tau is",
    check_disagree(&|c, l, t| {
        let mut f = footprint(c, l, t);
        f.disagree = false;
        f.unresolved = f.undetermined || f.over_tau;
        f
    })
);

/// A record whose budget ran out at tick 43 on a grid of 8 ticks a landing is unusable from landing 6, and the horizon
/// stands at the landing at or after it, read by `landing_of`.
fn check_real_exhausted(landing_of: fn(&ReadParams) -> u32) {
    let read = ReadParams {
        dt_macro: DELTA_SYNC.number() as f32 / 8.0,
        delta_sync: DELTA_SYNC.number() as f32,
        horizon_steps: 80,
        ..Default::default()
    };
    let mut record = Record::default();
    record.sim.times = pack_times(43, 0);
    record.sim.budget_bits = pack_budget_bits(true, 0, 0, false);
    assert_eq!(CopyIn::of(&record, &read).unusable_from, Some(6));
    assert_eq!(landing_of(&read), 10);
    let off_grid = ReadParams {
        horizon_steps: 81,
        ..read
    };
    assert_eq!(
        landing_of(&off_grid),
        11,
        "a horizon between landings stands at the next"
    );
    // A grid twice as coarse, 16 ticks a landing: the record is unusable from landing 3 and the horizon stands at 5,
    // both counted on the read's own grid.
    let coarse = ReadParams {
        delta_sync: 2.0 * read.delta_sync,
        ..read
    };
    assert_eq!(CopyIn::of(&record, &coarse).unusable_from, Some(3));
    assert_eq!(
        landing_of(&coarse),
        5,
        "the horizon is not on the read's landing grid"
    );
}

#[test]
fn a_real_exhausted_record_is_unusable_from_the_landing_after() {
    check_real_exhausted(horizon_landing);
}

validation::negative_control!(
    a_real_exhausted_record_is_unusable_from_the_landing_after,
    "a horizon rounded down to the landing before it",
    expected = "a horizon between landings stands at the next",
    check_real_exhausted(|read| landings(read.horizon_steps, read.delta_sync, read.dt_macro))
);

#[cfg(feature = "controls")]
mod horizon_on_the_default_grid {
    use super::*;
    validation::negative_control!(
        a_real_exhausted_record_is_unusable_from_the_landing_after,
        "the horizon counted on the default landing grid",
        expected = "the horizon is not on the read's landing grid",
        check_real_exhausted(|read| horizon_landing(&ReadParams {
            delta_sync: DELTA_SYNC.number() as f32,
            ..*read
        }))
    );
}

// ---- Resolved, unresolved, E = 0. ----------------------------------------------------------------------------------

fn check_tau(resolve: &Resolve) {
    let same = vec![copy([0.0, 0.0, 1.0], 0); 4];
    let f = resolve(&same, 0, TAU);
    assert!(
        f.ensemble_spread == 0.0 && !f.unresolved,
        "identical copies are resolved"
    );
    // One copy of four tilted by θ: the three others are a quarter of the chord from the centroid and it is three
    // quarters, so spread_shape = 3·chord/16, chord = 2 sin(θ/2): θ = 0.2 gives 0.0374, θ = 0.04 gives 0.0075.
    let mut moved = same.clone();
    moved[3].n = tilted(0.2);
    let f = resolve(&moved, 0, TAU);
    assert!(
        f.spread_shape > TAU,
        "θ = 0.2 is past tau: {}",
        f.spread_shape
    );
    assert!(
        f.over_tau && f.unresolved,
        "one copy moved past tau is unresolved"
    );
    assert_eq!(f.winner, Winner::Shape);
    let mut near = same;
    near[3].n = tilted(0.04);
    let f = resolve(&near, 0, TAU);
    assert!(
        f.spread_shape < TAU && !f.unresolved,
        "a copy moved short of tau is resolved"
    );
}

#[test]
fn identical_copies_are_resolved_and_one_moved_past_tau_is_not() {
    check_tau(&footprint);
}

validation::negative_control!(
    identical_copies_are_resolved_and_one_moved_past_tau_is_not,
    "the spread ignored",
    expected = "one copy moved past tau is unresolved",
    check_tau(&|c, l, t| {
        let mut f = footprint(c, l, t);
        f.over_tau = false;
        f.unresolved = f.undetermined || f.exhausted;
        f
    })
);

fn check_e0(event: fn(&[u32]) -> f64) {
    for n in [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], tilted(2.0)] {
        let one = [copy(n, 2)];
        let shape = spread_shape(&[n]);
        let ev = event(&[2]);
        let (e, _) = ensemble_spread(shape, ev);
        assert!(e == 0.0, "one copy has no spread: E = 0 never splits");
        let f = footprint(&one, 0, TAU);
        assert!(!f.unresolved);
    }
}

#[test]
fn at_e_0_nothing_splits() {
    check_e0(spread_event);
}

validation::negative_control!(
    at_e_0_nothing_splits,
    "spread_event without its guard for fewer than two copies",
    expected = "one copy has no spread",
    check_e0(|c| {
        let n = c.len() as f64;
        (1.0 - 1.0 / n) / (1.0 - 1.0 / n)
    })
);

// ---- The seam. -----------------------------------------------------------------------------------------------------

fn check_seam(resolve: &Resolve) {
    // Copies on two branches, far apart on the sphere and in two classes: past tau by both spreads.
    let mut copies = vec![copy([0.0, 0.0, 1.0], 0); 4];
    copies[2] = copy([0.0, 0.0, -1.0], 1);
    copies[3] = copy([0.0, 0.0, -1.0], 1);
    for (k, c) in copies.iter_mut().enumerate() {
        c.branch = Some(u32::from(k >= 2));
    }
    let f = resolve(&copies, 0, TAU);
    assert!(f.seam, "copies on two branches straddle a seam");
    assert!(
        !f.unresolved,
        "a seam-straddling footprint does not split on its spread"
    );
    assert!(f.ensemble_spread > TAU, "its spread keeps its value");
    // A copy the mask blanked is decode_failed, its n̂ NaN: still the seam's, never undetermined.
    let mut masked = copies.clone();
    masked[3] = CopyIn {
        n: [f32::NAN; 3],
        state: STATE_DECODE_FAILED,
        ..masked[3]
    };
    let f = resolve(&masked, 0, TAU);
    assert!(
        f.seam && !f.undetermined && !f.unresolved,
        "a masked copy on a seam is not undetermined"
    );
    // A non-finite copy on a seam still is.
    let mut failed = copies;
    failed[3] = CopyIn {
        n: [f32::NAN; 3],
        state: STATE_SIM_FAILED,
        ..failed[3]
    };
    let f = resolve(&failed, 0, TAU);
    assert!(
        f.seam && f.undetermined && f.unresolved,
        "a non-finite copy on a seam is undetermined"
    );
}

#[test]
fn a_seam_straddling_footprint_is_seam() {
    check_seam(&footprint);
}

validation::negative_control!(
    a_seam_straddling_footprint_is_seam,
    "the branch word ignored",
    expected = "copies on two branches straddle a seam",
    check_seam(&|c, l, t| {
        let c: Vec<CopyIn> = c.iter().map(|c| CopyIn { branch: None, ..*c }).collect();
        footprint(&c, l, t)
    })
);

#[cfg(feature = "controls")]
mod masked_read_as_non_finite {
    use super::*;
    validation::negative_control!(
        a_seam_straddling_footprint_is_seam,
        "a copy's shape read before its state, so the mask's NaN is non-finite",
        expected = "a masked copy on a seam is not undetermined",
        check_seam(&|c, l, t| {
            let mut f = footprint(c, l, t);
            f.undetermined = c.iter().any(|c| !c.n.iter().all(|x| x.is_finite()));
            f.unresolved = f.undetermined || f.exhausted;
            f
        })
    );
}

// ---- The event class. ----------------------------------------------------------------------------------------------

fn check_class(class: fn(u32, u32, [[f32; 2]; 3]) -> u32) {
    // Bodies 0 and 1 close, body 2 far: pair 2 (opposite body 2) is the tightest now.
    let r = [[0.0, 0.0], [0.1, 0.0], [5.0, 0.0]];
    assert_eq!(
        class(STATE_BOUNDED, 0, r),
        2,
        "a bounded copy's class is its tightest pair"
    );
    let r = [[5.0, 0.0], [0.0, 0.0], [0.1, 0.0]];
    assert_eq!(
        class(STATE_BOUNDED, 0, r),
        0,
        "a bounded copy's class is its tightest pair"
    );
    let escape = class(STATE_ESCAPE, 1, r);
    let collision = class(STATE_COLLISION, 1, r);
    assert!(
        escape >= 3 && collision >= 3 && escape != collision,
        "a stopped copy's class is its outcome"
    );
}

#[test]
fn the_event_class_is_the_tightest_pair_or_the_outcome() {
    check_class(event_class);
}

validation::negative_control!(
    the_event_class_is_the_tightest_pair_or_the_outcome,
    "the class ⊕ detail bin alone, every bounded copy one class",
    expected = "a bounded copy's class is its tightest pair",
    check_class(|s, d, _| qr_class_histogram_bin(s, d))
);

// ---- The quad: counts, saturation and the reduction's members. -----------------------------------------------------

fn unresolved_quad(n: usize) -> QuadResolve {
    let mut reads = Vec::new();
    for _ in 0..n * n {
        reads.extend([copy([0.0, 0.0, 1.0], 0), copy([0.0, 0.0, -1.0], 1)]);
    }
    of_reads(&reads, n, 2, 3, 0, TAU)
}

fn check_saturation(n_unresolved_of: fn(&QuadResolve) -> u32) {
    let q = unresolved_quad(256);
    assert_eq!(q.counts.unresolved, 65_536);
    assert_eq!(
        q.reduction.coherence, 0.0,
        "coherence is read from the true count"
    );
    assert_eq!(
        n_unresolved_of(&q),
        65_535,
        "n_unresolved saturates at its 16 bits, never wraps to 0"
    );
}

#[test]
fn n_unresolved_saturates_at_n_256() {
    check_saturation(|q| qr_n_unresolved(q.reduction.qr_w5));
}

validation::negative_control!(
    n_unresolved_saturates_at_n_256,
    "the count cast to 16 bits, wrapping",
    expected = "n_unresolved saturates",
    check_saturation(|q| u32::from(q.counts.unresolved as u16))
);

fn check_members(read_shape: fn(&QuadReduction) -> f32) {
    let mut reads = Vec::new();
    // Footprint 0 resolved, its copies of one energy, so no error_ratio; footprint 1 split one of two at the poles:
    // spread_shape 0.5, spread_event 1, error_ratio 2 from energies 0.1 apart at t = 0 and 0.2 now.
    reads.extend([copy([0.0, 0.0, 1.0], 0), copy([0.0, 0.0, 1.0], 0)]);
    let mut a = copy([0.0, 0.0, 1.0], 0);
    let mut b = copy([0.0, 0.0, -1.0], 1);
    a.energy = [-1.0, -1.0];
    b.energy = [-1.1, -1.2];
    reads.extend([a, b]);
    let q = of_reads(&reads, 1, 2, 7, 0, TAU);
    let r = &q.reduction;
    assert_eq!(q.counts.unresolved, 1);
    assert!(
        (read_shape(r) - 0.5).abs() < 1e-3,
        "spread_shape reads back from its packed place"
    );
    assert!((qr_spread_event(r.qr_w2) - 1.0).abs() < 1e-3);
    assert_eq!(qr_spread_winner(r.qr_w0), Winner::Event as u32);
    assert!((qr_error_ratio(r.qr_w2) - 2.0).abs() < 1e-2);
    assert_eq!(qr_level(r.qr_w0), 7);
    assert_eq!(qr_n_unresolved(r.qr_w5), 1);
    assert_eq!(qr_n_seam(r.qr_w9), 0);
    assert_eq!(r.coherence, 0.5);
    let total: u32 = r.class_histogram.iter().sum();
    assert_eq!(total, 4, "every copy is in the histogram");
}

#[test]
fn the_reduction_reads_back_its_members() {
    check_members(|r| qr_spread_shape(r.qr_w1));
}

validation::negative_control!(
    the_reduction_reads_back_its_members,
    "spread_shape read from spread_event's place",
    expected = "spread_shape reads back",
    check_members(|r| qr_spread_shape(r.qr_w2))
);

/// A bounded record of three unit masses in a scalene triangle.
fn bounded() -> Record {
    let mut r = Record::default();
    r.sim.packed_a = set_state(0, STATE_BOUNDED);
    r.sim.r = [[-1.0, 0.0], [1.0, 0.0], [0.3, 1.5]];
    r.sim.E_0 = -1.0;
    r.ic.m0 = 1.0;
    r.ic.m1 = 1.0;
    r.ic.m2 = 1.0;
    r
}

/// Two copies of a 2 × 2 field of one bounded record, one copy's last footprint failed: only that one is undetermined,
/// resolved by `resolve`.
fn check_bodies(resolve: fn(&[&Stored], i32, f64) -> Result<QuadResolve, ResolveError>) {
    let read = ReadParams {
        dt_macro: DELTA_SYNC.number() as f32 / 8.0,
        delta_sync: DELTA_SYNC.number() as f32,
        horizon_steps: 80,
        ..Default::default()
    };
    let stored = |records: Vec<Record>| Stored {
        field: crate::field::Field {
            size: [2, 2],
            outcomes: vec![Default::default(); records.len()],
        },
        records,
        read,
        steps: None,
        echo: None,
    };
    let a = stored(vec![bounded(); 4]);
    let mut b = stored(vec![bounded(); 4]);
    b.records[3].sim.packed_a = set_state(0, STATE_SIM_FAILED);
    let q = resolve(&[&a, &b], 0, TAU).expect("two copies of one size");
    assert!(
        q.at(1, 1).is_some_and(|f| f.undetermined && f.unresolved),
        "the failed copy's footprint is not undetermined"
    );
    assert_eq!(q.copies, 2);
    assert!(q
        .at(0, 0)
        .is_some_and(|f| !f.unresolved && f.spread_shape == 0.0));
    assert_eq!(q.counts.unresolved, 1);
    assert_eq!(
        resolve(&[&a, &stored(vec![bounded(); 3])], 0, TAU),
        Err(ResolveError::Mismatch)
    );
}

#[test]
fn a_quad_of_bodies_resolves_its_copies_footprint_by_footprint() {
    check_bodies(quad);
}

validation::negative_control!(
    a_quad_of_bodies_resolves_its_copies_footprint_by_footprint,
    "a resolve of copy 0 alone",
    expected = "the failed copy's footprint is not undetermined",
    check_bodies(|copies, level, tau| quad(&copies[..1], level, tau))
);

// ---- The energy meter. ---------------------------------------------------------------------------------------------

/// A non-finite `E_0` reads as an infinite ratio, kept by the quad's max; copies of one energy have no meter.
fn check_broken_meter(ratio: fn(&[[f32; 2]]) -> f64) {
    let broken = [[f32::NAN, f32::NAN], [-1.0, -1.0], [-1.1, -1.2]];
    assert_eq!(
        ratio(&broken),
        f64::INFINITY,
        "a non-finite energy reads as no meter"
    );
    assert!(
        ratio(&[[-1.0, -1.0], [-1.0, -2.0]]).is_nan(),
        "copies of one energy read a meter"
    );
    assert!((ratio(&[[-1.0, -1.0], [-1.1, -1.3]]) - 3.0).abs() < 1e-5);
}

#[test]
fn a_non_finite_energy_reads_as_an_infinite_error_ratio() {
    check_broken_meter(error_ratio);
}

validation::negative_control!(
    a_non_finite_energy_reads_as_an_infinite_error_ratio,
    "a ratio of the deviations as they fall",
    expected = "a non-finite energy reads as no meter",
    check_broken_meter(|e| {
        let e0: Vec<f64> = e.iter().map(|x| f64::from(x[0])).collect();
        let et: Vec<f64> = e.iter().map(|x| f64::from(x[1])).collect();
        let s0 = max_dev(&e0);
        if s0 == 0.0 {
            f64::NAN
        } else {
            max_dev(&et) / s0
        }
    })
);

/// Pass criterion, written before the run: of four records, two bitwise equal bounded ones are repeats, a third that
/// differs in one position is not, and two equal `decode_failed` ones (a chart's mask) are not.
fn check_repeats(repeats: fn(&[Record]) -> Vec<bool>) {
    let mut moved = bounded();
    moved.sim.r[2][0] = 0.31;
    let mut masked = Record::default();
    masked.sim.packed_a = set_state(0, STATE_DECODE_FAILED);
    let r = repeats(&[bounded(), bounded(), moved, masked, masked]);
    assert_eq!(&r[..3], &[true, true, false]);
    assert_eq!(
        &r[3..],
        &[false, false],
        "a mask's failures read as repeats"
    );
}

#[test]
fn a_repeat_is_a_bitwise_equal_record_never_a_failed_one() {
    check_repeats(repeats);
}

validation::negative_control!(
    a_repeat_is_a_bitwise_equal_record_never_a_failed_one,
    "failed records compared like any other",
    expected = "a mask's failures read as repeats",
    check_repeats(|records| {
        records
            .iter()
            .map(|a| records.iter().filter(|b| *b == a).count() > 1)
            .collect()
    })
);

/// Pass criterion, written before the run: `quad` marks the repeats of copy 0's records, and the counts carry them.
fn check_quad_repeats(distinct: bool) {
    let read = ReadParams {
        dt_macro: DELTA_SYNC.number() as f32 / 8.0,
        delta_sync: DELTA_SYNC.number() as f32,
        horizon_steps: 80,
        ..Default::default()
    };
    let mut records = vec![bounded(); 4];
    if distinct {
        for (k, r) in records.iter_mut().enumerate() {
            r.sim.r[2][0] += k as f32;
        }
    }
    let s = Stored {
        field: crate::field::Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        },
        records,
        read,
        steps: None,
        echo: None,
    };
    let q = quad(&[&s, &s], 0, TAU).expect("one size");
    assert_eq!(q.counts.repeat, 4, "the repeated decode was not counted");
}

#[test]
fn a_quad_counts_its_repeated_footprints() {
    check_quad_repeats(false);
}

validation::negative_control!(
    a_quad_counts_its_repeated_footprints,
    "distinct records",
    expected = "the repeated decode was not counted",
    check_quad_repeats(true)
);

// ---- The trust flag. -----------------------------------------------------------------------------------------------

/// Four copies at the pole whose energies are `e0` at `t = 0` and `et` at the landing.
fn metered(e0: [f32; 4], et: [f32; 4]) -> Vec<CopyIn> {
    (0..4)
        .map(|k| CopyIn {
            energy: [e0[k], et[k]],
            ..copy([0.0, 0.0, 1.0], 0)
        })
        .collect()
}

/// Pass criterion, written before the run: with `refine_error_ratio_trust` 10, a footprint whose energies spread 20
/// times their spread at `t = 0` is untrusted and one at 2 times is not; one with no meter (one energy at `t = 0`, a
/// NaN ratio) is not; one with a non-finite `E_0` (an infinite ratio) is. `far` is the 20-times footprint's spread now.
fn check_trust(far: f32) {
    let e0 = [-1.0, -1.1, -1.0, -1.0];
    let at = |s: f32| [-1.0, -1.0 - s, -1.0, -1.0];
    let untrusted = |c: &[CopyIn]| footprint(c, 0, TAU).untrusted;
    assert!(
        untrusted(&metered(e0, at(far))),
        "a footprint at error_ratio 20 read trusted"
    );
    assert!(!untrusted(&metered(e0, at(0.2))));
    assert!(
        !untrusted(&metered([-1.0; 4], at(0.2))),
        "no meter read untrusted"
    );
    assert!(untrusted(&metered([-1.0, f32::NAN, -1.0, -1.0], at(0.2))));
    let counts = Counts::of(&[
        footprint(&metered(e0, at(far)), 0, TAU),
        footprint(&metered(e0, at(0.2)), 0, TAU),
    ]);
    assert_eq!(counts.untrusted, 1);
}

#[test]
fn an_error_ratio_over_the_threshold_is_untrusted() {
    check_trust(2.0);
}

validation::negative_control!(
    an_error_ratio_over_the_threshold_is_untrusted,
    "the far footprint at error_ratio 5, under the threshold",
    expected = "a footprint at error_ratio 20 read trusted",
    check_trust(0.5)
);

/// Pass criterion, written before the run: an unresolved footprint with a masked copy has no finite spread and is
/// counted unread; one unresolved by its classes alone is not.
fn check_unread(masked: CopyIn) {
    let mut m = vec![copy([0.0, 0.0, 1.0], 0); 4];
    m[3] = masked;
    let mut split = vec![copy([0.0, 0.0, 1.0], 0); 4];
    split[3] = copy([0.0, 0.0, 1.0], 1);
    let counts = Counts::of(&[footprint(&m, 0, TAU), footprint(&split, 0, TAU)]);
    assert_eq!(counts.unresolved, 2);
    assert_eq!(
        counts.unread, 1,
        "a masked footprint was not counted unread"
    );
}

#[test]
fn a_footprint_with_no_finite_spread_is_counted_unread() {
    check_unread(CopyIn {
        n: [f32::NAN; 3],
        state: STATE_DECODE_FAILED,
        ..copy([0.0, 0.0, 1.0], 0)
    });
}

validation::negative_control!(
    a_footprint_with_no_finite_spread_is_counted_unread,
    "the masked copy given a finite shape",
    expected = "a masked footprint was not counted unread",
    check_unread(CopyIn {
        state: STATE_DECODE_FAILED,
        ..copy([0.0, 0.0, 1.0], 0)
    })
);
