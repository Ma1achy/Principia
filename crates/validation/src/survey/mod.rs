//! The uniform-grid survey: one region marched through a [`Dispatch`], kept as a label and a decay time per pixel, so two
//! dispatches' pictures can be compared by what they say and not by their bytes (parity contract §5).
//!
//! **One path.** [`run`] is `Marcher` → `SlotBuffers` → [`Dispatch::advance`] → `into_samples`, the field's own march
//! with refinement off: a flat `w × h` grid, no quadtree, no frame budget. That is also the prebake. Nothing here names
//! `Lanes` or a device: the dispatch is an argument, and every comparison is of two values of the same function.
//!
//! **Planes are shifted grids.** Plane `k` of a run is the grid moved by the `k`-th Halton (2,3) point inside each
//! pixel's footprint (`field::ensemble`), so `E + 1` planes are `E + 1` independent samplings of one region at one
//! resolution, which is what the sampling noise of the statistic is measured on ([`statistic`]).
//!
//! **Domain** (pitfalls §10): one chart, window, horizon and sim key held fixed, one resolution. A bound measured on
//! this grid says what two samplings of this region may differ by; it says nothing about a pixel's label on a
//! trajectory.

pub mod parity;
pub mod statistic;

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::{Batch, Dispatch, FieldError, Marcher, Poll, SlotBuffers};
use engine::first_slice::Quad;
use kernel::chart::Latent;
use ledger::display::State;
use render::colour::outcome::{class, K};

/// The labels a pixel can carry: the outcome palette's `K` classes, and the three ends it folds into its first
/// (`running`, `sim_failed`, `decode_failed`) and the reserved codes, each counted apart, so a dispatch that fails a
/// pixel is a flip and not a bounded one.
pub const LABELS: usize = K + 4;

/// The label of a sample with `state` and `detail`.
pub fn label(state: u32, detail: u32) -> u8 {
    let extra = |s: State| (state == s.code()).then_some(s);
    let k = if extra(State::Running).is_some() {
        K
    } else if extra(State::SimFailed).is_some() {
        K + 1
    } else if extra(State::DecodeFailed).is_some() {
        K + 2
    } else if extra(State::Reserved6).is_some() || extra(State::Reserved7).is_some() {
        K + 3
    } else {
        class(state, detail)
    };
    k as u8
}

/// A region marched on one grid: a label per pixel, and for each pixel that ended in an escape or a collision the
/// fraction of the horizon it ended at (its decay time).
#[derive(Clone, Debug, PartialEq)]
pub struct Survey {
    /// `[w, h]`.
    pub size: [usize; 2],
    /// The label of each pixel, row by row from the bottom left ([`label`]).
    pub labels: Vec<u8>,
    /// Each pixel's end time as a fraction of the horizon, `None` where it did not decay (bounded or failed).
    pub decay: Vec<Option<f32>>,
}

impl Survey {
    /// The pixel count.
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    /// Whether the survey has no pixel.
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    /// How many pixels carry each label.
    pub fn counts(&self) -> [usize; LABELS] {
        let mut c = [0; LABELS];
        for &l in &self.labels {
            c[l as usize] += 1;
        }
        c
    }

    /// The label at `(x, y)`.
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.labels[y * self.size[0] + x]
    }
}

/// The app's zero view of the latent chart over its default window at `horizon`: the region every survey here marches
/// unless a caller names another.
pub fn zero_view(horizon: f64) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon { t: horizon },
        ..quad.sim_key()
    }
}

/// `sim` marched over a `size` grid as `planes` shifted grids on `dispatch`, `substeps` counted steps a call, to the end
/// of every slot: plane `k` is the grid shifted by Halton point `k` (plane 0 is the centres).
///
/// A call that comes back [`Poll::Pending`] is repeated: a device that cannot read back yet is waited for, never
/// compared half-done.
pub fn run(
    dispatch: &dyn Dispatch,
    sim: &SimConfig,
    size: [usize; 2],
    planes: u32,
    substeps: u32,
) -> Result<Vec<Survey>, FieldError> {
    assert!(planes >= 1, "a survey is at least one plane");
    let marcher = Marcher::new(sim, size, false)?;
    let n = marcher.len();
    let slots = SlotBuffers::new(n * planes as usize, n);
    let batch = Batch {
        marcher: &marcher,
        cancel: None,
    };
    while dispatch.advance(&batch, &slots, substeps)? != Poll::Done {}
    let read = marcher.read();
    let samples = slots.into_samples();
    Ok(samples
        .chunks(n)
        .map(|plane| {
            let mut labels = Vec::with_capacity(n);
            let mut decay = Vec::with_capacity(n);
            for (outcome, record) in plane {
                let l = label(outcome.state, outcome.detail);
                let decayed = (1..K).contains(&usize::from(l));
                labels.push(l);
                decay.push(decayed.then(|| record.read(&read).t_end_fraction));
            }
            Survey {
                size,
                labels,
                decay,
            }
        })
        .collect())
}

/// Every pixel's whole `SimState` of plane 0 of `sim` marched over a `size` grid on `dispatch`, row by row from the
/// bottom left: what the parity suite diffs field by field.
pub fn states(
    dispatch: &dyn Dispatch,
    sim: &SimConfig,
    size: [usize; 2],
    substeps: u32,
) -> Result<Vec<kernel::payload::SimState>, FieldError> {
    let marcher = Marcher::new(sim, size, true)?;
    let slots = SlotBuffers::new(marcher.len(), marcher.len());
    let batch = Batch {
        marcher: &marcher,
        cancel: None,
    };
    while dispatch.advance(&batch, &slots, substeps)? != Poll::Done {}
    let read = marcher.read();
    Ok(slots
        .into_samples()
        .into_iter()
        .map(|(_, record)| record.read(&read))
        .collect())
}
