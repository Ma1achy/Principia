//! The initial-condition constructor's shape sphere (render_gui_spec §G8): the Inspector's pane 2 sphere, whose point is
//! the IC's signed `n̂`, dragged over the whole sphere to set the IC's shape.
//!
//! **What a drag holds.** Only the shape changes. The IC keeps its masses, its `√I`, the direction of `ρ`, its centre of
//! mass and its centre-of-mass velocity, and its Jacobi momenta in the frame with `ρ̃` on `+x`. With the masses, `ρ`'s
//! direction and `√I` held, the Jacobi momenta in that frame are the lab frame's turned by a held angle and unscaled,
//! and the particle momenta are a function of the Jacobi momenta and the masses alone (`momentum::to_particles`), so
//! every body's velocity is held exactly: a drag replaces the positions and nothing else.
//!
//! **The positions are the shape sphere chart's own placement** ([`shape_sphere::place`], `Φ`'s configuration:
//! chart_reference §3.2's closed-form inverse, unweighted and reconstructed by the shared `config::reconstruct`), with
//! the chart's gauge parameters set to the IC's: its inertia `I` the IC's, its fibre phase `φ_f` the direction of
//! the IC's `ρ`, then moved onto the IC's centre of mass. Don't route a drag through the IC's latent point (`encode`,
//! then the chart's `D_mom` on the held block): that is the lookup, which clamps the momenta and has no point at a
//! collision. The start read here ([`start`]) is of `C` of the state built ([`crate::precision::compute_built`]); the app
//! integrates a drag, as every IC edit, through the IC's latent point, which has none at a collision.
//!
//! **The frame at `ρ̃ = 0`.** At the collision of bodies 0 and 1, `n̂ = (−1, 0, 0)`, `ρ` has no direction, so the
//! constructor keeps the angle of `ρ` from the IC's last state with `ρ̃ ≠ 0` ([`HeldFrame`]) and places `ρ` along it, so a
//! drag off the landmark restores `ρ` where it was. A drag landing near the landmark leaves `r₁ − r₀` as rounding,
//! so the frame holds the angle each IC was placed along rather than reading it back. An IC that has never had
//! `ρ̃ ≠ 0` takes the decode's angle 0.
//!
//! **The mirror twin** ([`twin`]) is `Π·x`, the reflection `y → −y` of positions and velocities: `L_z` opposite, its
//! shape at `(θ, π − φ)`, and the same fate. It is shown, never enforced: a drag onto its point reaches the twin only
//! where the held momenta are their own mirror image, so [`is_twin`] compares whole states up to the gauge, never
//! shapes alone.

use kernel::chart::shape_sphere::{place, spherical};
use kernel::decode::descriptor::{describe, energy};
use kernel::decode::mass::Masses;
use kernel::decode::Ic;
use kernel::detect::t0::t0;
use kernel::payload::STATE_COLLISION;

use crate::contract::sim_config::SimConfig;
use crate::inspector::canonical::{canonical, Hopf};
use crate::inspector::ic_edit::PlainIc;
use crate::precision::{built_ic, march_key};

/// The shape-sphere round trip's bound, `‖shape(Φ(n)) − n‖` (the constants register's `shape_roundtrip_bound`): how
/// near a drag's IC's point must be to the point dragged to.
pub const ROUND_TRIP: f64 = ledger::constants::SHAPE_ROUNDTRIP_BOUND.number();

/// The direction of `ρ = r₁ − r₀` of `ic`, `atan2(ρ_y, ρ_x)`; `None` where `ρ = 0` or is not finite.
pub fn rho_angle(ic: &PlainIc) -> Option<f64> {
    let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let finite = rho.iter().all(|x| x.is_finite());
    (finite && (rho[0] != 0.0 || rho[1] != 0.0)).then(|| libm::atan2(rho[1], rho[0]))
}

/// The constructor's memory of the frame: the angle `ρ` is placed along where the IC has no direction of its own, and the
/// positions of bodies 0 and 1 of the last IC the constructor placed along it.
///
/// A placed IC's `ρ` points along the angle by construction, but at the dragged landmark `r₁ − r₀` is rounding alone
/// (a few ulp of the positions), whose `atan2` is noise. So the angle of an IC the constructor placed is the angle it
/// was placed along, never read back from its positions. The match is on `r₀` and `r₁` alone, which decide `ρ`, so an
/// edit of the masses, the velocities or body 2 keeps the frame; an edit that moves them without turning `ρ` (a scale)
/// carries it
/// ([`HeldFrame::carry`]). Don't drop `placed` for a floor on `‖ρ‖`: any floor is a guess at the rounding, and a drag
/// that stops just past it turns the system.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeldFrame {
    /// The angle, in radians: the one the last placed IC was placed along, or the angle of `ρ` of the IC's last state
    /// with `ρ̃ ≠ 0`; 0 if it never had one.
    pub angle: f64,
    /// `r₀` and `r₁` of the last IC placed along `angle`, while they are the IC's.
    pub placed: Option<[[f64; 2]; 2]>,
}

impl HeldFrame {
    /// Records `ic`'s angle of `ρ`: kept where `ic` has the `r₀` and `r₁` last placed or `ρ̃ = 0`, else read from `ic`.
    pub fn observe(&mut self, ic: &PlainIc) {
        if self.holds(ic) {
            return;
        }
        self.placed = None;
        if let Some(a) = rho_angle(ic) {
            self.angle = a;
        }
    }

    /// The angle `ρ` is placed along for `ic`: the held one where `ic` has the `r₀` and `r₁` last placed or no `ρ`, else
    /// its own.
    pub fn of(&self, ic: &PlainIc) -> f64 {
        if self.holds(ic) {
            return self.angle;
        }
        rho_angle(ic).unwrap_or(self.angle)
    }

    /// `ic` with its shape set to `n`, `ρ` placed along `angle`, recorded as the IC last placed ([`reshape_along`]).
    pub fn place(&mut self, ic: &PlainIc, n: [f64; 3], angle: f64) -> Option<PlainIc> {
        let next = reshape_along(ic, n, angle)?;
        self.angle = angle;
        self.placed = Some(pair(&next));
        Some(next)
    }

    /// Whether `ic`'s `r₀` and `r₁` are the ones last placed.
    pub fn holds(&self, ic: &PlainIc) -> bool {
        self.placed == Some(pair(ic))
    }

    /// The frame kept through an edit from `from` to `to` that moves the positions without turning `ρ` (a scale about
    /// a point): a placed IC stays placed.
    pub fn carry(&mut self, from: &PlainIc, to: &PlainIc) {
        if self.holds(from) {
            self.placed = Some(pair(to));
        }
    }

    /// The frame turned by `by` radians with the IC, `from` the IC before the turn and `to` after: the held angle turns,
    /// and a placed IC stays placed.
    pub fn turn(&mut self, by: f64, from: &PlainIc, to: &PlainIc) {
        let placed = self.holds(from);
        self.angle = self.of(from) + by;
        self.placed = placed.then_some(pair(to));
    }
}

/// `r₀` and `r₁` of `ic`, which decide `ρ`.
fn pair(ic: &PlainIc) -> [[f64; 2]; 2] {
    [ic.r[0], ic.r[1]]
}

/// The point `n̂` at the angles `(θ, φ)`: the shape sphere chart's spherical map at `s = θ/2π`, `t = 1 − φ/π`, so
/// the unwrap and the chart give one point for one place.
pub fn n_at(theta: f64, phi: f64) -> [f64; 3] {
    let pi = std::f64::consts::PI;
    spherical(theta / (pi + pi), 1.0 - phi / pi, pi)
}

/// `ic` with its shape set to the point `n` (a unit vector), holding everything else (the module's note), `ρ` placed
/// along `frame`'s angle for `ic` ([`HeldFrame::of`]). `None` where `ic` has no centre of mass or no size.
pub fn reshape(ic: &PlainIc, n: [f64; 3], frame: &HeldFrame) -> Option<PlainIc> {
    reshape_along(ic, n, frame.of(ic))
}

/// `ic` with its shape set to the point `n` and `ρ` placed along `angle` radians, holding everything else.
pub fn reshape_along(ic: &PlainIc, n: [f64; 3], angle: f64) -> Option<PlainIc> {
    let com = ic.com_frame()?;
    let inertia = ic.inertia();
    if !(inertia > 0.0 && inertia.is_finite()) {
        return None;
    }
    let masses = Masses {
        m: com.m,
        m01: com.m[0] + com.m[1],
        degenerate: None,
    };
    let config = place(n, inertia, angle, &masses);
    let centre = ic.centre();
    Some(PlainIc {
        r: config.r.map(|r| [r[0] + centre[0], r[1] + centre[1]]),
        ..*ic
    })
}

/// The state the engine integrates for the built `ic`: `C` of its centre-of-mass frame
/// ([`crate::precision::built_ic`]).
pub fn integrated(ic: &PlainIc) -> Option<Ic<f64>> {
    Some(built_ic(&ic.com_frame()?))
}

/// The descriptor's `V₀` and `E₀ = K₀ + V₀` of the integrated `state` (dd_decoder §3.6): `V₀` is `−∞` on its bits
/// where two bodies coincide, and `E₀` with it.
pub fn energies(state: &Ic<f64>) -> (f64, f64) {
    let d = describe(state);
    (d.V_0, energy(&d))
}

/// What the start of the built IC's run reads: its descriptor's `V₀` and `E₀`, and the dispatch-time label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    /// The descriptor's `V₀`: `−∞` on its bits where two bodies coincide (dd_decoder §3.6).
    pub v0: f64,
    /// `E₀ = K₀ + V₀`.
    pub e0: f64,
    /// The run is labelled `collision` at `t = 0`.
    pub collision: bool,
    /// The closest pair's separation in the integrated state.
    pub d_min: f64,
    /// The collision radius the label was read against, `√r_coll²` as the march holds it.
    pub r_coll: f64,
}

/// The start of `ic`'s run under `sim`: the descriptor of [`integrated`] and its `t = 0` label under `sim`'s collision
/// radius. `None` where `ic` has no state or `sim` is refused.
pub fn start(ic: &PlainIc, sim: &SimConfig) -> Option<Start> {
    let state = integrated(ic)?;
    let key = march_key(sim).ok()?;
    let (v0, e0) = energies(&state);
    let r = state.r;
    let gap = |j: usize, k: usize| libm::hypot(r[j][0] - r[k][0], r[j][1] - r[k][1]);
    Some(Start {
        v0,
        e0,
        collision: t0(&state, None, &key.radius).state == STATE_COLLISION,
        d_min: gap(0, 1).min(gap(1, 2)).min(gap(0, 2)),
        r_coll: f64::from(key.radius.root()),
    })
}

/// The mirror twin `Π·x` of `ic`: positions and velocities reflected, `y → −y`.
pub fn twin(ic: &PlainIc) -> PlainIc {
    PlainIc {
        m: ic.m,
        r: ic.r.map(|[x, y]| [x, -y]),
        v: ic.v.map(|[x, y]| [x, -y]),
    }
}

/// The twin's place on the sphere: `(θ, π − φ)` of `h`.
pub fn twin_point(h: &Hopf) -> Hopf {
    Hopf::of_n([h.n[0], h.n[1], -h.n[2]])
}

/// Whether `b` is `a`'s mirror twin up to the gauge: the canonical representatives of `Π·a` and `b` agree, positions
/// and velocities, to `tol` in the representative's units (`I = 1`), and their masses as ratios. A shape alone is not
/// enough: a drag onto the twin's point with held momenta that have a `y`-component reaches another system. Where
/// `ρ̃ = 0` the representative fixes no rotation, so two twins there can read as not: a miss, never a false twin.
pub fn is_twin(a: &PlainIc, b: &PlainIc, tol: f64) -> bool {
    let (Some(x), Some(y)) = (canonical(&twin(a)), canonical(b)) else {
        return false;
    };
    let close = |p: &[[f64; 2]; 3], q: &[[f64; 2]; 3]| {
        p.iter()
            .flatten()
            .zip(q.iter().flatten())
            .all(|(u, w)| (u - w).abs() <= tol)
    };
    let masses =
        x.ic.m
            .iter()
            .zip(&y.ic.m)
            .all(|(u, w)| (u - w).abs() <= tol);
    masses && close(&x.ic.r, &y.ic.r) && close(&x.ic.v, &y.ic.v)
}
