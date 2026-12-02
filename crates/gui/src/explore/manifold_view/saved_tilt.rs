//! The tilt of a chart saved at a tilt (render_gui_spec §G2; chart_reference §1.1): its stored pair `(q₁, q₂)` is not
//! orthonormal and its named dimensions are not off its plane, so both tilt maps act in the orthonormal frame
//! `(q̂₁, q̂₂⊥, t̂_X, t̂_Y)` built from it, and the tilted pair is the stored pair carried by the map: `(M q₁, M q₂)`.
//!
//! - `q̂₁ = q₁/|q₁|`, `q̂₂⊥ = normalise(q₂ − (q₂·q̂₁) q̂₁)`.
//! - A target `e` is projected off the plane and normalised, `t̂ = t/|t|`; the second is also orthogonalised against the
//!   first. A dimension whose `|t|²` is at most [`VANISHES`] is no target; a second that vanishes is the one-target case.
//! - `M` is the kernel's map ([`SliceFrame::latent_basis`]) on `(a, b, X, Y) → (q̂₁, q̂₂⊥, t̂_X, t̂_Y)`. At both angles 0
//!   the stored pair is returned as it is, so the chart reopens bit for bit.
//!
//! The tilt's state is the slice frame (angles, targets, map) beside the chart, and the plane is the tilted pair at the
//! frame, times the zoom the view holds ([`zoom`]). Don't re-orthonormalise the stored pair: a pair saved under Lean each
//! axis with one target and both angles set is skewed, and carrying `q₂` rather than giving `M q̂₂⊥` the length `|q₂|`
//! keeps the tilt continuous at 0.

use engine::contract::set_field::SetField;
use engine::contract::sim_config::{Latent, Plane, SimConfig, SliceFrame, TiltMap, LATENT_DIM};

use super::saved::SavedChart;
use super::tilt::{tilt_range, Angles};
use super::{add, axis, dot, frame_edit, norm, Target};

/// `|t|²` at or under which a projected dimension is no target: its angle to the plane has a sine of 10⁻⁶.
pub const VANISHES: f64 = 1e-12;

/// The orthonormal frame of a stored pair, and the pair in it.
#[derive(Clone, Copy, Debug)]
struct Ortho {
    /// `q̂₁`.
    e1: Latent,
    /// `q̂₂⊥`.
    e2: Latent,
    /// `|q₁|`.
    l1: f64,
    /// `q₂·q̂₁`.
    c1: f64,
    /// `q₂·q̂₂⊥`, `|q₂⊥|`.
    c2: f64,
}

impl Ortho {
    /// The frame of `plane`'s pair; `None` where it spans no plane or is not finite.
    fn of(plane: &Plane) -> Option<Self> {
        let l1 = norm(&plane.q1);
        let e1 = plane.q1.map(|v| v / l1);
        let c1 = dot(&plane.q2, &e1);
        let off = add(&plane.q2, -c1, &e1);
        let c2 = norm(&off);
        let e2 = off.map(|v| v / c2);
        let finite = [l1, c1, c2].iter().all(|v| v.is_finite());
        (finite && l1 > 0.0 && c2 > 0.0).then_some(Self { e1, e2, l1, c1, c2 })
    }

    /// The dimension `d` projected off the plane, and off `against` where given, normalised, and whether the projection
    /// moved it; `None` where it vanishes.
    fn target(&self, d: usize, against: Option<&Latent>) -> Option<(Latent, bool)> {
        let moved = self.e1[d] != 0.0 || self.e2[d] != 0.0;
        let mut t = add(
            &add(&axis(d, 1.0), -self.e1[d], &self.e1),
            -self.e2[d],
            &self.e2,
        );
        if let Some(h) = against {
            t = add(&t, -dot(&t, h), h);
        }
        let square = dot(&t, &t);
        (square > VANISHES).then(|| (t.map(|v| v / square.sqrt()), moved))
    }
}

/// A target the Tilt section offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The named dimension.
    pub dim: usize,
    /// Whether the plane moves it: the entry is listed marked.
    pub projected: bool,
}

/// The name an offer is listed under: the dimension's, marked where projected.
pub fn name(offer: Offer) -> String {
    let name = super::AXES[offer.dim];
    if offer.projected {
        format!("{name} ⊥")
    } else {
        name.to_owned()
    }
}

/// The targets `chart` offers: every named dimension but its first parent's two axes, projected off its plane, the
/// vanishing ones dropped. Empty where its pair spans no plane.
pub fn offers(chart: &SavedChart) -> Vec<Offer> {
    let home = chart.view();
    let Some(o) = Ortho::of(&chart.plane) else {
        return Vec::new();
    };
    (0..LATENT_DIM)
        .filter(|&d| d != home.a && d != home.b)
        .filter_map(|dim| {
            o.target(dim, None)
                .map(|(_, projected)| Offer { dim, projected })
        })
        .collect()
}

/// The pair `chart` has at `frame`'s angles, targets and map, at the stored scale; `None` where the pair spans no plane
/// or a target of the frame is not offered.
pub fn pair(chart: &SavedChart, frame: &SliceFrame) -> Option<(Latent, Latent)> {
    let stored = (chart.plane.q1, chart.plane.q2);
    if frame.tau1 == 0.0 && frame.tau2 == 0.0 {
        return Some(stored);
    }
    let o = Ortho::of(&chart.plane)?;
    let (x, y) = (
        usize::try_from(frame.tilt_x).ok()?,
        usize::try_from(frame.tilt_y).ok()?,
    );
    let home = chart.view();
    let ok = |d: usize| d < LATENT_DIM && d != home.a && d != home.b;
    if !(ok(x) && ok(y)) {
        return None;
    }
    let (tx, _) = o.target(x, None)?;
    let ty = if y == x {
        None
    } else {
        o.target(y, Some(&tx)).map(|(t, _)| t)
    };
    let on = SliceFrame {
        tilt_x: 2,
        tilt_y: if ty.is_some() { 3 } else { 2 },
        ..*frame
    };
    let (u1, u2) = on.latent_basis(0, 1, 1.0, 0.0)?;
    let zero = [0.0; LATENT_DIM];
    let image = |u: &Latent| {
        let mut w = add(&add(&zero, u[0], &o.e1), u[1], &o.e2);
        w = add(&w, u[2], &tx);
        match &ty {
            Some(ty) => add(&w, u[3], ty),
            None => w,
        }
    };
    let (w1, w2) = (image(&u1), image(&u2));
    let q1 = w1.map(|v| v * o.l1);
    let q2 = add(&w2.map(|v| v * o.c2), o.c1, &w1);
    let finite = q1.iter().chain(&q2).all(|v| v.is_finite());
    finite.then_some((q1, q2))
}

/// The zoom of `sim`'s view of `chart`: the ratio of its pair to the tilted pair at its frame; `None` where it is no
/// zoom of it.
pub fn zoom(chart: &SavedChart, sim: &SimConfig) -> Option<f64> {
    let (p1, _) = pair(chart, &sim.slice.frame)?;
    let k = dot(&sim.plane.q1, &p1) / dot(&p1, &p1);
    (k.is_finite() && k > 0.0).then_some(k)
}

/// `frame` with the tilt of `chart` at its own zero: the angles 0, each target one the chart offers (the frame's where it
/// is, else the first), the rest as it was. The plan is unclear here; chose to zero the frame's angles on a chart saved
/// at a tilt, because they were the parent's and the chart's own tilt starts at none.
pub fn own_frame(chart: &SavedChart, frame: SliceFrame) -> SliceFrame {
    let offered = offers(chart);
    let target = |t: u32| {
        let dim = usize::try_from(t).ok();
        let fits = offered.iter().any(|o| Some(o.dim) == dim);
        match (fits, offered.first()) {
            (false, Some(first)) => u32::try_from(first.dim).unwrap_or(t),
            _ => t,
        }
    };
    SliceFrame {
        tau1: 0.0,
        tau2: 0.0,
        tilt_x: target(frame.tilt_x),
        tilt_y: target(frame.tilt_y),
        ..frame
    }
}

/// The angles of `sim`'s tilt of a chart saved at a tilt: the frame's, with no rotation.
// The plan is unclear here; chose no γ on such a chart, because the slice frame stores no rotation and the stored pair
// has no axes to turn about.
pub fn angles(sim: &SimConfig) -> Angles {
    Angles {
        tau1: sim.slice.frame.tau1,
        tau2: sim.slice.frame.tau2,
        gamma: 0.0,
    }
}

/// The edit setting `frame` on `chart` at `sim`'s zoom: the frame and the tilted pair, one history entry. `None` where
/// the tilt is not built on this pair or the view is no zoom of it.
fn edit(chart: &SavedChart, sim: &SimConfig, frame: SliceFrame) -> Option<SetField> {
    let k = zoom(chart, sim)?;
    let (q1, q2) = pair(chart, &frame)?;
    let scaled = |q: Latent| if k == 1.0 { q } else { q.map(|v| v * k) };
    Some(frame_edit(frame, Some((scaled(q1), scaled(q2)))))
}

/// The tilt to `(τ₁, τ₂)` degrees on `sim`'s chart, within the map's span.
pub fn turn(chart: &SavedChart, sim: &SimConfig, tau1: f64, tau2: f64) -> Option<SetField> {
    let frame = sim.slice.frame;
    let (lo, hi) = tilt_range(frame.tilt_map);
    edit(
        chart,
        sim,
        SliceFrame {
            tau1: tau1.clamp(lo, hi),
            tau2: tau2.clamp(lo, hi),
            ..frame
        },
    )
}

/// The pick of `dim` as `which`'s target; `None` for the one it already is or one not offered.
pub fn pick(chart: &SavedChart, sim: &SimConfig, which: Target, dim: usize) -> Option<SetField> {
    let frame = sim.slice.frame;
    let to = u32::try_from(dim).ok()?;
    let now = match which {
        Target::X => frame.tilt_x,
        Target::Y => frame.tilt_y,
    };
    if to == now || !offers(chart).iter().any(|o| o.dim == dim) {
        return None;
    }
    let picked = match which {
        Target::X => SliceFrame {
            tilt_x: to,
            ..frame
        },
        Target::Y => SliceFrame {
            tilt_y: to,
            ..frame
        },
    };
    edit(chart, sim, picked)
}

/// The choice of `map`: the angles within its span, the pair re-tilted. `None` for the map it already is.
pub fn map(chart: &SavedChart, sim: &SimConfig, map: TiltMap) -> Option<SetField> {
    let frame = sim.slice.frame;
    if frame.tilt_map == map {
        return None;
    }
    let (lo, hi) = tilt_range(map);
    edit(
        chart,
        sim,
        SliceFrame {
            tilt_map: map,
            tau1: frame.tau1.clamp(lo, hi),
            tau2: frame.tau2.clamp(lo, hi),
            ..frame
        },
    )
}

/// The reset of the tilt to none, at `sim`'s zoom.
pub fn reset(chart: &SavedChart, sim: &SimConfig) -> Option<SetField> {
    edit(
        chart,
        sim,
        SliceFrame {
            tau1: 0.0,
            tau2: 0.0,
            ..sim.slice.frame
        },
    )
}

/// The reset of the zoom to 1 at `sim`'s tilt.
pub fn unzoom(chart: &SavedChart, sim: &SimConfig) -> Option<SetField> {
    let (q1, q2) = pair(chart, &sim.slice.frame)?;
    Some(frame_edit(sim.slice.frame, Some((q1, q2))))
}
