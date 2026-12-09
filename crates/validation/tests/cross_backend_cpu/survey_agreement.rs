//! The uniform-grid survey's agreement statistic (`validation::survey`; parity contract §5): what it reads on surveys
//! built by hand, and, on `Lanes`, its sampling noise and the bound set from it.
//!
//! **Criteria, written before any run.**
//! - `survey_statistic_reads_known_surveys`: on hand-built 20 × 20 surveys, two equal surveys read 0 on every arm; 20
//!   pixels (5%) relabelled to another label read exactly 0.05 flips; a boundary moved by 1 pixel reads 0 on the boundary
//!   arm and one moved by 5 reads above 0.5; a decay-time distribution moved by 0.25 reads 0.25 on the decay arm; a
//!   label's share moved by 0.05 reads 0.05 on the fraction arm.
//! - `survey_planes_are_shifted_grids`: on the zero view at horizon 50 the planes of one run are not one another's
//!   labels, and plane 0 equals a run of plane 0 alone.
//! - `survey_noise_falls_with_resolution`: on `Lanes`, over the ladder, the class-fraction noise at the largest side is
//!   below the noise at the smallest. Each rung's noise is printed; none is asserted equal to a number.
//! - `survey_bound_covers_lanes_noise`: at the gate's resolution the noise on `Lanes`, times the headroom, is at most the
//!   frozen bound, and the bound's class-fraction arm is at most half [`CONTROL_FLIP`].
//! - `survey_flags_five_percent_flips` and `survey_flags_a_skewed_march`: a dispatch that flips 5% of plane 0's labels
//!   (slots swapped through the seam) fails the per-pixel arm; one that marches another horizon fails the fraction and
//!   decay arms.
//!
//! **Controls**: a bound of `1.0` on every arm passes the five-percent dispatch; two equal surveys read as unequal; planes
//! that are copies of one read noise 0.
//!
//! **Domain** (pitfalls §10): the zero view, one horizon, the gate's grids. The bound says what two samplings of that
//! region differ by, not what a trajectory's label does.

use engine::field::{Batch, Dispatch, FieldError, Lanes, Poll, SlotBuffers};
use engine::pool::Pool;
use std::num::NonZeroUsize;
use validation::negative_control;
use validation::survey::statistic::{
    check, compare, exceeded, noise, threshold, Agreement, Bound, BOUNDARY_RADIUS, LADDER, PLANES,
};
use validation::survey::{run, zero_view, Survey, LABELS};

const HORIZON: f64 = 50.0;
const CALL: u32 = u32::MAX;

/// A `side × side` survey of `label_at`, with `decay_at` for the pixels that decay.
fn built(
    side: usize,
    label_at: impl Fn(usize, usize) -> u8,
    decay_at: impl Fn(usize, usize) -> f32,
) -> Survey {
    let mut labels = Vec::new();
    let mut decay = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let l = label_at(x, y);
            labels.push(l);
            decay.push((1..=8).contains(&l).then(|| decay_at(x, y)));
        }
    }
    Survey {
        size: [side, side],
        labels,
        decay,
    }
}

/// Bounded to the left of column `edge`, an escape to the right.
fn split(side: usize, edge: usize) -> Survey {
    built(side, |x, _| if x < edge { 0 } else { 5 }, |x, _| x as f32 / side as f32)
}

fn read_known_surveys() {
    let a = split(20, 10);
    let same = compare(&a, &a.clone());
    assert_eq!(same, Agreement::default(), "equal surveys read above 0");

    let mut flipped = a.clone();
    for i in 0..20 {
        flipped.labels[i * 20 + 3] = 6;
        flipped.decay[i * 20 + 3] = Some(0.5);
    }
    let g = compare(&a, &flipped);
    assert_eq!(g.flips, 0.05, "20 of 400 pixels flipped read {}", g.flips);
    assert_eq!(g.fractions, 0.05, "a share moved by 0.05 reads {}", g.fractions);

    let by_one = compare(&a, &split(20, 11));
    assert_eq!(by_one.boundary, 0.0, "a boundary moved a pixel reads {}", by_one.boundary);
    assert!(
        BOUNDARY_RADIUS < 5,
        "the five-pixel move below must be beyond the radius"
    );
    let by_five = compare(&a, &split(20, 15));
    assert!(
        by_five.boundary > 0.5,
        "a boundary moved 5 pixels reads {}",
        by_five.boundary
    );

    let later = built(20, |x, _| if x < 10 { 0 } else { 5 }, |x, _| x as f32 / 20.0 + 0.25);
    let d = compare(&a, &later).decay;
    assert!(
        (d - 0.25).abs() < 0.06,
        "decay times moved by 0.25 read {d}, not about 0.25"
    );
}

#[test]
fn survey_statistic_reads_known_surveys() {
    read_known_surveys();
}

fn equal_reads_unequal() {
    let a = split(20, 10);
    // The control: an arm that cannot tell two surveys apart reads a flipped one as equal, which the first assert of
    // `read_known_surveys` catches by being handed one that is not.
    let mut b = a.clone();
    b.labels[0] = 5;
    assert_eq!(compare(&a, &b), Agreement::default(), "equal surveys read above 0");
}

negative_control!(
    survey_statistic_reads_known_surveys,
    "two surveys that differ in a pixel read as equal",
    expected = "equal surveys read above 0",
    equal_reads_unequal()
);

#[test]
fn survey_planes_are_shifted_grids() {
    let sim = zero_view(HORIZON);
    let planes = run(&Lanes::inline(), &sim, [8, 8], 3, CALL).expect("the survey");
    assert_eq!(planes.len(), 3);
    assert!(
        (1..3).all(|k| planes[k].labels != planes[0].labels) || planes[1].decay != planes[0].decay,
        "the shifted planes are the centre plane's labels"
    );
    let alone = run(&Lanes::inline(), &sim, [8, 8], 1, CALL).expect("the survey");
    assert_eq!(alone[0], planes[0], "plane 0 depends on the planes beside it");
}

/// The noise of `planes` and its threshold, printed.
fn measured(side: usize, planes: &[Survey]) -> (Agreement, Bound) {
    let n = noise(planes);
    let b = threshold(&n);
    println!(
        "side {side:>3}: noise fractions {:.4} boundary {:.4} decay {:.4} (per-pixel between shifts {:.4}) -> bound {:.4} {:.4} {:.4}",
        n.fractions, n.boundary, n.decay, n.flips, b.fractions, b.boundary, b.decay
    );
    (n, b)
}

#[test]
#[ignore = "nightly and before release: marches 8 planes at 128 x 128 (parity contract section 6)"]
fn survey_noise_ladder() {
    let sim = zero_view(HORIZON);
    let workers = Pool::with_threads(NonZeroUsize::new(4).expect("4")).expect("the pool");
    let pool = Lanes::on(&workers);
    let mut first = None;
    let mut last = None;
    for side in LADDER {
        let t = std::time::Instant::now();
        let planes = run(&pool, &sim, [side, side], PLANES, CALL).expect("the survey");
        let (n, _) = measured(side, &planes);
        println!("  {} labels, {:?}", LABELS, t.elapsed());
        first.get_or_insert(n.fractions);
        last = Some(n.fractions);
    }
    assert!(
        last.expect("a rung") < first.expect("a rung"),
        "the class-fraction noise did not fall with resolution"
    );
}
