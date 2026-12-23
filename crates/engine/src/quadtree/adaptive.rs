//! The adaptive quadtree: which quads of the view are its leaves, and why each one stopped.
//!
//! **The tree** ([`tree`]) grows from the cells covering the view (its roots). A quad is decided from what is held of it
//! ([`Held`]): nothing yet, its centres with the copies still to come, its centres with no copy ever to come, or its
//! footprint resolve. A quad that splits has its four children decided in turn; one that stops is a leaf, and so is a
//! quad not held yet ([`Decision::Pending`]), which the planner asks for.
//!
//! **Who decides depth** (refinement policy § 0.1). In view above the screen floor the camera does: under
//! [`Floor::Trigger`] such a quad splits whatever its footprints say. At or below the floor, and off screen, the
//! criterion does: a resolved block keeps, the stop below fires, and an unresolved block splits down to
//! `MAX_REL_DEPTH`, the picture's budget or the deepest level. Off screen is adequate by definition, so a quad the view
//! does not see is never split by the camera, only by its footprints ([`Leaf::seen`]). Under [`Floor::Veto`] (prin-rs's
//! order) the criterion is read first in view above the floor too.
//!
//! **The stop** ([`Gain`], refinement policy § 2): the area exponent `alpha_area = log₂(A_coarse / A_fine) / k`, the
//! structured unresolved area of the quad's box in an ancestor `k` levels up against the quad's own, judged over two
//! levels from the grandparent where it is resolved, else one from the parent. A line reads 1, a sea 0. A quad whose
//! split showed no gain (`0 ≤ alpha_area < alpha_lo`, and its spread did not fall by `2^alpha_lo` a level either) stops
//! as [`Decision::Floor`], and so does a block unresolved with no structure in it whose spread did not fall (noise at
//! this sampling). An empty coarse box is told from a full one by its unresolved count, and a negative exponent never
//! floors. A quad with no resolved ancestor has no exponent and never floors. A block whose decode repeated
//! ([`super::resolve::repeats`]) is never kept or floored: it stops as [`Decision::F32Floor`] where the criterion
//! decides. A quad that has run out of f32 starts stops whole wherever it is ([`Held::F32Floor`]). A block none of
//! whose unresolved footprints has a finite spread (masked or non-finite copies) has no spread to judge: it is never
//! floored, and stops as [`Decision::Undetermined`] where the criterion decides.
//!
//! **The trust flag** (dd_generation_root § 3.7). A block with an untrusted footprint (`error_ratio` over
//! `refine_error_ratio_trust`) has a spread partly made of integration error, so its two-scale exponent may be the
//! integrator's and not the field's. Such a block floors only when a third scale agrees: the exponent read over each
//! span, from the grandparent and from the parent, both say Floor. Without the third scale (no resolved grandparent)
//! the stop is refused and the block splits, which acquires one. [`Tree::refused_by_trust`] lists the refusals.
//!
//! **The decision grain.** `decide` runs on blocks of `grain × grain` footprints inside each `N × N` quad: the quad
//! stays the unit of compute and storage, the block is the unit of decision. A child quad is computed where any block
//! over its quadrant splits, so a block grain of `N` is the whole quad's decision and one of `N/2` the quadrant's; a
//! quadrant no block of which splits is a leaf drawn from its parent's texels.
//!
//! **The screen floor** is `quad_px / N ≤ 1`: a quad's texels are at most one physical pixel on screen
//! ([`Camera::texel_px`]).
//!
//! **`decide`'s order** ([`decide_in`]): MaxLevel → (criterion first) Keep or Seam, Floor → in view above the floor:
//! MaxRelDepth, (veto) F32Floor, (veto) Undetermined, Split → else: MaxRelDepth → F32Floor → Undetermined → Split.
//! `Pending` and `BudgetExhausted` are set by the tree, outside `decide`. A quad with no copies to resolve is decided by
//! the camera alone ([`by_camera`]), the only place [`Decision::ScreenFloor`] comes from.
//!
//! **The stop breakdown** ([`Tree::breakdown`]) weighs each stop by the subtree it forecloses: the quads a split would
//! have reached below the leaf down to the depth cap. A Floor at level 2 forecloses far more than a leaf count says.
//!
//! Pure: the same view, policy and quads held give the same tree on every platform and in the browser.

use std::collections::BTreeMap;

use std::collections::HashSet;

use ledger::constants::{
    REFINE_ALPHA_LO, REFINE_FLOOR_SHARE, REFINE_MERGE_BAND, REFINE_STRUCTURE_MIN,
};

use super::resolve::{Counts, Footprint, QuadResolve};
use super::{pow2, QuadAddress};

/// Why a quad of the tree is where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Decision {
    /// Not held yet, or held with its copies still to come: asked for.
    Pending,
    /// Every footprint is resolved: refining does not pay.
    Keep,
    /// Every footprint is resolved but some straddle a declared chart seam: no split from their spreads.
    Seam,
    /// Split: its children are decided in turn.
    Split,
    /// With no copies to read, its texels are at most one pixel on screen.
    ScreenFloor,
    /// `MAX_REL_DEPTH` levels past the camera's.
    MaxRelDepth,
    /// The address lattice's finest level.
    MaxLevel,
    /// Every unresolved footprint has a copy whose step budget ran out (a finer step resolves it, never a finer cell),
    /// or every one has no finite spread to read.
    Undetermined,
    /// It wanted to split, and its children are finer than the picture's budget holds.
    BudgetExhausted,
    /// The split that made it showed no gain, or it is unresolved noise: going deeper re-samples it.
    Floor,
    /// Its neighbouring samples begin alike in f32, so a finer cell marches the same starts again: the whole quad's
    /// ([`Held::F32Floor`]), or a block's where the criterion decides. Terminal.
    F32Floor,
    /// Released by a merge: the live tree let it go when its parent stopped again ([`live`]). Never a leaf.
    Merged,
    /// The integrator did not resolve it: most of its unresolved footprints have a copy whose separation hit the
    /// regularised floor and a drift-suspect copy, in it and in its box one level up. Terminal: a finer cell re-samples
    /// what the integrator cannot resolve.
    IntegrationFloor,
    /// Split to keep the 2:1 balance, not because the criterion asked: a leaf beside it is two or more levels finer.
    /// Never a leaf.
    BalanceForced,
}

impl Decision {
    /// Every decision, in the order the overlay lists them.
    pub const ALL: [Self; 14] = [
        Self::Pending,
        Self::Keep,
        Self::Seam,
        Self::Split,
        Self::ScreenFloor,
        Self::MaxRelDepth,
        Self::MaxLevel,
        Self::Undetermined,
        Self::BudgetExhausted,
        Self::Floor,
        Self::F32Floor,
        Self::Merged,
        Self::IntegrationFloor,
        Self::BalanceForced,
    ];

    /// The decision's name as the overlay's label says it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Keep => "keep",
            Self::Seam => "seam",
            Self::Split => "split",
            Self::ScreenFloor => "screen floor",
            Self::MaxRelDepth => "max depth",
            Self::MaxLevel => "max level",
            Self::Undetermined => "undetermined",
            Self::BudgetExhausted => "budget",
            Self::Floor => "floor",
            Self::F32Floor => "f32 floor",
            Self::Merged => "merged",
            Self::IntegrationFloor => "integration floor",
            Self::BalanceForced => "balance",
        }
    }

    /// Which of a region's block decisions names it: a cap that stopped a split ahead of a criterion's stop, so a
    /// region the cap cut is not reported as kept.
    fn rank(self) -> u8 {
        match self {
            Self::Split => 11,
            Self::MaxLevel => 10,
            Self::BudgetExhausted => 9,
            Self::MaxRelDepth => 8,
            Self::ScreenFloor => 7,
            Self::F32Floor => 6,
            Self::Undetermined => 5,
            Self::IntegrationFloor => 4,
            Self::Floor => 3,
            Self::Seam => 2,
            Self::Keep => 1,
            Self::Pending | Self::Merged | Self::BalanceForced => 0,
        }
    }

    /// Whether the decision is a stop: neither a split, nor a quad still to come, nor one released.
    pub fn is_stop(self) -> bool {
        !matches!(
            self,
            Self::Split | Self::Pending | Self::Merged | Self::BalanceForced
        )
    }

    /// Whether the decision splits the quad: by the criterion or the camera, or for the balance.
    pub fn splits(self) -> bool {
        matches!(self, Self::Split | Self::BalanceForced)
    }

    /// Whether the 2:1 balance may split a leaf that stopped for it: a criterion's stop that a finer cell does not
    /// contradict. Don't split a terminal stop (the integration floor, Undetermined, F32Floor) or a cap: a finer cell
    /// re-samples what the integrator or the decode cannot resolve, and a cap is the depth the view allows.
    fn balances(self) -> bool {
        matches!(self, Self::Keep | Self::Seam | Self::Floor)
    }
}

/// Whether the screen floor triggers a split or only vetoes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Floor {
    /// A quad in view above the floor splits, whatever its footprints say.
    Trigger,
    /// The criterion is read first everywhere: a resolved quad is kept above the floor too.
    Veto,
}

/// What the camera shows, in the anchor plane's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The view's rectangle, `[u₀, v₀, u₁, v₁]`.
    pub view: [f64; 4],
    /// How many physical pixels the root square is across on screen.
    pub root_px: f64,
}

impl Camera {
    /// A quad's texels' size on screen in physical pixels at `level`, `N = n`: `quad_px / N`.
    pub fn texel_px(&self, level: i32, n: usize) -> f64 {
        self.root_px * pow2(-level) / n.max(1) as f64
    }

    /// The camera's level: the finest whose cell is at least the view's larger side, so a zoom in buys depth. Exact
    /// powers of two, no logarithm.
    pub fn level(&self) -> i32 {
        let side = (self.view[2] - self.view[0]).max(self.view[3] - self.view[1]);
        let deepest = QuadAddress::deepest();
        if !(side.is_finite() && side > 0.0) {
            return 0;
        }
        let mut level = 0;
        while level > -deepest && pow2(-level) < side {
            level -= 1;
        }
        while level < deepest && pow2(-(level + 1)) >= side {
            level += 1;
        }
        level
    }

    /// Whether any of the quad is in the view.
    pub fn sees(&self, address: QuadAddress) -> bool {
        let r = address.rect();
        let v = self.view;
        r[0].max(v[0]) < r[2].min(v[2]) && r[1].max(v[1]) < r[3].min(v[3])
    }
}

/// The tree's knobs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Policy {
    /// The decision grain: blocks of `grain × grain` footprints. It divides `N`; a grain that does not is `N`.
    pub grain: usize,
    /// `MAX_REL_DEPTH`: the levels past the camera's a quad may go.
    pub max_rel_depth: u32,
    /// The screen floor's rule.
    pub floor: Floor,
    /// The finest level the picture's budget holds, `None` for no budget: a child finer is `BudgetExhausted`.
    pub budget_level: Option<i32>,
    /// The area exponent's floor `alpha_lo` (`refine_alpha_lo`); 0 turns the stop off and allows full depth.
    pub alpha_lo: f64,
    /// The trust rule: an untrusted block floors only where a third scale agrees. Off, the trust flag is not read.
    pub third_scale: bool,
    /// The integration floor: a block the integrator did not resolve stops as [`Decision::IntegrationFloor`].
    pub integration_floor: bool,
    /// The 2:1 balance: a leaf the view sees two or more levels coarser than a neighbour splits
    /// ([`Decision::BalanceForced`]).
    pub balance: bool,
    /// Whether the tree may grow. Off, under memory pressure, a split none of whose quads is held yet is
    /// `BudgetExhausted`. Don't stop a split with some of its quads held, or in the live tree at the landing before: the
    /// picture would go coarser, and in play the quads' kept marches would be let go and begin again from 0.
    pub grows: bool,
}

impl Policy {
    /// The register's `alpha_lo`.
    pub fn alpha_lo() -> f64 {
        REFINE_ALPHA_LO.number()
    }

    /// The deepest level a quad under `camera` may have: `MAX_REL_DEPTH` past the camera's, the budget's, the lattice's.
    pub fn deepest(&self, camera: &Camera) -> i32 {
        let rel = i64::from(camera.level()) + i64::from(self.max_rel_depth);
        let mut d = rel.min(i64::from(QuadAddress::deepest())) as i32;
        if let Some(b) = self.budget_level {
            d = d.min(b);
        }
        d
    }
}

/// What is held of a quad.
#[derive(Clone, Copy, Debug)]
pub enum Held<'a> {
    /// Nothing.
    Not,
    /// Its centres, with its copies still to come.
    Waiting,
    /// Its centres, and no copy will come: `E = 0`, a body with no records, or copies the source refused.
    Unresolvable,
    /// Every copy, resolved.
    Resolved(&'a QuadResolve),
    /// Its centres, and it has run out of f32 starts (`crate::deep::floor`): it stops whatever its copies say, above the
    /// screen floor too. A fact of the address, so when its copies land moves no split.
    F32Floor,
}

/// A structured count read as structure only above chance (`refine_structure_min`).
fn above_chance(count: u32) -> f64 {
    let c = f64::from(count);
    if c >= REFINE_STRUCTURE_MIN.number() {
        c
    } else {
        0.0
    }
}

/// A quad's structured weight: its structured footprints, read as structure only above chance. The quantity the area
/// exponent judges, so the one a merge memory is keyed on: on a sea the unresolved count never moves while structure can
/// appear from nothing.
pub fn structured_weight(r: &QuadResolve) -> f64 {
    above_chance(r.counts.structured)
}

/// Whether a merge memory judged at structured weight `at` still stands at `now`: within `refine_merge_band` of it
/// either way, and one judged at none only while there is none. Read afresh each time, never stored as a flag. A memory
/// that does not stand lets the quad split, and the live tree drops it there.
pub fn memory_stands(at: f64, now: f64) -> bool {
    let band = REFINE_MERGE_BAND.number();
    if at <= 0.0 {
        now <= 0.0
    } else {
        now > at / band && now < at * band
    }
}

/// The median of the finite `ensemble_spread`s of `footprints`, `None` where none is finite.
fn median_spread<'a>(footprints: impl Iterator<Item = &'a Footprint>) -> Option<f64> {
    let mut v: Vec<f64> = footprints
        .map(|p| p.ensemble_spread)
        .filter(|x| x.is_finite())
        .collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    Some(if v.len() % 2 == 1 {
        v[m]
    } else {
        0.5 * (v[m - 1] + v[m])
    })
}

/// `alpha_area` over `levels` levels from a coarse box holding `unresolved` unresolved footprints, `coarse` of them
/// structure, to the quad's `fine` structured footprints. A coarse cell is `4^levels` fine cells' area, so the areas'
/// ratio is `4^levels` times the counts'. An empty box (nothing unresolved) has no gain to judge and reads `None`; a full
/// one with no structure, under a quad with none either, reads 0, noise. Don't read both as 0: any positive `alpha_lo`
/// would floor an empty mask. A box with no structure under a quad with some reads `None` too, never 0: that is the
/// limit of a negative exponent, refinement discovering structure, and 0 would floor it.
pub fn area_exponent(unresolved: usize, coarse: f64, fine: f64, levels: i32) -> Option<f64> {
    if coarse <= 0.0 {
        (unresolved > 0 && fine <= 0.0).then_some(0.0)
    } else if fine <= 0.0 {
        Some(f64::INFINITY)
    } else {
        Some(libm::log2(pow2(2 * levels) * coarse / fine) / f64::from(levels))
    }
}

/// Whether a split showed no gain at `alpha_lo = lo`: its area exponent is in `[0, lo)`, and its spread exponent, where
/// there is one, under `lo`. Don't floor a negative exponent: the children found more structure than the box held,
/// which is refinement discovering it, and `d = 2 − alpha` above 2 is no dimension in the plane.
pub fn no_gain(area: Option<f64>, spread: Option<f64>, lo: f64) -> bool {
    lo > 0.0 && area.is_some_and(|a| (0.0..lo).contains(&a)) && spread.is_none_or(|s| s < lo)
}

/// What the split that made a quad bought, per level, from an ancestor's resolve of the quad's box to the quad's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    /// `alpha_area`: `None` where the coarse box had nothing unresolved (no gain to judge) or no structure under a quad
    /// with some (structure discovered), 0 where box and quad were unresolved with no structure (noise, a full mask),
    /// `+∞` where the quad resolved all its structure.
    pub area: Option<f64>,
    /// The spread exponent: `log₂` of the ratio of the median `ensemble_spread`s, per level; `None` unless both are
    /// finite and positive.
    pub spread: Option<f64>,
}

impl Gain {
    /// The gain of the quad at `at`, resolved as `fine`, from `coarse`, the resolve of its ancestor at `from`, one or
    /// two levels up. `None` where `from` is not an ancestor of `at` that far up.
    pub fn of(
        fine: &QuadResolve,
        at: QuadAddress,
        coarse: &QuadResolve,
        from: QuadAddress,
    ) -> Option<Self> {
        Self::of_by(fine, at, coarse, from, area_exponent)
    }

    /// [`Gain::of`] with the area exponent `area`.
    fn of_by(
        fine: &QuadResolve,
        at: QuadAddress,
        coarse: &QuadResolve,
        from: QuadAddress,
        area: fn(usize, f64, f64, i32) -> Option<f64>,
    ) -> Option<Self> {
        // The child against its own box in its ancestor, not the sibling set: under the block grain a kept quadrant has
        // no child quad, so a sibling sum has gaps.
        if fine.n != coarse.n {
            return None;
        }
        let k = at.level - from.level;
        let (x, y) = box_in(at, from, coarse.n)?;
        let boxed = || coarse.region(x, y);
        let unresolved = boxed().filter(|p| p.unresolved).count();
        let coarse_structured = above_chance(boxed().filter(|p| p.structured).count() as u32);
        let fine_structured = above_chance(fine.counts.structured);
        let levels = f64::from(k);
        let area = area(unresolved, coarse_structured, fine_structured, k);
        let spread = match (
            median_spread(boxed()),
            median_spread(fine.footprints.iter()),
        ) {
            (Some(c), Some(f)) if c > 0.0 && f > 0.0 => Some(libm::log2(c / f) / levels),
            _ => None,
        };
        Some(Self { area, spread })
    }

    /// Whether the split showed no gain at `alpha_lo = lo` ([`no_gain`]).
    pub fn none(&self, lo: f64) -> bool {
        no_gain(self.area, self.spread, lo)
    }

    /// Whether the spread fell by at least `2^lo` a level.
    fn spread_falls(&self, lo: f64) -> bool {
        self.spread.is_some_and(|s| s >= lo)
    }
}

/// The texels of the quad at `at`'s box in its ancestor at `from`, one or two levels up, of `N = n`: `None` where `from`
/// is not such an ancestor or the box is under a texel.
fn box_in(at: QuadAddress, from: QuadAddress, n: usize) -> Option<([usize; 2], [usize; 2])> {
    let k = at.level - from.level;
    if !(1..=2).contains(&k) || at.parent_at(from.level) != Some(from) {
        return None;
    }
    let side = n >> k;
    if side == 0 {
        return None;
    }
    let ox = (at.i - (from.i << k)) as usize * side;
    let oy = (at.j - (from.j << k)) as usize * side;
    Some(([ox, ox + side], [oy, oy + side]))
}

/// Whether `counts` read the integrator as not resolving the block: something unresolved, and at least
/// `refine_floor_share` of it with a limited copy and as much with a drift-suspect copy.
pub fn integration_limited(counts: &Counts) -> bool {
    let share = REFINE_FLOOR_SHARE.number();
    let least = share * f64::from(counts.unresolved);
    counts.unresolved > 0
        && f64::from(counts.limited) >= least
        && f64::from(counts.suspect) >= least
}

/// Whether the quad at `address`, resolved at `n` texels, is integration-limited in its box in its parent where that
/// is resolved: the integration floor's persistence over one level.
fn persists<'a>(n: usize, address: QuadAddress, held: &dyn Fn(QuadAddress) -> Held<'a>) -> bool {
    let Some(from) = address.parent() else {
        return false;
    };
    let Held::Resolved(coarse) = held(from) else {
        return false;
    };
    let Some((x, y)) = box_in(address, from, n).filter(|_| coarse.n == n) else {
        return false;
    };
    let boxed: Vec<Footprint> = coarse.region(x, y).copied().collect();
    integration_limited(&Counts::of(&boxed))
}

/// Where a block is and what is known of the split that made its quad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Read {
    /// The view sees the region the block decides.
    pub seen: bool,
    /// The gain of the split that made the quad; `None` with no resolved ancestor.
    pub gain: Option<Gain>,
    /// The third scale: the gain from the parent, where `gain` is from the grandparent and the parent is resolved too.
    pub third: Option<Gain>,
    /// The quad's box in its parent is integration-limited too ([`integration_limited`]).
    pub persists: bool,
}

impl Read {
    /// In view, no ancestor resolved.
    pub const IN_VIEW: Self = Self {
        seen: true,
        gain: None,
        third: None,
        persists: false,
    };
}

/// Whether `gain` floors a block of `counts` at `alpha_lo = lo`: no gain, or noise (unresolved with no structure above
/// chance, its spread not falling), the noise stop read only on a box that held something unresolved.
fn floors(gain: &Gain, counts: &Counts, lo: f64) -> bool {
    let noise =
        gain.area.is_some() && above_chance(counts.structured) <= 0.0 && !gain.spread_falls(lo);
    gain.none(lo) || (lo > 0.0 && noise)
}

/// Past `MAX_REL_DEPTH` levels from the camera's.
fn past_rel_depth(level: i32, camera: &Camera, policy: &Policy) -> bool {
    i64::from(level) >= i64::from(camera.level()) + i64::from(policy.max_rel_depth)
}

/// Whether the camera wants the quad at `level` split: the view sees it and its texels are larger than a pixel.
fn above_floor(level: i32, n: usize, camera: &Camera, seen: bool) -> bool {
    seen && camera.texel_px(level, n) > 1.0
}

/// Whether the criterion, not the camera, decides a quadrant of the quad at `level`: under the veto everywhere, under
/// the trigger at or below the floor and off screen.
fn criterion_decides(level: i32, n: usize, camera: &Camera, policy: &Policy, seen: bool) -> bool {
    policy.floor == Floor::Veto || !above_floor(level, n, camera, seen)
}

/// The decision of a quad at `level` with `N = n` texels the camera alone decides: one with no copies to resolve.
/// `None` off screen: there is nothing to decide depth there. At `E = 0` nothing is ever unresolved, so reading the
/// criterion would keep the view at its roots under the veto.
pub fn by_camera(
    level: i32,
    n: usize,
    camera: &Camera,
    policy: &Policy,
    seen: bool,
) -> Option<Decision> {
    if !seen {
        None
    } else if level >= QuadAddress::deepest() {
        Some(Decision::MaxLevel)
    } else if camera.texel_px(level, n) <= 1.0 {
        Some(Decision::ScreenFloor)
    } else if past_rel_depth(level, camera, policy) {
        Some(Decision::MaxRelDepth)
    } else {
        Some(Decision::Split)
    }
}

/// The decision of a block of an in-view quad with no resolved ancestor ([`decide_in`] at [`Read::IN_VIEW`]).
pub fn decide(counts: &Counts, level: i32, n: usize, camera: &Camera, policy: &Policy) -> Decision {
    decide_in(counts, level, n, camera, policy, &Read::IN_VIEW)
}

/// The decision of a block of a quad at `level` with `N = n` texels, from its footprints' `counts`, `read` where it
/// is and what its split bought.
pub fn decide_in(
    counts: &Counts,
    level: i32,
    n: usize,
    camera: &Camera,
    policy: &Policy,
    read: &Read,
) -> Decision {
    decide_why(counts, level, n, camera, policy, read).0
}

/// [`decide_in`], and whether the trust rule refused the block a Floor.
fn decide_why(
    counts: &Counts,
    level: i32,
    n: usize,
    camera: &Camera,
    policy: &Policy,
    read: &Read,
) -> (Decision, bool) {
    if level >= QuadAddress::deepest() {
        return (Decision::MaxLevel, false);
    }
    let above = above_floor(level, n, camera, read.seen);
    let repeats = counts.repeat > 0;
    // Every unresolved footprint ran out of steps or has no finite spread. Don't test the two kinds apart: a block of
    // some of each passes both tests, and its median is then over the truncated copies alone. Don't let the median of
    // the finite spreads stand for a block with none: it reads no fall, and the noise stop would floor it.
    let blind = counts.unresolved > 0 && counts.unresolved == counts.exhausted + counts.unread;
    let mut refused = false;
    if (policy.floor == Floor::Veto || !above) && !repeats {
        if counts.unresolved == 0 {
            // A resolved block with a seam footprint stops as Seam, so the stop says why.
            let d = if counts.seam > 0 {
                Decision::Seam
            } else {
                Decision::Keep
            };
            return (d, false);
        }
        // Read before the area exponent and the trust rule: an untrusted spread is what the integration floor is for,
        // and refusing its Floor to split would re-sample what the integrator cannot resolve. Persistence over one
        // level is the plan's "stays high"; the plan is unclear here, chose one level because the parent's box is the
        // only other scale a quad has read when it is decided.
        if policy.integration_floor && !blind && read.persists && integration_limited(counts) {
            return (Decision::IntegrationFloor, false);
        }
        // A blind block is Undetermined below, never floored: its spread is over truncated or unreadable copies,
        // which says nothing about the field.
        if let Some(gain) = read.gain.filter(|_| !blind) {
            let lo = policy.alpha_lo;
            if floors(&gain, counts, lo) {
                // Don't fit a three-point least-squares slope instead: at equal spacing it is the two-level exponent
                // again. Both spans read the same fine footprints, so this checks consistency, not new evidence.
                let trusted = !policy.third_scale || counts.untrusted == 0;
                if trusted || read.third.is_some_and(|g| floors(&g, counts, lo)) {
                    return (Decision::Floor, false);
                }
                refused = true;
            }
        }
    }
    if past_rel_depth(level, camera, policy) {
        return (Decision::MaxRelDepth, refused);
    }
    // In view above the floor under the trigger the camera splits, Undetermined and F32Floor unread: a quad decided
    // while its copies were still to come splits, so stopping it once they land would make the converged tree hang
    // on when they landed.
    if above && policy.floor == Floor::Trigger {
        return (Decision::Split, refused);
    }
    if repeats {
        return (Decision::F32Floor, refused);
    }
    // A blind block stops: finer cells don't resolve it, and a block with structure past those footprints still
    // splits.
    if blind {
        return (Decision::Undetermined, refused);
    }
    (Decision::Split, refused)
}

/// The counts of `resolve`'s blocks of `grain × grain` footprints, row by row from the bottom left, `N/grain` a side.
pub fn block_counts(resolve: &QuadResolve, grain: usize) -> Vec<Counts> {
    let n = resolve.n;
    let g = effective_grain(grain, n);
    let b = n / g;
    let mut out = Vec::with_capacity(b * b);
    for by in 0..b {
        for bx in 0..b {
            let block: Vec<Footprint> = resolve
                .region([bx * g, bx * g + g], [by * g, by * g + g])
                .copied()
                .collect();
            out.push(Counts::of(&block));
        }
    }
    out
}

/// `grain` where it is at least 1 and divides `n` into an even number of blocks a side, else `n`: the whole quad.
pub fn effective_grain(grain: usize, n: usize) -> usize {
    // An odd count of blocks a side would put a middle block across two quadrants.
    if grain >= 1
        && grain <= n
        && n.is_multiple_of(grain)
        && (grain == n || (n / grain).is_multiple_of(2))
    {
        grain
    } else {
        n.max(1)
    }
}

/// One region of the picture: a quad drawn whole, or a quadrant of one whose other quadrants split.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    /// The region: the quad itself, or the quadrant's cell one level finer.
    pub cell: QuadAddress,
    /// The quad whose texels the region shows.
    pub from: QuadAddress,
    /// Why it stopped.
    pub decision: Decision,
    /// `P_complexity` of a pending leaf: the share of unresolved footprints over it in the quad it was split from, 0
    /// where nothing is known.
    pub complexity: f64,
    /// The view sees the region: an unseen leaf is the criterion's depth off screen, never drawn.
    pub seen: bool,
}

/// One quad of the tree, held or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub address: QuadAddress,
    /// Split where any quadrant split, else the quad's stop.
    pub decision: Decision,
}

/// One stop reason of a tree's breakdown ([`Tree::breakdown`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub decision: Decision,
    /// The leaves that stopped for it.
    pub leaves: usize,
    /// The quads the leaves' subtrees would have held down to the depth cap: what the stop forecloses.
    pub foreclosed: f64,
    /// The leaves' share of the area of every stopped leaf.
    pub area: f64,
}

/// The tree of a view: every quad decided and the regions the picture is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    /// Roots first, then depth first, children bottom row first.
    pub nodes: Vec<Node>,
    pub leaves: Vec<Leaf>,
    /// The quads a standing merge memory floored: a split their own criterion gave turned to `Floor`.
    pub floored_by_memory: Vec<QuadAddress>,
    /// The quads with a block the trust rule refused a Floor: untrusted, with no third scale agreeing.
    pub refused_by_trust: Vec<QuadAddress>,
    /// The quads the 2:1 balance made: a child of a leaf it split, which the criterion did not ask for.
    pub balance_forced: Vec<QuadAddress>,
    /// The quads whose split waits for memory ([`Policy::grows`]).
    pub held_back: Vec<QuadAddress>,
}

impl Tree {
    /// The quads to ask for: each pending leaf's, highest `P_complexity` first, then in the tree's order.
    pub fn pending(&self) -> Vec<(QuadAddress, f64)> {
        let mut out: Vec<(QuadAddress, f64)> = self
            .leaves
            .iter()
            .filter(|l| l.decision == Decision::Pending)
            .map(|l| (l.from, l.complexity))
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    /// The quads the picture shows texels of, each once, in the tree's order: those of the leaves the view sees.
    pub fn drawn(&self) -> Vec<QuadAddress> {
        Self::once(self.leaves.iter().filter(|l| l.seen))
    }

    /// The quads only unseen leaves need, each once, in the tree's order: the criterion's depth off screen, asked for
    /// after the picture's.
    pub fn beyond(&self) -> Vec<QuadAddress> {
        let drawn = self.drawn();
        Self::once(self.leaves.iter().filter(|l| !l.seen))
            .into_iter()
            .filter(|a| !drawn.contains(a))
            .collect()
    }

    fn once<'a>(leaves: impl Iterator<Item = &'a Leaf>) -> Vec<QuadAddress> {
        let mut out: Vec<QuadAddress> = Vec::new();
        for l in leaves {
            if !out.contains(&l.from) {
                out.push(l.from);
            }
        }
        out
    }

    /// The finest level a leaf the view sees shows texels of.
    pub fn finest(&self) -> Option<i32> {
        self.leaves
            .iter()
            .filter(|l| l.seen)
            .map(|l| l.from.level)
            .max()
    }

    /// How many leaves stopped for each reason.
    pub fn stops(&self) -> BTreeMap<Decision, usize> {
        let mut out = BTreeMap::new();
        for l in &self.leaves {
            *out.entry(l.decision).or_insert(0) += 1;
        }
        out
    }

    /// The stops weighed by the subtree each forecloses, the most foreclosing first. A leaf at level `ℓ` stopped above
    /// `deepest` forecloses the `Σ_{k=1}^{deepest−ℓ} 4^k` quads below it; one at the cap forecloses none. Pending and
    /// split leaves are not stops, and off-screen leaves are not counted.
    pub fn breakdown(&self, deepest: i32) -> Vec<Stop> {
        let mut by: BTreeMap<Decision, Stop> = BTreeMap::new();
        let mut area = 0.0;
        // Only what the view sees: the readout sits over the picture.
        for l in self
            .leaves
            .iter()
            .filter(|l| l.seen && l.decision.is_stop())
        {
            let below = deepest.saturating_sub(l.cell.level).max(0);
            // Σ_{k=1}^{below} 4^k = (4^{below+1} − 4) / 3.
            let foreclosed = (pow2(2 * (below + 1)) - 4.0) / 3.0;
            let cell = pow2(-2 * l.cell.level);
            area += cell;
            let s = by.entry(l.decision).or_insert(Stop {
                decision: l.decision,
                leaves: 0,
                foreclosed: 0.0,
                area: 0.0,
            });
            s.leaves += 1;
            s.foreclosed += foreclosed;
            s.area += cell;
        }
        let mut out: Vec<Stop> = by
            .into_values()
            .map(|s| Stop {
                area: if area > 0.0 { s.area / area } else { 0.0 },
                ..s
            })
            .collect();
        out.sort_by(|a, b| b.foreclosed.total_cmp(&a.foreclosed));
        out
    }

    /// Whether the picture is converged: no leaf the view sees pending. Off screen the criterion's depth is asked for
    /// as the picture's budget allows, and never holds the picture unconverged.
    pub fn converged(&self) -> bool {
        self.leaves
            .iter()
            .all(|l| !l.seen || l.decision != Decision::Pending)
    }
}

/// The quadrant (0..4, bottom row first) of the block `(bx, by)` of `b` a side, `None` where one block is the quad.
fn quadrant_of(bx: usize, by: usize, b: usize) -> Option<usize> {
    (b >= 2).then(|| (by / (b / 2)) * 2 + bx / (b / 2))
}

/// The tree over `roots` (cells the view's cover holds) of quads of `N = n` texels, each decided from `held`.
pub fn tree<'a>(
    roots: &[QuadAddress],
    n: usize,
    held: &dyn Fn(QuadAddress) -> Held<'a>,
    camera: &Camera,
    policy: &Policy,
) -> Tree {
    remembering(roots, n, held, camera, policy, &|_, _| false, &|_| false)
}

/// [`tree`] with the live tree's merge memories: `stands(a, r)` is whether the quad at `a`, resolved as `r`, was merged
/// back for no gain and its memory still stands ([`live`]). Where it does, a quadrant the criterion would split is
/// `Floor`. `had(a)` is whether the live tree holds the quad at `a` already, at whatever landing: a split into those is
/// no growth ([`Policy::grows`]).
pub fn remembering<'a>(
    roots: &[QuadAddress],
    n: usize,
    held: &dyn Fn(QuadAddress) -> Held<'a>,
    camera: &Camera,
    policy: &Policy,
    stands: &dyn Fn(QuadAddress, &QuadResolve) -> bool,
    had: &dyn Fn(QuadAddress) -> bool,
) -> Tree {
    let deepest = policy.deepest(camera);
    let mut forced = HashSet::new();
    // Each round splits the leaves two or more levels coarser than a neighbour, which can leave their children two
    // under a neighbour of theirs: to a fixed point, which comes since only cells above `deepest` are ever added.
    loop {
        let at = Look {
            n,
            held,
            camera,
            policy,
            stands,
            had,
            forced: &forced,
        };
        let mut t = Tree::default();
        for &root in roots {
            if camera.sees(root) {
                descend(&mut t, root, 0.0, &at);
            }
        }
        if !policy.balance {
            return t;
        }
        let want: Vec<QuadAddress> = unbalanced(&t, deepest)
            .into_iter()
            .filter(|a| !forced.contains(a))
            .collect();
        if want.is_empty() {
            return t;
        }
        forced.extend(want);
    }
}

/// The cells of the leaves the view sees that are two or more levels coarser than a leaf beside them across an edge,
/// stopped where the balance may split them ([`Decision::balances`]) and above `deepest`.
pub fn unbalanced(t: &Tree, deepest: i32) -> Vec<QuadAddress> {
    let cells: std::collections::HashMap<QuadAddress, Decision> = t
        .leaves
        .iter()
        .filter(|l| l.seen)
        .map(|l| (l.cell, l.decision))
        .collect();
    let Some(coarsest) = cells.keys().map(|a| a.level).min() else {
        return Vec::new();
    };
    let mut want = Vec::new();
    for fine in cells.keys() {
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            // The leaf over the cell beside `fine`: the same level or coarser, found by walking up. One finer is
            // never what holds it, since that is inside the cell beside.
            let mut at = QuadAddress {
                level: fine.level,
                i: fine.i + di,
                j: fine.j + dj,
            };
            while at.level >= coarsest {
                if let Some(&d) = cells.get(&at) {
                    if at.level + 1 < fine.level && at.level < deepest && d.balances() {
                        want.push(at);
                    }
                    break;
                }
                let Some(up) = at.parent() else { break };
                at = up;
            }
        }
    }
    want.sort_by_key(|a| (a.level, a.j, a.i));
    want.dedup();
    want
}

/// What a descent reads: the quads held, the camera, the policy and the merge memories.
struct Look<'a, 'h> {
    n: usize,
    held: &'h dyn Fn(QuadAddress) -> Held<'a>,
    camera: &'h Camera,
    policy: &'h Policy,
    stands: &'h dyn Fn(QuadAddress, &QuadResolve) -> bool,
    had: &'h dyn Fn(QuadAddress) -> bool,
    /// The cells the 2:1 balance splits: a leaf's cell, a whole quad's or a quadrant's.
    forced: &'h HashSet<QuadAddress>,
}

/// The gain of the split that made the quad at `address`, resolved as `r`: from its grandparent where that is resolved
/// (two levels, whose cells split cleanly at the parent's midlines), else from its parent. Second, the third scale: the
/// gain from the parent too, where the first is the grandparent's.
fn gain_of<'a>(
    r: &QuadResolve,
    address: QuadAddress,
    held: &dyn Fn(QuadAddress) -> Held<'a>,
) -> (Option<Gain>, Option<Gain>) {
    let from = |k: i32| {
        let from = address.parent_at(address.level - k)?;
        match held(from) {
            Held::Resolved(c) => Gain::of(r, address, c, from),
            _ => None,
        }
    };
    // No resolved ancestor, no exponent, so no Floor: the bootstrap levels split blind.
    match (from(2), from(1)) {
        (Some(g), third) => (Some(g), third),
        (None, g) => (g, None),
    }
}

fn descend(t: &mut Tree, address: QuadAddress, complexity: f64, at: &Look) {
    let Look {
        n,
        held,
        camera,
        policy,
        stands,
        had,
        forced,
    } = *at;
    let seen = camera.sees(address);
    let whole = |t: &mut Tree, decision: Decision, complexity: f64| {
        t.nodes.push(Node { address, decision });
        t.leaves.push(Leaf {
            cell: address,
            from: address,
            decision,
            complexity,
            seen,
        });
    };
    let children = address.children();
    let child_seen = |k: usize| children.is_some_and(|c| camera.sees(c[k]));
    // Each quadrant's decision, `None` where nothing decides it (off screen with nothing to read), and its share of
    // unresolved footprints.
    let level = address.level;
    let quadrants: [(Option<Decision>, f64); 4] = match held(address) {
        Held::Not => return whole(t, Decision::Pending, complexity),
        Held::F32Floor => return whole(t, Decision::F32Floor, complexity),
        Held::Waiting if policy.floor == Floor::Veto => {
            return whole(t, Decision::Pending, complexity)
        }
        // The camera splits a quad in view above the floor before its copies land; elsewhere the criterion decides,
        // so it waits for them.
        Held::Waiting => std::array::from_fn(|k| {
            let d = if above_floor(level, n, camera, child_seen(k)) {
                by_camera(level, n, camera, policy, true)
            } else {
                Some(Decision::Pending)
            };
            (d, complexity)
        }),
        Held::Unresolvable => std::array::from_fn(|k| {
            (
                by_camera(level, n, camera, policy, child_seen(k)),
                complexity,
            )
        }),
        Held::Resolved(r) => {
            let (gain, third) = gain_of(r, address, held);
            let persists = policy.integration_floor && persists(n, address, held);
            let mut refused = [false; 4];
            let counts = block_counts(r, policy.grain);
            let b = n / effective_grain(policy.grain, n);
            let mut q = [(Some(Decision::Pending), 0.0); 4];
            let mut unresolved = [0u32; 4];
            let mut footprints = [0u32; 4];
            for (k, c) in counts.iter().enumerate() {
                let at: Vec<usize> = match quadrant_of(k % b, k / b, b) {
                    Some(at) => vec![at],
                    None => vec![0, 1, 2, 3],
                };
                for at in at {
                    let read = Read {
                        seen: child_seen(at),
                        gain,
                        third,
                        persists,
                    };
                    let (d, r) = decide_why(c, level, n, camera, policy, &read);
                    refused[at] |= r;
                    if q[at].0.is_none_or(|old| d.rank() > old.rank()) {
                        q[at].0 = Some(d);
                    }
                    unresolved[at] += c.unresolved;
                    footprints[at] += c.footprints;
                }
            }
            for k in 0..4 {
                q[k].1 = f64::from(unresolved[k]) / f64::from(footprints[k].max(1));
            }
            if refused.contains(&true) {
                t.refused_by_trust.push(address);
            }
            // A parent merged back for no gain is not split into the same children again while its memory stands. Don't
            // floor a quadrant the trust rule refused a Floor: the memory is keyed on structured weight alone, so it
            // still stands when the landing's footprints turn untrusted, and the refusal is the newer evidence.
            if stands(address, r) {
                let mut floored = false;
                for (k, quadrant) in q.iter_mut().enumerate() {
                    if quadrant.0 == Some(Decision::Split)
                        && !refused[k]
                        && criterion_decides(level, n, camera, policy, child_seen(k))
                    {
                        quadrant.0 = Some(Decision::Floor);
                        floored = true;
                    }
                }
                if floored {
                    t.floored_by_memory.push(address);
                }
            }
            q
        }
    };
    // A quad whose split the picture's budget does not hold is one leaf, its quadrants drawn from it whole: don't
    // leave four quadrant leaves of one quad, the overlay would show a split that did not happen.
    let over_budget = policy
        .budget_level
        .is_some_and(|deepest| level + 1 > deepest);
    let held_back = !policy.grows
        && !over_budget
        && children.is_some_and(|c| c.iter().all(|&c| matches!(held(c), Held::Not) && !had(c)));
    if held_back
        && (forced.contains(&address) || quadrants.iter().any(|q| q.0 == Some(Decision::Split)))
    {
        t.held_back.push(address);
    }
    let quadrants = quadrants.map(|(d, share)| match d {
        Some(Decision::Split) if over_budget || held_back => {
            (Some(Decision::BudgetExhausted), share)
        }
        d => (d, share),
    });
    // The balance splits a whole leaf's cell (its four quadrants) or a quadrant's, after the criterion and never in its
    // place: it only adds.
    let by_criterion = quadrants.iter().any(|q| q.0 == Some(Decision::Split));
    let mut balanced = [false; 4];
    let quadrants: [(Option<Decision>, f64); 4] = std::array::from_fn(|k| match quadrants[k] {
        (Some(d), share)
            if d.balances()
                && !held_back
                && level < policy.deepest(camera)
                && (forced.contains(&address)
                    || children.is_some_and(|c| forced.contains(&c[k]))) =>
        {
            balanced[k] = true;
            (Some(Decision::Split), share)
        }
        q => q,
    });
    if quadrants.iter().all(|q| q.0 != Some(Decision::Split)) {
        let stop = quadrants
            .iter()
            .filter_map(|q| q.0)
            .max_by_key(|d| d.rank())
            .unwrap_or(Decision::Keep);
        return whole(t, stop, complexity);
    }
    t.nodes.push(Node {
        address,
        decision: if by_criterion {
            Decision::Split
        } else {
            Decision::BalanceForced
        },
    });
    let Some(children) = children else {
        return;
    };
    for (k, child) in children.into_iter().enumerate() {
        if balanced[k] {
            t.balance_forced.push(child);
        }
        match quadrants[k] {
            (Some(Decision::Split), share) => descend(t, child, share, at),
            (Some(d), share) => t.leaves.push(Leaf {
                cell: child,
                from: address,
                decision: d,
                complexity: share,
                seen: camera.sees(child),
            }),
            (None, _) => {}
        }
    }
}

pub mod live;

#[cfg(test)]
mod tests;
