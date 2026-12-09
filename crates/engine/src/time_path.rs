//! A path between views whose window reads time (chart_composition § 17 and § 18.4): the morph's time and the lock's
//! time. Time is the map's last coordinate ([`crate::time_coordinate`]), so a path treats it as it treats a latent one.
//!
//! **The morph** ([`TimeBlend`]) blends time linearly: the time a pixel reads on a frame is the line between the time
//! it reads at `A` and at `B`, so two time windows blend like any two windows, an IC-only end (every pixel at its
//! playhead) blends with a time axis, and nothing in the planner cuts. The ends are exact: at `s = 0` and `s = 1` the
//! frame's time is its end's own, by selection and not by arithmetic, since `a + s·(b − a)` need not return `b` bitwise at
//! `s = 1`.
//!
//! **The lock** ([`TimeLock`]) records the pinned pixel's time beside its start state: the anchor is `(IC, t)`. `t` is
//! held off the sim key, in the view, as the window along time is a view (§ 18.1): a lock's navigation moves no key.
//! An end whose window leans toward time holds `t` by moving its playhead, the window's centre along time, as a latent
//! end holds its anchor by moving `z₀` (`crate::path::hold_plane`). An end that leans toward none reads one time at
//! every pixel, its playhead, the app's clock: the lock does not drag the clock, so the end *slides*, its pin showing
//! the time it showed when the lock took it, and a morph from a time axis to it moves the pin's time from `t` to that
//! one along a line, with no jump. Tilt, zoom and slice about the pin keep each end's pin time, wherever it is.

use crate::path::lock::solve;
use crate::time_coordinate::{Axis, TimeRefused, TimedPlane, Zoomed};

/// The pointwise line from `a` to `b` at `s`, exact at both ends by selection.
fn line(a: f64, b: f64, s: f64) -> f64 {
    if s == 0.0 {
        a
    } else if s == 1.0 {
        b
    } else {
        // Don't write `(1 - s)·a + s·b`: where `a == b` it rounds off `a` at interior `s` (3.0 at s = 0.01 gives
        // 2.9999999999999996), which moves a row off its boundary mid-morph for a pixel both ends read alike.
        a + s * (b - a)
    }
}

/// A morph's time at the share `s`, from `a`'s window to `b`'s.
#[derive(Clone, Copy, Debug)]
pub struct TimeBlend<'a> {
    a: &'a TimedPlane,
    b: &'a TimedPlane,
    s: f64,
}

impl<'a> TimeBlend<'a> {
    /// The frame at `s`, refused unless `s` is finite and in `[0, 1]`.
    pub fn new(a: &'a TimedPlane, b: &'a TimedPlane, s: f64) -> Result<Self, TimeRefused> {
        match s.is_finite() && (0.0..=1.0).contains(&s) {
            true => Ok(Self { a, b, s }),
            false => Err(TimeRefused::NotFinite),
        }
    }

    /// The time at the screen point `(s, u)` on this frame.
    pub fn time_at(&self, s: f64, u: f64) -> f64 {
        line(self.a.time_at(s, u), self.b.time_at(s, u), self.s)
    }

    /// The frame's horizon: the march's top blends as the window does.
    pub fn horizon(&self) -> f64 {
        line(self.a.time.horizon, self.b.time.horizon, self.s)
    }

    /// The target time at `(s, u)`, checked against the frame's horizon.
    pub fn target(&self, s: f64, u: f64) -> Result<f64, TimeRefused> {
        let t = self.time_at(s, u);
        if !t.is_finite() {
            return Err(TimeRefused::NotFinite);
        }
        if t < 0.0 {
            return Err(TimeRefused::BeforeStart { t });
        }
        if t > self.horizon() {
            return Err(TimeRefused::PastHorizon {
                t,
                horizon: self.horizon(),
            });
        }
        Ok(t)
    }

    /// The boundary at `(s, u)` on the grid of quantum `quantum`: the latest at or before its target time.
    pub fn index_at(&self, s: f64, u: f64, quantum: f64) -> Result<u64, TimeRefused> {
        crate::time_coordinate::index_at_or_before(quantum, self.target(s, u)?)
    }
}

/// A lock's time: the pinned pixel's address and the time it showed when the lock was recorded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeLock {
    /// The pin's address in the window's `[0, 1]²`.
    pub pin: [f64; 2],
    /// The anchor's latent point, the IC the pin shows on the view the lock was recorded on.
    pub z: [f64; 8],
    /// The anchor's time.
    pub t: f64,
}

/// One end of a locked path: its view, whether it holds the anchor's time, and the time its pin shows.
#[derive(Clone, Debug, PartialEq)]
pub struct LockedEnd {
    /// The view, its playhead re-centred so its pin shows [`LockedEnd::pin_time`].
    pub view: TimedPlane,
    /// Whether the end holds the anchor's time. Decided when the lock takes the end and kept through every edit: a
    /// tilt toward time does not make a sliding end hold, as a tilt does not make a latent end hold a state it
    /// couldn't.
    pub holds: bool,
    /// The time the pin shows: the anchor's where the end holds it, its own where it slides.
    pub pin_time: f64,
    /// Whether the playhead reached [`LockedEnd::pin_time`] bit for bit; where the playhead's spacing is coarser than
    /// the time's, the nearer of the two floats either side.
    pub exact: bool,
    /// The IC the pin shows: the anchor's latent point, held by `z₀` as a latent end holds it.
    pub z: [f64; 8],
}

impl TimeLock {
    /// The lock of `view` at its pixel `pin`: the time the pixel reads, refused where it is not finite.
    pub fn record(view: &TimedPlane, pin: [f64; 2]) -> Result<Self, TimeRefused> {
        let t = view.time_at(pin[0], pin[1]);
        let z = view.point(pin[0], pin[1]);
        match t.is_finite() && pin.iter().all(|x| x.is_finite()) && z.iter().all(|x| x.is_finite())
        {
            true => Ok(Self { pin, z, t }),
            false => Err(TimeRefused::NotFinite),
        }
    }

    /// `view` taken as an end of the path: holding `t` where its window leans toward time, sliding at its own pin time
    /// where it reads one time everywhere.
    pub fn end(&self, view: &TimedPlane) -> LockedEnd {
        let holds = view.time.column != [0.0; 2];
        let pin_time = match holds {
            true => self.t,
            false => view.time_at(self.pin[0], self.pin[1]),
        };
        LockedEnd::centred(self.pin, view.clone(), holds, pin_time, self.z)
    }
}

impl LockedEnd {
    fn centred(pin: [f64; 2], view: TimedPlane, holds: bool, pin_time: f64, z: [f64; 8]) -> Self {
        let (view, exact_time) = hold_time(&view, pin, pin_time);
        let (view, exact_ic) = hold_ic(&view, pin, &z);
        Self {
            view,
            holds,
            pin_time,
            exact: exact_time && exact_ic,
            z,
        }
    }

    fn again(&self, pin: [f64; 2], view: TimedPlane, pin_time: f64) -> Self {
        Self::centred(pin, view, self.holds, pin_time, self.z)
    }

    /// The end tilted toward time about the pin: the axis turned about the window's centre, then `z₀` and the playhead
    /// re-centred, so the pin keeps its IC and its time.
    pub fn tilt(&self, pin: [f64; 2], axis: Axis, degrees: f64) -> Result<Self, TimeRefused> {
        let view = self.view.tilt_toward_time(axis, degrees)?;
        Ok(self.again(pin, view, self.pin_time))
    }

    /// The end zoomed about the pin by `k`: columns scaled about the centre, the playhead re-centred. The time axis
    /// floors at one boundary ([`TimedPlane::zoom`]).
    pub fn zoom(
        &self,
        pin: [f64; 2],
        k: f64,
        quantum: f64,
        pixels: [u32; 2],
    ) -> Result<(Self, Zoomed), TimeRefused> {
        let zoomed = self.view.zoom(k, quantum, pixels)?;
        Ok((self.again(pin, zoomed.view.clone(), self.pin_time), zoomed))
    }

    /// The end sliced along time to the playhead `t`: on an end that holds, the window pans along time and the pin,
    /// held, keeps its time, so nothing moves at the pin (the slice is inert); on an end that slides, the window's
    /// centre is `t` and the pin reads `t` plus its offset along the window (zero on an end that reads one time
    /// everywhere), which becomes its own pin time.
    pub fn slice(&self, pin: [f64; 2], t: f64) -> Result<Self, TimeRefused> {
        let view = self.view.with_playhead(t)?;
        let pin_time = match self.holds {
            true => self.pin_time,
            false => view.time_at(pin[0], pin[1]),
        };
        Ok(self.again(pin, view, pin_time))
    }
}

/// `view` with `z₀` re-solved so its pixel `pin` reads the latent point `target`, componentwise bit for bit where a
/// float does, with whether every component did.
fn hold_ic(view: &TimedPlane, pin: [f64; 2], target: &[f64; 8]) -> (TimedPlane, bool) {
    let at = |z0: &[f64; 8]| {
        let mut v = view.clone();
        v.plane.z0 = *z0;
        v.point(pin[0], pin[1])
    };
    let offset = at(&[0.0; 8]);
    let first = core::array::from_fn(|i| target[i] - offset[i]);
    let (z0, held) = solve(first, target, at);
    let mut out = view.clone();
    out.plane.z0 = z0;
    (out, held.iter().all(|&h| h))
}

/// `view` with its playhead re-solved so its pixel `pin` reads `target`, bit for bit where a float does (`solve`'s
/// bracket and bisection: the pixel's time is one rounded sum with the playhead a term, non-decreasing in it), with
/// whether it did.
fn hold_time(view: &TimedPlane, pin: [f64; 2], target: f64) -> (TimedPlane, bool) {
    let at = |p: &[f64; 1]| {
        let mut v = view.clone();
        v.time.playhead = p[0];
        [v.time_at(pin[0], pin[1])]
    };
    let offset = at(&[0.0])[0];
    let (c, held) = solve([target - offset], &[target], at);
    let mut out = view.clone();
    out.time.playhead = c[0];
    (out, held[0])
}
