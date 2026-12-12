//! Aarseth–Zare, the regularisation occupant of integrator_contract Part 2b § "Aarseth–Zare: the equations, the
//! reference body, the Levi-Civita inverse and the step control (transcribed)" (Aarseth & Zare 1974, Celest. Mech.
//! 10, 185). Planar, `G = 1`.
//!
//! **Two pairs about a reference body, re-registered at every sync boundary.** At each boundary the reference body `a`
//! is re-chosen from the Cartesian state ([`reference_body`]: the body not in the longest of the pairs `(0,1)`,
//! `(0,2)`, `(1,2)`, the first maximum winning a tie), the other two being `b < c`; the pairs `(a,b)` and `(a,c)` are
//! Levi-Civita regularised, the side `(b,c)` is not ([`register`]). The interval is marched in fictitious time `τ` on
//! `(u₁, p₁, u₂, p₂, t)` with the energy `E` held ([`AzSystem`], its [`Flow`]), and mapped back at its end
//! ([`AzSystem::image`]). Each registration is counted per trajectory ([`AzCount::re_registrations`]), with each change of
//! reference body ([`AzCount::switches`]).
//!
//! **The Levi-Civita inverse is the conditioned branch** ([`lc_inverse`]): the larger component is computed directly and
//! the smaller derived from it, so its accuracy does not depend on the configuration's orientation. The
//! unstable form it replaces is kept, [`lc_inverse_unstable`], only to measure what it loses. Their guards compare with
//! the floor `TINY`, Part 2c rule 1's one exception.
//!
//! **The step control** ([`march`]), `driver.rs`'s as Part 2b transcribes it, on the fixed sync grid `t = k·Δ_sync`:
//! the interval `dt_left` is `Δ_sync`, the entry size `dτ_entry = η·dt_left/(max(A₀, TINY)·max(B₀, TINY))`;
//! each step's size the least of the finite, positive constraints `c₀ = η·dt_left/ab`, `c₁ = dτ_entry` and the
//! predictive limit `c₂ = f·d_min/(P_max·ab)` on the relative momenta `P₁, P₂`, `ab` the floored `A·B`; then
//! the landing clamp `dτ = min(dτ, max(dt_left − t_s, 0)/ab)`; one step of the stepper; the landing ([`AzParams`]'s
//! `secant_tries` secant retakes, then up to `bisect_tries` halvings, each a counted step), which keeps a step that ends
//! the clock at or short of the boundary, never past it, so that the state lands with its clock; and the exit,
//! when the interval clock reaches the boundary, the state is not finite (tested explicitly on its bits, step 7: the guard that catches a non-finite entry size, the doubly
//! degenerate state among them), or the step budget is spent. The floor signal (`A < TINY` or `B < TINY`) and the
//! entry-cap hit (`c₀ > c₁`) are counted, non-terminal signals (Part 6). Each step's physical increment is fed
//! to the trajectory's `dt_max` ([`super::dt_max`]; step 8).
//!
//! **No precision-dependent constant in a branch** (Part 2c rule 1). The interval skip of step 1 (`SYNC_EPS`) is an
//! integer test on the grid's boundary index; the landing takes no tolerance: its branches compare the interval
//! clock with `dt_left`, a step size with the bracket's ends, and integer counts with their caps. `TINY` is the one
//! excepted floor, and the equations of motion floor `|R₃|` at it.
//!
//! **The step budget** (Part 6): a copy's running total of steps, every RK4 call and secant retake counted,
//! is checked at every step against `max(N_min, step_budget_rate·t)`, `t` its physical time since `t = 0`; a copy that
//! exceeds it ends undetermined, never run on. Read at the boundaries, it is the bound on steps per sync interval,
//! which adds no behaviour. The running total crosses calls in [`AzCount`]; the seam's call
//! ([`Regularisation::advance`]) starts one at `t_now`; the payload's budget word is [`super::budget`]'s.
//!
//! **The stepper slot under Aarseth–Zare** is [`AzStepper`]: every stepper fills it through its form on the
//! regularised system ([`super::form`]), RK4's profile `symplectic: false` (Part 2a's table), and a time-transformed
//! leapfrog in Mikkola–Tanikawa form fills it as a type of its own, with Part 2a's row for the pair (order 2, one
//! evaluation, symplectic, step-reversible, not run-reversible, owning its time mapping); its equations are not in the
//! corpus and none is built.
//!
//! The values the step control reads (`η`, `Δ_sync`, `TINY`, `N_min`, the budget's rate) are calibrations, and the
//! landing's two integer caps are Part 2b's, so the occupant reads them from its [`AzConfig`], never from a literal
//! here.

use core::marker::PhantomData;

use super::dt_max::DtMax;
use super::form::Flow;
use super::{Kind, Regularisation};
use crate::driver::advance::{AdvanceParams, AdvanceReal, Advanced, Cadence, Reached};
use crate::driver::carried::{Carried, Resume};
use crate::driver::failure;
use crate::occupant::{CapabilityProfile, Geom, State, Stepper};
use crate::physics::PairGeom;

/// The float type Aarseth–Zare runs at: an occupant's.
pub trait AzReal: AdvanceReal {}

impl<R: AdvanceReal> AzReal for R {}

/// A 2-vector.
pub(super) type V<R> = [R; 2];

#[inline]
pub(super) fn add<R: AzReal>(a: V<R>, b: V<R>) -> V<R> {
    [a[0] + b[0], a[1] + b[1]]
}

#[inline]
pub(super) fn sub<R: AzReal>(a: V<R>, b: V<R>) -> V<R> {
    [a[0] - b[0], a[1] - b[1]]
}

#[inline]
pub(super) fn scale<R: AzReal>(s: R, a: V<R>) -> V<R> {
    [s * a[0], s * a[1]]
}

#[inline]
pub(super) fn dot<R: AzReal>(a: V<R>, b: V<R>) -> R {
    a[0] * b[0] + a[1] * b[1]
}

#[inline]
pub(super) fn norm<R: AzReal>(a: V<R>) -> R {
    dot(a, a).square_root()
}

/// `L(u)w = (u₀w₀ − u₁w₁, u₁w₀ + u₀w₁)`.
#[inline]
pub(super) fn lmul<R: AzReal>(u: V<R>, w: V<R>) -> V<R> {
    [u[0] * w[0] - u[1] * w[1], u[1] * w[0] + u[0] * w[1]]
}

/// `L(u)ᵀw = (u₀w₀ + u₁w₁, −u₁w₀ + u₀w₁)`.
#[inline]
pub(super) fn ltmul<R: AzReal>(u: V<R>, w: V<R>) -> V<R> {
    [u[0] * w[0] + u[1] * w[1], u[0] * w[1] - u[1] * w[0]]
}

/// `max(x, floor)`, a NaN `x` kept.
#[inline]
pub(super) fn floored<R: AzReal>(x: R, floor: R) -> R {
    if floor > x {
        floor
    } else {
        x
    }
}

/// `min(a, b)`, a NaN `a` kept.
#[inline]
pub(super) fn least<R: AzReal>(a: R, b: R) -> R {
    if b < a {
        b
    } else {
        a
    }
}

/// `|x|`.
#[inline]
pub(super) fn abs<R: AzReal>(x: R) -> R {
    if x < R::default() {
        -x
    } else {
        x
    }
}

/// `2` at `R`.
#[inline]
pub(super) fn two<R: AzReal>() -> R {
    R::one() + R::one()
}

/// Whether `x` is finite, on its bits (Part 2c).
#[inline]
pub(super) fn finite<R: AzReal>(x: R) -> bool {
    !x.non_finite_bits()
}

// ── The Levi-Civita map ────────────────────────────────────────────────────────────────────────────────────────

/// The Levi-Civita map `R = L(u)u = (u₀² − u₁², 2u₀u₁)` (Part 2b).
#[inline]
pub fn lc<R: AzReal>(u: V<R>) -> V<R> {
    lmul(u, u)
}

/// The two magnitudes of the inverse, `a = √max((r + x)/2, 0) = |u₀|` and `b = √max((r − x)/2, 0) = |u₁|`, `r = |R|`.
#[inline]
fn halves<R: AzReal>(r: V<R>) -> (R, R) {
    let m = norm(r);
    let zero = R::default();
    let a = floored((m + r[0]) / two(), zero).square_root();
    let b = floored((m - r[0]) / two(), zero).square_root();
    (a, b)
}

/// The conditioned Levi-Civita inverse, `u` from `R` (Part 2b, the default): on `x ≥ 0`, `u₀ = a` and
/// `u₁ = y/(2a)` if `a > TINY`, otherwise `b`; on `x < 0`, `u₁ = −b` if `y < 0`, otherwise `b`, and `u₀ = y/(2u₁)` if
/// `|u₁| > TINY`, otherwise `a`. Both give `u₀ ≥ 0`.
#[inline]
pub fn lc_inverse<R: AzReal>(r: V<R>, tiny: R) -> V<R> {
    let (a, b) = halves(r);
    let (x, y) = (r[0], r[1]);
    if x >= R::default() {
        let u1 = if a > tiny { y / (two::<R>() * a) } else { b };
        [a, u1]
    } else {
        let u1 = if y < R::default() { -b } else { b };
        let u0 = if abs(u1) > tiny {
            y / (two::<R>() * u1)
        } else {
            a
        };
        [u0, u1]
    }
}

/// The unstable inverse the conditioned one replaces, kept only to measure its loss (Part 2b): `u₀ = a`, then
/// `u₁ = y/(2u₀)` if `u₀ > TINY`, otherwise `b`. It cancels catastrophically as `R` turns towards `−x`.
#[inline]
pub fn lc_inverse_unstable<R: AzReal>(r: V<R>, tiny: R) -> V<R> {
    let (a, b) = halves(r);
    let u1 = if a > tiny { r[1] / (two::<R>() * a) } else { b };
    [a, u1]
}

// ── The reference body ─────────────────────────────────────────────────────────────────────────────────────────

/// The reference body `a` for the positions `r` (Part 2b): the body not in the longest of the pairs taken in the order
/// `(0,1), (0,2), (1,2)`, the first maximum winning a tie (a strict `>`), so `a = [2, 1, 0][argmax]`. The pairs are
/// compared by their `d²` ([`PairGeom::d2`]), comparison-only (Part 2c rule 2), which orders them as their distances.
#[inline]
pub fn reference_body<R: AzReal>(r: &[[R; 2]; 3]) -> u32 {
    // Pair ids: d2[2] is (0,1), d2[1] is (2,0), d2[0] is (1,2).
    let d2 = PairGeom::new(r).d2();
    let mut longest = d2[2];
    let mut a = 2;
    if d2[1] > longest {
        longest = d2[1];
        a = 1;
    }
    if d2[0] > longest {
        a = 0;
    }
    a
}

/// `v[i]`, read at a constant index.
#[inline]
fn pick<T: Copy>(v: &[T; 3], i: u32) -> T {
    if i == 0 {
        v[0]
    } else if i == 1 {
        v[1]
    } else {
        v[2]
    }
}

/// The bodies `(b, c)` other than `a`, `b < c`.
#[inline]
const fn others(a: u32) -> (u32, u32) {
    if a == 0 {
        (1, 2)
    } else if a == 1 {
        (0, 2)
    } else {
        (0, 1)
    }
}

/// The three bodies' values `(x_a, x_b, x_c)` put back at their indices.
#[inline]
fn place<T: Copy>(a: u32, xa: T, xb: T, xc: T) -> [T; 3] {
    if a == 0 {
        [xa, xb, xc]
    } else if a == 1 {
        [xb, xa, xc]
    } else {
        [xb, xc, xa]
    }
}

// ── The regularised system ─────────────────────────────────────────────────────────────────────────────────────

/// The regularised positions and the interval clock: `(u₁, u₂, t)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AzQ<R> {
    /// `u₁`, the pair `(a, b)`.
    pub u1: V<R>,
    /// `u₂`, the pair `(a, c)`.
    pub u2: V<R>,
    /// The interval clock `t`, physical time since the interval's boundary.
    pub t: R,
}

/// The regularised momenta `(p₁, p₂)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AzP<R> {
    /// `p₁ = 2L₁ᵀP₁`.
    pub p1: V<R>,
    /// `p₂ = 2L₂ᵀP₂`.
    pub p2: V<R>,
}

/// One interval's registration: the reference body, the masses and their factors, and the energy `E` held through it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AzSystem<R> {
    /// The reference body `a`.
    pub a: u32,
    /// The masses, by body index.
    pub m: [R; 3],
    /// `m_a`, `m_b`, `m_c`.
    pub mabc: [R; 3],
    /// `μ₁ = m_a m_b/(m_a + m_b)` and `μ₂ = m_a m_c/(m_a + m_c)`.
    pub mu: [R; 2],
    /// The velocity-space mass matrix: `K₁₁ = m_b(m_a + m_c)/M`, `K₂₂ = m_c(m_a + m_b)/M`, `K₁₂ = −m_b m_c/M`.
    pub k: [R; 3],
    /// The physical energy `E`, held through the interval.
    pub e: R,
    /// The floor `TINY`, which also floors `|R₃|` in the equations of motion.
    pub tiny: R,
}

impl<R: AzReal> AzSystem<R> {
    /// `A = |u₁|²` and `B = |u₂|²`, unfloored.
    #[inline]
    pub fn ab(q: &AzQ<R>) -> (R, R) {
        (dot(q.u1, q.u1), dot(q.u2, q.u2))
    }

    /// `|R₃| = |R₂ − R₁|` as the equations of motion read it: floored at `TINY`, the working precision's (Part 2b).
    #[inline]
    pub fn r3(&self, q: &AzQ<R>) -> R {
        floored(norm(sub(lc(q.u2), lc(q.u1))), self.tiny)
    }

    /// The relative positions and momenta `(R₁, R₂, P₁, P₂)`: `R = L(u)u`, `P₁ = L₁p₁/(2A)`, `P₂ = L₂p₂/(2B)`, `A` and
    /// `B` floored at `TINY` (Part 2b).
    #[inline]
    pub fn phys(&self, q: &AzQ<R>, p: &AzP<R>) -> [V<R>; 4] {
        let (a, b) = Self::ab(q);
        let a = floored(a, self.tiny);
        let b = floored(b, self.tiny);
        [
            lc(q.u1),
            lc(q.u2),
            scale(R::one() / (two::<R>() * a), lmul(q.u1, p.p1)),
            scale(R::one() / (two::<R>() * b), lmul(q.u2, p.p2)),
        ]
    }

    /// The regularised energy of `(q, p)` (integrator_contract Part 1): the physical energy of the
    /// relative positions and momenta the regularised state gives ([`AzSystem::phys`]), each separation floored at
    /// `TINY`, read from the regularised coordinates and momenta, never through the Cartesian return.
    #[inline]
    pub fn energy(&self, q: &AzQ<R>, p: &AzP<R>) -> R {
        energy_of(self.mabc, self.mu, self.phys(q, p), self.tiny)
    }

    /// The Cartesian state the regularised `(q, p)` maps back to (Part 2b, "Registration and return"): `V₁`, `V₂` from
    /// `P₁`, `P₂` through `K`; `r_a = 0`, `r_b = R₁`, `r_c = R₂`, `v_a = 0`, `v_b = V₁`, `v_c = V₂`; then shifted to the
    /// centre of mass; the momenta `pᵢ = mᵢvᵢ`.
    #[inline]
    pub fn image(&self, q: &AzQ<R>, p: &AzP<R>) -> State<R> {
        let [r1, r2, p1, p2] = self.phys(q, p);
        let [k11, k22, k12] = self.k;
        let det = k11 * k22 - k12 * k12;
        let v1 = scale(R::one() / det, sub(scale(k22, p1), scale(k12, p2)));
        let v2 = scale(R::one() / det, sub(scale(k11, p2), scale(k12, p1)));
        let [ma, mb, mc] = self.mabc;
        let total = ma + mb + mc;
        let rc = scale(R::one() / total, add(scale(mb, r1), scale(mc, r2)));
        let vc = scale(R::one() / total, add(scale(mb, v1), scale(mc, v2)));
        let zero = [R::default(); 2];
        let r = place(self.a, sub(zero, rc), sub(r1, rc), sub(r2, rc));
        let v = place(self.a, sub(zero, vc), sub(v1, vc), sub(v2, vc));
        let m = self.m;
        State {
            m,
            r,
            p: [scale(m[0], v[0]), scale(m[1], v[1]), scale(m[2], v[2])],
        }
    }
}

/// The physical energy at the relative positions and momenta `[R₁, R₂, P₁, P₂]` (Part 2b, "Coordinates and mass
/// factors"): `E = |P₁|²/(2μ₁) + P₁·P₂/m_a + |P₂|²/(2μ₂) − m_a m_b/|R₁| − m_a m_c/|R₂| − m_b m_c/|R₃|`, each `|Rᵢ|`
/// floored at `TINY` (`system.rs`'s `energy_phys`).
#[inline]
fn energy_of<R: AzReal>(mabc: [R; 3], mu: [R; 2], [r1, r2, p1, p2]: [V<R>; 4], tiny: R) -> R {
    let [ma, mb, mc] = mabc;
    let two = two::<R>();
    let kinetic = dot(p1, p1) / (two * mu[0]) + dot(p1, p2) / ma + dot(p2, p2) / (two * mu[1]);
    let potential = ma * mb / floored(norm(r1), tiny)
        + ma * mc / floored(norm(r2), tiny)
        + mb * mc / floored(norm(sub(r2, r1)), tiny);
    kinetic - potential
}

/// Registers the Cartesian state `s` (Part 2b, "Registration and return"): the reference body ([`reference_body`]),
/// `R₁ = r_b − r_a`, `R₂ = r_c − r_a`, `V₁ = v_b − v_a`, `V₂ = v_c − v_a` (`v = p/m`), the momenta `P = K·V`, the energy
/// `E` with each `|Rᵢ|` floored at `TINY`, `u` by the conditioned inverse, `p₁ = 2L₁ᵀP₁`, `p₂ = 2L₂ᵀP₂`, and the
/// interval clock `t = 0`.
#[inline]
pub fn register<R: AzReal>(s: &State<R>, tiny: R) -> (AzSystem<R>, AzQ<R>, AzP<R>) {
    let a = reference_body(&s.r);
    let (b, c) = others(a);
    let (ma, mb, mc) = (pick(&s.m, a), pick(&s.m, b), pick(&s.m, c));
    let v = |i: u32| scale(R::one() / pick(&s.m, i), pick(&s.p, i));
    let (ra, va) = (pick(&s.r, a), v(a));
    let r1 = sub(pick(&s.r, b), ra);
    let r2 = sub(pick(&s.r, c), ra);
    let v1 = sub(v(b), va);
    let v2 = sub(v(c), va);
    let total = ma + mb + mc;
    let mu = [ma * mb / (ma + mb), ma * mc / (ma + mc)];
    let k = [
        mb * (ma + mc) / total,
        mc * (ma + mb) / total,
        -(mb * mc) / total,
    ];
    let p1 = add(scale(k[0], v1), scale(k[2], v2));
    let p2 = add(scale(k[2], v1), scale(k[1], v2));
    let two = two::<R>();
    let e = energy_of([ma, mb, mc], mu, [r1, r2, p1, p2], tiny);
    let u1 = lc_inverse(r1, tiny);
    let u2 = lc_inverse(r2, tiny);
    let system = AzSystem {
        a,
        m: s.m,
        mabc: [ma, mb, mc],
        mu,
        k,
        e,
        tiny,
    };
    let q = AzQ {
        u1,
        u2,
        t: R::default(),
    };
    let p = AzP {
        p1: scale(two, ltmul(u1, p1)),
        p2: scale(two, ltmul(u2, p2)),
    };
    (system, q, p)
}

impl<R: AzReal> Flow<R> for AzSystem<R> {
    type Q = AzQ<R>;
    type P = AzP<R>;

    /// `du₁/dτ = B·p₁/(4μ₁) + L₁ᵀ(L₂p₂)/(4m_a)`, `du₂/dτ = A·p₂/(4μ₂) + L₂ᵀ(L₁p₁)/(4m_a)`, `dt/dτ = A·B` (Part 2b).
    #[inline]
    fn q_rate(&self, q: &AzQ<R>, p: &AzP<R>) -> AzQ<R> {
        let (a, b) = Self::ab(q);
        let four = two::<R>() * two::<R>();
        let ma4 = R::one() / (four * self.mabc[0]);
        AzQ {
            u1: add(
                scale(b / (four * self.mu[0]), p.p1),
                scale(ma4, ltmul(q.u1, lmul(q.u2, p.p2))),
            ),
            u2: add(
                scale(a / (four * self.mu[1]), p.p2),
                scale(ma4, ltmul(q.u2, lmul(q.u1, p.p1))),
            ),
            t: a * b,
        }
    }

    /// `dp₁/dτ = −∂Γ/∂u₁` and `dp₂/dτ = −∂Γ/∂u₂` (Part 2b), `A` and `B` unfloored and `|R₃|` floored at `TINY`
    /// ([`AzSystem::r3`]):
    ///
    /// ```text
    /// ∂Γ/∂u₁ = u₁|p₂|²/(4μ₂) + L(p₁)ᵀ(L₂p₂)/(4m_a) − 2m_a m_c u₁ − m_b m_c (2u₁B/|R₃| + 2(A·B/|R₃|³) L₁ᵀR₃) − 2E·B·u₁
    /// ∂Γ/∂u₂ = u₂|p₁|²/(4μ₁) + L(p₂)ᵀ(L₁p₁)/(4m_a) − 2m_a m_b u₂ − m_b m_c (2u₂A/|R₃| − 2(A·B/|R₃|³) L₂ᵀR₃) − 2E·A·u₂
    /// ```
    #[inline]
    fn p_rate(&self, q: &AzQ<R>, p: &AzP<R>) -> AzP<R> {
        let (a, b) = Self::ab(q);
        let two = two::<R>();
        let four = two * two;
        let [ma, mb, mc] = self.mabc;
        let r3 = sub(lc(q.u2), lc(q.u1));
        let n3 = self.r3(q);
        let cube = a * b / (n3 * n3 * n3);
        let l1p1 = lmul(q.u1, p.p1);
        let l2p2 = lmul(q.u2, p.p2);
        let ma4 = R::one() / (four * ma);
        let mbc = mb * mc;
        let g1 = sub(
            sub(
                add(
                    scale(dot(p.p2, p.p2) / (four * self.mu[1]), q.u1),
                    scale(ma4, ltmul(p.p1, l2p2)),
                ),
                scale(two * ma * mc, q.u1),
            ),
            add(
                scale(
                    mbc,
                    add(
                        scale(two * b / n3, q.u1),
                        scale(two * cube, ltmul(q.u1, r3)),
                    ),
                ),
                scale(two * self.e * b, q.u1),
            ),
        );
        let g2 = sub(
            sub(
                add(
                    scale(dot(p.p1, p.p1) / (four * self.mu[0]), q.u2),
                    scale(ma4, ltmul(p.p2, l1p1)),
                ),
                scale(two * ma * mb, q.u2),
            ),
            add(
                scale(
                    mbc,
                    sub(
                        scale(two * a / n3, q.u2),
                        scale(two * cube, ltmul(q.u2, r3)),
                    ),
                ),
                scale(two * self.e * a, q.u2),
            ),
        );
        AzP {
            p1: scale(-R::one(), g1),
            p2: scale(-R::one(), g2),
        }
    }

    #[inline]
    fn q_add(q: &AzQ<R>, h: R, dq: &AzQ<R>) -> AzQ<R> {
        AzQ {
            u1: add(q.u1, scale(h, dq.u1)),
            u2: add(q.u2, scale(h, dq.u2)),
            t: q.t + h * dq.t,
        }
    }

    #[inline]
    fn p_add(p: &AzP<R>, h: R, dp: &AzP<R>) -> AzP<R> {
        AzP {
            p1: add(p.p1, scale(h, dp.p1)),
            p2: add(p.p2, scale(h, dp.p2)),
        }
    }

    #[inline]
    fn q_weighted(two: R, k: [&AzQ<R>; 4]) -> AzQ<R> {
        let w = |a: R, b: R, c: R, d: R| a + two * b + two * c + d;
        // The components are passed, never a field selector as a `fn` pointer: an indirect call does not lower to SPIR-V.
        let v = |c: [&V<R>; 4], i: usize| w(c[0][i], c[1][i], c[2][i], c[3][i]);
        let col = |a: &V<R>, b: &V<R>, c: &V<R>, d: &V<R>| [v([a, b, c, d], 0), v([a, b, c, d], 1)];
        AzQ {
            u1: col(&k[0].u1, &k[1].u1, &k[2].u1, &k[3].u1),
            u2: col(&k[0].u2, &k[1].u2, &k[2].u2, &k[3].u2),
            t: w(k[0].t, k[1].t, k[2].t, k[3].t),
        }
    }

    #[inline]
    fn p_weighted(two: R, k: [&AzP<R>; 4]) -> AzP<R> {
        let w = |a: R, b: R, c: R, d: R| a + two * b + two * c + d;
        let v = |c: [&V<R>; 4], i: usize| w(c[0][i], c[1][i], c[2][i], c[3][i]);
        let col = |a: &V<R>, b: &V<R>, c: &V<R>, d: &V<R>| [v([a, b, c, d], 0), v([a, b, c, d], 1)];
        AzP {
            p1: col(&k[0].p1, &k[1].p1, &k[2].p1, &k[3].p1),
            p2: col(&k[0].p2, &k[1].p2, &k[2].p2, &k[3].p2),
        }
    }
}

// ── The stepper slot ───────────────────────────────────────────────────────────────────────────────────────────

/// The stepper slot under Aarseth–Zare: a step `h` in fictitious time on the regularised system, and the
/// pair's profile. Every [`Stepper`] fills it through its form ([`super::form::Form`]); a time-transformed leapfrog in
/// Mikkola–Tanikawa form fills it as a type of its own, its profile Part 2a's row for the pair.
pub trait AzStepper {
    /// The profile of the pair this stepper forms with Aarseth–Zare.
    fn pair_profile() -> CapabilityProfile;

    /// One step `h` from `(q, p)` on the interval's system.
    fn regularised_step<R: AzReal>(
        system: &AzSystem<R>,
        q: &AzQ<R>,
        p: &AzP<R>,
        h: R,
    ) -> (AzQ<R>, AzP<R>);
}

impl<S: Stepper> AzStepper for S {
    #[inline]
    fn pair_profile() -> CapabilityProfile {
        S::FORM.pair_profile()
    }

    #[inline]
    fn regularised_step<R: AzReal>(
        system: &AzSystem<R>,
        q: &AzQ<R>,
        p: &AzP<R>,
        h: R,
    ) -> (AzQ<R>, AzP<R>) {
        S::FORM.step(system, q, p, h)
    }
}

// ── The march ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The values Aarseth–Zare's step control reads (integrator_contract Part 2b, Part 3), each from the occupant's
/// [`AzConfig`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AzParams<R> {
    /// The step factor `η`.
    pub eta: R,
    /// The sync quantum `Δ_sync`, the interval `dt_left`, which the step limit and the entry size also read: a
    /// re-registration at every boundary ties Aarseth–Zare's accuracy to `Δ_sync` whatever its step rule (pitfalls §4).
    pub delta_sync: R,
    /// The floor `TINY` (Part 3, Part 6; a calibration).
    pub tiny: R,
    /// The predictive limit's `f` (Part 2b: 0.02); the limit is off where it is not positive.
    pub predictive_f: R,
    /// The step budget's rate, steps per unit physical time per copy (a calibration).
    pub step_budget_rate: R,
    /// The step budget's floor `N_min` (a calibration).
    pub n_min: u32,
    /// Whether the landing clamp is on (Part 2b, step 3; the default). Off only to measure the closure without the
    /// landing fix.
    pub clamp: bool,
    /// The landing secant's most retakes (Part 2b, step 6: `land_max_iters`, 4); `0` turns it off.
    pub secant_tries: u32,
    /// The landing bisection's most halvings (Part 2b, step 6: 64). With this `0`, whatever `secant_tries` is, a step
    /// past the boundary is kept (the secant's last retake, where it takes any), the clock set to the boundary while the
    /// state stays overshot: a setting only for measuring an overshot landing (the no-tolerance landing's control),
    /// never the occupant's.
    pub bisect_tries: u32,
}

/// How an Aarseth–Zare copy's march stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum End {
    /// Still marching: its last interval landed on its boundary.
    Marching,
    /// The state was not finite at the explicit test (Part 2b, step 7): the copy stopped, its state latched at the
    /// last finite one.
    NonFinite,
    /// The step budget was spent: the copy is undetermined, never run on.
    Exhausted,
    /// The cadence's `done` ended the march: a terminal fired (Part 1).
    Done,
}

/// One trajectory's counts across its march, carried from call to call.
#[derive(Clone, Copy, Debug)]
pub struct AzCount<R> {
    /// The running total of steps since `t = 0`, every stepper call and secant retake counted.
    pub steps: u32,
    /// The steps the cadence followed: those the march kept, the secant's last retake in place of its others.
    pub accepted: u32,
    /// The registrations, one at each sync boundary the march left from (Part 2b, "The profile gains a field").
    pub re_registrations: u32,
    /// The registrations whose reference body differs from the previous one's.
    pub switches: u32,
    /// The steps on which `A < TINY` or `B < TINY` (Part 6's floor signal).
    pub floored: u32,
    /// The steps whose per-step size asked for more than the entry cap, `c₀ > c₁` (Part 6).
    pub cap_hits: u32,
    /// The steps whose size the predictive limit set, below the other constraints.
    pub predictive_bound: u32,
    /// The intervals whose entry size `dτ_entry` was not finite.
    pub non_finite_entries: u32,
    /// The steps that carried the interval clock past `2·dt_left` (Part 2b, step 7).
    pub overshoots: u32,
    /// The intervals whose landing ended short of the boundary, so that the march closed it with a further clamped
    /// step (Part 2b, step 6).
    pub closings: u32,
    /// The most halvings one landing took (Part 2b, step 6).
    pub most_bisections: u32,
    /// The most steps taken in one interval, for the record only: the budget is cumulative, with no cap
    /// per interval.
    pub largest_interval: u32,
    /// The largest physical step (Part 2b, step 8; Part 2c).
    pub dt_max: DtMax<R>,
    /// The last registration's reference body; `3` before the first.
    pub reference: u32,
    /// The energy `E` of the trajectory's first registration, at `t = 0`, against which its regularised energy drifts
    /// (integrator_contract Part 1, "The regularised energies, defined"); meaningful only where `referenced`.
    pub e_ref: R,
    /// Whether `e_ref` holds the first registration's `E`: false until the march's first registration.
    pub referenced: bool,
    /// How the march stands.
    pub end: End,
}

impl<R: AzReal> AzCount<R> {
    /// A trajectory at `t = 0`: no step, no registration, still marching.
    #[inline]
    pub fn new() -> Self {
        AzCount {
            steps: 0,
            accepted: 0,
            re_registrations: 0,
            switches: 0,
            floored: 0,
            cap_hits: 0,
            predictive_bound: 0,
            non_finite_entries: 0,
            overshoots: 0,
            closings: 0,
            most_bisections: 0,
            largest_interval: 0,
            dt_max: DtMax::new(),
            reference: 3,
            e_ref: R::default(),
            referenced: false,
            end: End::Marching,
        }
    }
}

impl<R: AzReal> Default for AzCount<R> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// What [`march`] reached.
#[derive(Clone, Copy, Debug)]
pub struct AzAdvanced<R> {
    /// The Cartesian state: at the boundary reached, or latched where the march ended.
    pub state: State<R>,
    /// The force evaluation at `state`'s positions.
    pub geom: Geom<R>,
    /// The last boundary landed on, `k`.
    pub boundary: u32,
    /// The physical time of `state`: `k·Δ_sync` on a landing, exactly; where the march ended between boundaries,
    /// `k·Δ_sync + min(t_s, Δ_sync)` (Part 2b, step 7).
    pub t: R,
    /// The trajectory's counts.
    pub count: AzCount<R>,
    /// The energy `E` of the march's first registration: the physical energy at its start, against which its
    /// regularised energy drifts (integrator_contract Part 1). `0` where no interval was marched.
    pub registered: R,
    /// The regularised energy where the march ended ([`AzSystem::energy`] of its last interval's regularised state;
    /// integrator_contract Part 1). `0` where no interval was marched.
    pub regularised: R,
}

/// What the march asks and tells as it goes: the explicit finiteness test it exits on (Part 2b, step 7), a slot so that
/// its control can remove it, and, for a measurement, each registration and each step's pre-floor `A` and `B`, which
/// the occupant's own watch ([`ExplicitTest`]) ignores.
pub trait Watch<R> {
    /// Whether the state `(q, p)` is finite.
    fn finite(&mut self, q: &AzQ<R>, p: &AzP<R>) -> bool;

    /// A registration's regularised positions, before its interval is marched.
    #[inline]
    fn registered(&mut self, _q: &AzQ<R>) {}

    /// A step's `A` and `B`, before the floor.
    #[inline]
    fn sized(&mut self, _a: R, _b: R) {}

    /// The dτ mode, fixed when the march is built: per step (`true`, the occupant's, Part 2b, step 3), `c₀` sized from
    /// the step's own `A·B`; or (`false`) every step of an interval at the entry size `c₁`, prin-rs's
    /// `FixedPerInterval`. The fixed mode is the step-limit ablation's `dtau`-off arm alone (pitfalls §8; validation's
    /// `ablation`), never the occupant's: no watch the shipping path builds turns it off.
    const PER_STEP: bool = true;
}

/// The test the occupant runs: every component of `(u₁, p₁, u₂, p₂, t)`, on its bits.
#[derive(Clone, Copy, Debug)]
pub struct ExplicitTest;

impl<R: AzReal> Watch<R> for ExplicitTest {
    #[inline]
    fn finite(&mut self, q: &AzQ<R>, p: &AzP<R>) -> bool {
        finite(q.u1[0])
            && finite(q.u1[1])
            && finite(q.u2[0])
            && finite(q.u2[1])
            && finite(q.t)
            && finite(p.p1[0])
            && finite(p.p1[1])
            && finite(p.p2[0])
            && finite(p.p2[1])
    }
}

/// Whether any component of the regularised state `(q, p)` is not finite, and whether any is NaN, on the bits: the
/// state step 7 rejected, read for `sim_failed`'s cause (`crate::driver::failure`).
#[inline]
fn state_bits<R: AzReal>(q: &AzQ<R>, p: &AzP<R>) -> (bool, bool) {
    let xs = [
        q.u1[0], q.u1[1], q.u2[0], q.u2[1], q.t, p.p1[0], p.p1[1], p.p2[0], p.p2[1],
    ];
    let (mut bad, mut nan) = (false, false);
    let mut i = 0;
    while i < 9 {
        bad = bad || xs[i].non_finite_bits();
        nan = nan || xs[i].nan_bits();
        i += 1;
    }
    (bad, nan)
}

/// Whether a constraint is usable: finite and positive (Part 2b, step 3).
#[inline]
fn usable<R: AzReal>(c: R) -> bool {
    finite(c) && c > R::default()
}

/// The step's size before the clamp: the least of the usable constraints, and whether it was the predictive limit's;
/// where none is usable, the entry size `c₁` as it stands, which is then not finite (Part 2b, step 7).
#[inline]
fn size<R: AzReal>(c0: R, c1: R, c2: R) -> (R, bool) {
    let mut h = c1;
    let mut have = false;
    let mut by_limit = false;
    if usable(c0) {
        h = c0;
        have = true;
    }
    if usable(c1) && (!have || c1 < h) {
        h = c1;
        have = true;
    }
    if usable(c2) && (!have || c2 < h) {
        h = c2;
        by_limit = true;
    }
    (h, by_limit)
}

/// The predictive limit (Part 2b, step 4): `f·d_min/(P_max·ab)`, `d_min = min(|R₁|, |R₂|, |R₂ − R₁|)` and
/// `P_max = max(|P₁|, |P₂|, |P₂ − P₁|)` on the relative momenta. Where `f ≤ 0`, the denominator is not
/// positive, or `d_min` or the denominator is not finite, the value is not finite or not positive, so step 3's usable
/// test drops it and the limit is off.
#[inline]
fn predictive<R: AzReal>(system: &AzSystem<R>, q: &AzQ<R>, p: &AzP<R>, f: R, ab: R) -> R {
    let [r1, r2, p1, p2] = system.phys(q, p);
    let d_min = least(least(norm(r1), norm(r2)), norm(sub(r2, r1)));
    let (n1, n2, n3) = (norm(p1), norm(p2), norm(sub(p2, p1)));
    let p_max = floored(floored(n1, n2), n3);
    f * d_min / (p_max * ab)
}

/// The step budget for any regularised occupant ([`super::budget`]), named here too for the callers that took it from
/// this module.
pub use super::budget::over_allowance;

/// Whether the running total `steps` exceeds Aarseth–Zare's budget `max(N_min, rate·t)` at physical time `t`:
/// [`over_allowance`] at its values.
#[inline]
pub fn over_budget<R: AzReal>(steps: u32, t: R, params: &AzParams<R>) -> bool {
    over_allowance(steps, t, params.step_budget_rate, params.n_min)
}

/// One step's size and the signals its rule counts (Part 2b, steps 3 and 4; Part 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepSize<R> {
    /// The fictitious-time step `dτ`, after the landing clamp.
    pub h: R,
    /// The floor signal: `A < TINY` or `B < TINY`.
    pub floored: bool,
    /// The entry-cap hit: the per-step size `c₀` asked for more than the entry size `c₁`.
    pub cap_hit: bool,
    /// Whether the predictive limit set the size, below the other usable constraints.
    pub by_limit: bool,
}

/// The size of the step from `(q, p)` in an interval whose entry size is `entry` (Part 2b, steps 3 and 4): `ab` the
/// floored `A·B`; the least of the usable (finite, positive) constraints `c₀ = η·dt_left/ab`, `c₁ = entry` and the
/// predictive limit `c₂`, the entry size as it stands where none is usable; then, where the clamp is on, the landing
/// clamp `min(dτ, max(dt_left − t_s, 0)/ab)`. A state degenerate only mid-interval has a non-finite `c₀` and a finite
/// entry size, so its step is finite, a counted cap hit; one degenerate at the interval's entry has neither, and its
/// non-finite size reaches the stepper and the explicit finiteness test (step 7).
#[inline]
pub fn step_size<R: AzReal>(
    system: &AzSystem<R>,
    q: &AzQ<R>,
    p: &AzP<R>,
    entry: R,
    params: &AzParams<R>,
) -> StepSize<R> {
    step_size_in(system, q, p, entry, params, true)
}

/// [`step_size`] in the dτ mode `per_step` ([`Watch::PER_STEP`]): with it `false`, `c₀` is the entry size `c₁`
/// itself, so every step of the interval is sized at the entry size, cut by the predictive limit and clamped as in the
/// per-step mode; the floor signal and the cap hit read the step's own `c₀` as there.
#[inline]
pub fn step_size_in<R: AzReal>(
    system: &AzSystem<R>,
    q: &AzQ<R>,
    p: &AzP<R>,
    entry: R,
    params: &AzParams<R>,
    per_step: bool,
) -> StepSize<R> {
    let (a, b) = AzSystem::ab(q);
    let ab = floored(a, params.tiny) * floored(b, params.tiny);
    let c0 = params.eta * params.delta_sync / ab;
    let c2 = predictive(system, q, p, params.predictive_f, ab);
    let (mut h, by_limit) = size(if per_step { c0 } else { entry }, entry, c2);
    if params.clamp {
        h = least(h, floored(params.delta_sync - q.t, R::default()) / ab);
    }
    StepSize {
        h,
        floored: a < params.tiny || b < params.tiny,
        cap_hit: c0 > entry,
        by_limit,
    }
}

/// The entry size of an interval registered at `q` (Part 2b, step 2): `η·dt_left/(max(A₀, TINY)·max(B₀, TINY))`.
#[inline]
pub fn entry_size<R: AzReal>(q: &AzQ<R>, params: &AzParams<R>) -> R {
    let (a0, b0) = AzSystem::ab(q);
    params.eta * params.delta_sync / (floored(a0, params.tiny) * floored(b0, params.tiny))
}

/// One landing's retakes (Part 2b, step 6), from the saved state `(q, p)` whose step `h` gave `(q1, p1)` past the
/// boundary `dt_left`: the secant on `t(h)`, at most `secant_tries` retakes, stopping where a retake ends the clock on
/// the boundary, its increment is not finite or not positive, or the tries are spent; then, where the last retake is
/// still past, a bisection on `h` between `0` (the saved state) and that retake's step, at most `bisect_tries` halvings, stopping where a halving
/// ends the clock on the boundary or the bracket's midpoint is one of its ends. The bisection keeps the bracket's short
/// end, so the step kept ends the clock at or short of the boundary, never past it. Every branch compares the clock
/// with `dt_left`, a step with the bracket's ends, or a count with its cap. Each retake is a counted step.
struct Landing<R> {
    q: AzQ<R>,
    p: AzP<R>,
    /// The retakes taken.
    retakes: u32,
    /// The halvings taken.
    halvings: u32,
}

/// [`Landing`]'s retakes.
#[inline]
fn land<S: AzStepper, R: AzReal>(
    system: &AzSystem<R>,
    (q, p): (&AzQ<R>, &AzP<R>),
    h: R,
    (q1, p1): (AzQ<R>, AzP<R>),
    params: &AzParams<R>,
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

/// What one interval's march left: the last finite state, its interval clock, and whether it landed: on its boundary
/// with the march going on, or with a terminal that fired on the landing step itself (the landing registered, then the
/// march ended).
struct Interval<R> {
    q: AzQ<R>,
    p: AzP<R>,
    landed: bool,
    /// The call took its `work` steps with the interval not finished: its locals are in the [`Resume`].
    paused: bool,
}

/// Marches one sync interval from the registration's `(q, p)` at boundary `k` (Part 2b, the step control, steps 2 to 8),
/// the cadence after every kept step on its Cartesian image, the counts in `count`. The interval lands when a kept
/// step ends the clock at or past the boundary, with no tolerance; with the landing's retakes on, a kept step
/// never ends past it, so the state's own clock is the boundary's.
#[inline]
#[allow(clippy::too_many_arguments)]
fn interval<S: AzStepper, R: AzReal, C: Cadence<R>, X: Watch<R>>(
    system: &AzSystem<R>,
    (q0, p0): (AzQ<R>, AzP<R>),
    k: u32,
    params: &AzParams<R>,
    count: &mut AzCount<R>,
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
        // A paused interval goes on from its saved loop locals, not from `(q, p)`, which stand on its registration.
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
        entry = entry_size(&q0, params);
        if !finite(entry) {
            count.non_finite_entries += 1;
        }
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
                cadence.regularised_drift(system.energy(&q, &p) - count.e_ref);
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
            // state latched, never marched on into the next interval (Part 2a § "The sync grid is a fixed quantum of
            // physical time": "a terminal event … still latches at the step it fires on"). The landing itself still
            // counts ([`Interval::landed`]): the boundary is reached, its time exact, and the march then ends.
            // A terminal is read before the budget: one found on a step the budget allowed is the copy's outcome, and a
            // copy never stores a terminal beside `budget_exhausted` (payload §2).
            if cadence.done() {
                count.end = End::Done;
                go = false;
            } else if over_budget(count.steps, t0 + q.t, params) {
                count.end = End::Exhausted;
                go = false;
            } else if landed {
                go = false;
            }
        } else {
            count.end = End::NonFinite;
            go = false;
            // The cause by what failed: the step size that produced the rejected state, else that state itself
            // (payload §2; the contract's dated line of 13 Nov 2026).
            let (_, nan) = state_bits(&q, &p);
            cadence.non_finite(failure::regularised(size_finite, nan));
        }
        if go {
            let (a, b) = AzSystem::ab(&q);
            watch.sized(a, b);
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
            if q1.t > two::<R>() * dt_left {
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

/// `(q, p)` written into `x` from `at`: `u₁`, `u₂`, the interval clock, `p₁`, `p₂`, 9 numbers.
#[inline]
fn pack_state<R: AzReal>(x: &mut [R; 16], q: &AzQ<R>, p: &AzP<R>) {
    x[0] = q.u1[0];
    x[1] = q.u1[1];
    x[2] = q.u2[0];
    x[3] = q.u2[1];
    x[4] = q.t;
    x[5] = p.p1[0];
    x[6] = p.p1[1];
    x[7] = p.p2[0];
    x[8] = p.p2[1];
}

/// [`pack_state`]'s inverse.
#[inline]
fn unpack_state<R: AzReal>(x: &[R; 16]) -> (AzQ<R>, AzP<R>) {
    (
        AzQ {
            u1: [x[0], x[1]],
            u2: [x[2], x[3]],
            t: x[4],
        },
        AzP {
            p1: [x[5], x[6]],
            p2: [x[7], x[8]],
        },
    )
}

/// Aarseth–Zare's march over the sync grid: from the Cartesian `state` at boundary `k_now` to boundary
/// `k_target`, registering at each boundary, with the stepper `S`, the watch `watch` (its finiteness test) and the
/// trajectory's counts `count` carried in. A copy whose march has ended is not marched again. On a landing the time is the boundary's,
/// `k·Δ_sync`, exactly.
#[inline]
pub fn march<S: AzStepper, R: AzReal, C: Cadence<R>, X: Watch<R>>(
    state: &State<R>,
    k_now: u32,
    k_target: u32,
    count: AzCount<R>,
    params: &AzParams<R>,
    cadence: &mut C,
    watch: &mut X,
) -> AzAdvanced<R> {
    march_work::<S, R, C, X>(
        state,
        k_now,
        k_target,
        count,
        params,
        cadence,
        watch,
        u32::MAX,
        &mut Resume::idle(),
    )
    .0
}

/// [`march`] cut after `work` counted steps: where the interval has not landed by then, the second value is true, its
/// loop locals are in `resume`, and a call with the same `resume` and `state` goes on from the step after, its
/// registration rebuilt from `state` (the one the interval began from) and not counted again. The state a paused call
/// returns is its input.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn march_work<S: AzStepper, R: AzReal, C: Cadence<R>, X: Watch<R>>(
    state: &State<R>,
    k_now: u32,
    k_target: u32,
    count: AzCount<R>,
    params: &AzParams<R>,
    cadence: &mut C,
    watch: &mut X,
    work: u32,
    resume: &mut Resume<R>,
) -> (AzAdvanced<R>, bool) {
    let mut s = *state;
    let mut k = k_now;
    let mut count = count;
    let mut t_s = R::default();
    let mut registered = R::default();
    let mut regularised = R::default();
    let mut paused = false;
    let first = count.re_registrations;
    while k < k_target && count.end == End::Marching && !paused {
        let (system, q, p) = register(&s, params.tiny);
        if resume.live == 0 {
            if count.re_registrations == first {
                registered = system.e;
            }
            if !count.referenced {
                count.e_ref = system.e;
                count.referenced = true;
            }
            count.re_registrations += 1;
            if count.reference != 3 && count.reference != system.a {
                count.switches += 1;
            }
            count.reference = system.a;
            watch.registered(&q);
        }
        let out = interval::<S, R, C, X>(
            &system,
            (q, p),
            k,
            params,
            &mut count,
            cadence,
            watch,
            work,
            resume,
        );
        if out.paused {
            paused = true;
        } else {
            regularised = system.energy(&out.q, &out.p);
            s = system.image(&out.q, &out.p);
            if out.landed {
                k += 1;
            } else {
                t_s = least(out.q.t, params.delta_sync);
            }
        }
    }
    (
        AzAdvanced {
            state: s,
            geom: Geom::new(&s.m, &s.r),
            boundary: k,
            t: R::count(k) * params.delta_sync + t_s,
            count,
            registered,
            regularised,
        },
        paused,
    )
}

/// The latest sync boundary at or before a physical time: the sync grid's ([`super::sync`]), named here too for the
/// callers that took it from this module.
pub use super::sync::boundary_at_or_before;

/// Where Aarseth–Zare's values come from: the occupant's configuration, a type, so that the composed occupant stays a
/// type (Part 2b). Its values are calibrations (the module's note); `Δ_sync` and `η` are the caller's, at run time.
pub trait AzConfig {
    /// The step control's values at `R` on the sync quantum `delta_sync` at the step factor `eta`.
    fn params<R: AzReal>(delta_sync: R, eta: R) -> AzParams<R>;

    /// The `Δ_sync` and `η` the occupant seam marches at, which carries neither: the default `Δ_sync` and `η`.
    #[inline]
    fn controls<R: AzReal>() -> (R, R) {
        (super::sync::delta_sync::<R>(), super::sync::eta::<R>())
    }

    /// [`AzConfig::params`] at [`AzConfig::controls`].
    #[inline]
    fn seam<R: AzReal>() -> AzParams<R> {
        let (delta_sync, eta) = Self::controls::<R>();
        Self::params::<R>(delta_sync, eta)
    }
}

/// Aarseth–Zare with the values of `C`.
#[derive(Clone, Copy, Debug)]
pub struct AarsethZare<C>(PhantomData<C>);

impl<C: AzConfig> AarsethZare<C> {
    /// `ADVANCE` in physical time (Part 2a): from `state` at the latest boundary at or before `t_now` to the
    /// latest boundary at or before `t_target`, never stopping between boundaries but where the march ends, its
    /// counts `count` carried in.
    #[inline]
    pub fn advance_to<S: AzStepper, R: AzReal, Cd: Cadence<R>>(
        state: &State<R>,
        t_now: R,
        t_target: R,
        count: AzCount<R>,
        cadence: &mut Cd,
    ) -> AzAdvanced<R> {
        Self::advance_to_work::<S, R, Cd>(
            state,
            t_now,
            t_target,
            count,
            cadence,
            u32::MAX,
            &mut Resume::idle(),
        )
        .0
    }

    /// [`AarsethZare::advance_to`] cut after `work` counted steps ([`march_work`]).
    #[inline]
    pub fn advance_to_work<S: AzStepper, R: AzReal, Cd: Cadence<R>>(
        state: &State<R>,
        t_now: R,
        t_target: R,
        count: AzCount<R>,
        cadence: &mut Cd,
        work: u32,
        resume: &mut Resume<R>,
    ) -> (AzAdvanced<R>, bool) {
        let params = C::seam::<R>();
        march_work::<S, R, Cd, ExplicitTest>(
            state,
            boundary_at_or_before(t_now, params.delta_sync),
            boundary_at_or_before(t_target, params.delta_sync),
            count,
            &params,
            cadence,
            &mut ExplicitTest,
            work,
            resume,
        )
    }
}

impl<C: AzConfig> Regularisation for AarsethZare<C> {
    const KIND: Kind = Kind::AarsethZare;

    #[inline]
    fn profile<S: Stepper>() -> CapabilityProfile {
        <S as AzStepper>::pair_profile()
    }

    /// The seam's `ADVANCE`: `t_now` and `t_target` on the macro-step grid, physical time `index·dt_macro`, mapped to
    /// the sync grid ([`AarsethZare::advance_to`]); a fresh trajectory count at `t_now`. `substeps` is the steps the
    /// cadence followed.
    #[inline]
    fn advance<S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
        state: &State<R>,
        _geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut Cd,
    ) -> Advanced<R> {
        advance_seam::<C, S, R, Cd>(
            state,
            t_now,
            t_target,
            params,
            cadence,
            AzCount::new(),
            u32::MAX,
            &mut Resume::idle(),
        )
        .0
    }

    /// The seam's `ADVANCE` with how the march ended: a landing on the boundary at or before `t_target`
    /// is the target reached, whatever the steps it took (Part 2a, Cost 2), and a march ended non-finite or by its
    /// budget ends the run, latched where it stopped (Part 2a § "The sync grid is a fixed quantum of physical time").
    #[inline]
    fn advance_reaching<S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
        state: &State<R>,
        _geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut Cd,
    ) -> (Advanced<R>, Reached) {
        let (out, reached, _, _, _) = advance_seam::<C, S, R, Cd>(
            state,
            t_now,
            t_target,
            params,
            cadence,
            AzCount::new(),
            u32::MAX,
            &mut Resume::idle(),
        );
        (out, reached)
    }

    /// The seam's `ADVANCE` with the trajectory's buffer: Aarseth–Zare keeps no regularised state of its own there; it
    /// carries its running step total, which its budget reads, so a march split into calls spends its budget
    /// at the same step as one call (Part 2a § "The sync grid is a fixed quantum of physical time": live march,
    /// catch-up and re-boot reach the same state), and adds to its count the registrations this call made at a sync
    /// boundary after `t = 0` (Part 2b, "The profile gains a field"): every registration of the call but one at
    /// boundary 0.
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
        let (out, reached, _) = Self::advance_work::<S, R, Cd>(
            state,
            _geom,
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

    /// [`Regularisation::advance_carrying`] bounded to `work` counted steps ([`march_work`]): a paused call has
    /// brought the carried step total, `E` and registration count up to date, so the call that goes on from it counts
    /// nothing twice.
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
        let seed = AzCount {
            steps: carried.steps,
            // The `E` of the first registration, the reference its regularised energy drifts against across calls
            // (Part 1), in Heggie's frozen-energy slot `x[12]`, held once `registered` is set; Aarseth–Zare
            // keeps no other number there.
            e_ref: carried.x[12],
            referenced: carried.registered == 1,
            ..AzCount::new()
        };
        let (out, reached, later, count, paused) = advance_seam::<C, S, R, Cd>(
            state, t_now, t_target, params, cadence, seed, work, resume,
        );
        carried.re_registrations += later;
        carried.steps = count.steps;
        if count.referenced {
            carried.x[12] = count.e_ref;
            carried.registered = 1;
        }
        (out, reached, paused)
    }
}

/// How a march that ended at `end` on boundary `boundary` ended its seam call, its target boundary `target`:
/// [`End::Marching`], every interval landed up to the boundary at or before the target, is the target reached;
/// [`End::Done`] is the target reached where the terminal fired on the target boundary's landing step, as a stepper's
/// terminal on its last substep completes the macro-step, and short of it otherwise; [`End::NonFinite`] and
/// [`End::Exhausted`] end the copy's march.
#[inline]
pub(super) fn reached(end: End, boundary: u32, target: u32) -> Reached {
    match end {
        End::Marching => Reached::Target,
        End::Done => {
            if boundary == target {
                Reached::Target
            } else {
                Reached::Short
            }
        }
        End::NonFinite => Reached::NonFinite,
        End::Exhausted => Reached::Exhausted,
    }
}

/// [`AarsethZare`]'s seam `ADVANCE` from the trajectory's counts `seed` (its running step total and its first
/// registration's `E`, where held), with how its march ended ([`reached`]), the registrations it made at a sync
/// boundary after `t = 0` (the call's registrations, less the one at boundary 0 where the call started there and
/// registered), and the counts where it stopped.
#[inline]
#[allow(clippy::too_many_arguments)]
fn advance_seam<C: AzConfig, S: Stepper, R: AdvanceReal, Cd: Cadence<R>>(
    state: &State<R>,
    t_now: u32,
    t_target: u32,
    params: &AdvanceParams<R>,
    cadence: &mut Cd,
    seed: AzCount<R>,
    work: u32,
    resume: &mut Resume<R>,
) -> (Advanced<R>, Reached, u32, AzCount<R>, bool) {
    let delta_sync = C::seam::<R>().delta_sync;
    let t_now = R::count(t_now) * params.dt_macro;
    let t_target = R::count(t_target) * params.dt_macro;
    let count = AzCount {
        steps: seed.steps,
        e_ref: seed.e_ref,
        referenced: seed.referenced,
        ..AzCount::new()
    };
    let (out, paused) = AarsethZare::<C>::advance_to_work::<S, R, Cd>(
        state, t_now, t_target, count, cadence, work, resume,
    );
    let target = boundary_at_or_before(t_target, delta_sync);
    let registrations = out.count.re_registrations;
    let later = if registrations > 0 && boundary_at_or_before(t_now, delta_sync) == 0 {
        registrations - 1
    } else {
        registrations
    };
    (
        Advanced {
            state: out.state,
            geom: out.geom,
            substeps: out.count.accepted,
        },
        if paused {
            Reached::Short
        } else {
            reached(out.count.end, out.boundary, target)
        },
        later,
        out.count,
        paused,
    )
}
