//! Degeneracy routing (ic_inspector_scratchpad § "Degeneracy routing"): which of the two ingestion paths integrates an
//! IC the Inspector built, and the check of one against the other.
//!
//! - **Chart-encode**: the IC's latent point `z = E(C(x))`, decoded at f64 as `computeIC` decodes it and marched. It is
//!   what the atlas holds at `z`, so lock, centre and mark place the same IC that pane 3 shows.
//! - **Direct inject**: `C(x)` itself, marched (`computeICState`), never through `z`.
//!
//! `κ_C` ([`crate::inspector::readouts::Gauge::kappa`]) past its flag, `1/ε` with `ε` the encode's clamp, routes to
//! direct inject and flags it, naming the site (`ρ → 0` or `R → 0`): there the encode's links reach their clamps and `z`
//! no longer decodes to the IC. Below it both paths run and their difference is reported ([`TwoPath`]): the states'
//! Part 4 distance, which is the ingestion's own error and is judged against [`tolerance`], and the two runs' fates,
//! which are reported and not judged, since a chaotic IC's two runs may part on a rounding of the start.

use kernel::decode::Ic;

use crate::contract::sim_config::{Latent, SimConfig};
use crate::inspector::canonical::canonical;
use crate::inspector::ic_edit::PlainIc;
use crate::inspector::readouts::{
    as_built, compute_ic, compute_ic_state, conditioning_flag, gauge, phys_distance, Orbit,
};
use crate::precision::built_ic;

/// The two paths' agreement factor `k`: they agree where the Part 4 distance between the chart-encode state
/// `D(E(C(x)))` and `C(x)` is at most `k·max(κ_C, 1)·ε₆₄` ([`tolerance`]).
pub const AGREEMENT: f64 = ledger::constants::ROUTING_AGREEMENT.number();

/// The two paths' agreement tolerance at the conditioning `kappa`: `k·max(κ_C, 1)·ε₆₄`. It grows with `κ_C` because the
/// paths differ by the encode's round trip of `C(x)`, whose rounding `C`'s conditioning amplifies: as `R → 0` the
/// distance grows as `κ_C·ε₆₄` with the paths still agreeing. Don't make it absolute: a fixed bound either passes a
/// clamp at a small `κ_C` or fails rounding at a large one.
pub fn tolerance(kappa: f64) -> f64 {
    AGREEMENT * kappa.max(1.0) * f64::EPSILON
}

/// The ingestion path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// Through the latent point `z`.
    ChartEncode,
    /// `C(x)` itself.
    DirectInject,
}

/// Where canonicalisation is ill-conditioned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    /// `ρ → 0`: the rotation pin is undefined.
    Rho,
    /// `R → 0`: the scale is undefined.
    Size,
}

/// The route of one IC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    /// `κ_C`.
    pub kappa: f64,
    /// The path that integrates it.
    pub path: Path,
    /// The site, where `κ_C` is past its flag.
    pub site: Option<Site>,
}

impl Route {
    /// Whether the route is flagged: direct inject past the threshold.
    pub fn flagged(&self) -> bool {
        self.path == Path::DirectInject
    }
}

/// The threshold `κ_C` routes at: [`conditioning_flag`], `1/ε`.
pub fn threshold() -> f64 {
    conditioning_flag()
}

/// The route of `ic` under `threshold`; `None` where it has no centre-of-mass frame.
pub fn route_at(ic: &PlainIc, threshold: f64) -> Option<Route> {
    let kappa = gauge(ic)?.kappa;
    if kappa.is_nan() || kappa >= threshold {
        let size = libm::sqrt(ic.inertia());
        let share = canonical(ic).map_or(0.0, |c| libm::hypot(c.rho_t[0], c.rho_t[1]));
        let site = if share < size { Site::Rho } else { Site::Size };
        return Some(Route {
            kappa,
            path: Path::DirectInject,
            site: Some(site),
        });
    }
    Some(Route {
        kappa,
        path: Path::ChartEncode,
        site: None,
    })
}

/// The route of `ic` ([`route_at`] at [`threshold`]).
pub fn route(ic: &PlainIc) -> Option<Route> {
    route_at(ic, threshold())
}

/// The chart-encode path's latent point and its decode.
pub type Encoded = (Latent, Ic<f64>);

/// The two paths' states of `ic`: `C(x)` and, where `ic` has a finite latent point, that point and its decode at f64 as
/// `computeIC` decodes it. `None` where `ic` has no state.
pub fn states(ic: &PlainIc, sim: &SimConfig) -> Option<(Ic<f64>, Option<Encoded>)> {
    let direct = built_ic(&as_built(ic)?);
    let encoded = ic.latent().and_then(|z| {
        let (decoded, _) = crate::inspector::gpu_trace::Start::Latent(z)
            .decoded(sim)
            .ok()?;
        Some((z, decoded))
    });
    Some((direct, encoded))
}

/// The Part 4 distance from `C(x)` to the chart-encode state `D(E(C(x)))`; `None` where `ic` has no state or no
/// latent point.
pub fn distance(ic: &PlainIc, sim: &SimConfig) -> Option<f64> {
    let (direct, encoded) = states(ic, sim)?;
    encoded.map(|(_, decoded)| phys_distance(&direct, &decoded))
}

/// The two paths run and compared, for an IC below the threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoPath {
    /// The Part 4 distance from `C(x)` to the chart-encode state.
    pub distance: f64,
    /// The tolerance it is judged against ([`tolerance`] at the IC's `κ_C`).
    pub tolerance: f64,
    /// Whether both runs end in the same class with the same escaper or pair.
    pub same_fate: bool,
    /// `|t_end|`'s difference between the two runs.
    pub t_end_gap: f64,
}

impl TwoPath {
    /// Whether the two paths agree: the states within the tolerance. The fates are reported beside it, not judged.
    pub fn agree(&self) -> bool {
        self.distance <= self.tolerance
    }
}

/// An IC routed and integrated: its route, its latent point where it has one, the routed path's orbit, and the two-path
/// check where both ran.
#[derive(Clone, Debug, PartialEq)]
pub struct Routed {
    /// The route.
    pub route: Route,
    /// The latent point, `E(C(x))`, where it is finite.
    pub z: Option<Latent>,
    /// The orbit of the routed path.
    pub orbit: Orbit,
    /// Both paths compared, below the threshold.
    pub check: Option<TwoPath>,
}

/// `ic` routed and integrated under `sim`: below the threshold the chart-encode orbit, with the direct one run beside
/// it and the two compared; past it the direct orbit alone, flagged.
pub fn inspect(sim: &SimConfig, ic: &PlainIc) -> Result<Routed, String> {
    let route = route(ic).ok_or("the IC has no centre-of-mass frame")?;
    let x = as_built(ic).ok_or("the IC has no state")?;
    let z = ic.latent();
    let direct = compute_ic_state(sim, &x).map_err(|e| e.0)?;
    let (Path::ChartEncode, Some(at)) = (route.path, z) else {
        return Ok(Routed {
            route: Route {
                path: Path::DirectInject,
                ..route
            },
            z,
            orbit: direct,
            check: None,
        });
    };
    let encoded = compute_ic(sim, &at).map_err(|e| e.0)?;
    let check = TwoPath {
        distance: phys_distance(&direct.ic, &encoded.ic),
        tolerance: tolerance(route.kappa),
        same_fate: encoded.state() == direct.state()
            && kernel::payload::sd_detail(encoded.sim_state.packed_a)
                == kernel::payload::sd_detail(direct.sim_state.packed_a),
        t_end_gap: (encoded.t_end() - direct.t_end()).abs(),
    };
    Ok(Routed {
        route,
        z,
        orbit: encoded,
        check: Some(check),
    })
}
