//! The steps each sample took in the interval that ends at the landing shown, for the effort heatmap: the stored total
//! at the landing less the total at the landing before. A record holds only the running total, so the difference needs
//! two landings of one march, and [`Counted`] takes it where a kept march passes both.
//!
//! What is counted is the accepted steps, the ones `total_substeps` sums, not the attempts of an adaptive stepper.
// The plan is unclear here; chose accepted steps because the payload's own total counts them, so the intervals' counts
// add up to it.

use super::{Cancel, FieldError, Kept, Stored, NO_STEPS};
use crate::checkerboard::Checker;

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
pub struct Counted {
    inner: Box<dyn Kept>,
    /// The last landing whose texels all stand on it, their totals there and the steps of the interval that ends there.
    last: Option<(u32, Vec<u32>, Vec<u32>)>,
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
        let at = landing.unwrap_or(self.top());
        let checkered = checker.is_some() && landing.is_some_and(|k| k > 0);
        if checkered || at > self.top() || self.outside() {
            self.last = None;
            return self.inner.to_checkered(landing, checker, cancel);
        }
        let mut last = self.last.take();
        let mut go = cancel.clone();
        if let Some(before) = at.checked_sub(1) {
            let held = |k: u32| last.as_ref().is_some_and(|l| l.0 == k);
            if !held(before) && !held(at) && self.stands().is_none_or(|k| k <= before) {
                go = cancel.part();
                let Some(stored) = self.inner.to(Some(before), &go)? else {
                    return Ok(None);
                };
                last = Some((before, totals(&stored), Vec::new()));
            }
        }
        let Some(mut stored) = self.inner.to_checkered(landing, None, &go)? else {
            if !self.forgets() {
                self.last = last;
            }
            return Ok(None);
        };
        let now = totals(&stored);
        let steps = match last {
            Some((k, _, steps)) if k == at => Some(steps),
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
        Ok(Some(stored))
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
