//! The adaptive quadtree: which quads of the view are its leaves, and why each one stopped.
//!
//! **The tree** ([`tree`]) grows from the cells covering the view (its roots). A quad is decided from what is held of it
//! ([`Held`]): nothing yet, its centres with the copies still to come, its centres with no copy ever to come, or its
//! footprint resolve. A quad that splits has its four children decided in turn; one that stops is a leaf, and so is a
//! quad not held yet ([`Decision::Pending`]), which the planner asks for. A child the view does not see is never
//! descended into: off screen, depth is later work.
//!
//! **The decision grain.** `decide` runs on blocks of `grain × grain` footprints inside each `N × N` quad: the quad
//! stays the unit of compute and storage, the block is the unit of decision. A child quad is computed where any block
//! over its quadrant splits, so a block grain of `N` is the whole quad's decision and one of `N/2` the quadrant's; a
//! quadrant no block of which splits is a leaf drawn from its parent's texels.
//!
//! **The screen floor** is `quad_px / N ≤ 1`: a quad's texels are at most one physical pixel on screen
//! ([`Camera::texel_px`]). Under [`Floor::Trigger`] a quad the view sees splits until its texels reach the floor,
//! whatever its footprints say, exhausted ones included; the criterion's resolves only weigh the planner's order. Under
//! [`Floor::Veto`] (prin-rs's order) a resolved quad is kept first and the floor only stops a quad that wanted to split.
//!
//! **`decide`'s order** ([`decide`]): MaxLevel → (veto) Keep or Seam → ScreenFloor → MaxRelDepth → (veto)
//! Undetermined → Split. `Pending` and `BudgetExhausted` are set by the tree, outside `decide`. A quad with no copies to
//! resolve is decided by the camera alone ([`by_camera`]).
//!
//! Pure: the same view, policy and quads held give the same tree on every platform and in the browser.

use std::collections::BTreeMap;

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
    /// Its texels are at most one pixel on screen.
    ScreenFloor,
    /// `MAX_REL_DEPTH` levels past the camera's.
    MaxRelDepth,
    /// The address lattice's finest level.
    MaxLevel,
    /// Every unresolved footprint has a copy whose step budget ran out: a finer step resolves it, never a finer cell.
    Undetermined,
    /// It wanted to split, and its children are finer than the picture's budget holds.
    BudgetExhausted,
}

impl Decision {
    /// Every decision, in the order the overlay lists them.
    pub const ALL: [Self; 9] = [
        Self::Pending,
        Self::Keep,
        Self::Seam,
        Self::Split,
        Self::ScreenFloor,
        Self::MaxRelDepth,
        Self::MaxLevel,
        Self::Undetermined,
        Self::BudgetExhausted,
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
        }
    }

    /// Which of a region's block decisions names it: a cap that stopped a split ahead of a criterion's stop, so a
    /// region the floor cut is not reported as kept.
    fn rank(self) -> u8 {
        match self {
            Self::Split => 8,
            Self::MaxLevel => 7,
            Self::BudgetExhausted => 6,
            Self::MaxRelDepth => 5,
            Self::ScreenFloor => 4,
            Self::Undetermined => 3,
            Self::Seam => 2,
            Self::Keep => 1,
            Self::Pending => 0,
        }
    }
}

/// Whether the screen floor triggers a split or only vetoes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Floor {
    /// A quad the view sees splits down to one pixel a texel, whatever its footprints say.
    Trigger,
    /// A resolved quad is kept before the floor is read: the floor stops only a quad that wanted to split.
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
}

/// A stop by the camera, or `None` where the camera lets the quad split: MaxLevel, ScreenFloor, MaxRelDepth.
fn camera_stop(level: i32, n: usize, camera: &Camera, policy: &Policy) -> Option<Decision> {
    if level >= QuadAddress::deepest() {
        Some(Decision::MaxLevel)
    } else if camera.texel_px(level, n) <= 1.0 {
        Some(Decision::ScreenFloor)
    } else if i64::from(level) >= i64::from(camera.level()) + i64::from(policy.max_rel_depth) {
        Some(Decision::MaxRelDepth)
    } else {
        None
    }
}

/// The decision of a quad at `level` with `N = n` texels the camera alone decides: one with no copies to resolve. At
/// `E = 0` nothing is ever unresolved, so reading the criterion would keep the view at its roots under the veto.
pub fn by_camera(level: i32, n: usize, camera: &Camera, policy: &Policy) -> Decision {
    camera_stop(level, n, camera, policy).unwrap_or(Decision::Split)
}

/// The decision of a block of a quad at `level` with `N = n` texels, from its footprints' `counts`.
pub fn decide(counts: &Counts, level: i32, n: usize, camera: &Camera, policy: &Policy) -> Decision {
    if level >= QuadAddress::deepest() {
        return Decision::MaxLevel;
    }
    if policy.floor == Floor::Veto && counts.unresolved == 0 {
        // A resolved block with a seam footprint stops as Seam, so the stop says why.
        return if counts.seam > 0 {
            Decision::Seam
        } else {
            Decision::Keep
        };
    }
    if let Some(stop) = camera_stop(level, n, camera, policy) {
        return stop;
    }
    // Under the veto a block whose every unresolved footprint ran out of steps stops: finer cells don't resolve it, and
    // a block with structure past its exhausted footprints still splits. Don't read it under the trigger: a quad first
    // decided while its copies were still to come splits, so the converged tree would hang on when the copies landed.
    if policy.floor == Floor::Veto && counts.unresolved > 0 && counts.unresolved == counts.exhausted
    {
        return Decision::Undetermined;
    }
    Decision::Split
}

/// The counts of `resolve`'s blocks of `grain × grain` footprints, row by row from the bottom left, `N/grain` a side.
pub fn block_counts(resolve: &QuadResolve, grain: usize) -> Vec<Counts> {
    let n = resolve.n;
    let g = effective_grain(grain, n);
    let b = n / g;
    let mut out = Vec::with_capacity(b * b);
    for by in 0..b {
        for bx in 0..b {
            let block: Vec<Footprint> = (0..g)
                .flat_map(|y| (0..g).map(move |x| (bx * g + x, by * g + y)))
                .filter_map(|(x, y)| resolve.at(x, y).copied())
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
}

/// One quad of the tree, held or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub address: QuadAddress,
    /// Split where any quadrant split, else the quad's stop.
    pub decision: Decision,
}

/// The tree of a view: every quad decided and the regions the picture is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    /// Roots first, then depth first, children bottom row first.
    pub nodes: Vec<Node>,
    pub leaves: Vec<Leaf>,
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

    /// The quads the picture shows texels of, each once, in the tree's order.
    pub fn drawn(&self) -> Vec<QuadAddress> {
        let mut out: Vec<QuadAddress> = Vec::new();
        for l in &self.leaves {
            if !out.contains(&l.from) {
                out.push(l.from);
            }
        }
        out
    }

    /// The finest level a leaf shows texels of.
    pub fn finest(&self) -> Option<i32> {
        self.leaves.iter().map(|l| l.from.level).max()
    }

    /// How many leaves stopped for each reason.
    pub fn stops(&self) -> BTreeMap<Decision, usize> {
        let mut out = BTreeMap::new();
        for l in &self.leaves {
            *out.entry(l.decision).or_insert(0) += 1;
        }
        out
    }

    /// Whether the tree is converged: no leaf pending.
    pub fn converged(&self) -> bool {
        self.leaves.iter().all(|l| l.decision != Decision::Pending)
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
    let mut t = Tree::default();
    for &root in roots {
        descend(&mut t, root, 0.0, n, held, camera, policy);
    }
    t
}

fn descend<'a>(
    t: &mut Tree,
    address: QuadAddress,
    complexity: f64,
    n: usize,
    held: &dyn Fn(QuadAddress) -> Held<'a>,
    camera: &Camera,
    policy: &Policy,
) {
    if !camera.sees(address) {
        return;
    }
    let whole = |t: &mut Tree, decision: Decision, complexity: f64| {
        t.nodes.push(Node { address, decision });
        t.leaves.push(Leaf {
            cell: address,
            from: address,
            decision,
            complexity,
        });
    };
    // Each quadrant's decision, and its share of unresolved footprints.
    let quadrants: [(Decision, f64); 4] = match held(address) {
        Held::Not => return whole(t, Decision::Pending, complexity),
        Held::Waiting if policy.floor == Floor::Veto => {
            return whole(t, Decision::Pending, complexity)
        }
        Held::Waiting | Held::Unresolvable => {
            [(by_camera(address.level, n, camera, policy), complexity); 4]
        }
        Held::Resolved(r) => {
            let counts = block_counts(r, policy.grain);
            let b = n / effective_grain(policy.grain, n);
            let mut q = [(Decision::Pending, 0.0); 4];
            let mut unresolved = [0u32; 4];
            let mut footprints = [0u32; 4];
            for (k, c) in counts.iter().enumerate() {
                let d = decide(c, address.level, n, camera, policy);
                let at: Vec<usize> = match quadrant_of(k % b, k / b, b) {
                    Some(at) => vec![at],
                    None => vec![0, 1, 2, 3],
                };
                for at in at {
                    if d.rank() > q[at].0.rank() {
                        q[at].0 = d;
                    }
                    unresolved[at] += c.unresolved;
                    footprints[at] += c.footprints;
                }
            }
            for k in 0..4 {
                q[k].1 = f64::from(unresolved[k]) / f64::from(footprints[k].max(1));
            }
            q
        }
    };
    // A quad whose split the picture's budget does not hold is one leaf, its quadrants drawn from it whole: don't
    // leave four quadrant leaves of one quad, the overlay would show a split that did not happen.
    let over_budget = policy
        .budget_level
        .is_some_and(|deepest| address.level + 1 > deepest);
    let quadrants = quadrants.map(|(d, share)| match d {
        Decision::Split if over_budget => (Decision::BudgetExhausted, share),
        d => (d, share),
    });
    if quadrants.iter().all(|q| q.0 != Decision::Split) {
        let stop = quadrants
            .iter()
            .map(|q| q.0)
            .max_by_key(|d| d.rank())
            .unwrap_or(Decision::Keep);
        return whole(t, stop, complexity);
    }
    t.nodes.push(Node {
        address,
        decision: Decision::Split,
    });
    let Some(children) = address.children() else {
        return;
    };
    for (k, child) in children.into_iter().enumerate() {
        let (d, share) = quadrants[k];
        if d == Decision::Split {
            descend(t, child, share, n, held, camera, policy);
        } else if camera.sees(child) {
            t.leaves.push(Leaf {
                cell: child,
                from: address,
                decision: d,
                complexity: share,
            });
        }
    }
}

#[cfg(test)]
mod tests;
