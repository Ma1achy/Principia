//! The escape detector (integrator_contract Part 7; dd_integrator §3.6; pitfalls §2): closure and `E_rel`, the window,
//! the escaper and ionisation.
//!
//! **The rule, two conditions** (Part 7): `ESCAPE ⟺ |Δn̂| over the window < tau AND E_rel > 0`. The shape point has
//! settled and the farthest body is unbound. There is no receding test, no `r_esc` and no persistence counter: the detector reads
//! the state and the lagged shape point, nothing else ([`Detector::sample`]'s inputs).
//!
//! **`E_rel`** ([`relative`], [`e_rel`]): for a candidate body `b`, `E_rel = ½|Δv|² − (M_pair + m_b)/d`, with `Δv` and
//! `d` the velocity and distance of `b` relative to the centre of mass of the other two and `M_pair` their mass
//! (`G = 1`). It takes the **total** mass; the pair's mass alone biases toward escape. Every term is a difference of
//! positions or of velocities, so it is the same before and after the centre-of-mass projection.
//!
//! **The window** ([`window`], [`is_mark`]): `|Δn̂|` is the chord between the shape point now and the one held from one
//! window, 0.4 time units, earlier. The occupant's sampling points are the macro-step boundaries for an unregularised
//! occupant and the sync boundaries for a regularised one, each `index · quantum` in physical time. The lagged point is
//! one register, [`Detector::lagged`]: set to `n̂(0)` at `t = 0`, and at the first sampling point at or after each
//! `k · 0.4` the test reads `|n̂ − n̂_lag|` and the register takes `n̂`. So the window spans from one mark's sampling
//! point to the next's, within one quantum of 0.4. "At or after" is decided on the two float products, `k · 0.4` and
//! `index · quantum`: where the quantum is 0.4 over a power of two the products are equal and the window is 0.4
//! exactly, and where they are equal as decimals but not as floats (a quantum of 0.03 at `t = 1.2`) the mark can fall
//! one sampling point late. Whether a
//! sampling point is such a mark is a function of its index and the quantum alone ([`is_mark`]), so a resumed march
//! needs only the register (`SimState`'s `_nhat_lag_*`, payload §1) to go on as the uncut one. The settling test reads
//! this register, never `closure_min`, which is a minimum against the IC's shape and a different quantity.
//!
//! **The escaper** ([`escaper`]): the body with the largest `d`, the same `d` as in its `E_rel` and the lowest index
//! of a tie, and it is a candidate only where its own `E_rel > 0`. It is the escape's `detail`. The plan is unclear
//! here: "the body with `E_rel > 0` and the largest `d`" also reads as the farthest of the bodies that have
//! `E_rel > 0`. Chose the farthest body, tested on its own `E_rel`, because under the other reading the energy
//! condition does not hold back a bound hierarchy: a member of the inner binary moves at the binary's orbital speed
//! relative to the centre of mass of the other two, which lies about half way to the far body, so its `E_rel` turns
//! positive with the binary's phase once the third body is a few binary separations away, bound or not (measured on
//! `fixtures/escape/settled_bound_hierarchy.toml` at `t = 0`: `+0.37` for one binary member, `−0.40` for the other,
//! `−0.15` for the third body). A body that escapes from a pair of comparable masses becomes the farthest, so there
//! this reading can only fire later. Neither reading is exact, because the rule treats "the other two" as one mass
//! whether or not they are the bound pair: where the inner pair is light and slow beside a heavy third body, a member
//! of the pair can be the farthest body with `E_rel > 0` while every pair is bound, and the rule fires on a bound
//! system (measured, and recorded in `plan/KNOWN.md`: masses `(0.001, 0.001, 1)`, the pair's separation 1, the heavy
//! body at 400 on a circular orbit, total `E < 0`; the window chord is `4.5·10⁻⁵` and `E_rel = +1.2·10⁻⁴` for the far
//! member, so it fires at the first mark).
//!
//! **Triple ejection** ([`ionised`]) is a classification of a firing the rule has already made, never a second way to
//! fire: where all three pairwise two-body energies are positive, all three separations are growing and the total
//! energy is positive, the escape's `detail` is 3. The total energy is read from the stored `E_0`, its sign decided
//! once per trajectory at `t = 0`: the live `E` differs from it only by drift, and a label must not flip on
//! integration error.
//!
//! **The decisions' forms** ([`settled`], [`Relative::unbound`]; integrator contract Part 4): neither decision takes a
//! driver `/` or `√`, and each is built from [`crate::canon::Wide`] operations (a mantissa and an integer exponent, each
//! float operation a rounded sum or an exact-partial-product), which every IEEE backend rounds alike, with no subnormal
//! or overflowing intermediate for any finite input. `E_rel > 0` is `|W|⁴·|D|² > 4·(M_pair + m_b)²·m_b⁴·M_pair⁶`,
//! `D = m_i(r_b − r_i) + m_j(r_b − r_j)` and `W = M_pair·p_b − m_b(p_i + p_j)` being `M_pair·d` and `M_pair·m_b·Δv`
//! cleared of their denominators. `|Δn̂| < tau` is `Σ(Nₖ − J·n̂_lagₖ)² < tau²·J²`, `N = n̂·J` in the Jacobi pair
//! differences: `J = m₀m₁|ρ|² + m₂|Λ|²`, `N = (m₀m₁|ρ|² − m₂|Λ|², 2s ρ·Λ, 2s ρ∧Λ)`, `s = √(m₀m₁m₂)`, `Λ = m₀(r₂ − r₀) +
//! m₁(r₂ − r₁)`; `s` is [`crate::canon::wide_sqrt`]'s, a software root. The plan is unclear here: it gives the lagged
//! register `n̂_lag` no form of its own, and `shape` writes it with its `/` and `√`. Chose to read it as a stored input of the
//! decision, like the state, because the decision is then identical given identical stored values; the register itself can
//! differ by an ulp between backends, about `eps/tau` of a chord. The ionisation gate's [`pair_unbound`] still divides by masses. A value that is not finite fires nothing. The farthest body is chosen the same way, by
//! `|D_a|²·M_b² > |D_b|²·M_a²`. The floats `v2`, `d2` and `mass` of [`Relative`] are values for the other rules and
//! reports, never the decision.
//!
//! The decisions' inputs are `NHAT_CHORD`, `E_REL`, `ESCAPER` and `E0_SIGN` of `crate::branch_inputs`.
//!
//! **After it fires** the label is live by default: the next mark re-reads it, and the label written when the loop ends
//! is the last mark's ([`crate::detect::label`]). With the cadence's stop option on
//! (`crate::driver::cadence::WrapperCadence`), the first firing sets the run's `done` flag and stays.

use spirv_std::num_traits::Float;

use crate::canon::{
    difference, vector, wide, wide_add, wide_greater, wide_mul, wide_norm2, wide_scale, wide_sqrt,
    wide_sub, Wide,
};
use crate::detect::label::Label;
use crate::driver::advance::{Count, Width};
use crate::generated::constants::{ESCAPE_WINDOW, TAU};
use crate::generated::links::LinkReal;
use crate::payload::{
    DETAIL_ESCAPE_ALL_THREE_TRIPLE_EJECTION, DETAIL_ESCAPE_BODY_0, DETAIL_ESCAPE_BODY_1,
    DETAIL_ESCAPE_BODY_2, STATE_ESCAPE,
};
use crate::real::IeeeBits;
use crate::shape::shape;
use crate::Real;

/// The provisional settling threshold `tau`, `10⁻³`, a chord on the unit shape sphere, so a pure number: the
/// register's `tau`, which is prin-rs's `CLOSURE_TAU` (`src/outcome.rs:263` at `8600d45`), inside the recorded gap
/// between escapers and bound trajectories, `7.04·10⁻⁵ … 2.70·10⁻²`. Provisional until the gap is re-measured with
/// this `E_rel` and the confirmed value replaces it.
pub const TAU_PROVISIONAL: f64 = TAU;

/// The float type the detector runs at: the shape map's, with a sampling index converted and compared ([`Count`]), a
/// register value read at its width ([`Width`]) and a value's bits read ([`IeeeBits`]). f32 and f64.
pub trait EscapeReal: Real + Float + Count + Width + IeeeBits + LinkReal {}

impl<R: Real + Float + Count + Width + IeeeBits + LinkReal> EscapeReal for R {}

/// `tau` at the width `R` ([`TAU_PROVISIONAL`]).
#[inline]
pub fn tau<R: Width>() -> R {
    R::at_width(const { TAU_PROVISIONAL as f32 }, TAU_PROVISIONAL)
}

/// The window `|Δn̂|` is taken over, 0.4 time units, at the width `R` (the register's `escape_window`; provisional).
#[inline]
pub fn window<R: Width>() -> R {
    R::at_width(const { ESCAPE_WINDOW as f32 }, ESCAPE_WINDOW)
}

/// The window marks at or before the sampling point `index` of a grid of `quantum`: the largest `k` with
/// `k · window ≤ index · quantum`, each side one product, decided by comparing those products (the quotient only
/// proposes `k`, as `crate::regularisation::az::boundary_at_or_before` does).
#[inline]
pub fn marks_at_or_before<R: EscapeReal>(index: u32, quantum: R) -> u32 {
    let w = window::<R>();
    let t = R::count(index) * quantum;
    let mut k = (t / w).whole();
    if k > 0 && R::count(k) * w > t {
        k -= 1;
    }
    if k < u32::MAX && R::count(k + 1) * w <= t {
        k += 1;
    }
    k
}

/// Whether the sampling point `index` of a grid of `quantum` is the first at or after a window mark `k · 0.4`
/// (the module's note): it has passed a mark its predecessor had not. A function of the index and the quantum alone.
/// The point at `t = 0` is none: the register is set there, not read.
#[inline]
pub fn is_mark<R: EscapeReal>(index: u32, quantum: R) -> bool {
    index > 0 && marks_at_or_before(index, quantum) > marks_at_or_before(index - 1, quantum)
}

/// Whether `x` is finite, by its bits.
#[inline]
fn finite<R: EscapeReal>(x: R) -> bool {
    !x.non_finite_bits()
}

/// Whether the shape point of the state `(m, r)` has settled over the window: `|n̂ − n̂_lag| < tau`, decided as
/// `Σ(Nₖ − J·n̂_lagₖ)² < tau²·J²` (the module's note), `J > 0` the common denominator of `n̂ = N/J`. Differences are
/// formed before they are squared, so the cancellation is the shape point's own, not the squares'. `J = 0` (the bodies
/// coincident) is not settled.
#[inline]
pub fn settled<R: EscapeReal>(m: &[R; 3], r: &[[R; 2]; 3], n_lag: [R; 3]) -> bool {
    let all = finite(m[0])
        & finite(m[1])
        & finite(m[2])
        & finite(r[0][0])
        & finite(r[0][1])
        & finite(r[1][0])
        & finite(r[1][1])
        & finite(r[2][0])
        & finite(r[2][1])
        & finite(n_lag[0])
        & finite(n_lag[1])
        & finite(n_lag[2]);
    if !all {
        return false;
    }
    let (m0, m1, m2) = (wide(m[0]), wide(m[1]), wide(m[2]));
    let (x0, x1, x2) = (vector(r[0]), vector(r[1]), vector(r[2]));
    let rho = difference(x0, x1);
    let d02 = difference(x0, x2);
    let d12 = difference(x1, x2);
    let lam = [
        wide_add(wide_mul(m0, d02[0]), wide_mul(m1, d12[0])),
        wide_add(wide_mul(m0, d02[1]), wide_mul(m1, d12[1])),
    ];
    let m01 = wide_mul(m0, m1);
    let a = wide_mul(m01, wide_norm2(rho));
    let b = wide_mul(m2, wide_norm2(lam));
    let j = wide_add(a, b);
    let p = wide_add(wide_mul(rho[0], lam[0]), wide_mul(rho[1], lam[1]));
    let q = wide_sub(wide_mul(rho[0], lam[1]), wide_mul(rho[1], lam[0]));
    let s2 = wide_scale(wide_sqrt(wide_mul(m01, m2)), 1);
    let n = [wide_sub(a, b), wide_mul(s2, p), wide_mul(s2, q)];
    let e0 = wide_sub(n[0], wide_mul(j, wide(n_lag[0])));
    let e1 = wide_sub(n[1], wide_mul(j, wide(n_lag[1])));
    let e2 = wide_sub(n[2], wide_mul(j, wide(n_lag[2])));
    let sum = wide_add(
        wide_add(wide_mul(e0, e0), wide_mul(e1, e1)),
        wide_mul(e2, e2),
    );
    let t = wide(tau::<R>());
    wide_greater(wide_mul(wide_mul(t, t), wide_mul(j, j)), sum)
}

/// One body's two-body relation to the other two (the module's note): its squared speed and squared distance relative
/// to their centre of mass, and the total mass, as floats for reports and the other rules; and the two decisions that
/// are built without a driver division or root: whether it is unbound, and the cleared-denominator form of `d²` that the
/// farthest body is chosen by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Relative<R> {
    /// `|Δv|²`, a value.
    pub v2: R,
    /// `d²`, a value.
    pub d2: R,
    /// `M_pair + m_b`.
    pub mass: R,
    unbound: bool,
    d_num: Wide<R>,
    d_den: Wide<R>,
}

impl<R: EscapeReal> Relative<R> {
    /// `E_rel = ½|Δv|² − (M_pair + m_b)/d`, the value: for a report, never the decision.
    #[inline]
    pub fn e_rel(&self) -> R {
        let two = R::one() + R::one();
        self.v2 / two - self.mass / Float::sqrt(self.d2)
    }

    /// Whether `E_rel > 0`, decided as `|W|⁴·|D|² > 4·(M_pair + m_b)²·m_b⁴·M_pair⁶` (the module's note): `v²d > 2·mass`
    /// squared, both sides positive, then multiplied through by `(m_b·M_pair)⁴·M_pair²`, positive.
    #[inline]
    pub fn unbound(&self) -> bool {
        self.unbound
    }

    /// Whether this body is strictly farther from the other two's centre of mass than `other`, `d²` against `d²`
    /// compared as `|D|²·M_other² > |D_other|²·M²`.
    #[inline]
    fn farther_than(&self, other: &Relative<R>) -> bool {
        wide_greater(
            wide_mul(self.d_num, other.d_den),
            wide_mul(other.d_num, self.d_den),
        )
    }
}

/// The relation of the body of mass `mb` at `rb` with momentum `pb` to the two others, `(mi, ri, pi)` and
/// `(mj, rj, pj)`.
#[inline]
fn relative_of<R: EscapeReal>(
    (mb, rb, pb): (R, [R; 2], [R; 2]),
    (mi, ri, pi): (R, [R; 2], [R; 2]),
    (mj, rj, pj): (R, [R; 2], [R; 2]),
) -> Relative<R> {
    let pair = mi + mj;
    let dr = [
        rb[0] - (mi * ri[0] + mj * rj[0]) / pair,
        rb[1] - (mi * ri[1] + mj * rj[1]) / pair,
    ];
    let dv = [
        pb[0] / mb - (pi[0] + pj[0]) / pair,
        pb[1] / mb - (pi[1] + pj[1]) / pair,
    ];
    // A state with a value that is not finite is read as all zeros, so nothing is unbound and no body is farther.
    let ok = finite(mb)
        & finite(mi)
        & finite(mj)
        & finite(rb[0])
        & finite(rb[1])
        & finite(ri[0])
        & finite(ri[1])
        & finite(rj[0])
        & finite(rj[1])
        & finite(pb[0])
        & finite(pb[1])
        & finite(pi[0])
        & finite(pi[1])
        & finite(pj[0])
        & finite(pj[1]);
    let z = R::zero();
    let g = |x: R| wide(if ok { x } else { z });
    let (wb, wi, wj) = (g(mb), g(mi), g(mj));
    let (xb, xi, xj) = (
        [g(rb[0]), g(rb[1])],
        [g(ri[0]), g(ri[1])],
        [g(rj[0]), g(rj[1])],
    );
    let (qb, qi, qj) = (
        [g(pb[0]), g(pb[1])],
        [g(pi[0]), g(pi[1])],
        [g(pj[0]), g(pj[1])],
    );
    let m_pair = wide_add(wi, wj);
    let (bi, bj) = (difference(xi, xb), difference(xj, xb));
    let d = [
        wide_add(wide_mul(wi, bi[0]), wide_mul(wj, bj[0])),
        wide_add(wide_mul(wi, bi[1]), wide_mul(wj, bj[1])),
    ];
    let w = [
        wide_sub(
            wide_mul(m_pair, qb[0]),
            wide_mul(wb, wide_add(qi[0], qj[0])),
        ),
        wide_sub(
            wide_mul(m_pair, qb[1]),
            wide_mul(wb, wide_add(qi[1], qj[1])),
        ),
    ];
    let d_num = wide_norm2(d);
    let w2 = wide_norm2(w);
    let m_pair2 = wide_mul(m_pair, m_pair);
    let total = wide_add(m_pair, wb);
    let u = wide_mul(wide_mul(total, wide_mul(wb, wb)), wide_mul(m_pair2, m_pair));
    Relative {
        v2: dv[0] * dv[0] + dv[1] * dv[1],
        d2: dr[0] * dr[0] + dr[1] * dr[1],
        mass: pair + mb,
        unbound: wide_greater(
            wide_mul(wide_mul(w2, w2), d_num),
            wide_scale(wide_mul(u, u), 2),
        ),
        d_num,
        d_den: m_pair2,
    }
}

/// Each body's relation to the other two, by body index, at masses `m`, positions `r` and momenta `p`. Constant
/// indices only (gpu_determinism_note rule 5).
#[inline]
pub fn relative<R: EscapeReal>(m: &[R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> [Relative<R>; 3] {
    let b0 = (m[0], r[0], p[0]);
    let b1 = (m[1], r[1], p[1]);
    let b2 = (m[2], r[2], p[2]);
    [
        relative_of(b0, b1, b2),
        relative_of(b1, b2, b0),
        relative_of(b2, b0, b1),
    ]
}

/// Each body's `E_rel` about the centre of mass of the other two, with the total mass (the module's note).
#[inline]
pub fn e_rel<R: EscapeReal>(m: &[R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> [R; 3] {
    let [a, b, c] = relative(m, r, p);
    [a.e_rel(), b.e_rel(), c.e_rel()]
}

/// The candidate escaper: the farthest body, and whether it is unbound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Escaper {
    /// Whether the farthest body has `E_rel > 0`.
    pub found: bool,
    /// The body with the largest `d`, the lowest index of a tie.
    pub body: u32,
}

/// The escaper among the bodies' relations `rel` (the module's note): the body whose `d²` is largest, a later body
/// replacing an earlier only where strictly farther, found where its own `E_rel > 0`. Constant indices only.
#[inline]
pub fn escaper_of<R: EscapeReal>(rel: &[Relative<R>; 3]) -> Escaper {
    let [a, b, c] = *rel;
    let (mut body, mut far) = (DETAIL_ESCAPE_BODY_0, a);
    if b.farther_than(&far) {
        body = DETAIL_ESCAPE_BODY_1;
        far = b;
    }
    if c.farther_than(&far) {
        body = DETAIL_ESCAPE_BODY_2;
        far = c;
    }
    Escaper {
        found: far.unbound(),
        body,
    }
}

/// The escaper of the state `(m, r, p)`: [`escaper_of`] its bodies' [`relative`] relations.
#[inline]
pub fn escaper<R: EscapeReal>(m: &[R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> Escaper {
    escaper_of(&relative(m, r, p))
}

/// Whether the pair `(mi, ri, pi)`, `(mj, rj, pj)` is unbound and separating: its two-body energy
/// `½μ|Δv|² − mᵢmⱼ/r` is positive, decided as `(μ|Δv|²)²·r² > 4·(mᵢmⱼ)²`, both sides positive, and `Δr·Δv > 0`; `μ` and `Δv` still hold divisions.
#[inline]
pub fn pair_unbound<R: EscapeReal>(
    (mi, ri, pi): (R, [R; 2], [R; 2]),
    (mj, rj, pj): (R, [R; 2], [R; 2]),
) -> bool {
    let dr = [rj[0] - ri[0], rj[1] - ri[1]];
    let dv = [pj[0] / mj - pi[0] / mi, pj[1] / mj - pi[1] / mi];
    let mm = mi * mj;
    let k = mm / (mi + mj) * (dv[0] * dv[0] + dv[1] * dv[1]);
    let r2 = dr[0] * dr[0] + dr[1] * dr[1];
    let four = R::count(4);
    k * k * r2 > four * mm * mm && dr[0] * dv[0] + dr[1] * dv[1] > R::zero()
}

/// The ionisation gate's predicate on the state `(m, r, p)` of a trajectory whose stored initial energy is `e_0` (the
/// module's note): all three pairs unbound and separating ([`pair_unbound`]), and `E_0 > 0`. It reads no `E_rel`, no
/// shape point and no live total energy; the detector asks it only of an escape that has fired.
#[inline]
pub fn ionised<R: EscapeReal>(m: &[R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3], e_0: R) -> bool {
    let b0 = (m[0], r[0], p[0]);
    let b1 = (m[1], r[1], p[1]);
    let b2 = (m[2], r[2], p[2]);
    e_0 > R::zero() && pair_unbound(b1, b2) && pair_unbound(b2, b0) && pair_unbound(b0, b1)
}

/// An escape test's verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Whether escape has fired.
    pub fired: bool,
    /// The escaper's body index; where not fired, 0, which nothing reads.
    pub escaper: u32,
    /// The escape's `detail`: the escaper's body index, or 3, a triple ejection; where not fired, 0, which nothing
    /// reads.
    pub detail: u32,
}

/// The escape test on the state `(m, r, p)` against the lagged shape point `n_lag`, for a trajectory whose stored
/// initial energy is `e_0` (the module's note): fired where the shape has settled and the farthest body is unbound,
/// its escaper that body, its `detail` 3 where the ionisation gate holds and the escaper otherwise.
#[inline]
pub fn test<R: EscapeReal>(
    m: &[R; 3],
    r: &[[R; 2]; 3],
    p: &[[R; 2]; 3],
    n_lag: [R; 3],
    e_0: R,
) -> Verdict {
    let candidate = escaper(m, r, p);
    let fired = settled(m, r, n_lag) && candidate.found;
    let detail = if fired && ionised(m, r, p, e_0) {
        DETAIL_ESCAPE_ALL_THREE_TRIPLE_EJECTION
    } else {
        candidate.body
    };
    Verdict {
        fired,
        escaper: candidate.body,
        detail,
    }
}

/// The run's escape detector (the module's note): the lagged shape point, the stored `E_0` and the verdict, which
/// stays once fired.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detector<R> {
    n_lag: [R; 3],
    e_0: R,
    verdict: Verdict,
}

impl<R: EscapeReal> Detector<R> {
    /// The detector of a run from masses `m` and positions `r` whose initial energy is `e_0`: the register set to
    /// `n̂(0)`, nothing fired. There is no escape at `t = 0`: the rule needs a window of history.
    #[inline]
    pub fn new(m: &[R; 3], r: &[[R; 2]; 3], e_0: R) -> Self {
        Self::resumed(shape(*r, *m), e_0)
    }

    /// The detector of a march taken up again, still running: the register as stored, `n_lag`, and the stored `E_0`.
    #[inline]
    pub fn resumed(n_lag: [R; 3], e_0: R) -> Self {
        Detector {
            n_lag,
            e_0,
            verdict: Verdict {
                fired: false,
                escaper: DETAIL_ESCAPE_BODY_0,
                detail: DETAIL_ESCAPE_BODY_0,
            },
        }
    }

    /// The occupant's sampling point `index` on its grid of `quantum`, physical time `index · quantum`, at the state
    /// `(m, r, p)`: where it is a window mark ([`is_mark`]), the escape test against the register ([`test`]), the label
    /// until the next mark, fired or not (the label is live: `crate::detect::escape_rule`'s note), and then the register
    /// takes the state's shape point. Any other point is not read. A march that stops at the first label stops calling
    /// this once it has fired (`crate::driver::cadence::WrapperCadence`).
    #[inline]
    pub fn sample(&mut self, m: &[R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3], index: u32, quantum: R) {
        if is_mark(index, quantum) {
            self.verdict = test(m, r, p, self.n_lag, self.e_0);
            self.n_lag = shape(*r, *m);
        }
    }

    /// Takes up a label a re-booted march stored, `verdict`, until the next mark re-reads it.
    #[inline]
    pub fn hold(&mut self, verdict: Verdict) {
        self.verdict = verdict;
    }

    /// Whether the label is an escape at this playhead; under the stop option it sets the run's `done` flag.
    #[inline]
    pub fn fired(&self) -> bool {
        self.verdict.fired
    }

    /// The verdict.
    #[inline]
    pub fn verdict(&self) -> Verdict {
        self.verdict
    }

    /// The lagged shape point, the register `SimState` stores (`_nhat_lag_0`, `_1`, `_2`).
    #[inline]
    pub fn lagged(&self) -> [R; 3] {
        self.n_lag
    }

    /// `packed_a` with the escape written through the generated descriptor setters where it fired, `state` `escape`
    /// and its `detail`; every other bit kept, and `packed_a` as it was where it did not.
    #[inline]
    pub fn label(&self, packed_a: u32) -> u32 {
        if self.verdict.fired {
            Label {
                state: STATE_ESCAPE,
                detail: self.verdict.detail,
            }
            .write(packed_a)
        } else {
            packed_a
        }
    }
}
