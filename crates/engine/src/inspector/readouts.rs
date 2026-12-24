//! The Inspector's readouts: what is read off the IC being inspected, in the frame each is shown in, the
//! canonicalisation's conditioning number, and the orbit the timeline scrubs.
//!
//! **Two frames** (ic_inspector_scratchpad § "Measurement readouts"):
//!
//! - **The class readouts** ([`Class`]) are read off the canonical representative `C(x)` (the centre of mass at the
//!   origin and at rest, `ρ̃` on `+x`, `I = 1`, `Σm = 1`): latent `z`, `α, β`, the masses, `E`, `L_z`, the pair
//!   separations, the two side ratios, each body's distance from the centre of mass, the triangle's interior angles, `I`, each `|pᵢ|` and the
//!   Jacobi momenta. Each of the four handles (translate, boost, rotate, scale) moves `x` along its class, and `C` takes
//!   the class to one point, so none of these moves under any handle, scale-all included. Don't read `E`, `L_z`, a
//!   separation or a `|pᵢ|` off the IC as built: scale-all moves each of them there.
//! - **The gauge readouts** ([`Gauge`]) are read off the IC as built, in its own frame: its size `√I`, its total
//!   momentum `P`, the boost `v_com` the centre-of-mass frame removes, and the conditioning number `κ_C`. Each is the
//!   gauge itself, or how well `C` can remove it, so each moves with its own handle by construction.
//!
//! **The conditioning number** `κ_C` ([`conditioning`]) is the gain of canonicalisation in Part 4's physical norm: at
//! the IC as built `x`, `κ_C(x) = σ_max(W_C · J_C(x) · W_x⁻¹)`, `J_C = ∂C/∂x` the 15 × 12 Jacobian of `C`'s output
//! against the three positions and momenta, the masses held, `W_x` and `W_C` Part 4's weights (1 on a mass, `1/R` on a position, `1/P` on a
//! momentum) at `x` and at `C(x)`. `J_C` is exact, not a difference: `kernel::canon::canonicalise` at the forward-mode
//! dual number takes the smooth form of `C`, every step applied. Don't difference `C` at f64 instead: its branches skip
//! the scale step within `τ_I` of `I = 1` and the turn at `ρ_y = 0`, so a difference across a skip is a jump, not a
//! slope. `C` has two steps that can be ill-conditioned: the turn that puts `ρ̃` on `+x` divides by `|ρ̃|`, and the
//! scale that puts `I` at 1 divides by `√I`. So `κ_C` grows without bound as `ρ̃ → 0` and as `R = √I → 0`, and is
//! `+∞` at either, where `C` is not differentiable. It is finite at the other pole, `λ̃ = 0`, where encode's `κ`
//! (inverse_encode_contract Part 4) is `+∞`: `C` is well-conditioned there and only `β` is undefined. It is flagged
//! past [`conditioning_flag`].

use kernel::canon::canonicalise;
use kernel::decode::Ic;
use kernel::dual::Dual;
use kernel::encode::encode;
use kernel::generated::links::Defaults;
use kernel::occupant::State;
use kernel::payload::{
    pa_d_min, pa_d_min_is_unset, sd_detail, sd_dmin_pair, sd_state, tm_t_end_step, STATE_ESCAPE,
};
use ledger::constants::EPS_Z;

use crate::compute::ComputeError;
use crate::contract::display;
use crate::contract::sim_config::{Latent, SimConfig};
use crate::inspector::ic_edit::PlainIc;
use crate::inspector::Marched;
use crate::precision::rk45;
use crate::precision::{built_ic, decode_only, SimState64};

/// The 15 components of a state, masses, positions and momenta, in `kernel::encode::ingest::Phys`'s order.
type Phys = [f64; 15];

/// The pairs, pair `k` at `k` in the ledger's numbering (`display::pair_name`): pair `k` is the pair without body `k`,
/// so `r₂₃`, `r₁₃`, `r₁₂` (0-based `(1, 2)`, `(0, 2)`, `(0, 1)`). Don't list them as `(0, 1)` first: every separation
/// is named by `pair_name(k)` and the `SimState`'s `dmin_pair` is in this numbering.
pub fn pairs() -> [(usize, usize); 3] {
    [(1, 2), (0, 2), (0, 1)]
}

/// The readouts of the IC's class, each read off its canonical representative `C(x)` (the module's note).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Class {
    /// Latent `z`, encode of the representative under the default links.
    pub z: [f64; 8],
    /// Whether any control was clamped, or `C` met `ρ = 0`: encode's `lookup_clamped`.
    pub clamped: bool,
    /// The shape angles `α`, `β` the encode's block inverse reads.
    pub alpha: f64,
    /// See [`Class::alpha`].
    pub beta: f64,
    /// The masses as ratios, `Σm = 1`.
    pub masses: [f64; 3],
    /// The energy `E` (`G = 1`).
    pub energy: f64,
    /// The angular momentum `L_z` about the centre of mass.
    pub l_z: f64,
    /// The pair separations, in [`pairs`]' order.
    pub separations: [f64; 3],
    /// The side ratios `[r₂₃/r₁₃, r₂₃/r₁₂]`, bodies counted from 1: the side-ratio plane's coordinates. Not finite where
    /// the side below the line is 0.
    pub side_ratios: [f64; 2],
    /// Each body's distance from the centre of mass.
    pub com_distance: [f64; 3],
    /// The triangle's interior angle at each body, radians; NaN at a body another coincides with.
    pub angles: [f64; 3],
    /// The moment of inertia `I` about the centre of mass: 1 to round-off.
    pub inertia: f64,
    /// Each body's `|pᵢ|`.
    pub momenta: [f64; 3],
    /// The Jacobi momenta `(p_ρ, p_λ)`, the momentum block's input before its link.
    pub jacobi: [[f64; 2]; 2],
}

/// The readouts of the IC as built, in its own frame (the module's note).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauge {
    /// Its size, `R = √I` about its centre of mass, masses as ratios.
    pub size: f64,
    /// Its total momentum `P = Σ mᵢvᵢ`, the masses in their own unit.
    pub p_total: [f64; 2],
    /// The boost the centre-of-mass frame removes, `v_com`.
    pub v_com: [f64; 2],
    /// The canonicalisation's conditioning number `κ_C` ([`conditioning`]).
    pub kappa: f64,
}

impl Gauge {
    /// Whether `κ_C` is past [`conditioning_flag`] (or not a number).
    pub fn flagged(&self) -> bool {
        self.kappa.is_nan() || self.kappa >= conditioning_flag()
    }
}

/// `κ_C`'s flag: `1/ε`, the chart's clamp ε.
///
/// The plan is unclear here; chose `1/ε` because it is the gain the encode's links reach at their clamps
/// (inverse_encode_contract Part 4).
pub fn conditioning_flag() -> f64 {
    1.0 / EPS_Z.number()
}

/// The IC as built as a state `C` reads: the masses as ratios, the positions as given, the momenta `mᵢvᵢ` in the lab
/// frame, so `C`'s own boost step removes `P`. `None` where a mass is not positive and finite or a value is not finite.
pub fn as_built(ic: &PlainIc) -> Option<Ic<f64>> {
    let frame = ic.com_frame()?;
    Some(Ic {
        m: frame.m,
        r: ic.r,
        p: std::array::from_fn(|k| ic.v[k].map(|v| frame.m[k] * v)),
    })
}

/// The class readouts of `ic` (the module's note); `None` where it has no centre-of-mass frame or encode returned a
/// non-finite control.
pub fn class(ic: &PlainIc) -> Option<Class> {
    let frame = ic.com_frame()?;
    let enc = encode::<Defaults, f64>(&frame);
    let rep = enc.canonical.ic;
    let z = enc.z.z;
    if !z.iter().all(|x| x.is_finite()) {
        return None;
    }
    let plain = PlainIc {
        m: rep.m,
        r: rep.r,
        v: std::array::from_fn(|k| rep.p[k].map(|p| p / rep.m[k])),
    };
    let d = |j: usize, k: usize| plain.distance(j, k);
    let angle = |k: usize| {
        let (j, l) = ((k + 1) % 3, (k + 2) % 3);
        let (a, b) = (sub(rep.r[j], rep.r[k]), sub(rep.r[l], rep.r[k]));
        let cos = (a[0] * b[0] + a[1] * b[1]) / (d(j, k) * d(l, k));
        libm::acos(cos.clamp(-1.0, 1.0))
    };
    let c = plain.centre();
    let m01 = rep.m[0] + rep.m[1];
    Some(Class {
        z,
        clamped: enc.blocks.clamped != 0 || enc.canonical.clamped,
        alpha: enc.blocks.alpha,
        beta: enc.blocks.beta,
        masses: rep.m,
        energy: plain.energy(),
        l_z: plain.l_z(),
        separations: pairs().map(|(j, k)| d(j, k)),
        side_ratios: kernel::chart::side_ratio::ratios_of(&rep),
        com_distance: rep.r.map(|r| libm::hypot(r[0] - c[0], r[1] - c[1])),
        angles: [0, 1, 2].map(angle),
        inertia: plain.inertia(),
        momenta: rep.p.map(|p| libm::hypot(p[0], p[1])),
        jacobi: [
            [0, 1].map(|k| rep.p[1][k] + rep.p[2][k] * rep.m[1] / m01),
            rep.p[2],
        ],
    })
}

/// The gauge readouts of `ic` (the module's note); `None` where it has no centre-of-mass frame.
pub fn gauge(ic: &PlainIc) -> Option<Gauge> {
    let x = as_built(ic)?;
    Some(Gauge {
        size: libm::sqrt(ic.inertia()),
        p_total: [0, 1].map(|c| (0..3).map(|k| ic.m[k] * ic.v[k][c]).sum()),
        v_com: ic.v_com(),
        kappa: conditioning_of(&x),
    })
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// `max(1, maxⱼ ‖vⱼ − c‖)`: Part 4's extent of the block `v` about `c`.
fn extent(v: &[[f64; 2]; 3], c: [f64; 2]) -> f64 {
    v.iter()
        .map(|w| libm::hypot(w[0] - c[0], w[1] - c[1]))
        .fold(1.0, f64::max)
}

/// Part 4's weights at the state `x` (1 on a mass, `1/R` on a position, `1/P` on a momentum), its extents taken in its
/// own centre-of-mass frame.
///
/// Don't take the extents about the origin: `κ_C` would then move under translate-all and boost-all, which `C` removes
/// exactly. The plan is unclear here; chose the centre-of-mass frame's because Part 4 defines them on the section only.
fn weights(x: &Ic<f64>) -> Phys {
    let big: f64 = x.m.iter().sum();
    let com = [0, 1].map(|c| (0..3).map(|k| x.m[k] * x.r[k][c]).sum::<f64>() / big);
    let p_com = [0, 1].map(|c| (0..3).map(|k| x.p[k][c]).sum::<f64>() / big);
    let centred: [[f64; 2]; 3] = std::array::from_fn(|k| sub(x.p[k], p_com.map(|p| x.m[k] * p)));
    let (r, p) = (1.0 / extent(&x.r, com), 1.0 / extent(&centred, [0.0; 2]));
    [1.0, 1.0, 1.0, r, r, r, r, r, r, p, p, p, p, p, p]
}

fn components<R: Copy>(x: &Ic<R>) -> [R; 15] {
    [
        x.m[0], x.m[1], x.m[2], x.r[0][0], x.r[0][1], x.r[1][0], x.r[1][1], x.r[2][0], x.r[2][1],
        x.p[0][0], x.p[0][1], x.p[1][0], x.p[1][1], x.p[2][0], x.p[2][1],
    ]
}

fn state<R: Copy>(c: &[R; 15]) -> Ic<R> {
    Ic {
        m: [c[0], c[1], c[2]],
        r: [[c[3], c[4]], [c[5], c[6]], [c[7], c[8]]],
        p: [[c[9], c[10]], [c[11], c[12]], [c[13], c[14]]],
    }
}

/// `κ_C` of the IC as built `ic` ([`as_built`]); `+∞` where it has none.
pub fn conditioning(ic: &PlainIc) -> f64 {
    as_built(ic).map_or(f64::INFINITY, |x| conditioning_of(&x))
}

/// `κ_C(x)` (the module's note), `x.m` positive with `Σm = 1`: `+∞` at `ρ = 0` or `I = 0`, where `C` is not
/// differentiable, and for a state with a value that is not finite.
pub fn conditioning_of(x: &Ic<f64>) -> f64 {
    conditioning_over(x, 3..15)
}

/// [`conditioning_of`] with the mass columns added: not gauge-invariant, for the controls.
#[cfg(feature = "controls")]
#[doc(hidden)]
pub fn conditioning_with_masses(x: &Ic<f64>) -> f64 {
    conditioning_over(x, 0..15)
}

/// `κ_C` with the input columns `columns` of the 15.
fn conditioning_over(x: &Ic<f64>, columns: core::ops::Range<usize>) -> f64 {
    let comps = components(x);
    let rho = sub(x.r[1], x.r[0]);
    let w_in = weights(x);
    let big: f64 = x.m.iter().sum();
    let com = [0, 1].map(|c| (0..3).map(|k| x.m[k] * x.r[k][c]).sum::<f64>() / big);
    let inertia: f64 = (0..3)
        .map(|k| {
            let d = sub(x.r[k], com);
            x.m[k] * (d[0] * d[0] + d[1] * d[1])
        })
        .sum();
    if !comps.iter().all(|c| c.is_finite()) || rho == [0.0; 2] || inertia.is_nan() || inertia <= 0.0
    {
        return f64::INFINITY;
    }
    let out = canonicalise(x).ic;
    let w_out = weights(&out);
    // The masses are held: the 12 columns are the positions' and the momenta's. Don't add the mass columns: `C` reads
    // the masses with `M` taken as 1, so their columns carry each body's absolute position and the lab frame's total
    // momentum and would move `κ_C` under translate-all and boost-all. The steps that can be ill-conditioned, the turn
    // and the scale, are in the positions. The plan is unclear here: Part 4's `κ` has mass columns; chose to hold
    // them because `κ_C` is then gauge-invariant.
    let cols: Vec<Phys> = columns
        .map(|k| {
            let seeded: [Dual; 15] = std::array::from_fn(|j| {
                if j == k {
                    Dual::variable(comps[j])
                } else {
                    Dual::constant(comps[j])
                }
            });
            let slope = components(&canonicalise(&state(&seeded)).ic);
            std::array::from_fn(|j| w_out[j] * slope[j].d / w_in[k])
        })
        .collect();
    let kappa = sigma_max(cols);
    if kappa.is_nan() {
        f64::INFINITY
    } else {
        kappa
    }
}

/// The largest singular value of the matrix whose columns are `cols`, by one-sided Jacobi (Hestenes), as
/// `kernel::encode::ingest::singular_values` takes it for its 15 × 8 matrix: no Gram matrix is formed.
fn sigma_max(mut cols: Vec<Phys>) -> f64 {
    let dot = |a: &Phys, b: &Phys| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let n = cols.len();
    for _ in 0..64 {
        let mut rotated = false;
        for p in 0..n {
            for q in (p + 1)..n {
                let (a, b, g) = (
                    dot(&cols[p], &cols[p]),
                    dot(&cols[q], &cols[q]),
                    dot(&cols[p], &cols[q]),
                );
                if g.abs() <= f64::EPSILON * libm::sqrt(a * b) {
                    continue;
                }
                rotated = true;
                let zeta = (b - a) / (g + g);
                let t = zeta.signum() / (zeta.abs() + libm::hypot(1.0, zeta));
                let c = 1.0 / libm::hypot(1.0, t);
                let s = c * t;
                let (left, right) = cols.split_at_mut(q);
                for (u, v) in left[p].iter_mut().zip(right[0].iter_mut()) {
                    (*u, *v) = (c * *u - s * *v, s * *u + c * *v);
                }
            }
        }
        if !rotated {
            break;
        }
    }
    cols.iter()
        .map(|c| libm::sqrt(dot(c, c)))
        .fold(0.0, crate::inspector::nan_max)
}

/// Part 4's `‖x′ − x‖_phys`, `x` the reference: the largest of each mass's difference, each position's over `x`'s
/// position extent and each momentum's over its momentum extent.
pub fn phys_distance(x: &Ic<f64>, x2: &Ic<f64>) -> f64 {
    let (r, p) = (extent(&x.r, [0.0; 2]), extent(&x.p, [0.0; 2]));
    (0..3)
        .map(|k| {
            let dr = sub(x2.r[k], x.r[k]);
            let dp = sub(x2.p[k], x.p[k]);
            (x2.m[k] - x.m[k])
                .abs()
                .max(libm::hypot(dr[0], dr[1]) / r)
                .max(libm::hypot(dp[0], dp[1]) / p)
        })
        .fold(0.0, crate::inspector::nan_max)
}

/// The gauge error of `ic`: the largest `‖C(h·x) − C(x)‖_phys` over the four handles `h`, each a whole step of its
/// size: translate by the IC's size along `+x`, boost by its speed along `+x`, turn by a radian, scale by 2. 0 to
/// round-off where the gauge-fixing holds; `None` where `ic` has no centre-of-mass frame.
pub fn gauge_error(ic: &PlainIc) -> Option<f64> {
    let rep = canonicalise(&as_built(ic)?).ic;
    let size = libm::sqrt(ic.inertia());
    let centre = ic.centre();
    let moved: [PlainIc; 4] = [
        |h: &mut PlainIc, size: f64, _: [f64; 2]| h.translate([size, 0.0]),
        |h: &mut PlainIc, _: f64, _: [f64; 2]| h.boost([h.speed_unit(), 0.0]),
        |h: &mut PlainIc, _: f64, c: [f64; 2]| h.rotate(1.0, c),
        |h: &mut PlainIc, _: f64, c: [f64; 2]| h.scale(2.0, c),
    ]
    .map(|step| {
        let mut h = *ic;
        step(&mut h, size, centre);
        h
    });
    moved
        .iter()
        .map(|h| as_built(h).map(|x| phys_distance(&rep, &canonicalise(&x).ic)))
        .try_fold(0.0, |most, e| e.map(|e| crate::inspector::nan_max(most, e)))
}

/// The orbit the Inspector's timeline scrubs: an IC marched by `computeIC` or `computeICState` at f64 on the CPU, its
/// path read off as plain numbers, with its `SimState`'s scalars. CPU-f64 visualisation; no comparison is claimed.
#[derive(Clone, Debug, PartialEq)]
pub struct Orbit {
    /// The IC marched.
    pub ic: Ic<f64>,
    /// The `SimState` the march ended in.
    pub sim_state: SimState64,
    /// The physical time of each state of the path: 0, then each recorded step's, not equally spaced under a
    /// regulariser.
    pub times: Vec<f64>,
    /// The bodies' positions at each of `times`, body `k`'s at index `k`, in the centre-of-mass frame the march runs in.
    pub bodies: [Vec<[f64; 2]>; 3],
    /// The shape-sphere point `(θ, φ)` at each of `times` (`hover::sample::shape_of`).
    pub shape: Vec<[f64; 2]>,
    /// `|E(t) − E₀| / |E₀|` at each of `times`.
    pub energy_error: Vec<f64>,
    /// `|L_z(t) − L_z(0)|` at each of `times`.
    pub l_drift: Vec<f64>,
    /// The pair separations at each of `times`, in [`pairs`]' order.
    pub separations: Vec<[f64; 3]>,
    /// `E₀`.
    pub e0: f64,
    /// `L_z(0)`.
    pub l0: f64,
    /// The tick `τ`: `t_end_step · dt_macro` is the time the march ended at.
    pub dt_macro: f64,
}

/// The orbit read at the timeline's cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    /// The index of the path's state at or before the cursor.
    pub index: usize,
    /// That state's time.
    pub t: f64,
    /// `|ΔE/E|` there.
    pub energy_error: f64,
    /// `|ΔL_z|` there.
    pub l_drift: f64,
    /// The smallest pair separation of the path up to there.
    pub closest: f64,
    /// Whether the march has ended by there: its state is then decided.
    pub ended: bool,
}

fn l_z(s: &State<f64>) -> f64 {
    (0..3)
        .map(|k| s.r[k][0] * s.p[k][1] - s.r[k][1] * s.p[k][0])
        .sum()
}

impl Orbit {
    /// The orbit of the march `m`.
    pub fn of(m: &Marched) -> Self {
        let e0 = rk45::energy(&crate::precision::state_of(&m.ic));
        let l0 = l_z(&crate::precision::state_of(&m.ic));
        let pair = |s: &State<f64>, (j, k): (usize, usize)| {
            let d = sub(s.r[j], s.r[k]);
            libm::hypot(d[0], d[1])
        };
        Self {
            ic: m.ic,
            sim_state: m.sim_state,
            times: m.times.clone(),
            bodies: std::array::from_fn(|k| m.path.iter().map(|s| s.r[k]).collect()),
            shape: m
                .path
                .iter()
                .map(|s| {
                    crate::hover::sample::shape_of(&Ic {
                        m: s.m,
                        r: s.r,
                        p: s.p,
                    })
                })
                .collect(),
            energy_error: m
                .path
                .iter()
                .map(|s| ((rk45::energy(s) - e0) / e0).abs())
                .collect(),
            l_drift: m.path.iter().map(|s| (l_z(s) - l0).abs()).collect(),
            separations: m.path.iter().map(|s| pairs().map(|p| pair(s, p))).collect(),
            e0,
            l0,
            dt_macro: m.dt_macro,
        }
    }

    /// `t_end_step`, the tick the march ended at.
    pub fn t_end_step(&self) -> u32 {
        tm_t_end_step(self.sim_state.times)
    }

    /// `t_end_step · dt_macro`: the time the march ended at.
    pub fn t_end(&self) -> f64 {
        f64::from(self.t_end_step()) * self.dt_macro
    }

    /// The timeline's span: from 0 to the later of the march's end and its last recorded state.
    pub fn span(&self) -> f64 {
        self.t_end().max(self.times.last().copied().unwrap_or(0.0))
    }

    /// The `SimState`'s `state` code.
    pub fn state(&self) -> u32 {
        sd_state(self.sim_state.packed_a)
    }

    /// The `SimState`'s `state` and `detail` as a display name, 1-based ("escape body 1", "collision 1–2").
    pub fn state_name(&self) -> Option<&'static str> {
        display::name_of(self.state(), sd_detail(self.sim_state.packed_a))
    }

    /// The escaper, 1-based ("body 2"), where one body escaped.
    pub fn escaper(&self) -> Option<&'static str> {
        let detail = sd_detail(self.sim_state.packed_a);
        (self.state() == STATE_ESCAPE)
            .then(|| display::body_name(detail))
            .flatten()
    }

    /// The `SimState`'s `d_min` (f16) and its pair, 1-based ("1–2"); none where no separation was observed.
    pub fn d_min(&self) -> Option<(f64, Option<&'static str>)> {
        let a = self.sim_state.packed_a;
        (!pa_d_min_is_unset(a))
            .then(|| (f64::from(pa_d_min(a)), display::pair_name(sd_dmin_pair(a))))
    }

    /// The index of the path's last state at or before `t` (0 before the first).
    pub fn index_at(&self, t: f64) -> usize {
        self.times.partition_point(|&s| s <= t).saturating_sub(1)
    }

    /// The orbit at the cursor `t`.
    pub fn at(&self, t: f64) -> Cursor {
        let index = self.index_at(t);
        Cursor {
            index,
            t: self.times.get(index).copied().unwrap_or(0.0),
            energy_error: self.energy_error.get(index).copied().unwrap_or(f64::NAN),
            l_drift: self.l_drift.get(index).copied().unwrap_or(f64::NAN),
            // Not `f64::min`: it drops a NaN, which would read as a good separation.
            closest: self
                .separations
                .iter()
                .take(index + 1)
                .flatten()
                .copied()
                .fold(f64::INFINITY, |a, d| {
                    if a.is_nan() || d.is_nan() {
                        f64::NAN
                    } else {
                        a.min(d)
                    }
                }),
            ended: t >= self.t_end(),
        }
    }
}

/// `computeIC` for the Inspector: the IC at the latent point `z`, decoded at f64 on the latent chart whose centre is
/// `z` (`q₁ = q₂ = 0`, so every `uv` is `z`, and the centre is read), then marched by `sim_key`'s pair at f64 under its
/// horizon, with its path. Its `SimState` is `precision::compute_ic`'s at that chart and `uv`, bit for bit.
pub fn compute_ic(sim_key: &SimConfig, z: &Latent) -> Result<Orbit, ComputeError> {
    let chart = kernel::chart::Latent::<f64> {
        z0: *z,
        q1: [0.0; 8],
        q2: [0.0; 8],
    };
    let out = decode_only::<_, Defaults>(&chart, [0.5, 0.5], sim_key)?;
    let bound = crate::field::occupant::bind(sim_key.integrator)
        .map_err(|e| ComputeError(format!("{e:?}")))?;
    Ok(Orbit::of(&(bound.marched)(
        &out.ic,
        out.degenerate,
        sim_key,
    )?))
}

/// `computeICState` for the Inspector: the state the IC constructor built, `as_built` (`Σm = 1`, any frame and scale),
/// taken to `C(as_built)` and marched by `sim_key`'s pair at f64 with its path. Its `SimState` is
/// `precision::compute_built`'s, bit for bit.
pub fn compute_ic_state(sim_key: &SimConfig, as_built: &Ic<f64>) -> Result<Orbit, ComputeError> {
    let bound = crate::field::occupant::bind(sim_key.integrator)
        .map_err(|e| ComputeError(format!("{e:?}")))?;
    Ok(Orbit::of(&(bound.marched)(
        &built_ic(as_built),
        None,
        sim_key,
    )?))
}
