//! **Motion.** The camera moves in a gesture (a drag, a wheel, a pinch) and rests between gestures. While it moves the
//! scheduler asks only for a coarse cover of the view, so a frame never queues behind fine quads the next frame throws
//! away; once the view has held still for the debounce, the full plan resumes. The same samples give the view's
//! velocity, which the prefetch reads to look ahead of a pan.
//!
//! A drag that changes the plane (a tilt, a slice, a rotation) makes every quad held another plane's, and does so each
//! frame. The planes are sampled, not tracked ([`Sampler`]).
//!
//! There is no clock here: the caller says what time it is, in seconds, so a run is the same everywhere.

use super::QuadAddress;

/// The knobs of the two regimes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionSettings {
    /// Seconds the view holds still before the gesture is over and the full plan resumes.
    pub debounce: f64,
    /// How many levels coarser than the screen's the cover asked for in motion is.
    pub cover_offset: i32,
    /// Seconds ahead of a pan the prefetch looks, along the view's velocity.
    pub lookahead: f64,
    /// The most the prefetch reaches past the view on a side, in view widths: a velocity read over a very short frame
    /// is not a pan, and the cover must stay near the view.
    pub reach: f64,
    /// Seconds between two views below which their change gives no velocity: the change still counts as a gesture.
    pub min_interval: f64,
}

impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            debounce: 0.15,
            cover_offset: 2,
            lookahead: 0.5,
            reach: 2.0,
            min_interval: 1e-3,
        }
    }
}

/// What the camera is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gesture {
    /// A gesture is under way: the view changed within the debounce.
    pub moving: bool,
    /// The view's centre velocity, in plane units a second.
    pub velocity: [f64; 2],
}

/// The camera's samples, one a frame.
#[derive(Clone, Debug)]
pub struct Motion {
    settings: MotionSettings,
    /// The last view seen and when.
    last: Option<(f64, [f64; 4])>,
    /// When the view last changed.
    moved: f64,
    velocity: [f64; 2],
}

impl Motion {
    /// A camera that has not been seen yet: at rest.
    pub fn new(settings: MotionSettings) -> Self {
        Self {
            settings,
            last: None,
            moved: f64::NEG_INFINITY,
            velocity: [0.0; 2],
        }
    }

    /// Takes the view `[u₀, v₀, u₁, v₁]` as of `now` seconds, and says what the camera is doing. A view that is the
    /// last one exactly has not moved; one frame's change is a gesture for the debounce after it.
    pub fn observe(&mut self, now: f64, view: [f64; 4]) -> Gesture {
        let centre = |v: [f64; 4]| [0.5 * (v[0] + v[2]), 0.5 * (v[1] + v[3])];
        if let Some((then, was)) = self.last {
            if was != view {
                let dt = now - then;
                // Two views a hair apart in time are one move: dividing by that gap would give a velocity of no
                // meaning, so the last velocity stands.
                if dt >= self.settings.min_interval {
                    let (a, b) = (centre(was), centre(view));
                    self.velocity = [(b[0] - a[0]) / dt, (b[1] - a[1]) / dt];
                }
                self.moved = now;
            } else if now - self.moved >= self.settings.debounce {
                self.velocity = [0.0; 2];
            }
        }
        self.last = Some((now, view));
        Gesture {
            moving: now - self.moved < self.settings.debounce,
            velocity: self.velocity,
        }
    }
}

/// Which plane the quads asked for are of while a drag changes the plane each frame: one is kept until its cover is
/// drawn, then the newest is taken and those between are skipped. Don't follow every edit: each would drop the last
/// one's jobs, and no plane's cover would land before the drag ends.
#[derive(Clone, Debug)]
pub struct Sampler<P> {
    hand: Option<P>,
}

impl<P> Default for Sampler<P> {
    fn default() -> Self {
        Self { hand: None }
    }
}

impl<P: Clone> Sampler<P> {
    /// The plane to ask for this frame, `newest` the view's: the one in hand while it is `held`, which the caller says
    /// where a drag is live, the cover in hand is still to come and `newest` is another plane; else `newest`.
    pub fn next(&mut self, newest: &P, held: impl FnOnce(&P) -> bool) -> P {
        if !self.hand.as_ref().is_some_and(held) {
            self.hand = Some(newest.clone());
        }
        self.hand.clone().unwrap_or_else(|| newest.clone())
    }

    /// The plane last asked for.
    pub fn hand(&self) -> Option<&P> {
        self.hand.as_ref()
    }
}

/// The cells of `cells`' ancestors `offset` levels up, each once, in the order the cells first reach them: the cover
/// asked for in motion. A cell with no ancestor that high stands for itself.
pub fn coarse_cover(cells: &[QuadAddress], offset: i32) -> Vec<QuadAddress> {
    let mut cover: Vec<QuadAddress> = Vec::new();
    for cell in cells {
        let up = cell
            .ancestor_at(cell.level.saturating_sub(offset.max(0)))
            .unwrap_or(*cell);
        if !cover.contains(&up) {
            cover.push(up);
        }
    }
    cover
}

/// `view` moved along `velocity` for `lookahead` seconds, and the view with it: the rectangle the prefetch wants
/// quads of, reaching at most `reach` view widths past the view on a side. A view at rest is its own prefetch.
pub fn prefetch_rect(view: [f64; 4], velocity: [f64; 2], lookahead: f64, reach: f64) -> [f64; 4] {
    let (w, h) = (view[2] - view[0], view[3] - view[1]);
    let d = [
        (velocity[0] * lookahead).clamp(-reach * w, reach * w),
        (velocity[1] * lookahead).clamp(-reach * h, reach * h),
    ];
    [
        view[0] + d[0].min(0.0),
        view[1] + d[1].min(0.0),
        view[2] + d[0].max(0.0),
        view[3] + d[1].max(0.0),
    ]
}
