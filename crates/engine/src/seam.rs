//! Seams in refinement (design `principia_chart_composition.md` § 7.4, `principia_dd_refinement_policy.md` § 1 and § 6):
//! a composed chart is continuous away from its declared seams, and across one the difference between two nearby
//! pixels belongs to the chart and not to the dynamics. So a footprint whose copies are not all on one branch is
//! *flagged and kept*, never chased as structure. This is the CPU reference of the resolve pass's seam clause: pure
//! functions of one footprint's copies, so the GPU's resolve pass and this one are checked against the same rule.
//!
//! **Flag** ([`straddled`]): the copies' branch words (the IC record's, [`crate::chart_batch::Record::branch`]) are not
//! all one value. A copy the chart's mask blanks reaches the pass as `decode_failed` ([`CopyRead::Masked`]) and is on
//! another branch from any copy it doesn't blank, so a mask counts as a seam. Don't drop the copies on the far side of
//! the seam to get a quiet footprint: every copy stays in the spread, and the flag is what says the spread is the
//! chart's.
//!
//! **Clause** ([`footprint`]): on a flagged footprint the spread, event-class and latch clauses of `unresolved` do not
//! fire, and the undetermined clause fires only on a non-finite copy, not on one the mask blanked. A flagged footprint
//! is counted by `n_seam` and, unless a non-finite copy makes it unresolved, leaves `n_unresolved`; it is not a
//! resolved footprint either.
//!
//! **Decision** ([`decide`]): a quad that would keep (no unresolved footprint, at most one pixel across) but has a
//! flagged footprint takes [`Decision::Seam`]. [`coherence`] reads `n_unresolved` only, so a flagged footprint adds no
//! refinement priority.

/// One copy of a footprint, as the resolve pass reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyRead {
    /// A copy on the branch with this word.
    On(u32),
    /// A copy the chart's mask blanked: its record is `decode_failed`.
    Masked,
    /// A copy whose march went non-finite.
    NonFinite,
}

/// Whether a footprint's copies are not all on one branch. A non-finite copy has no branch and is not read as one.
pub fn straddled(copies: &[CopyRead]) -> bool {
    let mut seen: Option<CopyRead> = None;
    for &c in copies {
        if c == CopyRead::NonFinite {
            continue;
        }
        match seen {
            None => seen = Some(c),
            Some(first) if first != c => return true,
            Some(_) => {}
        }
    }
    false
}

/// The clauses of `unresolved(f)` before the seam clause: each fires on its own evidence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clauses {
    /// The shape spread exceeds the tolerance.
    pub spread: bool,
    /// The copies disagree on the event class.
    pub event_class: bool,
    /// The latch has set: the running divergence crossed.
    pub latch: bool,
}

/// A footprint's verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The copies straddle a seam.
    pub flagged: bool,
    /// The footprint is unresolved (counted by `n_unresolved`).
    pub unresolved: bool,
}

impl Verdict {
    /// The spread, event spread, ensemble spread and `error_ratio` of this footprint keep their values and read as
    /// the chart's, never as chaos.
    pub fn seam_contaminated(self) -> bool {
        self.flagged
    }
}

/// The verdict on one footprint's `copies` under the base clauses.
pub fn footprint(copies: &[CopyRead], base: Clauses) -> Verdict {
    let flagged = straddled(copies);
    let undetermined = copies
        .iter()
        .any(|&c| c == CopyRead::NonFinite || (!flagged && c == CopyRead::Masked));
    let unresolved = if flagged {
        undetermined
    } else {
        base.spread || base.event_class || base.latch || undetermined
    };
    Verdict {
        flagged,
        unresolved,
    }
}

/// A quad's counts over its `N²` footprints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    /// `n_unresolved`.
    pub unresolved: u32,
    /// `n_seam`: the flagged footprints, an unresolved flagged one included.
    pub seam: u32,
    /// `N²`.
    pub footprints: u32,
}

/// The quad's counts from its footprints' verdicts.
pub fn count(verdicts: &[Verdict]) -> Counts {
    Counts {
        unresolved: verdicts.iter().filter(|v| v.unresolved).count() as u32,
        seam: verdicts.iter().filter(|v| v.flagged).count() as u32,
        footprints: verdicts.len() as u32,
    }
}

/// `1 − n_unresolved / N²`: the refinement priority reads this, and a flagged footprint does not lower it.
pub fn coherence(c: Counts) -> f64 {
    1.0 - f64::from(c.unresolved) / f64::from(c.footprints)
}

/// What the scheduler does with a quad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Resolved at its pixel size: stop, nothing flagged.
    Keep,
    /// Refine: an unresolved footprint, or still wider than a pixel.
    Split,
    /// Stopped at a seam: no unresolved footprint, at pixel size, a flagged one.
    Seam,
}

/// The decision for a quad of `counts` whose tile is `tile_size_px` pixels across.
pub fn decide(c: Counts, tile_size_px: f64) -> Decision {
    if c.unresolved > 0 || tile_size_px > 1.0 {
        Decision::Split
    } else if c.seam > 0 {
        Decision::Seam
    } else {
        Decision::Keep
    }
}
