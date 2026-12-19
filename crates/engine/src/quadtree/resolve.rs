//! The footprint resolve: what a quad's `E + 1` copies say about each of its footprints, and the quad's
//! [`QuadReduction`] from them (refinement policy § 1; dd_generation_root § 3.7). Pure functions, on the CPU.
//!
//! **A footprint** ([`footprint`]) is one texel's `E + 1` copies, each read at the landing the quad stands at:
//! - `spread_shape`: the mean distance of the copies' unit shape vectors `n̂` from their centroid, ÷ 2 (the chord
//!   bound on the unit sphere). The mean distance of unit vectors from their centroid `c` is at most `√(1 − |c|²)`, so
//!   it never exceeds 0.5, and `spread_event` (which reaches 1) tends to win the max;
//! - `spread_event`: the share of copies off the modal event class, ÷ `(1 − 1/(E+1))`, so a maximally split
//!   footprint reads 1. The event class is the currently tightest pair while the copy runs or has reached the
//!   horizon, and its outcome (`class ⊕ detail`) once it has stopped on an event or failed;
//! - `ensemble_spread = max(spread_shape, spread_event)`, the max NaN-propagating ([`nan_max`]);
//! - `error_ratio = σ_E(t) / σ_E(0)`, `σ` the maximum deviation from the median: never a split input and never part
//!   of `ensemble_spread` (it is unbounded above, so it cannot join a max of bounded contributors). A footprint whose
//!   ratio exceeds `refine_error_ratio_trust` is [`Footprint::untrusted`]: the trust flag the stop reads.
//!
//! With fewer than two copies both spreads are 0, so at `E = 0` nothing is over `tau`.
//!
//! **Unresolved** is `undetermined ∨ ensemble_spread > tau ∨ the copies disagree on event class`, the last a clause of
//! its own (refinement policy § 1), so it fires whatever `tau` is. `undetermined` is read on `spread_shape` directly
//! (non-finite) and on each copy, never through the max: a NaN compares false with `tau`. A copy makes it undetermined
//! when it is unusable at the landing: `sim_failed`, `decode_failed`, a non-finite `n̂`, or past its first unusable
//! landing ([`Record::first_unusable`]), so exhaustion counts at a landing at or past that one, never by how many copies
//! of the run ran out. A footprint undetermined by exhaustion is also [`Footprint::exhausted`]: its remedy is a finer
//! step, never finer cells, so the decision reads that flag before any split clause.
//!
//! **A seam.** Where the copies carry branch words and are not all on one branch, the footprint is flagged
//! (`crate::seam`): its spread clauses do not fire, a copy the chart's mask blanked (`decode_failed`) does not make it
//! undetermined, and a non-finite or exhausted copy still does.
//!
//! **Structure** (refinement policy § 2.1): an unresolved footprint is structured where at least two of its eight
//! neighbours in the quad share copy 0's event class and land within `refine_structure_agree` (chord/2) of copy 0's
//! `n̂`. A sea's neighbours are independent draws and agree by chance a few times in ten thousand; a filament's agree
//! along it. Texels are cell-centred and tile the quad, so every footprint weighs one: don't port prin-rs's half
//! weights on the quad's edges, which are for samples on the cell corners.
//!
//! **A repeat** ([`quad`]): a footprint whose copy 0 record is bitwise another's in the quad, a failed one aside. A
//! decode that ran out of precision gives repeated initial conditions, whose spread is exactly 0 and reads resolved;
//! the stop tests the repeat, never a zero spread, since a uniform region has a zero spread over distinct ones.
//!
//! **The quad** ([`quad`]): every footprint's verdict, the counts `decide` reads ([`Counts`]), and the
//! [`QuadReduction`] members this pass reduces ([`reduction`]); the rest stay 0.

use std::sync::OnceLock;

use kernel::payload::{
    f32_to_f16_word, landing_tick, landings, ReadParams, STATE_BOUNDED, STATE_DECODE_FAILED,
    STATE_RUNNING, STATE_SIM_FAILED,
};
use ledger::constants::EPS_E;
use ledger::schema::Location;

use super::{qr_class_histogram_bin, QuadReduction};
use crate::field::{Record, Stored};
use crate::seam::{straddled, CopyRead};

/// One copy of a footprint as the resolve reads it, at the landing its quad stands at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CopyIn {
    /// The unit shape vector `n̂`.
    pub n: [f32; 3],
    /// The event class ([`event_class`]).
    pub class: u32,
    /// The `sample_descriptor` state.
    pub state: u32,
    /// The first landing the copy is no use at, where its step budget ran out ([`Record::first_unusable`]).
    pub unusable_from: Option<u32>,
    /// The chart's branch word, where the chart declares branches; `None` on a chart with none.
    pub branch: Option<u32>,
    /// `E_0` and the energy at the landing, for `error_ratio`.
    pub energy: [f32; 2],
    /// The sticky `saturated` bit: the substep law's cap, or a regularised march's separation floor or entry cap.
    pub saturated: bool,
    /// The energy-suspect predicate on the regularised drift's latch, at the register's `eps_e`.
    pub suspect: bool,
    /// The march's raw step counters: what the integration floor reads ([`Steps::limited`]).
    pub steps: Steps,
}

impl Steps {
    /// Whether the integrator did not resolve the copy: its separation hit the regularised floor. Don't read
    /// `saturated` here: the entry-cap hit sets it too, and a cap hit (the step shrunk below what the per-step rule
    /// asked, `c₀ > c₁`) fires on most steps of every copy (median rate 0.66 near-field, 0.55 sea; 0.99 on copies that
    /// end in a collision), so every copy reads saturated. The floor signal (a separation `Rᵢ = |Qᵢ|²` or `dt/dτ` below
    /// `TINY`, 1e-37 in f32) needs a near-exactly collisional orbit at a step point, the singularity the regularisation
    /// removes, so on the measured views this reads false. Regularisation off has no separation floor: its substep cap
    /// sets `saturated` also under pairs that ignore `n_sub`, so it is not read either.
    pub fn limited(&self) -> bool {
        self.floor_hits > 0
    }
}

/// A copy's raw step counters at its landing (payload §2's `budget_bits` and `total_substeps`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Steps {
    /// The steps whose separation hit the regularised floor `TINY`, saturating at the field's width.
    pub floor_hits: u32,
    /// The steps whose size the interval's entry size capped, saturating at the field's width.
    pub cap_hits: u32,
    /// The steps taken since `t = 0`.
    pub taken: u32,
    /// An interval hit the per-interval step cap and landed with its remaining step taken at once.
    pub interval_capped: bool,
}

impl CopyIn {
    /// Copy `record` read at `read`, the chart declaring no branches.
    pub fn of(record: &Record, read: &ReadParams) -> Self {
        let s = record.read(read);
        Self {
            n: s.n,
            class: event_class(s.state, s.detail, s.r),
            state: s.state,
            unusable_from: record.first_unusable(read),
            branch: None,
            energy: [s.E_0, s.E_0 + s.energy_drift],
            saturated: s.saturated,
            // A non-finite `E_0` reads suspect: `max` in the predicate would drop it and divide by the floor.
            suspect: !s.E_0.is_finite()
                || kernel::payload::suspect_energy(s.dE_reg_max, s.E_0, EPS_E.number() as f32),
            steps: Steps {
                floor_hits: s.floor_hits,
                cap_hits: s.cap_hits,
                taken: s.total_substeps,
                interval_capped: s.interval_capped,
            },
        }
    }
}

/// The event class of a copy in `state` with `detail` at positions `r`: the tightest pair (0, 1 or 2, pair `k`
/// opposite body `k`) while it runs or bounded at the horizon, else `3 +` its `class ⊕ detail` bin, so the two alphabets
/// never meet. Don't read `dmin_pair` here: it is the run's closest pair, not the pair that is tightest now.
pub fn event_class(state: u32, detail: u32, r: [[f32; 2]; 3]) -> u32 {
    if state == STATE_BOUNDED || state == STATE_RUNNING {
        let d2 = |a: [f32; 2], b: [f32; 2]| {
            let (x, y) = (a[0] - b[0], a[1] - b[1]);
            x * x + y * y
        };
        let d = [d2(r[1], r[2]), d2(r[2], r[0]), d2(r[0], r[1])];
        let mut best = 0;
        for k in 1..3 {
            if d[k] < d[best] {
                best = k;
            }
        }
        best as u32
    } else {
        3 + qr_class_histogram_bin(state, detail)
    }
}

/// `spread_shape`: the mean distance of `n` from their centroid, ÷ 2; 0 for fewer than two. A non-finite `n` makes it
/// NaN: nothing is discarded.
pub fn spread_shape(n: &[[f32; 3]]) -> f64 {
    if n.len() < 2 {
        return 0.0;
    }
    let count = n.len() as f64;
    let mut c = [0.0f64; 3];
    for v in n {
        for k in 0..3 {
            c[k] += f64::from(v[k]);
        }
    }
    let c = c.map(|x| x / count);
    let sum: f64 = n
        .iter()
        .map(|v| {
            let d = [0, 1, 2].map(|k| f64::from(v[k]) - c[k]);
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        })
        .sum();
    sum / count / 2.0
}

/// `spread_event`: the share of `classes` off the modal class, ÷ `(1 − 1/n)`; 0 for fewer than two.
pub fn spread_event(classes: &[u32]) -> f64 {
    let n = classes.len();
    if n < 2 {
        return 0.0;
    }
    let modal = classes
        .iter()
        .map(|c| classes.iter().filter(|x| *x == c).count())
        .max()
        .unwrap_or(0);
    let off = 1.0 - modal as f64 / n as f64;
    off / (1.0 - 1.0 / n as f64)
}

/// The larger of `a` and `b`, NaN where either is. Don't use `f64::max`: it returns the other operand for a NaN, so a
/// NaN `spread_shape` would read as the event spread, a confident number for a footprint that could not be read.
pub fn nan_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if b > a {
        b
    } else {
        a
    }
}

/// Which contributor won `ensemble_spread`'s max: `spread_winner`'s codes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Winner {
    /// `spread_shape`, and a tie (the first operand).
    #[default]
    Shape,
    /// `spread_event`.
    Event,
}

/// `ensemble_spread` and its winner.
pub fn ensemble_spread(shape: f64, event: f64) -> (f64, Winner) {
    let winner = if event > shape {
        Winner::Event
    } else {
        Winner::Shape
    };
    (nan_max(shape, event), winner)
}

/// The maximum deviation of `v` from its median, a non-finite value deviating infinitely; 0 for fewer than two.
fn max_dev(v: &[f64]) -> f64 {
    if v.len() < 2 {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let m = if s.len() % 2 == 1 {
        s[s.len() / 2]
    } else {
        0.5 * (s[s.len() / 2 - 1] + s[s.len() / 2])
    };
    v.iter()
        .map(|&x| {
            if x.is_finite() {
                (x - m).abs()
            } else {
                f64::INFINITY
            }
        })
        .fold(0.0, f64::max)
}

/// `error_ratio`: `σ_E(t) / σ_E(0)` over the copies' `[E_0, E(t)]`, NaN where `σ_E(0)` is 0 (one copy, or copies of
/// one energy: no meter), infinite where an `E_0` is non-finite. Max-deviation, not MAD: a median of deviations hides
/// one wild copy of eight. Don't divide a non-finite `σ_E(0)`: with a non-finite `E(t)` too it reads `∞/∞ = NaN`, and a
/// broken meter would pass for no meter.
pub fn error_ratio(energy: &[[f32; 2]]) -> f64 {
    let e0: Vec<f64> = energy.iter().map(|e| f64::from(e[0])).collect();
    let et: Vec<f64> = energy.iter().map(|e| f64::from(e[1])).collect();
    let s0 = max_dev(&e0);
    if s0 == 0.0 {
        f64::NAN
    } else if !s0.is_finite() {
        f64::INFINITY
    } else {
        max_dev(&et) / s0
    }
}

/// One footprint's resolve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Footprint {
    pub spread_shape: f64,
    pub spread_event: f64,
    pub ensemble_spread: f64,
    pub winner: Winner,
    /// Never a split input: the stop reads it only through [`Footprint::untrusted`].
    pub error_ratio: f64,
    /// `error_ratio > refine_error_ratio_trust`: part of the spread is integration error. A NaN ratio (no meter)
    /// is not untrusted; an infinite one (a broken meter) is.
    pub untrusted: bool,
    /// `ensemble_spread > tau`, on an unflagged footprint.
    pub over_tau: bool,
    /// The copies disagree on event class (`spread_event > 0`), on an unflagged footprint: a clause of its own, so it
    /// fires whatever `tau` is.
    pub disagree: bool,
    /// A non-finite `spread_shape`, or an unusable copy at the landing: failed, non-finite, or past its first unusable
    /// landing (on a flagged footprint, a masked copy does not count).
    pub undetermined: bool,
    /// Undetermined by a copy's step budget, which ran out before the landing: a finer step resolves it, never a finer
    /// cell, so step 4's `decide` reads this before any split clause.
    pub exhausted: bool,
    /// The copies straddle a declared seam.
    pub seam: bool,
    /// The verdict: counted in `n_unresolved`.
    pub unresolved: bool,
    /// Copy 0's `n̂` and event class: what neighbour agreement compares.
    pub nominal: [f32; 3],
    pub class: u32,
    /// Unresolved, and two of its eight neighbours agree with it: structure, not noise.
    pub structured: bool,
    /// Copy 0's record is bitwise another footprint's of the quad: the decode repeated.
    pub repeat: bool,
    /// A copy the integrator did not resolve ([`Steps::limited`]).
    pub limited: bool,
    /// A copy whose energy drift is suspect ([`CopyIn::suspect`]).
    pub suspect: bool,
}

/// How a copy reads to the seam clause: its branch, or masked, or non-finite. A `decode_failed` copy is the mask's
/// whatever its `n̂` (a NaN), so the state is read before the shape.
fn seam_read(c: &CopyIn) -> CopyRead {
    if c.state == STATE_DECODE_FAILED {
        CopyRead::Masked
    } else if c.state == STATE_SIM_FAILED || !c.n.iter().all(|x| x.is_finite()) {
        CopyRead::NonFinite
    } else {
        CopyRead::On(c.branch.unwrap_or(0))
    }
}

/// The resolve of a footprint of `copies` at `landing` against `tau`.
pub fn footprint(copies: &[CopyIn], landing: u32, tau: f64) -> Footprint {
    let n: Vec<[f32; 3]> = copies.iter().map(|c| c.n).collect();
    let classes: Vec<u32> = copies.iter().map(|c| c.class).collect();
    let shape = spread_shape(&n);
    let event = spread_event(&classes);
    let (ensemble, winner) = ensemble_spread(shape, event);
    let ratio = error_ratio(&copies.iter().map(|c| c.energy).collect::<Vec<_>>());
    let reads: Vec<CopyRead> = copies.iter().map(seam_read).collect();
    let seam = copies.iter().any(|c| c.branch.is_some()) && straddled(&reads);
    let non_finite = reads.contains(&CopyRead::NonFinite);
    let exhausted = copies
        .iter()
        .any(|c| c.unusable_from.is_some_and(|from| from <= landing));
    let (undetermined, over_tau, disagree) = if seam {
        (non_finite || exhausted, false, false)
    } else {
        let failed = reads.contains(&CopyRead::Masked);
        let undetermined = !shape.is_finite() || non_finite || failed || exhausted;
        (undetermined, ensemble > tau, event > 0.0)
    };
    Footprint {
        spread_shape: shape,
        spread_event: event,
        ensemble_spread: ensemble,
        winner,
        error_ratio: ratio,
        untrusted: ratio > ledger::constants::REFINE_ERROR_RATIO_TRUST.number(),
        over_tau,
        disagree,
        undetermined,
        exhausted,
        seam,
        unresolved: undetermined || over_tau || disagree,
        nominal: copies.first().map_or([f32::NAN; 3], |c| c.n),
        class: copies.first().map_or(u32::MAX, |c| c.class),
        structured: false,
        repeat: false,
        limited: copies.iter().any(|c| c.steps.limited()),
        suspect: copies.iter().any(|c| c.suspect),
    }
}

/// Whether footprints `a` and `b` agree: one event class, and copy 0's `n̂` within `refine_structure_agree` (chord/2).
fn agree(a: &Footprint, b: &Footprint) -> bool {
    let d2: f64 = (0..3)
        .map(|k| {
            let d = f64::from(a.nominal[k]) - f64::from(b.nominal[k]);
            d * d
        })
        .sum();
    let bound = 2.0 * ledger::constants::REFINE_STRUCTURE_AGREE.number();
    a.class == b.class && d2.is_finite() && d2 <= bound * bound
}

/// Marks each unresolved footprint of the `n × n` `footprints` (row by row from the bottom) with two agreeing neighbours
/// of its eight in the quad as structured.
pub fn mark_structure(footprints: &mut [Footprint], n: usize) {
    let marks: Vec<bool> = (0..footprints.len())
        .map(|i| {
            let p = &footprints[i];
            if !p.unresolved {
                return false;
            }
            let (x, y) = ((i % n) as i64, (i / n) as i64);
            let agreeing = (-1i64..=1)
                .flat_map(|dy| (-1i64..=1).map(move |dx| (x + dx, y + dy)))
                .filter(|&(jx, jy)| (jx, jy) != (x, y))
                .filter(|&(jx, jy)| jx >= 0 && jy >= 0 && jx < n as i64 && jy < n as i64)
                .filter(|&(jx, jy)| agree(p, &footprints[jy as usize * n + jx as usize]))
                .count();
            agreeing >= 2
        })
        .collect();
    for (p, m) in footprints.iter_mut().zip(marks) {
        p.structured = m;
    }
}

/// The landing a quad marched to `read`'s horizon stands at: the first at or after the horizon.
pub fn horizon_landing(read: &ReadParams) -> u32 {
    let k = landings(read.horizon_steps, read.delta_sync, read.dt_macro);
    if landing_tick(k, read.delta_sync, read.dt_macro) < read.horizon_steps {
        k + 1
    } else {
        k
    }
}

/// A quad's counts over its footprints: what `decide` reads. Each is the true count, never the reduction's 16-bit field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// `n_unresolved`: every unresolved footprint, an exhausted or undetermined one included.
    pub unresolved: u32,
    /// Footprints over `tau`.
    pub over_tau: u32,
    /// Undetermined footprints.
    pub undetermined: u32,
    /// Footprints whose copies disagree on event class.
    pub disagree: u32,
    /// Footprints with an exhausted copy: the ones a finer step resolves, never a split.
    pub exhausted: u32,
    /// `n_seam`.
    pub seam: u32,
    /// Unresolved footprints that are structure.
    pub structured: u32,
    /// Footprints whose copy 0 repeats another's.
    pub repeat: u32,
    /// Unresolved footprints, not exhausted, with no finite `ensemble_spread` (a masked or non-finite copy): what a
    /// median of the spreads drops. Disjoint from `exhausted`, so the two sum to the footprints with no spread to read.
    pub unread: u32,
    /// Footprints the trust flag marks ([`Footprint::untrusted`]).
    pub untrusted: u32,
    /// Unresolved footprints with a copy the integrator did not resolve ([`Footprint::limited`]): the integration floor's
    /// first share.
    pub limited: u32,
    /// Unresolved footprints with a drift-suspect copy ([`Footprint::suspect`]): its second, `suspect_fraction`.
    pub suspect: u32,
    /// `N²`.
    pub footprints: u32,
}

impl Counts {
    /// The counts of `footprints`.
    pub fn of(footprints: &[Footprint]) -> Self {
        let count = |f: fn(&Footprint) -> bool| footprints.iter().filter(|p| f(p)).count() as u32;
        Self {
            unresolved: count(|p| p.unresolved),
            over_tau: count(|p| p.over_tau),
            disagree: count(|p| p.disagree),
            undetermined: count(|p| p.undetermined),
            exhausted: count(|p| p.exhausted),
            seam: count(|p| p.seam),
            structured: count(|p| p.structured),
            repeat: count(|p| p.repeat),
            unread: count(|p| p.unresolved && !p.exhausted && !p.ensemble_spread.is_finite()),
            untrusted: count(|p| p.untrusted),
            limited: count(|p| p.unresolved && p.limited),
            suspect: count(|p| p.unresolved && p.suspect),
            footprints: footprints.len() as u32,
        }
    }

    /// `coherence = 1 − n_unresolved / N²`, from the true count; 1 for a quad of no footprint.
    pub fn coherence(&self) -> f64 {
        if self.footprints == 0 {
            1.0
        } else {
            1.0 - f64::from(self.unresolved) / f64::from(self.footprints)
        }
    }
}

/// A quad's resolve: each footprint's, row by row from the bottom left, its counts and its reduction.
#[derive(Clone, Debug, PartialEq)]
pub struct QuadResolve {
    /// The texels across and up.
    pub n: usize,
    /// The copies a footprint has, `E + 1`.
    pub copies: u32,
    /// The landing the copies are read at.
    pub landing: u32,
    /// The threshold the verdicts are against.
    pub tau: f64,
    pub footprints: Vec<Footprint>,
    pub counts: Counts,
    pub reduction: QuadReduction,
}

impl QuadResolve {
    /// Marks the footprints `repeat` flags as repeats and counts them again.
    pub fn mark_repeats(&mut self, repeat: &[bool]) {
        for (p, &r) in self.footprints.iter_mut().zip(repeat) {
            p.repeat = r;
        }
        self.counts = Counts::of(&self.footprints);
    }

    /// The footprints in texels `[x0, x1) × [y0, y1)`.
    pub fn region(&self, x: [usize; 2], y: [usize; 2]) -> impl Iterator<Item = &Footprint> {
        (y[0]..y[1].min(self.n))
            .flat_map(move |j| (x[0]..x[1].min(self.n)).filter_map(move |i| self.at(i, j)))
    }

    /// Texel `(x, y)`'s resolve, `y` up from the bottom row.
    pub fn at(&self, x: usize, y: usize) -> Option<&Footprint> {
        (x < self.n && y < self.n)
            .then(|| self.footprints.get(y * self.n + x))
            .flatten()
    }
}

/// Why a quad has no resolve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// No copy was given.
    NoCopies,
    /// The copies are not all `N × N` of one `N`, or not read at one horizon.
    Mismatch,
}

/// The per-copy reads of every footprint of `copies` (copy `k`'s body the `k`-th): footprint-major, `E + 1` a
/// footprint, copy 0 first.
pub fn reads(copies: &[&Stored]) -> Result<Vec<CopyIn>, ResolveError> {
    let first = copies.first().ok_or(ResolveError::NoCopies)?;
    let [w, h] = first.field.size;
    let same = copies
        .iter()
        .all(|c| c.field.size == [w, h] && c.read == first.read && c.records.len() == w * h);
    if w != h || !same {
        return Err(ResolveError::Mismatch);
    }
    let mut out = Vec::with_capacity(w * h * copies.len());
    for i in 0..w * h {
        out.extend(copies.iter().map(|c| CopyIn::of(&c.records[i], &c.read)));
    }
    Ok(out)
}

/// The resolve of the quad at `level` whose copies are `copies` (copy `k`'s body the `k`-th, every one through the
/// quad's own image), against `tau`, at the landing its records stand at.
pub fn quad(copies: &[&Stored], level: i32, tau: f64) -> Result<QuadResolve, ResolveError> {
    let reads = reads(copies)?;
    let landing = horizon_landing(&copies[0].read);
    let mut r = of_reads(
        &reads,
        copies[0].field.size[0],
        copies.len(),
        level,
        landing,
        tau,
    );
    r.mark_repeats(&repeats(&copies[0].records));
    Ok(r)
}

/// Which of `records` repeat an earlier or later one bitwise. A failed record (`sim_failed`, `decode_failed`) is never a
/// repeat: a chart's mask fails every footprint it blanks alike, and that is not a decode out of precision.
pub fn repeats(records: &[Record]) -> Vec<bool> {
    // Copy 0's whole record stands for the initial condition: the decoded state is not stored, and equal initial
    // conditions integrate to equal records.
    let key = |r: &Record| -> Option<Vec<u32>> {
        let s = kernel::payload::sd_state(r.sim.packed_a);
        (s != STATE_SIM_FAILED && s != STATE_DECODE_FAILED).then(|| {
            let mut k = crate::synthetic::simstate_words(&r.sim);
            k.extend(r.word);
            k.extend(crate::synthetic::ic_words(&r.ic));
            k
        })
    };
    let keys: Vec<Option<Vec<u32>>> = records.iter().map(key).collect();
    let mut seen: std::collections::HashMap<&[u32], usize> = std::collections::HashMap::new();
    for k in keys.iter().flatten() {
        *seen.entry(k.as_slice()).or_insert(0) += 1;
    }
    keys.iter()
        .map(|k| k.as_ref().is_some_and(|k| seen[k.as_slice()] > 1))
        .collect()
}

/// [`quad`] from the per-copy reads, footprint-major ([`reads`]), `e1` copies a footprint.
pub fn of_reads(
    reads: &[CopyIn],
    n: usize,
    e1: usize,
    level: i32,
    landing: u32,
    tau: f64,
) -> QuadResolve {
    let mut footprints: Vec<Footprint> = reads
        .chunks(e1)
        .map(|c| footprint(c, landing, tau))
        .collect();
    mark_structure(&mut footprints, n);
    let counts = Counts::of(&footprints);
    let reduction = reduction(reads, &footprints, counts, level);
    QuadResolve {
        n,
        copies: e1 as u32,
        landing,
        tau,
        footprints,
        counts,
        reduction,
    }
}

/// The `QuadReduction` members this pass reduces: `class_histogram` with `dominant_outcome` and `outcome_impurity`,
/// `level`, `spread_shape`, `spread_event`, `spread_winner`, `error_ratio`, `n_unresolved`, `n_seam` and `coherence`;
/// every other member 0. Each spread member is its max over the footprints, NaN kept, and `spread_winner` is the winner
/// of their max; `error_ratio` is the max over the footprints that have one. `n_unresolved` and `n_seam` saturate at
/// their 16 bits; `coherence` is from the true count.
pub fn reduction(
    reads: &[CopyIn],
    footprints: &[Footprint],
    counts: Counts,
    level: i32,
) -> QuadReduction {
    let mut r = QuadReduction::default();
    for c in reads {
        // A pair class's copy is bounded or running, whose bin reads no detail.
        let bin = c
            .class
            .checked_sub(3)
            .unwrap_or_else(|| qr_class_histogram_bin(c.state, 0));
        r.class_histogram[bin as usize] += 1;
    }
    let total: u32 = r.class_histogram.iter().sum();
    let (dominant, most) =
        r.class_histogram.iter().enumerate().fold(
            (0, 0),
            |best, (k, &v)| if v > best.1 { (k, v) } else { best },
        );
    let impurity = if total == 0 {
        0.0
    } else {
        1.0 - most as f32 / total as f32
    };
    let max_of = |f: fn(&Footprint) -> f64| {
        footprints
            .iter()
            .map(f)
            .fold(None, |m: Option<f64>, x| {
                Some(m.map_or(x, |m| nan_max(m, x)))
            })
            .unwrap_or(0.0)
    };
    let shape = max_of(|p| p.spread_shape);
    let event = max_of(|p| p.spread_event);
    // A NaN ratio is a footprint with no meter (`σ_E(0) = 0`), skipped; a broken meter reads infinite, and is kept.
    let ratio = footprints
        .iter()
        .map(|p| p.error_ratio)
        .filter(|x| !x.is_nan())
        .fold(f64::NAN, |m, x| if m.is_nan() || x > m { x } else { m });
    let (_, winner) = ensemble_spread(shape, event);
    let level = level.clamp(0, i32::from(u8::MAX)) as u32;
    let saturate = |x: u32| x.min(u32::from(u16::MAX));
    put(&mut r, "dominant_outcome", dominant as u32);
    put(&mut r, "spread_winner", winner as u32);
    put(&mut r, "level", level);
    put(&mut r, "outcome_impurity", f32_to_f16_word(impurity));
    put(&mut r, "spread_shape", f32_to_f16_word(shape as f32));
    put(&mut r, "spread_event", f32_to_f16_word(event as f32));
    put(&mut r, "error_ratio", f32_to_f16_word(ratio as f32));
    put(&mut r, "n_unresolved", saturate(counts.unresolved));
    put(&mut r, "n_seam", saturate(counts.seam));
    r.coherence = counts.coherence() as f32;
    r
}

/// Writes `bits` into member `name`'s packed location, as the ledger places it: the generated struct has readers only,
/// so the writer takes the word, offset and width from the same ledger the readers were generated from.
fn put(r: &mut QuadReduction, name: &str, bits: u32) {
    static PLACES: OnceLock<Vec<(&'static str, &'static str, u32, u32)>> = OnceLock::new();
    let places = PLACES.get_or_init(|| {
        ledger::reduction::ledger()
            .entries
            .iter()
            .filter_map(|e| match (e.name, &e.location) {
                (
                    Some(name),
                    Some(Location::Packed {
                        word,
                        offset,
                        width,
                    }),
                ) => Some((name, *word, *offset, *width)),
                _ => None,
            })
            .collect()
    });
    let &(_, word, offset, width) = places
        .iter()
        .find(|p| p.0 == name)
        .unwrap_or_else(|| panic!("`{name}` is no packed member of the reduction's ledger"));
    let w = match word {
        "qr_w0" => &mut r.qr_w0,
        "qr_w1" => &mut r.qr_w1,
        "qr_w2" => &mut r.qr_w2,
        "qr_w3" => &mut r.qr_w3,
        "qr_w4" => &mut r.qr_w4,
        "qr_w5" => &mut r.qr_w5,
        "qr_w6" => &mut r.qr_w6,
        "qr_w7" => &mut r.qr_w7,
        "qr_w8" => &mut r.qr_w8,
        "qr_w9" => &mut r.qr_w9,
        other => panic!("no word {other} in the reduction"),
    };
    let mask = (u32::MAX >> (32 - width)) << offset;
    *w = (*w & !mask) | ((bits << offset) & mask);
}

#[cfg(test)]
mod tests;
