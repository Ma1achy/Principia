//! The agreement statistic: how far two surveys of one region are apart, in four numbers that each ask a different
//! question of the picture (parity contract §5).
//!
//! - [`Agreement::fractions`]: the largest difference in the share of pixels carrying any one label.
//! - [`Agreement::boundary`]: the share of class-boundary pixels, of either survey, with no boundary pixel of the other
//!   within [`BOUNDARY_RADIUS`] pixels. A boundary that moved a pixel or two is not a different picture.
//! - [`Agreement::decay`]: the largest gap between the two surveys' distributions of decay time (the Kolmogorov
//!   distance), which sees a shift in *when* pixels end that no class fraction does.
//! - [`Agreement::flips`]: the share of pixels whose label differs. Meaningful only between two runs of the *same*
//!   grid (two dispatches of plane 0): between shifted grids a pixel next to a boundary changes label honestly. It is
//!   bounded by the fractions bound: a flip rate beyond what two honest samplings of the region differ by in any
//!   class share is a different picture.
//!
//! **Island prevalence** (contract §5, "where computed") is not computed: no island detector exists, so the statistic
//! does not claim one.
//!
//! **The noise** ([`noise`]) is the largest of each arm over every pair of a run's shifted planes, and the threshold
//! the rule [`threshold`] makes of it. Written before the calibration was run: `threshold = HEADROOM × noise` at the
//! resolution [`GATE_SIZE`], where a pair of planes is two samplings of the same region and so differ by sampling
//! alone. The rule moves the resolution, never the number.

use super::{Survey, LABELS};

/// How far a boundary may move between two surveys and still be the same boundary, in pixels (Chebyshev).
pub const BOUNDARY_RADIUS: usize = 2;

/// The factor between the largest sampling noise measured and the threshold set from it.
pub const HEADROOM: f64 = 2.0;

/// The share of pixels a dispatch that gets classes wrong is made to flip by the controls: what the threshold at
/// [`GATE_SIZE`] must sit at most half of.
pub const CONTROL_FLIP: f64 = 0.05;

/// The planes a calibration run measures its noise over: plane 0 and seven Halton shifts, 28 pairs.
pub const PLANES: u32 = 8;

/// The resolutions the calibration is measured at, side length in pixels.
pub const LADDER: [usize; 4] = [16, 32, 64, 128];

/// The side of the grid the gate's bound is set at: the smallest rung of [`LADDER`] whose class-fraction bound is at most
/// half of [`CONTROL_FLIP`], by the rule above, on `Lanes`.
pub const GATE_SIZE: usize = 128;

/// The bound at [`GATE_SIZE`]: twice the largest noise of [`PLANES`] shifted grids on `Lanes`, each arm rounded up in its
/// fourth decimal. Measured noise: fractions 0.0062, decay 0.0091. The boundary arm's noise is 0 at every rung: the
/// region's boundary pixels are dense (between a pair of shifted grids 30% of pixels change label even at 128 × 128), so
/// a boundary pixel of one grid always has one of the other within the radius, and the arm cannot see a flip there.
pub const BOUND: Bound = Bound {
    fractions: 0.0126,
    boundary: 0.0,
    decay: 0.0183,
};

/// The four numbers of an agreement between two surveys, each in `[0, 1]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Agreement {
    /// See the module.
    pub fractions: f64,
    /// See the module.
    pub boundary: f64,
    /// See the module.
    pub decay: f64,
    /// See the module.
    pub flips: f64,
}

/// The largest each arm of [`Agreement`] may be between two surveys that agree; [`Bound::flips`] is [`Bound::fractions`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bound {
    /// The class-share arm.
    pub fractions: f64,
    /// The boundary-location arm.
    pub boundary: f64,
    /// The decay-time arm.
    pub decay: f64,
}

impl Bound {
    /// The per-pixel flip arm's bound, the class-share one.
    pub fn flips(&self) -> f64 {
        self.fractions
    }
}

/// Which arms of `a` are above `bound`, each named with its value and its bound; empty where the surveys agree.
pub fn exceeded(a: &Agreement, bound: &Bound) -> Vec<String> {
    let mut out = Vec::new();
    for (name, v, b) in [
        ("class fractions", a.fractions, bound.fractions),
        ("boundary location", a.boundary, bound.boundary),
        ("decay-time shape", a.decay, bound.decay),
        ("per-pixel flips", a.flips, bound.flips()),
    ] {
        if v > b {
            out.push(format!("{name} {v:.4} is above the bound {b:.4}"));
        }
    }
    out
}

/// Panics naming every arm of `a` above `bound`: the check a gate and its controls share.
pub fn check(a: &Agreement, bound: &Bound) {
    let e = exceeded(a, bound);
    assert!(e.is_empty(), "the surveys disagree: {}", e.join("; "));
}

/// The bound a measured noise gives: `HEADROOM` times each arm.
pub fn threshold(noise: &Agreement) -> Bound {
    Bound {
        fractions: HEADROOM * noise.fractions,
        boundary: HEADROOM * noise.boundary,
        decay: HEADROOM * noise.decay,
    }
}

/// The agreement of `a` with `b`, two surveys of one grid size.
pub fn compare(a: &Survey, b: &Survey) -> Agreement {
    assert_eq!(
        a.size, b.size,
        "surveys of different grids have no agreement"
    );
    let n = a.len().max(1) as f64;
    let (ca, cb) = (a.counts(), b.counts());
    let fractions = (0..LABELS)
        .map(|l| ca[l].abs_diff(cb[l]) as f64 / n)
        .fold(0.0, f64::max);
    let flips = a
        .labels
        .iter()
        .zip(&b.labels)
        .filter(|(x, y)| x != y)
        .count() as f64
        / n;
    Agreement {
        fractions,
        boundary: boundary_mismatch(a, b),
        decay: decay_distance(a, b),
        flips,
    }
}

/// Whether pixel `(x, y)` has a 4-neighbour with another label.
fn on_boundary(s: &Survey, x: usize, y: usize) -> bool {
    let [w, h] = s.size;
    let here = s.at(x, y);
    (x > 0 && s.at(x - 1, y) != here)
        || (x + 1 < w && s.at(x + 1, y) != here)
        || (y > 0 && s.at(x, y - 1) != here)
        || (y + 1 < h && s.at(x, y + 1) != here)
}

fn boundary_set(s: &Survey) -> Vec<bool> {
    let [w, h] = s.size;
    let mut set = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            set[y * w + x] = on_boundary(s, x, y);
        }
    }
    set
}

/// How many pixels of `from`'s boundary have no pixel of `to`'s within the radius, and how many `from` has.
fn unmatched(from: &[bool], to: &[bool], size: [usize; 2]) -> (usize, usize) {
    let [w, h] = size;
    let r = BOUNDARY_RADIUS as isize;
    let (mut missed, mut total) = (0, 0);
    for y in 0..h {
        for x in 0..w {
            if !from[y * w + x] {
                continue;
            }
            total += 1;
            let near = (-r..=r).any(|dy| {
                (-r..=r).any(|dx| {
                    let (u, v) = (x as isize + dx, y as isize + dy);
                    (0..w as isize).contains(&u)
                        && (0..h as isize).contains(&v)
                        && to[v as usize * w + u as usize]
                })
            });
            if !near {
                missed += 1;
            }
        }
    }
    (missed, total)
}

fn boundary_mismatch(a: &Survey, b: &Survey) -> f64 {
    let (sa, sb) = (boundary_set(a), boundary_set(b));
    let (ma, ta) = unmatched(&sa, &sb, a.size);
    let (mb, tb) = unmatched(&sb, &sa, a.size);
    if ta + tb == 0 {
        return 0.0;
    }
    (ma + mb) as f64 / (ta + tb) as f64
}

/// The Kolmogorov distance between the decay times of `a` and of `b`; 0 where neither decays, 1 where only one does.
fn decay_distance(a: &Survey, b: &Survey) -> f64 {
    let sorted = |s: &Survey| {
        let mut t: Vec<f32> = s.decay.iter().flatten().copied().collect();
        t.sort_by(f32::total_cmp);
        t
    };
    let (ta, tb) = (sorted(a), sorted(b));
    match (ta.is_empty(), tb.is_empty()) {
        (true, true) => return 0.0,
        (true, false) | (false, true) => return 1.0,
        _ => {}
    }
    let (mut i, mut j, mut d) = (0, 0, 0.0f64);
    while i < ta.len() && j < tb.len() {
        let t = ta[i].min(tb[j]);
        while i < ta.len() && ta[i] <= t {
            i += 1;
        }
        while j < tb.len() && tb[j] <= t {
            j += 1;
        }
        d = d.max((i as f64 / ta.len() as f64 - j as f64 / tb.len() as f64).abs());
    }
    d
}

/// The largest of each arm over every pair of `planes`: the sampling noise of two surveys of one region at their
/// resolution. `flips` is the pair's per-pixel difference between shifted grids, reported with the rest and not a
/// threshold's input.
pub fn noise(planes: &[Survey]) -> Agreement {
    let mut worst = Agreement::default();
    for (i, a) in planes.iter().enumerate() {
        for b in &planes[i + 1..] {
            let g = compare(a, b);
            worst.fractions = worst.fractions.max(g.fractions);
            worst.boundary = worst.boundary.max(g.boundary);
            worst.decay = worst.decay.max(g.decay);
            worst.flips = worst.flips.max(g.flips);
        }
    }
    worst
}
