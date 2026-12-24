//! The steps each sample took in the interval that ends at the landing shown, for the effort heatmap: the stored total
//! at the landing less the total at the landing before. A record holds only the running total, so the difference needs
//! two landings of one march, and [`Counted`] takes it where a kept march passes both.
//!
//! What is counted is the accepted steps, the ones `total_substeps` sums, not the attempts of an adaptive stepper.
// The plan is unclear here; chose accepted steps because the payload's own total counts them, so the intervals' counts
// add up to it.

use super::{Cancel, FieldError, Kept, Step, Stored, NO_STEPS};
use crate::checkerboard::Checker;

/// A landing, the samples' totals there and the steps of the interval that ends there, empty where they were not counted.
type Totals = (u32, Vec<u32>, Vec<u32>);

/// A kept march that also gives each landing's interval steps ([the module](self)): [`Stored::steps`] of every landing
/// it stores, but under a checker, whose texels last marched two landings back, and outside the chart's domain, where
/// nothing marches.
///
/// A landing reached from further back is reached in two goes, the landing before it and then the landing, since the
/// march keeps no history: the records are the same either way, as every kept march's are.
///
/// A landing cancelled on the way keeps the totals it was to be counted from, so it is counted when it is asked for
/// again: the march then stands on it, and the landing before can't be read any more. One cancelled in the first of two
/// goes keeps none: the march may then stand on the landing before, and that one, asked for next, is not counted.
///
/// A share at a time ([`Kept::step`]) the two goes are calls of their own, and which one is in hand is read from where
/// the march stands and the totals held. Don't leave `step` to the trait's default: it marches a landing whole, on the
/// worker pool a page has not got.
pub struct Counted {
    inner: Box<dyn Kept>,
    /// The last landing whose texels all stand on it.
    last: Option<Totals>,
    #[cfg(feature = "controls")]
    forgets: bool,
}

impl Counted {
    /// `inner`, its intervals counted.
    pub fn new(inner: Box<dyn Kept>) -> Self {
        Self {
            inner,
            last: None,
            #[cfg(feature = "controls")]
            forgets: false,
        }
    }

    /// [`Counted::new`] that drops its totals at a cancelled landing: a control's.
    #[cfg(feature = "controls")]
    pub fn forgetting(inner: Box<dyn Kept>) -> Self {
        Self {
            forgets: true,
            ..Self::new(inner)
        }
    }

    fn forgets(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.forgets;
        #[cfg(not(feature = "controls"))]
        false
    }

    /// The landing asked for, where its steps are counted.
    fn counts(&self, landing: Option<u32>, checker: Option<Checker>) -> Option<u32> {
        let at = landing.unwrap_or(self.top());
        let checkered = checker.is_some() && landing.is_some_and(|k| k > 0);
        (!checkered && at <= self.top() && !self.outside()).then_some(at)
    }

    /// The landing before `at`, where the march has still to be read there before it goes on to `at`.
    fn first_go(&self, at: u32) -> Option<u32> {
        let held = |k: u32| self.last.as_ref().is_some_and(|l| l.0 == k);
        at.checked_sub(1)
            .filter(|&k| !held(k) && !held(at) && self.stands().is_none_or(|s| s <= k))
    }

    /// Gives `stored`, the records at `at`, their steps, and keeps its totals.
    fn count(&mut self, at: u32, stored: &mut Stored) {
        let now = totals(stored);
        let steps = match self.last.take() {
            Some((k, _, steps)) if k == at && steps.len() == now.len() => Some(steps),
            Some((k, before, _)) if k + 1 == at => Some(
                now.iter()
                    .zip(before)
                    .map(|(n, b)| n.checked_sub(b).unwrap_or(NO_STEPS))
                    .collect(),
            ),
            _ => (at == 0).then(|| vec![0; now.len()]),
        };
        self.last = steps.clone().map(|s| (at, now, s));
        stored.steps = steps;
    }
}

fn totals(stored: &Stored) -> Vec<u32> {
    stored
        .records
        .iter()
        .map(|r| r.sim.total_substeps)
        .collect()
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
        let Some(at) = self.counts(landing, checker) else {
            self.last = None;
            return self.inner.to_checkered(landing, checker, cancel);
        };
        let mut go = cancel.clone();
        if let Some(before) = self.first_go(at) {
            self.last = None;
            go = cancel.part();
            let Some(stored) = self.inner.to(Some(before), &go)? else {
                return Ok(None);
            };
            self.last = Some((before, totals(&stored), Vec::new()));
        }
        let Some(mut stored) = self.inner.to_checkered(landing, None, &go)? else {
            if self.forgets() {
                self.last = None;
            }
            return Ok(None);
        };
        self.count(at, &mut stored);
        Ok(Some(stored))
    }

    /// The count never reads as whole: a share cannot tell a job's one go from its second.
    fn step(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        work: u64,
        cancel: &Cancel,
    ) -> Result<Step, FieldError> {
        let Some(at) = self.counts(landing, checker) else {
            self.last = None;
            return self.inner.step(landing, checker, work, cancel);
        };
        let go = cancel.part();
        if let Some(before) = self.first_go(at) {
            self.last = None;
            let step = self.inner.step(Some(before), None, work, &go)?;
            self.last = step.stored.map(|s| (before, totals(&s), Vec::new()));
            // The second go is the next call's, so that a page reads its clock between them.
            return Ok(Step {
                work: step.work,
                stored: None,
            });
        }
        let mut step = self.inner.step(landing, None, work, &go)?;
        if let Some(stored) = &mut step.stored {
            self.count(at, stored);
        } else if cancel.is_set() && self.forgets() {
            self.last = None;
        }
        Ok(step)
    }

    fn texels(&self) -> &[u32] {
        self.inner.texels()
    }

    fn marched(&self) -> usize {
        self.inner.marched()
    }

    fn bytes(&self) -> usize {
        let held = self
            .last
            .as_ref()
            .map_or(0, |(_, t, s)| t.capacity() + s.capacity());
        self.inner.bytes() + size_of::<Self>() + held * size_of::<u32>()
    }

    fn outside(&self) -> bool {
        self.inner.outside()
    }
}
