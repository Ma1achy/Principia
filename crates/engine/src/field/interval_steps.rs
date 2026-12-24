//! The steps each sample took in the interval that ends at the landing shown, for the effort heatmap: the stored total
//! at the landing less the total at the landing before. A record holds only the running total, so the difference needs
//! two landings of one march, and [`Counted`] takes it where a kept march passes both.
//!
//! What is counted is the accepted steps, the ones `total_substeps` sums, not the attempts of an adaptive stepper.
// The plan is unclear here; chose accepted steps because the payload's own total counts them, so the intervals' counts
// add up to it.

use super::{Cancel, FieldError, Kept, Step, Stored, NO_STEPS};
use crate::checkerboard::Checker;

/// A texel as it was last counted: the landing it stood on, its total there and the steps of the interval that ends
/// there, [`NO_STEPS`] where they were not counted.
#[derive(Clone, Copy)]
struct Texel {
    at: u32,
    total: u32,
    steps: u32,
}

/// A fault a test's control puts in a counter.
#[cfg(feature = "controls")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A cancelled landing drops the totals it was to be counted from.
    Forgets,
    /// A texel that did not march is counted again, from the total it already had.
    Recounts,
    /// A checkered landing drops the totals, and is not counted.
    DropsCheckered,
}

/// A kept march that also gives each landing's interval steps ([the module](self)): [`Stored::steps`] of every landing
/// it stores, but outside the chart's domain, where nothing marches.
///
/// **Each texel's steps are of its own landing's interval**, as its record is of its own landing: under a checker the
/// texels held a landing behind keep the steps they were counted with there, and the landing's whole job, which marches
/// only those, leaves the others' as they are. Don't difference two landings' totals over the whole quad: a texel that
/// did not march between them would read 0.
///
/// A landing reached from further back is reached in several goes, each texel stopping at the landing before the one it
/// is to stand on, since the march keeps no history: the records are the same either way, as every kept march's are. A
/// whole landing takes two at most, a checkered one three: its held texels stand on the landing before, whose own steps
/// need the one before that. Playing forward, whole or in halves, takes one.
///
/// A landing cancelled on the way keeps the totals it was to be counted from, so it is counted when it is asked for
/// again: the march then stands on it, and the landing before can't be read any more. One cancelled before its last go
/// may leave the march on the landing that go ended on, and that one, asked for next, is not counted.
///
/// A share at a time ([`Kept::step`]) the goes are calls of their own, and which one is in hand is read from where the
/// march stands and the totals held. Don't leave `step` to the trait's default: it marches a landing whole, on the
/// worker pool a page has not got.
pub struct Counted {
    inner: Box<dyn Kept>,
    /// Every texel as last counted; empty before the first landing.
    last: Vec<Texel>,
    /// The landing and checker [`Kept::step`] is part way to.
    asked: Option<(u32, Option<Checker>)>,
    /// The texels the job in hand, or the last, marched: the most of any of its goes, each of which marches the texels
    /// short of its landing.
    marched: usize,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
}

impl Counted {
    /// `inner`, its intervals counted.
    pub fn new(inner: Box<dyn Kept>) -> Self {
        Self {
            inner,
            last: Vec::new(),
            asked: None,
            marched: 0,
            #[cfg(feature = "controls")]
            fault: None,
        }
    }

    /// [`Counted::new`] with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(inner: Box<dyn Kept>, fault: Fault) -> Self {
        Self {
            fault: Some(fault),
            ..Self::new(inner)
        }
    }

    fn forgets(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::Forgets);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn recounts(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::Recounts);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn drops(&self, _checker: Option<Checker>) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::DropsCheckered) && _checker.is_some();
        #[cfg(not(feature = "controls"))]
        false
    }

    /// The landing asked for and its checker, where its steps are counted. The horizon's own and landing 0 are whole.
    fn counts(
        &self,
        landing: Option<u32>,
        checker: Option<Checker>,
    ) -> Option<(u32, Option<Checker>)> {
        let at = landing.unwrap_or(self.top());
        let checker = checker.filter(|_| landing.is_some_and(|k| k > 0));
        (at <= self.top() && !self.outside() && !self.drops(checker)).then_some((at, checker))
    }

    /// The landing the march is first to be read at, whole, on its way to `at`; none where the next go is `at` itself.
    fn next_go(&self, at: u32, checker: Option<Checker>) -> Option<u32> {
        let lowest = self.last.iter().map(|t| t.at).min();
        let counted_at = |k: u32| lowest.is_some_and(|l| l >= k);
        let before = at.checked_sub(1).filter(|&k| !counted_at(k))?;
        let go = match before.checked_sub(1) {
            Some(k) if checker.is_some() && !counted_at(k) => k,
            _ => before,
        };
        // The march only goes forward: a landing cancelled past `go` is counted from what is held.
        self.stands().is_none_or(|s| s <= go).then_some(go)
    }

    /// Gives `stored`, the records just reached, their steps, and keeps its totals.
    fn count(&mut self, stored: &mut Stored) {
        let before = std::mem::take(&mut self.last);
        let recounts = self.recounts();
        let (stands, texels) = (self.stands().unwrap_or(0), self.inner.texels());
        self.last = stored
            .records
            .iter()
            .enumerate()
            .map(|(j, record)| {
                let at = texels.get(j).copied().unwrap_or(stands);
                let total = record.sim.total_substeps;
                let steps = match before.get(j) {
                    Some(b) if b.at == at && !recounts => b.steps,
                    Some(b) if b.at == at || b.at + 1 == at => {
                        total.checked_sub(b.total).unwrap_or(NO_STEPS)
                    }
                    _ if at == 0 => 0,
                    _ => NO_STEPS,
                };
                Texel { at, total, steps }
            })
            .collect();
        self.marched = self.marched.max(self.inner.marched());
        let counted = self.last.iter().any(|t| t.steps != NO_STEPS);
        stored.steps = counted.then(|| self.last.iter().map(|t| t.steps).collect());
    }
}

impl Kept for Counted {
    fn stands(&self) -> Option<u32> {
        self.inner.stands()
    }

    fn top(&self) -> u32 {
        self.inner.top()
    }

    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.asked = None;
        let Some((at, on)) = self.counts(landing, checker) else {
            self.last.clear();
            let stored = self.inner.to_checkered(landing, checker, cancel)?;
            self.marched = self.inner.marched();
            return Ok(stored);
        };
        self.marched = 0;
        let mut go = cancel.clone();
        for _ in 0..2 {
            let Some(before) = self.next_go(at, on) else {
                break;
            };
            go = cancel.part();
            let Some(mut stored) = self.inner.to(Some(before), &go)? else {
                return Ok(None);
            };
            self.count(&mut stored);
        }
        let Some(mut stored) = self.inner.to_checkered(landing, on, &go)? else {
            if self.forgets() {
                self.last.clear();
            }
            return Ok(None);
        };
        self.count(&mut stored);
        Ok(Some(stored))
    }

    /// The count never reads as whole: a share cannot tell a job's one go from its last.
    fn step(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        work: u64,
        cancel: &Cancel,
    ) -> Result<Step, FieldError> {
        let Some((at, on)) = self.counts(landing, checker) else {
            self.last.clear();
            let step = self.inner.step(landing, checker, work, cancel)?;
            self.marched = self.inner.marched();
            return Ok(step);
        };
        if self.asked.replace((at, on)) != Some((at, on)) {
            self.marched = 0;
        }
        if cancel.is_set() {
            self.asked = None;
        }
        let go = cancel.part();
        if let Some(before) = self.next_go(at, on) {
            let mut step = self.inner.step(Some(before), None, work, &go)?;
            if let Some(stored) = &mut step.stored {
                self.count(stored);
            }
            // The next go is the next call's, so that a page reads its clock between them.
            return Ok(Step {
                work: step.work,
                stored: None,
            });
        }
        let mut step = self.inner.step(landing, on, work, &go)?;
        if let Some(stored) = &mut step.stored {
            self.count(stored);
        } else if cancel.is_set() && self.forgets() {
            self.last.clear();
        }
        if step.stored.is_some() {
            self.asked = None;
        }
        Ok(step)
    }

    fn texels(&self) -> &[u32] {
        self.inner.texels()
    }

    fn marched(&self) -> usize {
        self.marched
    }

    fn bytes(&self) -> usize {
        self.inner.bytes() + size_of::<Self>() + self.last.capacity() * size_of::<Texel>()
    }

    fn outside(&self) -> bool {
        self.inner.outside()
    }
}
