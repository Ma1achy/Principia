//! The live tree: the adaptive tree held from one boundary of the playhead to the next, so it coarsens as well as grows
//! (refinement policy § 3).
//!
//! [`super::tree`] is decided afresh from what is held at one landing. So a parent that has become resolved at a later
//! boundary already reads Keep and its children drop out of the tree, and a leaf a cap stopped is decided again like any
//! other: nothing is terminal. What one landing cannot say is what the tree held before. [`Live`] keeps it:
//!
//! - **The resident quads**: the quads of the last pass's tree, and those of earlier passes still hidden under a quad
//!   not yet held at this landing (a quad is decided top-down, so after a move of the playhead its children wait for
//!   it). A quad leaves when the region over it is decided as a stop. Under Keep, Seam or Floor, or under a parent
//!   whose merge memory stands, it is **released by a merge** ([`super::Decision::Merged`]); under a cap, the budget or
//!   an unreadable block it is only dropped. Resident is counted apart from computed: every quad the tree has taken in
//!   once held, a quad taken in again after a merge counted again.
//! - **The no-gain merge.** A parent whose child quads are all leaves that stopped as `Floor` by their own criterion,
//!   where it decides, is merged back at the next pass: it stops as `Floor` and its children are released. A child
//!   floored by its own merge memory is no evidence: its own split showed gain.
//! - **The merge memory**: the parent's structured weight when it was merged for no gain
//!   ([`super::structured_weight`]). While the weight stays in the band ([`super::memory_stands`]) the parent is not
//!   split into the same children again; past it the region has changed and the parent is decided afresh. There is no
//!   expiry flag and no clock: whether it stands is read from the weight at each pass. A memory is dropped when its
//!   parent splits again, resolves (Keep, Seam), or is released, never because it was not read: a parent not yet held
//!   at a new landing keeps it, and so does one whose whole stop is a quadrant that outranks Floor.
//!
//! The plan is unclear here; chose the parent's merge on its child quads' own Floor, not prin-rs's exponent of the parent
//! against its children's sum, because Principia's stop reads each child against its own box in an ancestor
//! ([`super::Gain`]). Under the block grain a parent may have fewer than four child quads (the other quadrants are
//! leaves drawn from it); it merges when every child quad it has is a Floor leaf.
//!
//! There is no latch: each boundary's decision reads that boundary's resolves alone.

use std::collections::{HashMap, HashSet};

use super::{
    criterion_decides, memory_stands, remembering, structured_weight, Camera, Decision, Held, Node,
    Policy, Tree,
};
use crate::quadtree::resolve::QuadResolve;
use crate::quadtree::QuadAddress;

/// The live tree's counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// The quads the tree holds now.
    pub resident: usize,
    /// Every quad the tree has taken in once held: what was computed for it. A quad that left with the view and comes
    /// back is counted again, though a cache may hold it.
    pub computed: usize,
    /// The quads released by merges: under a stop that found the region resolved or without gain (Keep, Seam, Floor).
    pub merged: usize,
}

/// One pass of the live tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pass {
    /// The tree the view is drawn from.
    pub tree: Tree,
    /// The counts after the pass.
    pub counts: Counts,
    /// The quads taken in this pass.
    pub taken: Vec<QuadAddress>,
    /// The quads released by merges this pass, each [`Decision::Merged`].
    pub released: Vec<Node>,
    /// The quads let go otherwise this pass: under a stop that is not a merge, or with the view.
    pub dropped: Vec<QuadAddress>,
    /// The parents newly remembered as merged for no gain: the next pass merges them.
    pub remembered: Vec<QuadAddress>,
}

impl Pass {
    /// Whether the pass changed nothing: no quad taken in, released or dropped, and no merge newly remembered. Don't
    /// leave the memory out: children already resident that first read Floor change no quad, and the merge comes only
    /// at the next pass.
    pub fn still(&self) -> bool {
        self.taken.is_empty()
            && self.released.is_empty()
            && self.dropped.is_empty()
            && self.remembered.is_empty()
    }
}

/// Which of the live tree's rules hold. Every one does in the shipped tree; a test's control turns one off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rules {
    /// Quads are released when the region over them stops. Off: the running union, the tree only grows.
    pub merge: bool,
    /// The merge memory lasts until its parent splits, resolves or leaves. Off: it lasts one pass, so a parent is merged
    /// and split again in turn.
    pub memory: bool,
    /// A leaf stopped by a cap is decided again at every pass. Off: a capped leaf is never released.
    pub caps_retested: bool,
    /// A memory whose parent is not decided this pass (not yet held at a new landing) is kept. Off: dropped.
    pub hidden_memory: bool,
    /// A memory stands while its parent stops as anything but Keep or Seam. Off: only while it stops as Floor, so a
    /// parent whose other quadrants outrank Floor (Undetermined, Collapsed) loses it and splits again.
    pub memory_past_floor: bool,
    /// A newly remembered merge is a change of the pass. Off: a pass that only remembers reads still.
    pub remembering_moves: bool,
    /// The memory is keyed on the structured weight. Off: on the unresolved count, which a sea never moves.
    pub structured_key: bool,
    /// Only a child's own Floor shows its parent's split bought nothing. Off: a Floor its memory made counts too, and
    /// a merge climbs the tree.
    pub own_floor_only: bool,
    /// A parent the trust rule refused a Floor is never remembered as a merge. Off: it is, the memory cannot floor the
    /// refused quadrants, and the parent splits and is remembered afresh at every pass.
    pub refusals_unremembered: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            merge: true,
            memory: true,
            caps_retested: true,
            hidden_memory: true,
            memory_past_floor: true,
            remembering_moves: true,
            structured_key: true,
            own_floor_only: true,
            refusals_unremembered: true,
        }
    }
}

/// The live tree's state between passes.
#[derive(Clone, Debug, Default)]
pub struct Live {
    rules: Rules,
    resident: HashSet<QuadAddress>,
    /// The quads asked for and never yet held, of this pass's tree or an earlier one's, not under a stop: their marches
    /// may have begun.
    begun: HashSet<QuadAddress>,
    memory: HashMap<QuadAddress, f64>,
    merged_back: HashSet<QuadAddress>,
    capped: HashSet<QuadAddress>,
    counts: Counts,
}

/// Where a resident quad stands in a pass's tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    /// A quad of the tree.
    Held,
    /// Under a quad or quadrant still to come: not decided this pass.
    Hidden,
    /// Under a stop: released, by a merge where the stop is one (Keep, Seam, Floor).
    Released { merge: bool },
    /// Under no root the view sees: it left with the view, not by a merge.
    Departed,
}

/// The tree's quads and quadrant leaves, for looking up where an address stands.
struct Index {
    nodes: HashMap<QuadAddress, Decision>,
    /// Each quadrant leaf's decision, by its cell.
    quadrants: HashMap<QuadAddress, Decision>,
}

impl Index {
    fn of(tree: &Tree) -> Self {
        Self {
            nodes: tree.nodes.iter().map(|n| (n.address, n.decision)).collect(),
            quadrants: tree
                .leaves
                .iter()
                .filter(|l| l.cell != l.from)
                .map(|l| (l.cell, l.decision))
                .collect(),
        }
    }

    fn status(&self, a: QuadAddress) -> Status {
        if self.nodes.contains_key(&a) {
            return Status::Held;
        }
        let mut at = a;
        loop {
            if let Some(&d) = self.quadrants.get(&at) {
                return Self::under(d);
            }
            let Some(up) = at.parent() else {
                return Status::Departed;
            };
            if let Some(&d) = self.nodes.get(&up) {
                // A split node with no leaf over `at` (a quadrant off screen, decided by nothing) holds nothing there.
                return if d.splits() {
                    Status::Departed
                } else {
                    Self::under(d)
                };
            }
            at = up;
        }
    }

    fn under(d: Decision) -> Status {
        match d {
            Decision::Pending => Status::Hidden,
            // Don't count a release under a cap, the budget or an unreadable block as a merge: the region was not found
            // resolved or without gain, only stopped for now.
            Decision::Keep | Decision::Seam | Decision::Floor => Status::Released { merge: true },
            _ => Status::Released { merge: false },
        }
    }

    /// The tree's quad or quadrant leaf over `a`: the cell a released quad was merged into.
    fn over(&self, a: QuadAddress) -> Option<QuadAddress> {
        let mut at = a;
        loop {
            if self.quadrants.contains_key(&at) || self.nodes.contains_key(&at) {
                return Some(at);
            }
            at = at.parent()?;
        }
    }
}

fn capped(d: Decision) -> bool {
    matches!(
        d,
        Decision::ScreenFloor | Decision::MaxRelDepth | Decision::MaxLevel
    )
}

fn sorted(mut v: Vec<QuadAddress>) -> Vec<QuadAddress> {
    v.sort_by_key(|a| (a.level, a.j, a.i));
    v
}

impl Live {
    /// A live tree holding nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// A live tree under `rules`: a test's control.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn with_rules(rules: Rules) -> Self {
        Self {
            rules,
            ..Self::default()
        }
    }

    /// What a merge memory is keyed on.
    fn key(&self) -> fn(&QuadResolve) -> f64 {
        if self.rules.structured_key {
            structured_weight
        } else {
            |r| f64::from(r.counts.unresolved)
        }
    }

    /// The counts so far.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// The quads whose marches the tree still has a use for: the resident ones, and those asked for whose region is still
    /// to be decided. After a move of the playhead most are hidden under a quad still to come, and are asked for once it
    /// lands.
    pub fn marches(&self) -> Vec<QuadAddress> {
        sorted(self.resident.union(&self.begun).copied().collect())
    }

    /// The structured weight the quad at `a` was merged back for no gain at, where it remembers one.
    pub fn memory(&self, a: QuadAddress) -> Option<f64> {
        self.memory.get(&a).copied()
    }

    /// Whether the region at `cell` is a leaf a merge re-formed: what the quad lines label "merged".
    pub fn merged_back(&self, cell: QuadAddress) -> bool {
        self.merged_back.contains(&cell)
    }

    /// One pass over `roots` at the landing `held` reads: the tree decided with the merge memories, the quads it holds
    /// against the last pass's, and the parents whose split showed no gain remembered for the next pass. Passes at one
    /// landing until [`Pass::still`] are the playhead resting there.
    pub fn pass<'a>(
        &mut self,
        roots: &[QuadAddress],
        n: usize,
        held: &dyn Fn(QuadAddress) -> Held<'a>,
        camera: &Camera,
        policy: &Policy,
    ) -> Pass {
        let key = self.key();
        let tree = {
            let memory = &self.memory;
            let stands = |a: QuadAddress, r: &QuadResolve| {
                memory.get(&a).is_some_and(|&w| memory_stands(w, key(r)))
            };
            let had = |a: QuadAddress| self.resident.contains(&a);
            remembering(roots, n, held, camera, policy, &stands, &had)
        };
        let index = Index::of(&tree);
        // A quad still to come is not taken in until it is held: nothing has been computed for it yet.
        let mut taken = Vec::new();
        let mut resident = HashSet::new();
        for node in &tree.nodes {
            let had = self.resident.contains(&node.address);
            if node.decision != Decision::Pending || had {
                resident.insert(node.address);
            }
            if !had && node.decision != Decision::Pending {
                taken.push(node.address);
            }
        }
        if !self.rules.caps_retested {
            self.capped.extend(
                tree.leaves
                    .iter()
                    .filter(|l| l.cell == l.from && capped(l.decision))
                    .map(|l| l.cell),
            );
        }
        // Under the controls a quad under a stop is kept, and so are the ancestors that hold it, up to the tree's quad
        // over them.
        for &a in &self.resident {
            if matches!(index.status(a), Status::Released { .. })
                && (!self.rules.merge || self.capped.contains(&a))
            {
                let mut at = Some(a);
                while let Some(q) = at.filter(|q| !index.nodes.contains_key(q)) {
                    resident.insert(q);
                    at = q.parent();
                }
            }
        }
        let (mut released, mut dropped) = (Vec::new(), Vec::new());
        for &a in &self.resident {
            match index.status(a) {
                Status::Held => {}
                Status::Departed => dropped.push(a),
                Status::Hidden => {
                    resident.insert(a);
                }
                Status::Released { .. } if resident.contains(&a) => {}
                Status::Released { merge } => {
                    // A parent merged for no gain whose other quadrants outrank Floor stops whole as one of those:
                    // its memory says the quadrant over `a` was the merge.
                    let over = index.over(a);
                    if merge || over.is_some_and(|c| self.memory.contains_key(&c)) {
                        released.push(a);
                        self.merged_back.extend(over);
                    } else {
                        dropped.push(a);
                    }
                }
            }
        }
        let released = sorted(released);
        self.begun
            .retain(|&a| matches!(index.status(a), Status::Hidden));
        self.begun.extend(
            tree.nodes
                .iter()
                .filter(|node| node.decision == Decision::Pending)
                .map(|node| node.address),
        );
        self.begun.retain(|a| !resident.contains(a));
        self.capped.retain(|a| resident.contains(a));
        self.resident = resident;
        self.counts.computed += taken.len();
        self.counts.merged += released.len();
        self.counts.resident = self.resident.len();
        // A memory goes when its parent splits again, resolves or leaves; one under a quad still to come is kept. Don't
        // keep it only while the parent reads Floor: a quadrant that outranks Floor in the parent's stop (Undetermined,
        // Collapsed) would drop it, and the parent would split and merge in turn for ever.
        let (hidden, past_floor) = (self.rules.hidden_memory, self.rules.memory_past_floor);
        self.memory.retain(|&a, _| match index.status(a) {
            Status::Held => match index.nodes.get(&a) {
                Some(Decision::Split | Decision::Keep | Decision::Seam) | None => false,
                Some(Decision::Pending) => hidden,
                Some(Decision::Floor) => true,
                // A parent split only for the balance (`BalanceForced`) keeps it here too: the memory still floors the
                // quadrants the criterion would split. Dropped, the parent splits, is remembered and forced again, and
                // never rests.
                Some(_) => past_floor,
            },
            Status::Hidden => hidden,
            Status::Released { .. } | Status::Departed => false,
        });
        self.merged_back.retain(|&a| {
            index.nodes.get(&a).is_some_and(|d| !d.splits()) || index.quadrants.contains_key(&a)
        });
        if !self.rules.memory {
            self.memory.clear();
        }
        let mut remembered = Vec::new();
        if self.rules.merge {
            for (p, w) in stalled(&tree, n, held, camera, policy, key, &self.rules) {
                if self.memory.insert(p, w) != Some(w) && self.rules.remembering_moves {
                    remembered.push(p);
                }
            }
        }
        Pass {
            tree,
            counts: self.counts,
            taken: sorted(taken),
            dropped: sorted(dropped),
            remembered: sorted(remembered),
            released: released
                .into_iter()
                .map(|address| Node {
                    address,
                    decision: Decision::Merged,
                })
                .collect(),
        }
    }
}

/// The split parents of `tree` every child quad of which is a leaf stopped as `Floor` where the criterion decides, each
/// with its structured weight: the parents a merge for no gain takes back.
fn stalled<'a>(
    tree: &Tree,
    n: usize,
    held: &dyn Fn(QuadAddress) -> Held<'a>,
    camera: &Camera,
    policy: &Policy,
    key: fn(&QuadResolve) -> f64,
    rules: &Rules,
) -> Vec<(QuadAddress, f64)> {
    // Don't take a child that its own memory floored as no gain of the parent's split: its own split showed gain, and
    // the merge would climb to the root.
    let by_memory: HashSet<QuadAddress> = if rules.own_floor_only {
        tree.floored_by_memory.iter().copied().collect()
    } else {
        HashSet::new()
    };
    let whole: HashMap<QuadAddress, Decision> = tree
        .leaves
        .iter()
        .filter(|l| l.cell == l.from)
        .map(|l| (l.cell, l.decision))
        .collect();
    let split: HashSet<QuadAddress> = tree
        .nodes
        .iter()
        .filter(|n| n.decision.splits())
        .map(|n| n.address)
        .collect();
    // Don't remember a parent the trust rule refused a Floor: it split to acquire the third scale, not for no gain,
    // and the memory may not floor its refused quadrants, so it would split and be remembered again at every pass.
    let refused: HashSet<QuadAddress> = if rules.refusals_unremembered {
        tree.refused_by_trust.iter().copied().collect()
    } else {
        HashSet::new()
    };
    let mut out = Vec::new();
    for node in tree.nodes.iter().filter(|n| n.decision == Decision::Split) {
        let p = node.address;
        if refused.contains(&p) {
            continue;
        }
        let Some(children) = p.children() else {
            continue;
        };
        let quads: Vec<QuadAddress> = children
            .into_iter()
            .filter(|c| whole.contains_key(c) || split.contains(c))
            .collect();
        let stalled = !quads.is_empty()
            && quads.iter().all(|c| {
                whole.get(c) == Some(&Decision::Floor)
                    && !by_memory.contains(c)
                    && criterion_decides(p.level, n, camera, policy, camera.sees(*c))
            });
        if !stalled {
            continue;
        }
        if let Held::Resolved(r) = held(p) {
            out.push((p, key(r)));
        }
    }
    out
}
