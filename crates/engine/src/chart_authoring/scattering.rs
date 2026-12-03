//! The binary-plus-single scattering chart's definitions (design `principia_chart_composition.md` § 3.2, "The pull-in"):
//! bodies 0 and 1 are the binary, body 2 the single, `G = 1`, the plane. A start is four numbers — `v_∞/v_crit`,
//! `b/b_max`, the binary's phase at the single's pericentre passage, and the binary's orientation — and a state is the
//! single brought in from infinity along its hyperbola to a finite distance `d₀`, the binary placed where the Kepler
//! flight time says it is.
//!
//! **The hyperbola.** The single moves about the binary's centre of mass in the point-mass field of the total mass `M`:
//! `v₀² = v_∞² + 2M/d₀`, `h = b·v_∞`, `a_h = M/v_∞²`, `e_h² = 1 + (b·v_∞²/M)²`, `r = a_h(e_h cosh H − 1)`,
//! `t = √(a_h³/M)(e_h sinh H − H)`. The orbit is built from `H`, never from the true anomaly, because `b = 0`
//! (the radial orbit, `e_h = 1`) is a pixel of the chart and the true anomaly's formulas divide by `e_h − 1` there.
//! The single's pericentre direction is the reference direction of the frame; a start with `b < 0` is retrograde
//! (the single circulates against the binary), mirrored through it.
//!
//! **`b_max`.** The impact parameter whose pericentre is `q_max = c_q·a` (default `c_q = 3`), with gravitational
//! focusing: `b_max = q_max·√(1 + 2M/(q_max·v_∞²))`. Beyond it the single passes too far to disturb the binary.
//!
//! **`v_crit`** is the speed at infinity at which the total energy is zero: `½μ_s v_crit² = m₀m₁/(2a)`, so
//! `v_crit² = m₀ m₁ M/(a (m₀ + m₁) m₂)`.
//!
//! **The phase.** The binary's mean anomaly at the instant the single is at its pericentre, carried back to `d₀` by
//! the single's flight time and the binary's mean motion; **the orientation** is the angle from the single's pericentre
//! direction to the binary's periapsis. A circular binary has no periapsis: the plan is unclear here; chose the periapsis
//! to lie along the single's pericentre direction (orientation 0, the phase the binary's azimuth from it), because the
//! pair is then one angle and not two that move the same thing.
//!
//! **The pull-in distance and its tidal error.** The point-mass hyperbola ignores the binary's quadrupole. Averaged
//! over the binary's orbit it adds `−m₂ μ_b a²/(4R³)` (`μ_b` the binary's reduced mass), so the single's acceleration
//! is off by the fraction `ε(d) = 3 μ_b a_q²/(4 M_b d²)`, `a_q = a(1 + e)` the binary's reach. [`Setup::d0`] is the least
//! distance with `ε ≤ 1e-3`, and not under `10a` (which already exceeds twice `q_max`). The state at `d₀` is therefore the infinite
//! start up to a relative error of that order in the single's energy and angular momentum; [`Setup::tidal_error`] states it.

use std::f64::consts::TAU;

use kernel::decode::Ic;

type V = [f64; 2];

/// A binary of bodies 0 and 1 with a single, masses `Σ = 1`: the setup a start is read against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    /// The masses of bodies 0, 1 (the binary) and 2 (the single), `Σ = 1`.
    pub m: [f64; 3],
    /// The binary's semi-major axis.
    pub a: f64,
    /// The binary's eccentricity, `0 ≤ e < 1`.
    pub e: f64,
}

/// A start: the four numbers of the chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// `v_∞/v_crit`, positive.
    pub v_inf: f64,
    /// `b/b_max`, signed: positive is prograde, the single's angular momentum along the binary's.
    pub b: f64,
    /// The binary's mean anomaly at the single's pericentre passage, an angle.
    pub phase: f64,
    /// The angle from the single's pericentre direction to the binary's periapsis.
    pub orientation: f64,
}

/// Why a start has no state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A number is not finite, a speed not positive, or the binary not bound.
    Domain,
    /// The pericentre lies beyond the pull-in distance: no state at `d₀` on this orbit.
    BeyondPullIn,
}

/// The reading of a state against its own binary: the start it is, and what it was read from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// The start the state is.
    pub params: Params,
    /// The binary and masses of the state.
    pub setup: Setup,
    /// The single's distance from the binary's centre of mass.
    pub distance: f64,
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn rotate(a: V, angle: f64) -> V {
    let (s, c) = (libm::sin(angle), libm::cos(angle));
    [c * a[0] - s * a[1], s * a[0] + c * a[1]]
}

fn wrap(angle: f64) -> f64 {
    angle - TAU * libm::floor(angle / TAU)
}

/// `E` from `E − e sin E = M`, `0 ≤ e < 1`, by Newton from a start that does not overshoot at high `e`.
fn kepler_e(mean: f64, e: f64) -> f64 {
    let m = wrap(mean);
    let mut big = if e < 0.8 { m } else { std::f64::consts::PI };
    for _ in 0..60 {
        let f = big - e * libm::sin(big) - m;
        let next = big - f / (1.0 - e * libm::cos(big));
        let done = (next - big).abs() <= 4.0 * f64::EPSILON * next.abs().max(1.0);
        big = next;
        if done {
            break;
        }
    }
    big
}

impl Setup {
    /// Equal masses `1/3`, a binary of semi-major axis 1 and eccentricity `e`.
    pub fn equal(e: f64) -> Self {
        let t = 1.0 / 3.0;
        Setup {
            m: [t, t, t],
            a: 1.0,
            e,
        }
    }

    fn binary_mass(&self) -> f64 {
        self.m[0] + self.m[1]
    }

    fn total(&self) -> f64 {
        self.m[0] + self.m[1] + self.m[2]
    }

    fn reduced(&self) -> f64 {
        self.m[0] * self.m[1] / self.binary_mass()
    }

    /// `v_crit`, the speed at infinity of zero total energy.
    pub fn v_crit(&self) -> f64 {
        libm::sqrt(self.m[0] * self.m[1] * self.total() / (self.a * self.binary_mass() * self.m[2]))
    }

    /// The pericentre `b_max` reaches: `3a`. The plan fixes none.
    pub fn q_max(&self) -> f64 {
        3.0 * self.a
    }

    /// `b_max` at the speed at infinity `v_inf`.
    pub fn b_max(&self, v_inf: f64) -> f64 {
        let q = self.q_max();
        q * libm::sqrt(1.0 + 2.0 * self.total() / (q * v_inf * v_inf))
    }

    /// The fraction by which the binary's orbit-averaged quadrupole changes the single's acceleration at distance `d`.
    /// A leading-order estimate: the measured miss is up to about four times it.
    pub fn tidal_error(&self, d: f64) -> f64 {
        let reach = self.a * (1.0 + self.e);
        3.0 * self.reduced() * reach * reach / (4.0 * self.binary_mass() * d * d)
    }

    /// The pull-in distance: the least `d` whose [`tidal_error`](Self::tidal_error) is under `1e-3`, not under `10a`
    /// (`10a` already exceeds twice `q_max`).
    pub fn d0(&self) -> f64 {
        let reach = self.a * (1.0 + self.e);
        let least = reach * libm::sqrt(750.0 * self.reduced() / self.binary_mass());
        least.max(10.0 * self.a).max(2.0 * self.q_max())
    }

    /// The state of `p` at the pull-in distance.
    pub fn decode(&self, p: Params) -> Result<Ic<f64>, Refusal> {
        self.decode_at(p, self.d0())
    }

    /// The state of `p` with the single `d` from the binary's centre of mass.
    pub fn decode_at(&self, p: Params, d: f64) -> Result<Ic<f64>, Refusal> {
        let finite = [p.v_inf, p.b, p.phase, p.orientation, d, self.a, self.e]
            .iter()
            .all(|x| x.is_finite());
        let masses = self.m.iter().all(|m| m.is_finite() && *m > 0.0);
        if !finite
            || !masses
            || p.v_inf <= 0.0
            || d <= 0.0
            || !(0.0..1.0).contains(&self.e)
            || self.a <= 0.0
        {
            return Err(Refusal::Domain);
        }
        let mass = self.total();
        let v_inf = p.v_inf * self.v_crit();
        let b = p.b * self.b_max(v_inf);
        let sense = if b < 0.0 { -1.0 } else { 1.0 };
        let a_h = mass / (v_inf * v_inf);
        let beta = b.abs() * v_inf * v_inf / mass;
        let ecc = libm::sqrt(1.0 + beta * beta);
        let cosh_h = (1.0 + d / a_h) / ecc;
        if cosh_h < 1.0 {
            return Err(Refusal::BeyondPullIn);
        }
        // Incoming: `H < 0`.
        let h0 = -libm::acosh(cosh_h);
        let sinh_h = libm::sinh(h0);
        let denom = ecc * cosh_h - 1.0;
        let (cos_f, sin_f) = ((ecc - cosh_h) / denom, beta * sinh_h / denom);
        let angle = sense * libm::atan2(sin_f, cos_f);
        let r_hat = [libm::cos(angle), libm::sin(angle)];
        let n_h = libm::sqrt(mass / (a_h * a_h * a_h));
        let radial = a_h * ecc * sinh_h * n_h / denom;
        let h = b.abs() * v_inf;
        let tangential = sense * h / d;
        let rel_pos = [d * r_hat[0], d * r_hat[1]];
        let rel_vel = [
            radial * r_hat[0] - tangential * r_hat[1],
            radial * r_hat[1] + tangential * r_hat[0],
        ];
        // The time from `d` to the pericentre passage, then the binary's mean anomaly `d` ago.
        let to_pericentre = -(ecc * sinh_h - h0) / n_h;
        let mean_motion = libm::sqrt(self.binary_mass() / (self.a * self.a * self.a));
        let mean = p.phase - mean_motion * to_pericentre;
        let big = kepler_e(mean, self.e);
        let root = libm::sqrt(1.0 - self.e * self.e);
        let (cos_e, sin_e) = (libm::cos(big), libm::sin(big));
        let rho_peri = [self.a * (cos_e - self.e), self.a * root * sin_e];
        let speed = mean_motion * self.a / (1.0 - self.e * cos_e);
        let rho_dot_peri = [-speed * sin_e, speed * root * cos_e];
        let orientation = if self.e == 0.0 { 0.0 } else { p.orientation };
        let rho = rotate(rho_peri, orientation);
        let rho_dot = rotate(rho_dot_peri, orientation);
        Ok(self.assemble(rho, rho_dot, rel_pos, rel_vel))
    }

    /// The bodies, the binary's relative `ρ` and the single's `R` about the binary's centre of mass, momentum zero.
    fn assemble(&self, rho: V, rho_dot: V, big_r: V, big_v: V) -> Ic<f64> {
        let (mb, m) = (self.binary_mass(), self.total());
        let w = [-self.m[1] / mb, self.m[0] / mb];
        let mut ic = Ic {
            m: self.m,
            r: [[0.0; 2]; 3],
            p: [[0.0; 2]; 3],
        };
        for (k, wk) in w.iter().enumerate() {
            for c in 0..2 {
                ic.r[k][c] = -self.m[2] / m * big_r[c] + wk * rho[c];
                ic.p[k][c] = self.m[k] * (-self.m[2] / m * big_v[c] + wk * rho_dot[c]);
            }
        }
        for c in 0..2 {
            ic.r[2][c] = mb / m * big_r[c];
            ic.p[2][c] = self.m[2] * (mb / m) * big_v[c];
        }
        ic
    }
}

/// The start a state is, read against its own binary; `None` where it is not a binary and a single on a hyperbola: the
/// binary unbound or retrograde, or the single bound to it.
pub fn read(ic: &Ic<f64>) -> Option<Reading> {
    let (m0, m1, m2) = (ic.m[0], ic.m[1], ic.m[2]);
    let (mb, mass) = (m0 + m1, m0 + m1 + m2);
    let vel = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let centre = |f: &dyn Fn(usize) -> V| -> V {
        let (x, y) = (f(0), f(1));
        [(m0 * x[0] + m1 * y[0]) / mb, (m0 * x[1] + m1 * y[1]) / mb]
    };
    let c_pos = centre(&|i| ic.r[i]);
    let c_vel = centre(&|i| vel(i));
    let rho = sub(ic.r[1], ic.r[0]);
    let rho_dot = sub(vel(1), vel(0));
    let big_r = sub(ic.r[2], c_pos);
    let big_v = sub(vel(2), c_vel);
    let (rho_len, d) = (libm::hypot(rho[0], rho[1]), libm::hypot(big_r[0], big_r[1]));
    // The binary.
    let h_b = cross(rho, rho_dot);
    let eps_b = 0.5 * dot(rho_dot, rho_dot) - mb / rho_len;
    if eps_b.is_nan() || eps_b >= 0.0 || h_b <= 0.0 {
        return None;
    }
    let a = -mb / (2.0 * eps_b);
    let e_vec = [
        rho_dot[1] * h_b / mb - rho[0] / rho_len,
        -rho_dot[0] * h_b / mb - rho[1] / rho_len,
    ];
    let e = libm::hypot(e_vec[0], e_vec[1]);
    let setup = Setup {
        m: ic.m,
        a,
        e: if e < circular() { 0.0 } else { e },
    };
    // The single's hyperbola.
    let v_inf_sq = dot(big_v, big_v) - 2.0 * mass / d;
    if v_inf_sq.is_nan() || v_inf_sq <= 0.0 {
        return None;
    }
    let v_inf = libm::sqrt(v_inf_sq);
    let h = cross(big_r, big_v);
    let sense = if h < 0.0 { -1.0 } else { 1.0 };
    let b = h / v_inf;
    let a_h = mass / v_inf_sq;
    let beta = b.abs() * v_inf_sq / mass;
    let ecc = libm::sqrt(1.0 + beta * beta);
    let cosh_h = (1.0 + d / a_h) / ecc;
    if cosh_h < 1.0 {
        return None;
    }
    let radial = dot(big_r, big_v) / d;
    let h_anom = if radial < 0.0 {
        -libm::acosh(cosh_h)
    } else {
        libm::acosh(cosh_h)
    };
    let sinh_h = libm::sinh(h_anom);
    let denom = ecc * cosh_h - 1.0;
    let f = libm::atan2(beta * sinh_h / denom, (ecc - cosh_h) / denom);
    let peri_dir = libm::atan2(big_r[1], big_r[0]) - sense * f;
    // The time from the state to the pericentre passage, and the binary's mean anomaly then.
    let n_h = libm::sqrt(mass / (a_h * a_h * a_h));
    let to_pericentre = -(ecc * sinh_h - h_anom) / n_h;
    let mean_motion = libm::sqrt(mb / (a * a * a));
    let (orientation, mean_now) = if setup.e == 0.0 {
        (0.0, libm::atan2(rho[1], rho[0]) - peri_dir)
    } else {
        let omega = libm::atan2(e_vec[1], e_vec[0]);
        let in_peri = rotate(rho, -omega);
        let cos_e = in_peri[0] / a + setup.e;
        let sin_e = in_peri[1] / (a * libm::sqrt(1.0 - setup.e * setup.e));
        let big = libm::atan2(sin_e, cos_e);
        (omega - peri_dir, big - setup.e * libm::sin(big))
    };
    let v_crit = setup.v_crit();
    Some(Reading {
        params: Params {
            v_inf: v_inf / v_crit,
            b: b / setup.b_max(v_inf),
            phase: wrap(mean_now + mean_motion * to_pericentre),
            orientation: wrap(orientation),
        },
        setup,
        distance: d,
    })
}

/// The eccentricity under which a binary is read as circular.
fn circular() -> f64 {
    1e-9
}

/// Heggie & Sweatman 1991's planar set-up as a preset of the scattering chart: equal masses, zero total energy
/// (`v_∞ = v_crit`), the plane `(b/b_max, binary phase)`.
///
/// The plan is unclear here; chose a circular binary of semi-major axis 1, because the held copy states the planar
/// equal-mass runs at zero energy and the printed counts and no binary eccentricity or impact-parameter density, and the
/// circular binary is the case with one angle. The other two numbers are the preset's free axes' own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeggieSweatman1991 {
    /// The masses and the binary.
    pub setup: Setup,
    /// The start at the window's centre: `b = 0`, phase 0.
    pub centre: Params,
}

impl HeggieSweatman1991 {
    /// The preset.
    pub fn new() -> Self {
        HeggieSweatman1991 {
            setup: Setup::equal(0.0),
            centre: Params {
                v_inf: 1.0,
                b: 0.0,
                phase: 0.0,
                orientation: 0.0,
            },
        }
    }

    /// The axes of its window, by registry row name.
    pub fn axes(&self) -> [&'static str; 2] {
        ["b/b_max", "binary phase"]
    }

    /// The window's extent: `b/b_max ∈ [−1, 1]` and the phase over a full turn.
    pub fn window(&self) -> [[f64; 2]; 2] {
        [[-1.0, 1.0], [0.0, TAU]]
    }
}

impl Default for HeggieSweatman1991 {
    fn default() -> Self {
        Self::new()
    }
}
