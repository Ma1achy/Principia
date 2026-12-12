//! Heggie's global regularisation, the regularisation occupant of integrator_contract Part 2b § "Heggie: the equations,
//! the time transformations, the maps and the step control (transcribed)" (D. C. Heggie, Celest. Mech. 10 (1974)
//! 217–241). Planar, `G = 1`.
//!
//! **Three relative vectors, no reference body, registered once.** `qᵢ = rⱼ − rₖ`, `(j, k)` the cyclic successors of
//! `i`, each Levi-Civita regularised (`Qᵢ`, the conditioned inverse of [`super::az::lc_inverse`]) with its momentum
//! `Pᵢ = 2L(Qᵢ)ᵀpᵢ` ([`register`]); the state `(Q₀, P₀, Q₁, P₁, Q₂, P₂, t)` is marched in fictitious time `τ` under
//! `Γ*` with the energy `h` frozen at registration ([`HgSystem`], its [`Flow`]), and its Cartesian image is
//! [`HgSystem::image`]. [`march`] registers once, at `t = 0`, and carries the state across every boundary of the
//! sync grid, never re-registering. **Through the occupant seam** ([`Heggie`], its [`Regularisation`] impl)
//! the march is the same one, cut into `ADVANCE` calls: the regularised state, `h`, the interval clock and the running
//! step total cross from call to call in the trajectory's carried buffer ([`Carried`]; [`carried_state`]), so a call
//! registers only where the buffer holds no registration, at `t = 0` in a run from its IC, and marches on from the
//! state the last call left ([`march_on`]). A registration at a later boundary is a re-registration and is counted.
//!
//! **The time transformations** ([`HeggieTime`]): Eq. 20, `dτ = dt/(R₀R₁R₂)`, and Eq. 22 at n = 3/2, the
//! default ([`DEFAULT_TIME`]), `dτ = S^{3/2}/(R₀R₁R₂) dt`, whose momentum rates gain `3Γ*Qᵢ/S`, `S` floored at `TINY`.
//!
//! **The step control** ([`march`]), Part 2b's: the interval `dt_left = Δ_sync` with the interval clock reset at its
//! start; an entry `dt/dτ` that is not positive or not finite ends the march not finite; each step's size
//! `min(η·Δ_ref/d, dτ_entry)`, `d` the floored `dt/dτ`, `Δ_ref` the reference quantum, cut by the predictive limit `f·d_min/(v_max·dt/dτ)` on the
//! relative velocities of Heggie's Eq. 7, then by the landing clamp; one step of the stepper; the landing; the explicit
//! finiteness exit and the step budget ([`super::az::over_allowance`]). The floor signal (`dt/dτ < TINY`, `S < TINY`
//! under Eq. 22, or any `Rᵢ < TINY`) and the entry-cap hit (`η·Δ_ref/d > dτ_entry`) are counted, non-terminal
//! signals (Part 6). Each step's physical increment is fed to `dt_max` ([`super::dt_max`]).
//!
//! **The landing** (Part 2b, Heggie's step 8): no landing tolerance. A step that
//! ends the clock past the boundary is retaken from its saved state, by a secant (at most `secant_tries` retakes) and
//! then a bisection (at most `bisect_tries` halvings), each retake a counted step, so that the step kept ends the clock
//! on the boundary or short of it, never past; one kept short is closed by the march's next clamped step. The interval
//! lands when a kept step ends the clock at or past the boundary, so the stored state's own clock is the boundary's.
//!
//! **The regularised energy** ([`HgSystem::energy`]; integrator_contract Part 1): Heggie's Eq. 6
//! on the relative positions and momenta the regularised state gives, read from `(Q, P)`, never through the Cartesian
//! return. **The time-reversal map** ([`reversed`]; Part 2b): `(Q, P, t) → (Q, −P, −t)`, `h` held.
//!
//! **The stepper slot under Heggie** is [`HgStepper`]: every stepper fills it through its form on the regularised
//! system ([`super::form`]), the pair's profile its form's (Part 2b).
//!
//! No precision-dependent constant is in a branch here (Part 2c rule 1): `TINY` is the one excepted floor, and the
//! landing's only other constants are its two integer caps. The step control's values are calibrations, read from [`HgParams`], never from a literal here.

use super::az::{
    add, dot, finite, floored, lc, lc_inverse, least, lmul, ltmul, norm, over_allowance, scale,
    sub, two, AzReal, End, ExplicitTest, V,
};
use core::marker::PhantomData;

use super::az::reached;
use super::dt_max::DtMax;
use super::form::Flow;
use super::pairs::HeggieTime;
use super::sync::{boundary_of_step, delta_sync, eta};
use super::{Kind, Regularisation};
use crate::driver::advance::{AdvanceParams, AdvanceReal, Advanced, Cadence, Reached};
use crate::driver::carried::{Carried, Resume};
use crate::driver::failure;
use crate::occupant::{CapabilityProfile, Geom, State, Stepper};

/// Heggie's default time transformation: Eq. 22 at n = 3/2.
pub const DEFAULT_TIME: HeggieTime = HeggieTime::Eq22;

/// The regularised positions and the interval clock: `(Q₀, Q₁, Q₂, t)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HgQ<R> {
    /// `Q₀`, `Q₁`, `Q₂`: `Qᵢ` regularises `qᵢ = rⱼ − rₖ`.
    pub q: [V<R>; 3],
    /// The interval clock `t`, physical time since the interval's boundary.
    pub t: R,
}

/// The regularised momenta `(P₀, P₁, P₂)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HgP<R> {
    /// `Pᵢ = 2L(Qᵢ)ᵀpᵢ`.
    pub p: [V<R>; 3],
}

/// The system: the masses and their factors, the energy `h` frozen at registration, the floor and the time
/// transformation in force. It depends on nothing but the masses and `h`, so it is built once per trajectory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HgSystem<R> {
    /// The masses `mᵢ`.
    pub m: [R; 3],
    /// `M = m₀ + m₁ + m₂`.
    pub total: R,
    /// `μᵢ = mⱼmₖ/(mⱼ + mₖ)`, the reduced mass of the pair `qᵢ` joins.
    pub mu: [R; 3],
    /// `mmᵢ = mⱼmₖ`.
    pub mm: [R; 3],
    /// `1/mᵢ`.
    pub inv_m: [R; 3],
    /// The energy `h`, frozen at registration.
    pub h: R,
    /// The floor `TINY`.
    pub tiny: R,
    /// The time transformation in force.
    pub time: HeggieTime,
}

/// `Rᵢ = |Qᵢ|²`, unfloored.
#[inline]
fn rr<R: AzReal>(q: &HgQ<R>) -> [R; 3] {
    [
        dot(q.q[0], q.q[0]),
        dot(q.q[1], q.q[1]),
        dot(q.q[2], q.q[2]),
    ]
}

/// `Wᵢ = L(Qᵢ)Pᵢ`.
#[inline]
fn ws<R: AzReal>(q: &HgQ<R>, p: &HgP<R>) -> [V<R>; 3] {
    [
        lmul(q.q[0], p.p[0]),
        lmul(q.q[1], p.p[1]),
        lmul(q.q[2], p.p[2]),
    ]
}

/// The masses' factors of index `i` read cyclically: `(μᵢ, 1/mⱼ, 1/mₖ, mmⱼ, mmₖ)` for `(j, k)` the successors of `i`.
#[derive(Clone, Copy)]
struct Cyc<R> {
    mu_i: R,
    inv_mi: R,
    inv_mj: R,
    inv_mk: R,
    mm_j: R,
    mm_k: R,
}

/// `∂Γ*/∂Pᵢ = Pᵢ RⱼRₖ/(4μᵢ) − [L(Qᵢ)ᵀWₖ·Rⱼ/mⱼ + L(Qᵢ)ᵀWⱼ·Rₖ/mₖ]/4` (Part 2b, Eq. 21).
#[inline]
fn dgamma_dp<R: AzReal>(qi: V<R>, pi: V<R>, wj: V<R>, wk: V<R>, rj: R, rk: R, c: Cyc<R>) -> V<R> {
    let four = two::<R>() * two::<R>();
    sub(
        scale(rj * rk / (four * c.mu_i), pi),
        scale(
            R::one() / four,
            add(
                scale(rj * c.inv_mj, ltmul(qi, wk)),
                scale(rk * c.inv_mk, ltmul(qi, wj)),
            ),
        ),
    )
}

/// The momenta and their regularised counterparts of the other two indices, for [`dgamma_dq`].
#[derive(Clone, Copy)]
struct Others<R> {
    pj: V<R>,
    pk: V<R>,
    wj: V<R>,
    wk: V<R>,
    rj: R,
    rk: R,
    mu_j: R,
    mu_k: R,
}

/// `∂Γ*/∂Qᵢ = Qᵢ(Rₖ|Pⱼ|²/μⱼ + Rⱼ|Pₖ|²/μₖ)/4 − [2Qᵢ Wⱼ·Wₖ/mᵢ + L(Pᵢ)ᵀWₖ·Rⱼ/mⱼ + L(Pᵢ)ᵀWⱼ·Rₖ/mₖ]/4
/// − 2Qᵢ(mmⱼRₖ + mmₖRⱼ) − 2h RⱼRₖ Qᵢ` (Part 2b, Eq. 21).
#[inline]
fn dgamma_dq<R: AzReal>(qi: V<R>, pi: V<R>, o: Others<R>, c: Cyc<R>, h: R) -> V<R> {
    let two = two::<R>();
    let four = two * two;
    let kinetic = scale(
        (o.rk * dot(o.pj, o.pj) / o.mu_j + o.rj * dot(o.pk, o.pk) / o.mu_k) / four,
        qi,
    );
    let coupling = scale(
        R::one() / four,
        add(
            add(
                scale(two * c.inv_mi * dot(o.wj, o.wk), qi),
                scale(o.rj * c.inv_mj, ltmul(pi, o.wk)),
            ),
            scale(o.rk * c.inv_mk, ltmul(pi, o.wj)),
        ),
    );
    let potential = scale(two * (c.mm_j * o.rk + c.mm_k * o.rj), qi);
    let energy = scale(two * h * o.rj * o.rk, qi);
    sub(sub(sub(kinetic, coupling), potential), energy)
}

impl<R: AzReal> HgSystem<R> {
    /// The system of masses `m` with the frozen energy `h`, the floor `tiny` and the time transformation `time`.
    #[inline]
    pub fn new(m: [R; 3], h: R, tiny: R, time: HeggieTime) -> Self {
        let pair = |j: R, k: R| (j * k / (j + k), j * k);
        let (mu0, mm0) = pair(m[1], m[2]);
        let (mu1, mm1) = pair(m[2], m[0]);
        let (mu2, mm2) = pair(m[0], m[1]);
        HgSystem {
            m,
            total: m[0] + m[1] + m[2],
            mu: [mu0, mu1, mu2],
            mm: [mm0, mm1, mm2],
            inv_m: [R::one() / m[0], R::one() / m[1], R::one() / m[2]],
            h,
            tiny,
            time,
        }
    }

    /// The factors of index `i`, `(j, k)` its cyclic successors.
    #[inline]
    fn cyc(&self, i: u32) -> Cyc<R> {
        let (a, b, c) = (self.inv_m[0], self.inv_m[1], self.inv_m[2]);
        if i == 0 {
            Cyc {
                mu_i: self.mu[0],
                inv_mi: a,
                inv_mj: b,
                inv_mk: c,
                mm_j: self.mm[1],
                mm_k: self.mm[2],
            }
        } else if i == 1 {
            Cyc {
                mu_i: self.mu[1],
                inv_mi: b,
                inv_mj: c,
                inv_mk: a,
                mm_j: self.mm[2],
                mm_k: self.mm[0],
            }
        } else {
            Cyc {
                mu_i: self.mu[2],
                inv_mi: c,
                inv_mj: a,
                inv_mk: b,
                mm_j: self.mm[0],
                mm_k: self.mm[1],
            }
        }
    }

    /// `S = R₀ + R₁ + R₂` floored at `TINY` (Eq. 22's).
    #[inline]
    fn s_floored(&self, r: [R; 3]) -> R {
        floored(r[0] + r[1] + r[2], self.tiny)
    }

    /// Eq. 22's factor `S^{−3/2}`, `1/(S·√S)`, `S` floored at `TINY`.
    #[inline]
    fn factor(&self, r: [R; 3]) -> R {
        let s = self.s_floored(r);
        R::one() / (s * s.square_root())
    }

    /// `dt/dτ` under the time transformation in force, unfloored itself: `R₀R₁R₂` under Eq. 20, `R₀R₁R₂·S^{−3/2}` under
    /// Eq. 22, `S` floored at `TINY` (Part 2b; `driver.rs:203-215`). It is computed as the rate of `t` in [`Self::rates_of`]
    /// is, bitwise, so that the landing clamp sizes a step by the rate the step advances `t` at (Part 2b, step 5).
    #[inline]
    pub fn dt_dtau(&self, q: &HgQ<R>) -> R {
        let r = rr(q);
        let product = r[0] * r[1] * r[2];
        match self.time {
            HeggieTime::Eq20 => product,
            HeggieTime::Eq22 => product * self.factor(r),
        }
    }

    /// `Γ* = Σᵢ RⱼRₖ|Pᵢ|²/(8μᵢ) − Σᵢ Rᵢ Wⱼ·Wₖ/(4mᵢ) − Σᵢ mⱼmₖRⱼRₖ − h·R₀R₁R₂` (Part 2b), summed in that order.
    #[inline]
    pub fn gamma(&self, q: &HgQ<R>, p: &HgP<R>) -> R {
        self.gamma_at(rr(q), ws(q, p), p)
    }

    /// [`Self::gamma`] from `Rᵢ` and `Wᵢ` already computed.
    #[inline]
    fn gamma_at(&self, r: [R; 3], w: [V<R>; 3], p: &HgP<R>) -> R {
        let four = two::<R>() * two::<R>();
        let eight = two::<R>() * four;
        let kinetic = r[1] * r[2] * dot(p.p[0], p.p[0]) / (eight * self.mu[0])
            + r[2] * r[0] * dot(p.p[1], p.p[1]) / (eight * self.mu[1])
            + r[0] * r[1] * dot(p.p[2], p.p[2]) / (eight * self.mu[2]);
        let coupling = r[0] * self.inv_m[0] * dot(w[1], w[2]) / four
            + r[1] * self.inv_m[1] * dot(w[2], w[0]) / four
            + r[2] * self.inv_m[2] * dot(w[0], w[1]) / four;
        let potential =
            self.mm[0] * r[1] * r[2] + self.mm[1] * r[2] * r[0] + self.mm[2] * r[0] * r[1];
        kinetic - coupling - potential - self.h * r[0] * r[1] * r[2]
    }

    /// The rates under Eq. 20 (Part 2b, Eq. 21): `dQᵢ/dτ = ∂Γ*/∂Pᵢ`, `dPᵢ/dτ = −∂Γ*/∂Qᵢ`, `dt/dτ = R₀R₁R₂`.
    #[inline]
    fn rates_eq20(&self, q: &HgQ<R>, p: &HgP<R>, r: [R; 3], w: [V<R>; 3]) -> (HgQ<R>, HgP<R>) {
        let (c0, c1, c2) = (self.cyc(0), self.cyc(1), self.cyc(2));
        let others = |pj, pk, wj, wk, rj, rk, mu_j, mu_k| Others {
            pj,
            pk,
            wj,
            wk,
            rj,
            rk,
            mu_j,
            mu_k,
        };
        let o0 = others(
            p.p[1], p.p[2], w[1], w[2], r[1], r[2], self.mu[1], self.mu[2],
        );
        let o1 = others(
            p.p[2], p.p[0], w[2], w[0], r[2], r[0], self.mu[2], self.mu[0],
        );
        let o2 = others(
            p.p[0], p.p[1], w[0], w[1], r[0], r[1], self.mu[0], self.mu[1],
        );
        let neg = |v: V<R>| scale(-R::one(), v);
        (
            HgQ {
                q: [
                    dgamma_dp(q.q[0], p.p[0], w[1], w[2], r[1], r[2], c0),
                    dgamma_dp(q.q[1], p.p[1], w[2], w[0], r[2], r[0], c1),
                    dgamma_dp(q.q[2], p.p[2], w[0], w[1], r[0], r[1], c2),
                ],
                t: r[0] * r[1] * r[2],
            },
            HgP {
                p: [
                    neg(dgamma_dq(q.q[0], p.p[0], o0, c0, self.h)),
                    neg(dgamma_dq(q.q[1], p.p[1], o1, c1, self.h)),
                    neg(dgamma_dq(q.q[2], p.p[2], o2, c2, self.h)),
                ],
            },
        )
    }

    /// The rates under the time transformation in force (Part 2b): Eq. 20's as they stand; under Eq. 22 each scaled by
    /// `S^{−3/2}`, the momentum rates first gaining `3Γ*Qᵢ/S` (Heggie's Eqs. 23, 24), `S` floored at `TINY`.
    #[inline]
    pub fn rates_of(&self, q: &HgQ<R>, p: &HgP<R>) -> (HgQ<R>, HgP<R>) {
        let r = rr(q);
        let w = ws(q, p);
        let (dq, dp) = self.rates_eq20(q, p, r, w);
        match self.time {
            HeggieTime::Eq20 => (dq, dp),
            HeggieTime::Eq22 => {
                let s = self.s_floored(r);
                let f = self.factor(r);
                let control = (two::<R>() + R::one()) * self.gamma_at(r, w, p) / s;
                let term = |dpi: V<R>, qi: V<R>| scale(f, add(dpi, scale(control, qi)));
                (
                    HgQ {
                        q: [scale(f, dq.q[0]), scale(f, dq.q[1]), scale(f, dq.q[2])],
                        t: dq.t * f,
                    },
                    HgP {
                        p: [
                            term(dp.p[0], q.q[0]),
                            term(dp.p[1], q.q[1]),
                            term(dp.p[2], q.q[2]),
                        ],
                    },
                )
            }
        }
    }

    /// The relative positions and momenta `(qᵢ, pᵢ)` of the regularised state: `qᵢ = L(Qᵢ)Qᵢ`,
    /// `pᵢ = L(Qᵢ)Pᵢ/(2·max(Rᵢ, TINY))` (Part 2b; `system.rs:153-168`).
    #[inline]
    pub fn phys(&self, q: &HgQ<R>, p: &HgP<R>) -> ([V<R>; 3], [V<R>; 3]) {
        let r = rr(q);
        let back = |qi: V<R>, pi: V<R>, ri: R| {
            scale(
                R::one() / (two::<R>() * floored(ri, self.tiny)),
                lmul(qi, pi),
            )
        };
        (
            [lc(q.q[0]), lc(q.q[1]), lc(q.q[2])],
            [
                back(q.q[0], p.p[0], r[0]),
                back(q.q[1], p.p[1], r[1]),
                back(q.q[2], p.p[2], r[2]),
            ],
        )
    }

    /// Heggie's Eq. 6 in the centre-of-mass frame on the relative `(q, p)`:
    /// `Σᵢ [|pᵢ|²/(2μᵢ) − pⱼ·pₖ/mᵢ − mⱼmₖ/max(|qᵢ|, TINY)]` (Part 2b; `system.rs:170-186`).
    #[inline]
    pub fn energy_relative(&self, q: &[V<R>; 3], p: &[V<R>; 3]) -> R {
        let two = two::<R>();
        let term = |pi: V<R>, pj: V<R>, pk: V<R>, qi: V<R>, mu: R, inv_m: R, mm: R| {
            dot(pi, pi) / (two * mu) - dot(pj, pk) * inv_m - mm / floored(norm(qi), self.tiny)
        };
        term(
            p[0],
            p[1],
            p[2],
            q[0],
            self.mu[0],
            self.inv_m[0],
            self.mm[0],
        ) + term(
            p[1],
            p[2],
            p[0],
            q[1],
            self.mu[1],
            self.inv_m[1],
            self.mm[1],
        ) + term(
            p[2],
            p[0],
            p[1],
            q[2],
            self.mu[2],
            self.inv_m[2],
            self.mm[2],
        )
    }

    /// The regularised energy of `(q, p)` (integrator_contract Part 1): Eq. 6 on [`HgSystem::phys`],
    /// read from the regularised coordinates and momenta (`system.rs:188-192`).
    #[inline]
    pub fn energy(&self, q: &HgQ<R>, p: &HgP<R>) -> R {
        let (qv, pv) = self.phys(q, p);
        self.energy_relative(&qv, &pv)
    }

    /// The relative velocities of Heggie's Eq. 7, `q̇ᵢ = pᵢ/μᵢ − pₖ/mⱼ − pⱼ/mₖ` (`driver.rs:217-228`).
    #[inline]
    pub fn q_dot(&self, p: &[V<R>; 3]) -> [V<R>; 3] {
        let one = |pi: V<R>, pj: V<R>, pk: V<R>, mu: R, inv_mj: R, inv_mk: R| {
            sub(
                sub(scale(R::one() / mu, pi), scale(inv_mj, pk)),
                scale(inv_mk, pj),
            )
        };
        let [a, b, c] = self.inv_m;
        [
            one(p[0], p[1], p[2], self.mu[0], b, c),
            one(p[1], p[2], p[0], self.mu[1], c, a),
            one(p[2], p[0], p[1], self.mu[2], a, b),
        ]
    }

    /// The Cartesian state of `(q, p)` (Part 2b; Heggie Eqs. 10, 12): the relative positions closed by size
    /// ([`HgSystem::closed`]), then `rᵢ = (mⱼq̃ₖ − mₖq̃ⱼ)/M`, the momenta `mᵢvᵢ = pₖ − pⱼ`, in the centre-of-mass frame.
    ///
    /// **Why closed.** The march carries all three `qᵢ`, and their sum `c = q₀ + q₁ + q₂` is zero only in exact
    /// arithmetic: `Σq̇ᵢ ≡ 0`, so nothing in the dynamics takes out what the march's rounding puts in, and at f32 it grows
    /// to 1e-2 by `t = 150` on this app's views. [`HgSystem::cartesian`] on the `qᵢ` as marched gives each separation
    /// `qᵢ − (mᵢ/M)c`, a third of the gap on a tight pair of 1e-2 whatever its size, which misreads the pair's escape
    /// test and fakes collisions. Shared by size, the gap lands on the long separations, whose own rounding is that size.
    /// The march never reads its image, so the trajectory is unchanged.
    #[inline]
    pub fn image(&self, q: &HgQ<R>, p: &HgP<R>) -> State<R> {
        let (qv, pv) = self.phys(q, p);
        self.cartesian(&closed(&qv, self.closure_weights(q)), &pv)
    }

    /// The weights [`closed`] shares the closure gap by at the regularised positions `q`: `wᵢ = Rᵢ/S`, `Rᵢ = |Qᵢ|² = |qᵢ|`,
    /// `S = R₀ + R₁ + R₂` floored at `TINY` (Eq. 22's `S`), each separation's share in proportion to its size.
    ///
    /// The plan is unclear here (it offers `|qᵢ|²/Σ|qⱼ|²` or `|qᵢ|/Σ|qⱼ|`, to be measured); chose `|qᵢ|/Σ|qⱼ|` because, on
    /// one sync interval's rounding marched at f32 against f64 from the same state over the view's 444 escape samples,
    /// the two leave the same corrected error (99th percentile 7.15e-6 and 7.10e-6 of each separation), and this one
    /// needs no floor beyond `S`'s, where the squares would need their own and underflow first at f32.
    #[inline]
    pub fn closure_weights(&self, q: &HgQ<R>) -> [R; 3] {
        let r = rr(q);
        let s = self.s_floored(r);
        [r[0] / s, r[1] / s, r[2] / s]
    }

    /// The Cartesian state of the relative positions and momenta `(qv, pv)`, [`HgSystem::image`]'s second half, linear
    /// in them: `rᵢ = (mⱼqₖ − mₖqⱼ)/M` and `mᵢvᵢ = pₖ − pⱼ`. The FTLE shadow's displacement reads it on the relative
    /// displacements, closed as the image closes ([`super::heggie_joint::cartesian`]). On relative positions whose sum
    /// `c` is not zero, the separation of pair `i` it gives is `qᵢ − (mᵢ/M)c`.
    #[inline]
    pub fn cartesian(&self, qv: &[V<R>; 3], pv: &[V<R>; 3]) -> State<R> {
        let [m0, m1, m2] = self.m;
        let inv = R::one() / self.total;
        let r = |mj: R, qk: V<R>, mk: R, qj: V<R>| scale(inv, sub(scale(mj, qk), scale(mk, qj)));
        State {
            m: self.m,
            r: [
                r(m1, qv[2], m2, qv[1]),
                r(m2, qv[0], m0, qv[2]),
                r(m0, qv[1], m1, qv[0]),
            ],
            p: [sub(pv[2], pv[1]), sub(pv[0], pv[2]), sub(pv[1], pv[0])],
        }
    }
}

/// The relative vectors `v` closed by the weights `w`: `ṽᵢ = vᵢ − wᵢ·(v₀ + v₁ + v₂)`. With `Σwᵢ = 1` the result sums to
/// zero up to rounding, so [`HgSystem::cartesian`] gives each separation as `ṽᵢ`. Linear in `v` for fixed `w`: the image
/// closes the march's positions with [`HgSystem::closure_weights`], and the FTLE shadow closes its displacements with
/// the same weights frozen at the sample's state ([`super::heggie_joint::cartesian`]). No branch, no index but constants.
#[inline]
pub fn closed<R: AzReal>(v: &[V<R>; 3], w: [R; 3]) -> [V<R>; 3] {
    let c = add(add(v[0], v[1]), v[2]);
    [
        sub(v[0], scale(w[0], c)),
        sub(v[1], scale(w[1], c)),
        sub(v[2], scale(w[2], c)),
    ]
}

/// A registration: the system with its frozen `h`, and the regularised state at `t = 0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HgRegistered<R> {
    /// The system.
    pub system: HgSystem<R>,
    /// The regularised positions, the clock at `0`.
    pub q: HgQ<R>,
    /// The regularised momenta.
    pub p: HgP<R>,
}

/// Registers the Cartesian state `s`, in the centre-of-mass frame, under `time` (Part 2b; `system.rs:82-100`,
/// `:137-151`): `qᵢ = rⱼ − rₖ`, `pᵢ = (mⱼvⱼ − mₖvₖ)/3` (Eq. 8b), the energy `h` by Eq. 6, `Qᵢ` the conditioned inverse
/// of `qᵢ`, `Pᵢ = 2L(Qᵢ)ᵀpᵢ`, and the interval clock `t = 0`.
#[inline]
pub fn register<R: AzReal>(s: &State<R>, tiny: R, time: HeggieTime) -> HgRegistered<R> {
    let third = R::one() / (two::<R>() + R::one());
    let qv = [
        sub(s.r[1], s.r[2]),
        sub(s.r[2], s.r[0]),
        sub(s.r[0], s.r[1]),
    ];
    let pv = [
        scale(third, sub(s.p[1], s.p[2])),
        scale(third, sub(s.p[2], s.p[0])),
        scale(third, sub(s.p[0], s.p[1])),
    ];
    let unfrozen = HgSystem::new(s.m, R::default(), tiny, time);
    let system = HgSystem {
        h: unfrozen.energy_relative(&qv, &pv),
        ..unfrozen
    };
    let u = [
        lc_inverse(qv[0], tiny),
        lc_inverse(qv[1], tiny),
        lc_inverse(qv[2], tiny),
    ];
    let two = two::<R>();
    HgRegistered {
        system,
        q: HgQ {
            q: u,
            t: R::default(),
        },
        p: HgP {
            p: [
                scale(two, ltmul(u[0], pv[0])),
                scale(two, ltmul(u[1], pv[1])),
                scale(two, ltmul(u[2], pv[2])),
            ],
        },
    }
}

/// The time-reversal map (Part 2b § "The time-reversal maps"): `(Q, P, t) → (Q, −P, −t)`, an involution.
#[inline]
pub fn reversed<R: AzReal>(q: &HgQ<R>, p: &HgP<R>) -> (HgQ<R>, HgP<R>) {
    let neg = |v: V<R>| scale(-R::one(), v);
    (
        HgQ { q: q.q, t: -q.t },
        HgP {
            p: [neg(p.p[0]), neg(p.p[1]), neg(p.p[2])],
        },
    )
}

impl<R: AzReal> Flow<R> for HgSystem<R> {
    type Q = HgQ<R>;
    type P = HgP<R>;

    #[inline]
    fn q_rate(&self, q: &HgQ<R>, p: &HgP<R>) -> HgQ<R> {
        self.rates_of(q, p).0
    }

    #[inline]
    fn p_rate(&self, q: &HgQ<R>, p: &HgP<R>) -> HgP<R> {
        self.rates_of(q, p).1
    }

    #[inline]
    fn rates(&self, q: &HgQ<R>, p: &HgP<R>) -> (HgQ<R>, HgP<R>) {
        self.rates_of(q, p)
    }

    #[inline]
    fn q_add(q: &HgQ<R>, h: R, dq: &HgQ<R>) -> HgQ<R> {
        HgQ {
            q: [
                add(q.q[0], scale(h, dq.q[0])),
                add(q.q[1], scale(h, dq.q[1])),
                add(q.q[2], scale(h, dq.q[2])),
            ],
            t: q.t + h * dq.t,
        }
    }

    #[inline]
    fn p_add(p: &HgP<R>, h: R, dp: &HgP<R>) -> HgP<R> {
        HgP {
            p: [
                add(p.p[0], scale(h, dp.p[0])),
                add(p.p[1], scale(h, dp.p[1])),
                add(p.p[2], scale(h, dp.p[2])),
            ],
        }
    }

    #[inline]
    fn q_weighted(two: R, k: [&HgQ<R>; 4]) -> HgQ<R> {
        let w =
            |a: V<R>, b: V<R>, c: V<R>, d: V<R>| add(add(add(a, scale(two, b)), scale(two, c)), d);
        HgQ {
            q: [
                w(k[0].q[0], k[1].q[0], k[2].q[0], k[3].q[0]),
                w(k[0].q[1], k[1].q[1], k[2].q[1], k[3].q[1]),
                w(k[0].q[2], k[1].q[2], k[2].q[2], k[3].q[2]),
            ],
            t: k[0].t + two * k[1].t + two * k[2].t + k[3].t,
        }
    }

    #[inline]
    fn p_weighted(two: R, k: [&HgP<R>; 4]) -> HgP<R> {
        let w =
            |a: V<R>, b: V<R>, c: V<R>, d: V<R>| add(add(add(a, scale(two, b)), scale(two, c)), d);
        HgP {
            p: [
                w(k[0].p[0], k[1].p[0], k[2].p[0], k[3].p[0]),
                w(k[0].p[1], k[1].p[1], k[2].p[1], k[3].p[1]),
                w(k[0].p[2], k[1].p[2], k[2].p[2], k[3].p[2]),
            ],
        }
    }
}

// ── The stepper slot ───────────────────────────────────────────────────────────────────────────────────────────

/// The stepper slot under Heggie: a step `h` in fictitious time on the regularised system, and the pair's profile.
/// Every [`Stepper`] fills it through its form ([`super::form::Form`]; Part 2b).
pub trait HgStepper {
    /// The profile of the pair this stepper forms with Heggie.
    fn pair_profile() -> CapabilityProfile;

    /// One step `h` from `(q, p)` on the system.
    fn regularised_step<R: AzReal>(
        system: &HgSystem<R>,
        q: &HgQ<R>,
        p: &HgP<R>,
        h: R,
    ) -> (HgQ<R>, HgP<R>);
}

impl<S: Stepper> HgStepper for S {
    #[inline]
    fn pair_profile() -> CapabilityProfile {
        S::FORM.pair_profile()
    }

    #[inline]
    fn regularised_step<R: AzReal>(
        system: &HgSystem<R>,
        q: &HgQ<R>,
        p: &HgP<R>,
        h: R,
    ) -> (HgQ<R>, HgP<R>) {
        S::FORM.step(system, q, p, h)
    }
}

/// The profile of Heggie × `S` (Part 2b: the composed occupant's profile is the pair's, its form's).
#[inline]
pub fn profile<S: HgStepper>() -> CapabilityProfile {
    S::pair_profile()
}

// ── The march ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The values Heggie's step control reads (integrator_contract Part 2b, Part 3), each supplied by the caller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HgParams<R> {
    /// The step factor `η`: how accurately the march integrates.
    pub eta: R,
    /// The sync quantum `Δ_sync`, the interval `dt_left`: where the march lands, read by the landing clamp, the landing
    /// and the overshoot count.
    pub delta_sync: R,
    /// The reference quantum `Δ_ref` the step limit `η·Δ_ref/d`, the entry size and the cap hit read
    /// ([`super::sync::delta_ref`]).
    pub delta_ref: R,
    /// The floor `TINY` (Part 3, Part 6; a calibration).
    pub tiny: R,
    /// The predictive limit's `f` (callers use 0.02); the limit is off where it is not positive.
    pub predictive_f: R,
    /// The step budget's rate, steps per unit physical time per copy (a calibration).
    pub step_budget_rate: R,
    /// The step budget's floor `N_min` (a calibration).
    pub n_min: u32,
    /// Whether the landing clamp is on (Part 2b, Heggie's step 5; the default). Off it sizes no step to the boundary,
    /// but does not turn the landing off: a step that ends the clock past the boundary still takes the retakes (only
    /// `bisect_tries = 0` turns the landing off). Off only for a measurement, never the occupant's.
    pub clamp: bool,
    /// The landing secant's most retakes (Part 2b, Heggie's step 8: `land_max_iters`, 4); `0` turns it off.
    pub secant_tries: u32,
    /// The landing bisection's most halvings (Part 2b, Heggie's step 8: 64). With this `0`, whatever `secant_tries` is,
    /// a step past the boundary is kept (the secant's last retake, where it takes any), the boundary's time set over a
    /// state whose own clock is past it: a setting only for measuring the clock-only landing (the control), which the
    /// landing's rule forbids, never the occupant's.
    pub bisect_tries: u32,
    /// The time transformation ([`DEFAULT_TIME`]).
    pub time: HeggieTime,
}

/// One trajectory's counts across its march.
#[derive(Clone, Copy, Debug)]
pub struct HgCount<R> {
    /// The running total of steps since `t = 0`, every stepper call and landing retake counted, the step budget's count.
    pub steps: u32,
    /// The steps the cadence followed: those the march kept.
    pub accepted: u32,
    /// The steps on which the floor acts: `dt/dτ < TINY`, `S < TINY` under Eq. 22, or any `Rᵢ < TINY` (Part 6).
    pub floored: u32,
    /// The steps whose per-step size asked for more than the entry cap, `η·Δ_ref/d > dτ_entry` (Part 6).
    pub cap_hits: u32,
    /// The steps whose size the predictive limit cut.
    pub predictive_bound: u32,
    /// The intervals whose entry `dt/dτ` was not positive or not finite, which end the march.
    pub non_finite_entries: u32,
    /// The steps that carried the interval clock past `2·Δ_sync` with the clamp on.
    pub overshoots: u32,
    /// The intervals whose landing kept a step short of the boundary, so that the march closed them with a further
    /// clamped step (Part 2b, Heggie's step 8).
    pub closings: u32,
    /// The most halvings one landing took (Part 2b, Heggie's step 8).
    pub most_bisections: u32,
    /// The most steps taken in one interval, for the record.
    pub largest_interval: u32,
    /// The largest physical step (Part 2c rule 4).
    pub dt_max: DtMax<R>,
    /// How the march stands.
    pub end: End,
}

impl<R: AzReal> HgCount<R> {
    /// A trajectory at `t = 0`: no step, still marching.
    #[inline]
    pub fn new() -> Self {
        HgCount {
            steps: 0,
            accepted: 0,
            floored: 0,
            cap_hits: 0,
            predictive_bound: 0,
            non_finite_entries: 0,
            overshoots: 0,
            closings: 0,
            most_bisections: 0,
            largest_interval: 0,
            dt_max: DtMax::new(),
            end: End::Marching,
        }
    }
}

impl<R: AzReal> Default for HgCount<R> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// What [`march`] reached.
#[derive(Clone, Copy, Debug)]
pub struct HgAdvanced<R> {
    /// The Cartesian state: at the boundary reached, or latched where the march ended.
    pub state: State<R>,
    /// The force evaluation at `state`'s positions.
    pub geom: Geom<R>,
    /// The last boundary landed on, `k`.
    pub boundary: u32,
    /// The physical time of `state`: `k·Δ_sync` on a landing, exactly; where the march ended between boundaries,
    /// `k·Δ_sync + min(t, Δ_sync)`.
    pub t: R,
    /// The trajectory's counts.
    pub count: HgCount<R>,
    /// The system, registered once at `t = 0`, with its frozen `h`.
    pub system: HgSystem<R>,
    /// The regularised positions and the interval clock where the march ended.
    pub q: HgQ<R>,
    /// The regularised momenta where the march ended.
    pub p: HgP<R>,
}

impl<R: AzReal> HgAdvanced<R> {
    /// The regularised energy where the march ended (integrator_contract Part 1).
    #[inline]
    pub fn regularised(&self) -> R {
        self.system.energy(&self.q, &self.p)
    }
}

/// What the march asks and tells as it goes: the explicit finiteness test it exits on, a slot so that its control can
/// remove it, and, for a measurement, the registration and each step's pre-floor values.
pub trait HgWatch<R> {
    /// Whether the state `(q, p)` is finite.
    fn finite(&mut self, q: &HgQ<R>, p: &HgP<R>) -> bool;

    /// The registration's regularised positions.
    #[inline]
    fn registered(&mut self, _q: &HgQ<R>) {}

    /// A step's pre-floor `dt/dτ`, its `S` and its least `Rᵢ`.
    #[inline]
    fn sized(&mut self, _dt_dtau: R, _s: R, _r_least: R) {}

    /// The dτ mode, fixed when the march is built: per step (`true`, the occupant's, Part 2b, step 5), each step sized
    /// from its own `dt/dτ` and capped at the interval's entry size; or (`false`) every step of an interval at the entry
    /// size, prin-rs's `FixedPerInterval`. The fixed mode is the step-limit ablation's `dtau`-off arm alone (pitfalls
    /// §8; validation's `ablation`), never the occupant's: no watch the shipping path builds turns it off.
    const PER_STEP: bool = true;
}

impl<R: AzReal> HgWatch<R> for ExplicitTest {
    #[inline]
    fn finite(&mut self, q: &HgQ<R>, p: &HgP<R>) -> bool {
        let v = |x: V<R>| finite(x[0]) && finite(x[1]);
        v(q.q[0]) && v(q.q[1]) && v(q.q[2]) && finite(q.t) && v(p.p[0]) && v(p.p[1]) && v(p.p[2])
    }
}

/// One step's size and the signals its rule counts (Part 2b, step 5; Part 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HgStepSize<R> {
    /// The fictitious-time step `dτ`, after the landing clamp.
    pub h: R,
    /// The floor signal: `dt/dτ < TINY`, `S < TINY` under Eq. 22, or any `Rᵢ < TINY`.
    pub floored: bool,
    /// The entry-cap hit: `η·Δ_ref/d > dτ_entry`.
    pub cap_hit: bool,
    /// Whether the predictive limit cut the size.
    pub by_limit: bool,
}

/// The predictive limit (Part 2b, step 6): `f·d_min/(v_max·dt/dτ)`, `d_min = min |qᵢ|`, `v_max = max |q̇ᵢ|`, and
/// whether it is in force: not where `f ≤ 0`, the denominator is not positive, or `d_min` or the denominator is not
/// finite (`driver.rs:230-252`), the absence of a bound.
#[inline]
pub fn predictive<R: AzReal>(system: &HgSystem<R>, q: &HgQ<R>, p: &HgP<R>, f: R) -> (R, bool) {
    let zero = R::default();
    if f <= zero {
        return (zero, false);
    }
    let (qv, pv) = system.phys(q, p);
    let v = system.q_dot(&pv);
    let d_min = least(least(norm(qv[0]), norm(qv[1])), norm(qv[2]));
    let v_max = floored(floored(norm(v[0]), norm(v[1])), norm(v[2]));
    let denom = v_max * system.dt_dtau(q);
    let on = denom > zero && finite(d_min) && finite(denom);
    (f * d_min / denom, on)
}

/// The size of the step from `(q, p)` in an interval whose entry size is `entry` (Part 2b, step 5): the floor signal;
/// `d = max(dt/dτ, TINY)`; `min(η·Δ_ref/d, entry)`, a cap hit where the first is the larger; cut by the predictive
/// limit where it is smaller; then, with the clamp on, `min(dτ, max(dt_left − t, 0)/d)`.
#[inline]
pub fn step_size<R: AzReal>(
    system: &HgSystem<R>,
    q: &HgQ<R>,
    p: &HgP<R>,
    entry: R,
    params: &HgParams<R>,
) -> HgStepSize<R> {
    step_size_in(system, q, p, entry, params, true)
}

/// [`step_size`] in the dτ mode `per_step` ([`HgWatch::PER_STEP`]): with it `false`, the size before the predictive
/// limit is the entry size `entry` itself, for every step of the interval; the floor signal, the cap hit, the limit
/// and the clamp read as in the per-step mode.
#[inline]
pub fn step_size_in<R: AzReal>(
    system: &HgSystem<R>,
    q: &HgQ<R>,
    p: &HgP<R>,
    entry: R,
    params: &HgParams<R>,
    per_step: bool,
) -> HgStepSize<R> {
    let r = rr(q);
    let tiny = params.tiny;
    let dt_dtau = system.dt_dtau(q);
    // Part 6's `S < TINY` under Eq. 22 is counted by the `Rᵢ` arm: each `Rᵢ ≥ 0`, so `S < TINY` holds only where every
    // `Rᵢ < TINY` does.
    let floored_signal = dt_dtau < tiny || r[0] < tiny || r[1] < tiny || r[2] < tiny;
    let d = floored(dt_dtau, tiny);
    let c0 = params.eta * params.delta_ref / d;
    let mut h = if per_step { least(c0, entry) } else { entry };
    let mut by_limit = false;
    let (lim, on) = predictive(system, q, p, params.predictive_f);
    if on && lim < h {
        h = lim;
        by_limit = true;
    }
    if params.clamp {
        h = least(h, floored(params.delta_sync - q.t, R::default()) / d);
    }
    HgStepSize {
        h,
        floored: floored_signal,
        cap_hit: c0 > entry,
        by_limit,
    }
}

/// One landing's retakes (Part 2b, Heggie's step 8), from the saved state `(q, p)` whose step `h` gave
/// `(q1, p1)` past the boundary `dt_left`: the secant on `t(h)`, at most `secant_tries` retakes, stopping where a retake
/// ends the clock on the boundary, its increment is not finite or not positive, or the tries are spent; then, where the
/// last retake is still past, its clock finite, a bisection on `h` between `0` (the saved state) and that retake's
/// step, at most `bisect_tries` halvings, stopping where a halving ends the clock on the boundary or the bracket's
/// midpoint is one of its ends. The bisection keeps the bracket's short end, so the step kept ends the clock at or
/// short of the boundary, never past it. Every branch compares the clock with `dt_left`, a step with the bracket's
/// ends, `got` with 0, or a count with its cap. Each retake is a counted step.
struct Landing<R> {
    q: HgQ<R>,
    p: HgP<R>,
    /// The retakes the secant took.
    retakes: u32,
    /// The halvings the bisection took.
    halvings: u32,
}

/// [`Landing`]'s retakes.
#[inline]
fn land<S: HgStepper, R: AzReal>(
    system: &HgSystem<R>,
    (q, p): (&HgQ<R>, &HgP<R>),
    h: R,
    (q1, p1): (HgQ<R>, HgP<R>),
    params: &HgParams<R>,
) -> Landing<R> {
    let dt_left = params.delta_sync;
    let zero = R::default();
    let before = q.t;
    let want = dt_left - before;
    let (mut q1, mut p1) = (q1, p1);
    let mut cur = h;
    let mut retakes = 0;
    let mut go = true;
    while go && retakes < params.secant_tries {
        let got = q1.t - before;
        if !finite(got) || got <= zero || q1.t == dt_left {
            go = false;
        } else {
            cur = cur * want / got;
            (q1, p1) = S::regularised_step(system, q, p, cur);
            retakes += 1;
        }
    }
    let mut halvings = 0;
    if finite(q1.t) && q1.t > dt_left {
        // The bracket: `lo` the largest step known to end the clock at or short of the boundary, with its state (`0`,
        // the saved state, to begin with); `hi` the least known to end it past (the secant's last step).
        let (mut lo, mut lo_q, mut lo_p) = (zero, *q, *p);
        let mut hi = cur;
        let two = two::<R>();
        go = true;
        while go && halvings < params.bisect_tries {
            let mid = lo + (hi - lo) / two;
            if mid <= lo || mid >= hi {
                go = false;
            } else {
                let (qm, pm) = S::regularised_step(system, q, p, mid);
                halvings += 1;
                if finite(qm.t) && qm.t <= dt_left {
                    (lo, lo_q, lo_p) = (mid, qm, pm);
                    go = qm.t < dt_left;
                } else {
                    // Past, or a clock that is not finite (NaN, or −∞ through a negative stage weight): never kept.
                    hi = mid;
                }
            }
        }
        if params.bisect_tries > 0 {
            (q1, p1) = (lo_q, lo_p);
        }
    }
    Landing {
        q: q1,
        p: p1,
        retakes,
        halvings,
    }
}

/// What one interval's march left: the last finite state and whether it landed: on its boundary with the march going
/// on, or with a terminal that fired on the landing step itself.
struct Interval<R> {
    q: HgQ<R>,
    p: HgP<R>,
    landed: bool,
    /// The call took its `work` steps with the interval not finished: its locals are in the [`Resume`].
    paused: bool,
}

/// Whether any component of the regularised state `(q, p)` is not finite, and whether any is NaN, on the bits: the
/// state the finiteness test rejected, read for `sim_failed`'s cause (`crate::driver::failure`).
#[inline]
fn state_bits<R: AzReal>(q: &HgQ<R>, p: &HgP<R>) -> (bool, bool) {
    let xs = [
        q.q[0][0], q.q[0][1], q.q[1][0], q.q[1][1], q.q[2][0], q.q[2][1], q.t, p.p[0][0],
        p.p[0][1], p.p[1][0], p.p[1][1], p.p[2][0], p.p[2][1],
    ];
    let (mut bad, mut nan) = (false, false);
    let mut i = 0;
    while i < 13 {
        bad = bad || xs[i].non_finite_bits();
        nan = nan || xs[i].nan_bits();
        i += 1;
    }
    (bad, nan)
}
/// Marches one sync interval from `(q, p)`, its clock at `0`, at boundary `k` (Part 2b, Heggie's steps 2 to 9), the
/// cadence after every kept step on its Cartesian image, the counts in `count`. The interval lands when a kept step
/// ends the clock at or past the boundary, with no tolerance; with the landing's retakes on, a kept step
/// never ends past it, so the state's own clock is the boundary's.
#[inline]
#[allow(clippy::too_many_arguments)]
fn interval<S: HgStepper, R: AzReal, C: Cadence<R>, X: HgWatch<R>>(
    system: &HgSystem<R>,
    (q0, p0): (HgQ<R>, HgP<R>),
    k: u32,
    params: &HgParams<R>,
    count: &mut HgCount<R>,
    cadence: &mut C,
    watch: &mut X,
    work: u32,
    resume: &mut Resume<R>,
) -> Interval<R> {
    let dt_left = params.delta_sync;
    let t0 = R::count(k) * dt_left;
    let begin = count.steps;
    let (entry, mut q, mut p, mut kept_q, mut kept_p);
    let (mut stepped, mut landed, mut closed, mut here, mut size_finite);
    if resume.live != 0 {
        // A paused interval goes on from its saved loop locals, not from `(q, p)`, which stand on its first boundary.
        (q, p) = unpack_state(&resume.cur);
        (kept_q, kept_p) = unpack_state(&resume.kept);
        entry = resume.entry;
        stepped = resume.stepped != 0;
        landed = resume.landed != 0;
        closed = resume.closed != 0;
        size_finite = resume.size_finite != 0;
        here = resume.here;
        *resume = Resume::idle();
    } else {
        let entry_rate = system.dt_dtau(&q0);
        if !(finite(entry_rate) && entry_rate > R::default()) {
            count.non_finite_entries += 1;
            count.end = End::NonFinite;
            // A non-finite entry size is a non-finite step size: 2, whatever the registered state.
            cadence.non_finite(failure::DETAIL_DERIVED);
            return Interval {
                q: q0,
                p: p0,
                landed: false,
                paused: false,
            };
        }
        entry = params.eta * params.delta_ref / entry_rate;
        (q, p) = (q0, p0);
        (kept_q, kept_p) = (q, p);
        stepped = false;
        landed = false;
        closed = false;
        here = 0u32;
        // Whether the last step's size was finite; true before the first step, so a state rejected untaken is read
        // itself.
        size_finite = true;
    }
    let mut paused_here = false;
    let mut go = true;
    while go {
        if watch.finite(&q, &p) {
            if stepped {
                cadence.regularised_drift(system.energy(&q, &p) - system.h);
                let mut s = system.image(&q, &p);
                let mut g = Geom::new(&s.m, &s.r);
                cadence.after_step(&mut s, &mut g);
                count.accepted += 1;
                // A landing is a sampling point of the sync grid, boundary `k + 1` (Part 7: the escape window is
                // sampled at sync boundaries under a regularised occupant), on the state the cadence left, before
                // `done` is read, so a terminal it fires latches on this step.
                if q.t >= dt_left {
                    cadence.sample(&s, k + 1, dt_left);
                }
            }
            kept_q = q;
            kept_p = p;
            landed = q.t >= dt_left;
            // `done` is read before the landing: a terminal that fires on the landing step ends the march there, its
            // state latched (Part 2a § "The sync grid is a fixed quantum of physical time"); the landing itself
            // still counts ([`Interval::landed`]).
            // A terminal is read before the budget: one found on a step the budget allowed is the copy's outcome, and a
            // copy never stores a terminal beside `budget_exhausted` (payload §2).
            if cadence.done() {
                count.end = End::Done;
                go = false;
            } else if over_allowance(count.steps, t0 + q.t, params.step_budget_rate, params.n_min) {
                count.end = End::Exhausted;
                go = false;
            } else if landed {
                go = false;
            }
        } else {
            count.end = End::NonFinite;
            go = false;
            // The cause by what failed: the step size that produced the rejected state, else that state itself
            // (payload §2).
            let (_, nan) = state_bits(&q, &p);
            cadence.non_finite(failure::regularised(size_finite, nan));
        }
        if go {
            let r = rr(&q);
            watch.sized(
                system.dt_dtau(&q),
                r[0] + r[1] + r[2],
                least(least(r[0], r[1]), r[2]),
            );
            let sized = step_size_in(system, &q, &p, entry, params, X::PER_STEP);
            cadence.signals(sized.floored, sized.cap_hit);
            count.floored += u32::from(sized.floored);
            count.cap_hits += u32::from(sized.cap_hit);
            count.predictive_bound += u32::from(sized.by_limit);
            let h = sized.h;
            size_finite = finite(h);
            let before = q.t;
            let (mut q1, mut p1) = S::regularised_step(system, &q, &p, h);
            count.steps += 1;
            here += 1;
            if q1.t > dt_left {
                let l = land::<S, R>(system, (&q, &p), h, (q1, p1), params);
                (q1, p1) = (l.q, l.p);
                let retakes = l.retakes + l.halvings;
                count.steps += retakes;
                here += retakes;
                count.most_bisections = count.most_bisections.max(l.halvings);
                if q1.t < dt_left && !closed {
                    count.closings += 1;
                    closed = true;
                }
            }
            count.dt_max = count.dt_max.observe(q1.t - before);
            if params.clamp && q1.t > two::<R>() * dt_left {
                count.overshoots += 1;
            }
            q = q1;
            p = p1;
            stepped = true;
            // The unit of a lane's work is a counted step; a landing's retakes are one iteration's and are not cut.
            if count.steps - begin >= work {
                pack_state(&mut resume.cur, &q, &p);
                pack_state(&mut resume.kept, &kept_q, &kept_p);
                resume.entry = entry;
                resume.stepped = u32::from(stepped);
                resume.landed = u32::from(landed);
                resume.closed = u32::from(closed);
                resume.size_finite = u32::from(size_finite);
                resume.here = here;
                resume.live = 1;
                paused_here = true;
                go = false;
            }
        }
    }
    // Left after the loop, not from inside it: a march layer has no exit from a loop body.
    if paused_here {
        return Interval {
            q,
            p,
            landed: false,
            paused: true,
        };
    }
    count.largest_interval = count.largest_interval.max(here);
    Interval {
        q: kept_q,
        p: kept_p,
        landed: landed && (count.end == End::Marching || count.end == End::Done),
        paused: false,
    }
}

/// `(q, p)` written into `x` from `at`: `Q₀, Q₁, Q₂`, `P₀, P₁, P₂`, the interval clock, 13 numbers.
#[inline]
fn pack_state<R: AzReal>(x: &mut [R; 16], q: &HgQ<R>, p: &HgP<R>) {
    x[0] = q.q[0][0];
    x[1] = q.q[0][1];
    x[2] = q.q[1][0];
    x[3] = q.q[1][1];
    x[4] = q.q[2][0];
    x[5] = q.q[2][1];
    x[6] = p.p[0][0];
    x[7] = p.p[0][1];
    x[8] = p.p[1][0];
    x[9] = p.p[1][1];
    x[10] = p.p[2][0];
    x[11] = p.p[2][1];
    x[12] = q.t;
}

/// [`pack_state`]'s inverse.
#[inline]
fn unpack_state<R: AzReal>(x: &[R; 16]) -> (HgQ<R>, HgP<R>) {
    (
        HgQ {
            q: [[x[0], x[1]], [x[2], x[3]], [x[4], x[5]]],
            t: x[12],
        },
        HgP {
            p: [[x[6], x[7]], [x[8], x[9]], [x[10], x[11]]],
        },
    )
}

/// Where a march stands between two of its intervals: the regularised state with its interval clock, the sync
/// boundary it stands on, and the trajectory's counts so far.
#[derive(Clone, Copy, Debug)]
pub struct HgStanding<R> {
    /// The regularised positions and the interval clock.
    pub q: HgQ<R>,
    /// The regularised momenta.
    pub p: HgP<R>,
    /// The sync boundary the state stands on, `k`.
    pub boundary: u32,
    /// The trajectory's counts, its running step total among them.
    pub count: HgCount<R>,
}

/// Heggie's march over the sync grid, registered once (Part 2b, step 1): the Cartesian `state` at `t = 0`,
/// in the centre-of-mass frame, registered under `params.time` and marched to boundary `k_target` with the stepper `S`
/// and the watch `watch`, each boundary a sampling cadence that does not touch the regularised state or `h`. On a
/// landing the time is the boundary's, `k·Δ_sync`, exactly.
#[inline]
pub fn march<S: HgStepper, R: AzReal, C: Cadence<R>, X: HgWatch<R>>(
    state: &State<R>,
    k_target: u32,
    params: &HgParams<R>,
    cadence: &mut C,
    watch: &mut X,
) -> HgAdvanced<R> {
    let HgRegistered {
        system,
        q: q0,
        p: p0,
    } = register(state, params.tiny, params.time);
    watch.registered(&q0);
    let from = HgStanding {
        q: q0,
        p: p0,
        boundary: 0,
        count: HgCount::new(),
    };
    march_on::<S, R, C, X>(&system, state, from, k_target, params, cadence, watch)
}

/// [`march`] from where it stands, with no registration: `system` the one registered at `t = 0`, `state` the Cartesian
/// state at the boundary `from` stands on (returned as it is where no interval is marched), and `from` the regularised
/// state and counts the march has carried to there. [`march`] is this from its own registration at boundary 0, and a
/// march cut at any of its landings and taken up again here is the uncut march, step for step.
#[inline]
pub fn march_on<S: HgStepper, R: AzReal, C: Cadence<R>, X: HgWatch<R>>(
    system: &HgSystem<R>,
    state: &State<R>,
    from: HgStanding<R>,
    k_target: u32,
    params: &HgParams<R>,
    cadence: &mut C,
    watch: &mut X,
) -> HgAdvanced<R> {
    march_on_work::<S, R, C, X>(
        system,
        state,
        from,
        k_target,
        params,
        cadence,
        watch,
        u32::MAX,
        &mut Resume::idle(),
    )
    .0
}

/// [`march_on`] cut after `work` counted steps: where the interval has not landed by then, the second value is true,
/// its loop locals are in `resume`, and a call with the same `resume` (and `from` as the march stood at its first
/// boundary) goes on from the step after. The state, `q` and `p` a paused call returns are the call's input and the
/// interval's current ones; only an unpaused call's are a boundary's.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn march_on_work<S: HgStepper, R: AzReal, C: Cadence<R>, X: HgWatch<R>>(
    system: &HgSystem<R>,
    state: &State<R>,
    from: HgStanding<R>,
    k_target: u32,
    params: &HgParams<R>,
    cadence: &mut C,
    watch: &mut X,
    work: u32,
    resume: &mut Resume<R>,
) -> (HgAdvanced<R>, bool) {
    let mut s = *state;
    let (mut q, mut p) = (from.q, from.p);
    let mut k = from.boundary;
    let mut count = from.count;
    let mut t_s = R::default();
    let mut paused = false;
    while k < k_target && count.end == End::Marching && !paused {
        if resume.live == 0 {
            q.t = R::default();
        }
        let out = interval::<S, R, C, X>(
            system,
            (q, p),
            k,
            params,
            &mut count,
            cadence,
            watch,
            work,
            resume,
        );
        q = out.q;
        p = out.p;
        if out.paused {
            paused = true;
        } else {
            s = system.image(&q, &p);
            if out.landed {
                k += 1;
            } else {
                t_s = least(q.t, params.delta_sync);
            }
        }
    }
    (
        HgAdvanced {
            state: s,
            geom: Geom::new(&s.m, &s.r),
            boundary: k,
            t: R::count(k) * params.delta_sync + t_s,
            count,
            system: *system,
            q,
            p,
        },
        paused,
    )
}

// ── The occupant seam ──────────────────────────────────────────────────────────────────────────────────────────

/// Where Heggie's values come from: the occupant's configuration, a type, so that the composed occupant stays a type
/// (Part 2b). Its values are calibrations (the module's note), the time transformation among them ([`DEFAULT_TIME`]
/// the default's, Eq. 20 selectable); `Δ_sync` and `η` are the caller's, at run time.
pub trait HgConfig {
    /// The step control's values at `R` on the sync quantum `delta_sync` at the step factor `eta`.
    fn params<R: AzReal>(delta_sync: R, eta: R) -> HgParams<R>;

    /// The `Δ_sync` and `η` the occupant seam marches at, which carries neither: the default `Δ_sync` and `η`.
    #[inline]
    fn controls<R: AzReal>() -> (R, R) {
        (delta_sync::<R>(), eta::<R>())
    }

    /// [`HgConfig::params`] at [`HgConfig::controls`].
    #[inline]
    fn seam<R: AzReal>() -> HgParams<R> {
        let (delta_sync, eta) = Self::controls::<R>();
        Self::params::<R>(delta_sync, eta)
    }
}

/// Heggie with the values of `C`.
#[derive(Clone, Copy, Debug)]
pub struct Heggie<C>(PhantomData<C>);

/// Heggie's own numbers in a trajectory's carried buffer: `(Q, P, h)`, the interval clock in `Q`. The fourteen floats
/// are `Q₀, Q₁, Q₂` (six), `P₀, P₁, P₂` (six), `h`, and the clock `t`, in that order.
#[inline]
pub fn carried_state<R: AzReal>(carried: &Carried<R>) -> (HgQ<R>, HgP<R>, R) {
    let x = &carried.x;
    (
        HgQ {
            q: [[x[0], x[1]], [x[2], x[3]], [x[4], x[5]]],
            t: x[13],
        },
        HgP {
            p: [[x[6], x[7]], [x[8], x[9]], [x[10], x[11]]],
        },
        x[12],
    )
}

/// Writes Heggie's `(Q, P, h)`, the interval clock in `Q`, and its running step total into `carried`, registered
/// ([`carried_state`]'s order). The re-registration count is left as it stood.
#[inline]
pub fn carry<R: AzReal>(carried: &mut Carried<R>, q: &HgQ<R>, p: &HgP<R>, h: R, steps: u32) {
    carried.x = [
        q.q[0][0], q.q[0][1], q.q[1][0], q.q[1][1], q.q[2][0], q.q[2][1], p.p[0][0], p.p[0][1],
        p.p[1][0], p.p[1][1], p.p[2][0], p.p[2][1], h, q.t,
    ];
    carried.steps = steps;
    carried.registered = 1;
}

/// Heggie's seam `ADVANCE` (Part 2a): `t_now` and `t_target` on the macro-step grid, physical time
/// `index·dt_macro`, mapped to the sync grid, the latest boundary at or before each ([`boundary_of_step`]).
///
/// Where `carried` holds no registration, `state` is registered into it; that is the march's one registration when it
/// happens at boundary 0, and a re-registration, counted in [`Carried::re_registrations`], at any later boundary. The
/// march then goes on from the carried `(Q, P)` under the carried `h` with the carried step total ([`march_on`]), and
/// what it reached is written back. `(r, p)` of `state` are read only by a registration: the regularised state is
/// never rebuilt from them. `substeps` is the steps the cadence followed in this call.
///
/// The interval clock is carried as the march left it. The plan is unclear here (it asks for the clock to be carried
/// so that a re-boot reproduces the live march); chose to carry it and to leave the march as it is, because a call ends
/// on a sync boundary, where the clock is `Δ_sync` exactly, and the next interval restarts it at 0, so no interval
/// reads the clock it is handed and making one read it would change the direct march. The running step total is
/// carried for the same equality: the budget reads the total since `t = 0`, so a call that started its own
/// would run on where the direct march has spent its budget.
///
/// **Only a call that ended on a boundary can be marched on.** A march that ended between boundaries (not finite, its
/// budget spent, or a terminal mid-interval) leaves a mid-interval `(Q, P)` and clock in the buffer, and a further
/// call would restart the clock and take that state as standing on `k_now`. That is safe only because such a march is
/// never marched on: the wrapper stops at a failed or terminal run, and a spent budget stays spent, since the carried
/// total is checked against an allowance that has not grown before any further step is taken.
#[inline]
fn advance_seam<C: HgConfig, S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
    state: &State<R>,
    t_now: u32,
    t_target: u32,
    params: &AdvanceParams<R>,
    cadence: &mut Cd,
    carried: &mut Carried<R>,
) -> (Advanced<R>, Reached) {
    let (out, reached, _) = advance_seam_work::<C, S, R, Cd>(
        state,
        t_now,
        t_target,
        params,
        cadence,
        carried,
        u32::MAX,
        &mut Resume::idle(),
    );
    (out, reached)
}

/// [`advance_seam`] bounded to `work` counted steps ([`march_on_work`]): a paused call leaves the carried `(Q, P, h)`
/// as it stood on the interval's first boundary, with the running step total brought up to date, and returns the
/// state it was handed.
#[inline]
#[allow(clippy::too_many_arguments)]
fn advance_seam_work<C: HgConfig, S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
    state: &State<R>,
    t_now: u32,
    t_target: u32,
    params: &AdvanceParams<R>,
    cadence: &mut Cd,
    carried: &mut Carried<R>,
    work: u32,
    resume: &mut Resume<R>,
) -> (Advanced<R>, Reached, bool) {
    let values = C::seam::<R>();
    let k_now = boundary_of_step(t_now, params.dt_macro, values.delta_sync);
    let k_target = boundary_of_step(t_target, params.dt_macro, values.delta_sync);
    if carried.registered == 0 {
        let fresh = register(state, values.tiny, values.time);
        carry(carried, &fresh.q, &fresh.p, fresh.system.h, carried.steps);
        if k_now > 0 {
            carried.re_registrations += 1;
        }
    }
    let (q, p, h) = carried_state(carried);
    let system = HgSystem::new(state.m, h, values.tiny, values.time);
    let from = HgStanding {
        q,
        p,
        boundary: k_now,
        count: HgCount {
            steps: carried.steps,
            ..HgCount::new()
        },
    };
    let (out, paused) = march_on_work::<S, R, Cd, ExplicitTest>(
        &system,
        state,
        from,
        k_target,
        &values,
        cadence,
        &mut ExplicitTest,
        work,
        resume,
    );
    if paused {
        carried.steps = out.count.steps;
        return (
            Advanced {
                state: *state,
                geom: Geom::new(&state.m, &state.r),
                substeps: out.count.accepted,
            },
            Reached::Short,
            true,
        );
    }
    carry(carried, &out.q, &out.p, h, out.count.steps);
    (
        Advanced {
            state: out.state,
            geom: out.geom,
            substeps: out.count.accepted,
        },
        reached(out.count.end, out.boundary, k_target),
        false,
    )
}

impl<C: HgConfig> Regularisation for Heggie<C> {
    const KIND: Kind = Kind::Heggie;

    #[inline]
    fn profile<S: Stepper>() -> CapabilityProfile {
        <S as HgStepper>::pair_profile()
    }

    /// The seam's `ADVANCE` with nothing carried: the call registers `state` and marches from it. It is the march
    /// registered once only as a run's first marching call; a caller that calls again carries the state
    /// ([`Regularisation::advance_carrying`]).
    #[inline]
    fn advance<S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
        state: &State<R>,
        _geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut Cd,
    ) -> Advanced<R> {
        let mut none = Carried::unregistered();
        advance_seam::<C, S, R, Cd>(state, t_now, t_target, params, cadence, &mut none).0
    }

    /// [`Regularisation::advance`], nothing carried, with how the march ended ([`reached`]).
    #[inline]
    fn advance_reaching<S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
        state: &State<R>,
        _geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut Cd,
    ) -> (Advanced<R>, Reached) {
        let mut none = Carried::unregistered();
        advance_seam::<C, S, R, Cd>(state, t_now, t_target, params, cadence, &mut none)
    }

    /// The seam's `ADVANCE` with the trajectory's carried state, and how the march ended: a landing on the boundary at
    /// or before `t_target` is the target reached, whatever the steps it took (Part 2a, Cost 2), and a march ended
    /// non-finite or by its budget ends the run, latched where it stopped ([`reached`]).
    #[inline]
    fn advance_carrying<S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
        state: &State<R>,
        _geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut Cd,
        carried: &mut Carried<R>,
    ) -> (Advanced<R>, Reached) {
        advance_seam::<C, S, R, Cd>(state, t_now, t_target, params, cadence, carried)
    }

    /// [`Regularisation::advance_carrying`] bounded to `work` counted steps ([`advance_seam_work`]).
    #[inline]
    fn advance_work<S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
        state: &State<R>,
        _geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut Cd,
        carried: &mut Carried<R>,
        work: u32,
        resume: &mut Resume<R>,
    ) -> (Advanced<R>, Reached, bool) {
        advance_seam_work::<C, S, R, Cd>(
            state, t_now, t_target, params, cadence, carried, work, resume,
        )
    }
}
