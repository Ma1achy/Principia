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
//! - `survey_noise_falls_with_resolution` (nightly): on `Lanes`, over the ladder 16 to 128 pixels a side, the
//!   class-fraction noise at the largest side is below the noise at the smallest. Each rung is printed.
//! - `survey_bound_covers_lanes_noise` (nightly): at `GATE_SIZE` the noise on `Lanes`, times the headroom, is at most
//!   the frozen `BOUND`, and the bound's class-fraction arm is at most half `CONTROL_FLIP`.
//! - `survey_agrees_with_itself_through_the_seam`: two runs of one grid on `Lanes` pass the bound.
//! - `survey_flags_five_percent_flips`: a dispatch that swaps slots until 5% of plane 0's pixels changed label fails the
//!   per-pixel arm. `survey_flags_a_skewed_march`: one that marches another horizon fails the fraction and decay arms.
//!
//! **Controls**: a bound of 1.0 on every arm passes the flipping and the skewed dispatch; a zero bound fails equal
//! grids that differ in a pixel; planes that are copies of one are not shifted grids; a bound below the measured noise
//! does not cover it; noise that rises with resolution does not fall.
//!
//! **Measured** (release, 4 workers, the ladder run before the bound was frozen): fractions noise 0.0781, 0.0293,
//! 0.0176, 0.0062 at 16, 32, 64, 128 pixels a side; decay 0.1051, 0.0399, 0.0159, 0.0091; boundary 0 at every rung.
//!
//! **Domain** (pitfalls §10): the zero view, one horizon, the gate's grids. The bound says what two samplings of that
//! region differ by, not what a trajectory's label does.

use engine::field::{Batch, Dispatch, FieldError, Lanes, Poll, SlotBuffers};
use engine::pool::Pool;
use std::num::NonZeroUsize;
use validation::negative_control;
use validation::survey::statistic::{
    check, compare, exceeded, noise, threshold, Agreement, Bound, BOUND, BOUNDARY_RADIUS,
    CONTROL_FLIP, GATE_SIZE, LADDER, PLANES,
};
use validation::survey::{run, zero_view, Survey};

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
    built(
        side,
        |x, _| if x < edge { 0 } else { 5 },
        |x, _| x as f32 / side as f32,
    )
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
    assert_eq!(
        g.fractions, 0.05,
        "a share moved by 0.05 reads {}",
        g.fractions
    );

    let by_one = compare(&a, &split(20, 11));
    assert_eq!(
        by_one.boundary, 0.0,
        "a boundary moved a pixel reads {}",
        by_one.boundary
    );
    const { assert!(BOUNDARY_RADIUS < 5) };
    let by_five = compare(&a, &split(20, 15));
    assert!(
        by_five.boundary > 0.5,
        "a boundary moved 5 pixels reads {}",
        by_five.boundary
    );

    // Decay times spread evenly over [0, 1), then the same moved by 0.25.
    let spread = |at: f32| move |x: usize, y: usize| (((x - 10) * 20 + y) as f32 / 200.0) + at;
    let even = built(20, |x, _| if x < 10 { 0 } else { 5 }, spread(0.0));
    let later = built(20, |x, _| if x < 10 { 0 } else { 5 }, spread(0.25));
    let d = compare(&even, &later).decay;
    assert!(
        (d - 0.25).abs() < 0.06,
        "decay times moved by 0.25 read {d}, not about 0.25"
    );
}

#[test]
fn survey_statistic_reads_known_surveys() {
    read_known_surveys();
}

negative_control!(
    survey_statistic_reads_known_surveys,
    "two surveys that differ in a pixel read as equal",
    expected = "equal surveys read above 0",
    {
        let a = split(20, 10);
        let mut b = a.clone();
        b.labels[0] = 5;
        assert_eq!(
            compare(&a, &b),
            Agreement::default(),
            "equal surveys read above 0"
        );
    }
);

fn distinct(planes: &[Survey]) {
    assert!(
        planes[1..].iter().any(|p| p != &planes[0]),
        "the shifted planes are the centre plane's labels"
    );
}

negative_control!(
    survey_planes_are_shifted_grids,
    "planes that are copies of one are not shifted grids",
    expected = "are the centre plane's labels",
    distinct(&[split(8, 4), split(8, 4)])
);

#[test]
fn survey_planes_are_shifted_grids() {
    let sim = zero_view(HORIZON);
    let planes = run(&Lanes::inline(), &sim, [8, 8], 3, CALL).expect("the survey");
    assert_eq!(planes.len(), 3);
    distinct(&planes);
    let alone = run(&Lanes::inline(), &sim, [8, 8], 1, CALL).expect("the survey");
    assert_eq!(
        alone[0], planes[0],
        "plane 0 depends on the planes beside it"
    );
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

/// A dispatch that runs another and then, once every slot has ended, swaps slot pairs of plane 0 whose labels differ in
/// `clean`, until `share` of the plane's pixels have changed label: a dispatch that gets classes wrong, seen only
/// through the seam. A swap is the one mutation `SlotBuffers` offers; it leaves every class share as it was, so it is the
/// per-pixel and boundary arms' control and not the fraction arm's.
struct Swapping<'a> {
    inner: &'a dyn Dispatch,
    pairs: Vec<(usize, usize)>,
    done: std::sync::atomic::AtomicBool,
}

impl<'a> Swapping<'a> {
    fn new(inner: &'a dyn Dispatch, clean: &Survey, share: f64) -> Self {
        let n = clean.len();
        let want = (share * n as f64).round() as usize;
        let mut used = vec![false; n];
        let mut pairs = Vec::new();
        let mut changed = 0;
        for j in 0..n {
            if changed >= want {
                break;
            }
            if used[j] {
                continue;
            }
            for off in [n / 2, n / 3, n / 5, n / 7, n / 11] {
                let k = (j + off) % n;
                if !used[k] && clean.labels[k] != clean.labels[j] {
                    (used[j], used[k]) = (true, true);
                    pairs.push((j, k));
                    changed += 2;
                    break;
                }
            }
        }
        assert!(
            changed >= want,
            "the control found only {changed} of {want} pixels to flip"
        );
        Swapping {
            inner,
            pairs,
            done: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl Dispatch for Swapping<'_> {
    fn advance(
        &self,
        batch: &Batch<'_>,
        slots: &SlotBuffers,
        substeps: u32,
    ) -> Result<Poll, FieldError> {
        let poll = self.inner.advance(batch, slots, substeps)?;
        if poll == Poll::Done && !self.done.swap(true, std::sync::atomic::Ordering::SeqCst) {
            for &(a, b) in &self.pairs {
                slots.swap(a, b);
            }
        }
        Ok(poll)
    }
}

/// A dispatch that marches `other`'s march in place of the batch's: the same grid at another horizon, so the class
/// shares and the decay times move.
struct Skewed<'a> {
    inner: &'a dyn Dispatch,
    other: engine::field::Marcher,
}

impl Dispatch for Skewed<'_> {
    fn advance(
        &self,
        batch: &Batch<'_>,
        slots: &SlotBuffers,
        substeps: u32,
    ) -> Result<Poll, FieldError> {
        let b = Batch {
            marcher: &self.other,
            cancel: batch.cancel,
        };
        self.inner.advance(&b, slots, substeps)
    }
}

fn falls(first: f64, last: f64) {
    assert!(
        last < first,
        "the class-fraction noise did not fall with resolution"
    );
}

/// The noise at each rung of the ladder, printed, and that it falls.
#[test]
#[ignore = "nightly and before release: marches 8 planes at 16 to 128 pixels a side (parity contract section 6)"]
fn survey_noise_falls_with_resolution() {
    let sim = zero_view(HORIZON);
    let workers = Pool::with_threads(NonZeroUsize::new(4).expect("4")).expect("the pool");
    let lanes = Lanes::on(&workers);
    let mut seen = Vec::new();
    for side in LADDER {
        let planes = run(&lanes, &sim, [side, side], PLANES, CALL).expect("the survey");
        seen.push(measured(side, &planes).0.fractions);
    }
    falls(seen[0], seen[seen.len() - 1]);
}

negative_control!(
    survey_noise_falls_with_resolution,
    "noise that grows with resolution is not sampling noise",
    expected = "did not fall",
    falls(0.01, 0.02)
);

/// That `noise` at the gate's grid, as the rule bounds it, is inside the frozen bound, which sits at most half the
/// control's flip share.
fn covered(noise: &Agreement, frozen: &Bound) {
    let b = threshold(noise);
    for (name, got, want) in [
        ("fractions", b.fractions, frozen.fractions),
        ("boundary", b.boundary, frozen.boundary),
        ("decay", b.decay, frozen.decay),
    ] {
        assert!(
            got <= want,
            "the {name} threshold {got} is above the frozen bound {want}"
        );
    }
    assert!(
        frozen.fractions <= CONTROL_FLIP / 2.0,
        "the frozen bound {} is above half the control's flip share",
        frozen.fractions
    );
}

#[test]
#[ignore = "nightly and before release: marches 8 planes at 128 x 128 (parity contract section 6)"]
fn survey_bound_covers_lanes_noise() {
    let sim = zero_view(HORIZON);
    let workers = Pool::with_threads(NonZeroUsize::new(4).expect("4")).expect("the pool");
    let planes = run(
        &Lanes::on(&workers),
        &sim,
        [GATE_SIZE, GATE_SIZE],
        PLANES,
        CALL,
    )
    .expect("the survey");
    let (n, _) = measured(GATE_SIZE, &planes);
    covered(&n, &BOUND);
}

negative_control!(
    survey_bound_covers_lanes_noise,
    "a bound set below the measured noise is not covering it",
    expected = "above the frozen bound",
    covered(
        &Agreement {
            fractions: 0.0062,
            boundary: 0.0,
            decay: 0.0091,
            flips: 0.0
        },
        &Bound {
            fractions: 0.005,
            boundary: 0.0,
            decay: 0.0183
        }
    )
);

/// The side of the surveys the per-commit controls march: small, since the bound is a share and not a count.
const SMALL: usize = 24;

fn agree_on_the_same_grid() {
    let sim = zero_view(HORIZON);
    let lanes = Lanes::inline();
    let a = run(&lanes, &sim, [SMALL, SMALL], 1, CALL).expect("the survey")[0].clone();
    let b = run(&lanes, &sim, [SMALL, SMALL], 1, CALL).expect("the survey")[0].clone();
    check(&compare(&a, &b), &BOUND);
}

#[test]
fn survey_agrees_with_itself_through_the_seam() {
    agree_on_the_same_grid();
}

fn flipped_five_percent(bound: &Bound) {
    let sim = zero_view(HORIZON);
    let lanes = Lanes::inline();
    let size = [SMALL, SMALL];
    let clean = run(&lanes, &sim, size, 1, CALL).expect("the survey")[0].clone();
    let swapping = Swapping::new(&lanes, &clean, CONTROL_FLIP);
    let wrong = run(&swapping, &sim, size, 1, CALL).expect("the survey")[0].clone();
    let g = compare(&clean, &wrong);
    assert!(
        g.flips >= CONTROL_FLIP,
        "the control flipped {} of the pixels, not the {CONTROL_FLIP} it is built to",
        g.flips
    );
    let over = exceeded(&g, bound);
    assert!(
        over.iter().any(|m| m.starts_with("per-pixel flips")),
        "a dispatch that flips {} of the pixels is not flagged",
        g.flips
    );
}

#[test]
fn survey_flags_five_percent_flips() {
    flipped_five_percent(&BOUND);
}

negative_control!(
    survey_flags_five_percent_flips,
    "a bound that allows every flip share does not flag a flipping dispatch",
    expected = "is not flagged",
    flipped_five_percent(&Bound {
        fractions: 1.0,
        boundary: 1.0,
        decay: 1.0
    })
);

negative_control!(
    survey_agrees_with_itself_through_the_seam,
    "a bound of zero on a survey that differs in a pixel fails the check",
    expected = "the surveys disagree",
    {
        let a = split(20, 10);
        let mut b = a.clone();
        b.labels[0] = 5;
        check(
            &compare(&a, &b),
            &Bound {
                fractions: 0.0,
                boundary: 0.0,
                decay: 0.0,
            },
        );
    }
);

fn skewed_march(bound: &Bound) {
    let sim = zero_view(HORIZON);
    let lanes = Lanes::inline();
    let size = [SMALL, SMALL];
    let clean = run(&lanes, &sim, size, 1, CALL).expect("the survey")[0].clone();
    let other = engine::field::Marcher::new(&zero_view(8.0), size, false).expect("the march");
    let skewed = Skewed {
        inner: &lanes,
        other,
    };
    let wrong = run(&skewed, &sim, size, 1, CALL).expect("the survey")[0].clone();
    let over = exceeded(&compare(&clean, &wrong), bound);
    assert!(
        over.iter().any(|m| m.starts_with("class fractions"))
            && over.iter().any(|m| m.starts_with("decay-time")),
        "a march at another horizon is not flagged on the fraction and decay arms: {over:?}"
    );
}

#[test]
fn survey_flags_a_skewed_march() {
    skewed_march(&BOUND);
}

negative_control!(
    survey_flags_a_skewed_march,
    "a bound that allows every share does not flag a skewed march",
    expected = "is not flagged",
    skewed_march(&Bound {
        fractions: 1.0,
        boundary: 1.0,
        decay: 1.0
    })
);

#[test]
#[ignore = "scan"]
fn zz_scan() {
    use engine::contract::sim_config::Window;
    let workers = Pool::with_threads(NonZeroUsize::new(4).expect("4")).expect("the pool");
    let lanes = Lanes::on(&workers);
    for cy in 0..4 {
        for cx in 0..4 {
            let mut sim = zero_view(HORIZON);
            let (ox, oy) = [(0.0, 0.0), (0.0, 0.75)][cy % 2];
            let _ = (ox, oy);
            sim.chart.window = Window {
                centre: [0.03 + cx as f64 * 0.06, if cy < 2 { 0.03 + cy as f64 * 0.06 } else { 0.97 - (cy - 2) as f64 * 0.06 }],
                half: [0.03, 0.03],
            };
            let planes = run(&lanes, &sim, [8, 8], 8, CALL).expect("survey");
            let unstable = (0..64)
                .filter(|&i| planes.iter().any(|p| p.labels[i] != planes[0].labels[i]))
                .count();
            let c = planes[0].counts();
            println!("cell ({cx},{cy}) unstable {unstable}/64 counts {:?}", &c[..10]);
        }
    }
}
