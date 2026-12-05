//! The tilt of a chart saved at a tilt (render_gui_spec §G2; chart_reference §1.1): the pair's orthonormal frame and the
//! tilted pair are the engine's ([`engine::path::saved_tilt`]); this module builds the slice-frame edits that set them.
//! The tilt's state is the slice frame (angles, targets, map) beside the chart, and the plane is the tilted pair at the
//! frame, times the zoom the view holds ([`zoom`]).

use engine::contract::set_field::SetField;
use engine::contract::sim_config::{Latent, SimConfig, SliceFrame, TiltMap};
use engine::path::saved_tilt::Oblique;
use engine::path::TiltSpec;

use super::saved::SavedChart;
use super::tilt::{tilt_range, Angles};
use super::{dot, frame_edit, Target};

/// `|t|²` at or under which a projected dimension is no target: its angle to the plane has a sine of 10⁻⁶.
pub const VANISHES: f64 = 1e-12;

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
    Oblique::of(&chart.plane).map_or_else(Vec::new, |o| {
        o.offers((home.a, home.b), VANISHES)
            .into_iter()
            .map(|(dim, projected)| Offer { dim, projected })
            .collect()
    })
}

/// The pair `chart` has at `frame`'s angles, targets and map, at the stored scale; `None` where the pair spans no plane
/// or a target of the frame is not offered.
pub fn pair(chart: &SavedChart, frame: &SliceFrame) -> Option<(Latent, Latent)> {
    let spec = TiltSpec {
        tau1: frame.tau1,
        tau2: frame.tau2,
        map: frame.tilt_map,
        x: frame.tilt_x,
        y: frame.tilt_y,
    };
    let home = chart.view();
    Oblique::of(&chart.plane)?.tilted(&chart.plane, (home.a, home.b), &spec, VANISHES)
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
