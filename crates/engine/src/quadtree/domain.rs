//! The chart-domain skip: a quad wholly outside its chart's feasible region is never given to a backend. The march's
//! worker labels it itself ([`outside`]), so its pixels stand in the cache and the picture like any other quad's.
//!
//! **The rule.** A quad is judged on the points its job would march, each texel's own point for the copy asked for:
//!
//! - *wholly outside*: at every texel the chart's `validate` refuses the point and the decode gives it no system. The
//!   quad is skipped, and [`Outside`] is its body at every landing;
//! - *wholly inside* or *partly inside*: any other quad. It is marched whole, and the texels of it that are outside are
//!   labelled one by one at the start of the march.
//!
//! Don't judge a quad by its corners, or one copy by another: a parabola's tip can enter a quad between its corners, and
//! a copy's points are moved off copy 0's.
//!
//! Don't skip on `validate` alone. Below `K = 0` on the Burrau `K` chart and past the δm strip's ends it refuses points
//! that are drawn as systems, and a skip would blank them.
//!
//! **The label** is the one the march gives: each texel is begun exactly as a backend begins it, which settles it
//! `decode_failed` with its own `detail` and decoded descriptor before any step. So whether a quad is skipped or marched
//! changes no bit of a record. Don't fill the body with one constant: the `detail` and the descriptor differ by texel.
//!
//! Don't judge quads in the planner: labelling one is `N²` decodes, milliseconds each quad, and the planner runs on the
//! frame's thread.

use std::sync::atomic::{AtomicBool, Ordering};

use kernel::chart::ValidationResult;
use kernel::payload::STATE_DECODE_FAILED;

use super::repeat::Repeats;
use crate::checkerboard::Checker;
use crate::contract::sim_config::SimConfig;
use crate::field::{check_steps, Cancel, FieldError, Kept, Marcher, Outcome, Record, Stored};

/// A quad copy wholly outside its chart's domain, labelled: the kept march of a quad that has nothing to march. Its
/// records are the same at every landing, so it is made once and answers any landing, in any order.
pub struct Outside {
    sim: SimConfig,
    marcher: Marcher,
    outcomes: Vec<Outcome>,
    records: Vec<Record>,
}

/// Copy `copy` of `sim`'s quad of `size` samples, labelled, where it lies wholly outside its chart's domain; `None`
/// where it is to be marched: a texel of it is a system, or the key is refused, which the backend then reports.
pub fn outside(sim: &SimConfig, size: [usize; 2], copy: u32) -> Option<Outside> {
    let marcher = Marcher::new(sim, size, true).ok()?.at_copy(copy);
    let repeats = Repeats::of_sim(sim);
    let label = |i: usize| {
        let at = repeats.reduce(marcher.uv(i));
        if marcher.chart().validate(at, sim).ok()? == ValidationResult::Valid {
            return None;
        }
        let label = marcher.label(i).ok()??;
        (label.0.state == STATE_DECODE_FAILED).then_some(label)
    };
    let n = marcher.len();
    // Most quads are inside: the first texel settles those without waking the pool.
    if n == 0 || label(0).is_none() {
        return None;
    }
    let inside = AtomicBool::new(false);
    let labels = crate::pool::shared().ok()?.map(n, |i| {
        if inside.load(Ordering::Relaxed) {
            return Err(());
        }
        label(i).ok_or_else(|| inside.store(true, Ordering::Relaxed))
    });
    let (outcomes, records) = labels.ok()?.into_iter().unzip();
    Some(Outside {
        sim: sim.clone(),
        marcher,
        outcomes,
        records,
    })
}

impl Kept for Outside {
    /// Always `None`: no landing is behind it.
    fn stands(&self) -> Option<u32> {
        None
    }

    fn top(&self) -> u32 {
        self.marcher.top()
    }

    /// The checkerboard changes nothing: a texel's record at the landing before is its record at this one.
    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        _: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let landing = landing.unwrap_or(self.top());
        crate::field::check_landing(None, self.top(), landing)?;
        if cancel.is_set() {
            return Ok(None);
        }
        let (outcomes, records) = (self.outcomes.clone(), self.records.clone());
        let mut stored = self.marcher.stored_on(landing, outcomes, records)?;
        // Nothing marched, so no march received a uniform.
        stored.echo = None;
        check_steps(&self.sim, &stored.read)?;
        Ok(Some(stored))
    }

    /// Always empty: no texel marches, so none stands on a landing.
    fn texels(&self) -> &[u32] {
        &[]
    }

    fn marched(&self) -> usize {
        0
    }

    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.outcomes.capacity() * size_of::<Outcome>()
            + self.records.capacity() * size_of::<Record>()
    }

    fn outside(&self) -> bool {
        true
    }
}
