//! The IC Inspector's two gates on the Rust decode and encode (TASK-M2-27; REQ-VAL-021, REQ-VAL-022, REQ-VAL-121): the
//! reference tool's verified bounds (ic_inspector_scratchpad § "Status — as built"), re-established on
//! `kernel::decode` and `kernel::encode` at f64, the Inspector's CPU path.
//!
//! - **`inspector-handles`** (REQ-VAL-021; scratchpad § "Whole-system handles — the invariance audit"): each of the
//!   four whole-system handles, translate-all, boost-all, rotate-all and scale-all, leaves `z` fixed. Each handle is
//!   one reduction step of § "The quotient set": the CoM (Jacobi), the CoM frame (`P = 0`), the `ρ̃ → +x` pin and
//!   `R̃ = 1`. Per IC `x`, `max ‖E(h·x) − E(x)‖` over the four handles `h`.
//! - **`inspector-roundtrip`** (REQ-VAL-022): decode → canonicalise → `z`, `‖z − E(D(z))‖`; and the canonical CoM,
//!   `‖Σ mᵢrᵢ‖` of `C`'s output, within [`COM_BOUND`].
//!
//! **The norm, and the ball applied meanwhile** (RQ-476). `‖·‖` on `z` is the Euclidean norm on ℝ⁸, as the corpus
//! writes the errors with double bars. Whether "`|z| < 4`" is the ball `‖z‖ < 4` or the cube `[−4, 4]⁸` is RQ-476's;
//! meanwhile the gates draw the ball, by rejection from the cube. Every control is inside `|zₖ| < 4` either way, so
//! `s(1 − s) ≥ 0.018`, far from the `10⁻⁶` clamps. Under the cube the Rust round trip is about twice the reference's
//! bound, driven by the mass block's `artanh` at `|z_μ| → 4` (RQ-476 and REQ-VAL-121's proposal give both).
//!
//! **The random ICs, applied meanwhile** (RQ-477; `inspector-handles`): `x = g₀·D(z)`, `z` in the ball, `g₀` a
//! random gauge element (`crate::gauge`) with `s₀` on `2^[−octaves, octaves)`, `θ` on `[−π, π)`, either parity, the
//! offset on `s₀·[−span, span)²` and the boost on `s₀^{−1/2}·[−span, span)²`, so the IC is a general physical state. Each
//! handle's size is drawn alike, in proportion to the state it moves: the offset `s₀·[−span, span)²`, the boost
//! `s₀^{−1/2}·[−span, span)²`, the turn `[−π, π)`, the factor `2^[−octaves, octaves)`.
//!
//! **The negative inputs** (PIT-3). `inspector-handles`'s `leak` drops one of `C`'s steps, each a gauge fixing that
//! leaks ([`Leak`]), so its own handle moves `z` by order 1 and the others only by rounding (on the typical IC; the
//! leaky state is off the section, so its tail can pass the bound): the first handle that nudges `z` localises the
//! leak (§ "Whole-system handles"). `inspector-roundtrip`'s `encode: "mismatched"` encodes under every link of the
//! defaults swapped (`crate::eps_phys::Mismatched`), and its `shift` moves `C`'s output by a known offset before the CoM
//! is read, so the CoM check must fail it.
//!
//! **The shape checks** (TASK-M2-50; R-551, RQ-475; R-549, RQ-355; RQ-624; R-1018, RQ-821 (a) + (a2), read on `β`
//! under R-1020's offset link). Over RQ-475's families, equal-mass equilateral triangles and collinear states, each
//! through a random gauge element, and each collinear state once more through a gauge element that keeps it on the
//! `x`-axis, the axis sub-family ([`shape_families`]), on the decoder without its mirror step:
//! - **the equilateral line:** `|w − w_in|` on `C(x)`, `w_in` the input's own orientation (+1 for an `L⁺` input, −1 for
//!   an `L⁻` input), within [`POLE_BOUND`]: the sign is kept, so a decoder that still mirrors fails it;
//! - **the collinear line:** `|w|` on `C(x)` within [`EQUATOR_BOUND`]; the decoded angle at 0 or `π̂`, bit for bit
//!   where the input's `C(x)` has `λ̃_y` exactly `±0` (its `z_β` the encode's value there, [`beta_images`]), and every
//!   other member within [`COLLINEAR_TOL`] on `|λ̃_y|`. No member in a random gauge has `λ̃_y` exactly `±0` (0 of 2000
//!   at seeds 1, 2 and 3), so the members judged bit for bit are the axis sub-family's, every one of them when the
//!   states are on the line, and the check fails if one of them is not;
//! - **`β` flags nothing:** no collinear or equilateral state's `lookup_clamped` bit set by `β`;
//! - **reported, unjudged:** `D(E(x))`'s `|w|`.
//!
//! The controls (R-176), each of which must fail: `L⁻` read against `+1` ([`PoleControl::PlusOne`]); a decoder that
//! still mirrors, an `L⁻` input at `w = +1` ([`PoleControl::Mirrors`]); a collinear value off by one ulp on a member
//! judged bit for bit ([`RoundtripInput::beta_nudge`]) or past the tolerance on the others
//! ([`ShapeBounds::CollinearBelowMeasurement`]); a clamp on `β` ([`RoundtripInput::beta_clamp`]); and, kept, the
//! collinear states moved off the line ([`RoundtripInput::off_line`]) and the pole's and equator's bounds one step below
//! their own measurement ([`ShapeBounds::BelowMeasurement`]). *Was (before TASK-M2-57):* "every collinear state's
//! `z_β` at its clamp image with its `lookup_clamped` bit set, and no equilateral state's set, bit for bit;
//! `max |w − 1|` at the pole …; On `D(E(x))` a collinear state's `|w|` is the `β` clamp's image,
//! `sin2α·sin(π·ε_z)`, by design: it is reported, not judged".
//!
//! **The collinear tolerance, its criterion written before the run** (R-1018's (a1) under REQ-VAL-121; R-71, R-649;
//! TASK-M2-57). *The measure:* `|λ̃_y|` on `C(x)`, the encode's own `λ̃` at `I = 1`, over the collinear members whose
//! `C(x)` has `λ̃_y` not `±0`; (a1) offers it or the distance on the circle `d` of `z_β`. It is taken because, at
//! `I = 1`, `|λ̃_y|` is the state's distance from the line in the configuration's own units, while `β`, and so `z_β`,
//! is `atan2(λ̃_y, λ̃_x)`, which divides that distance by `|λ̃| = sin α` and grows without bound near the `α = 0` pole,
//! where `β` is undefined and the state is still on the line. *The run:* `random.json`'s collinear family, seed 1,
//! 2000 states, on this decoder. *The proposal:* 4 × the measured maximum, rounded up to the next `k·10ⁿ`,
//! `k ∈ {1, 2, 5}`, as [`EQUATOR_BOUND`] sits above its measurement. *The expectation, before the run:* the residue
//! is rounding: the family's scales `2^[−4, 4)` and offsets on `[−2, 2)` put an input coordinate's rounding at up to
//! about `2⁶ε` of a length at `I = 1`; a maximum above `10⁻¹²` is reported to the physics reviewer as unexplained, and
//! no tolerance is proposed from it. Proposed, provisional, until the owner confirms it at the M2 gate with
//! REQ-VAL-121's other values.
//!
//! *The measurement, on the named run* (seed 1, the 2000 collinear states in a random gauge, none with `λ̃_y` exactly
//! `±0`): `|λ̃_y|` has median `8.78×10⁻¹⁷`, 90th percentile `1.58×10⁻¹⁵`, 99th `1.72×10⁻¹⁴`, 99.9th `2.20×10⁻¹³` and
//! maximum `8.68×10⁻¹³`, below `10⁻¹²`. *The rule applied:* `4 × 8.68×10⁻¹³ = 3.47×10⁻¹²`, rounded up to
//! `5×10⁻¹²`, [`COLLINEAR_TOL`]. *Reported for the physics review, not explained:* other draws of the same family
//! reach above the `10⁻¹²` expectation, all under `5×10⁻¹²`: seed 2's maximum is `2.73×10⁻¹²` (2 of 2000 states above
//! `10⁻¹²`), seed 3's `2.3×10⁻¹³`, and `tests/inspector_gates.rs`'s own 6000 draws reach `3.85×10⁻¹²`.
//!
//! **The Randomise arm** (REQ-VAL-193; R-551, RQ-477 (c); [`RandomiseArm`]). The Inspector's Randomise distribution
//! (render GUI spec §G8's Randomise: masses on `[0.4, 1.8]` normalised, positions on `±0.9`, velocities on `±0.6`,
//! [`randomise_ic`]) runs beside REQ-VAL-021's arm, each handle at a random size and at the tool's button sizes
//! (Rotate 15°, Scale ×1.25), its max `‖Δz‖` reported over the draws as stated and over its in-ball subset
//! `‖E(x)‖ < radius` beside them, per seed. Its verdict is separate: it is reported while its bound in `gate.json`
//! (`randomise_bound`, [`crate::gate::ArmBound`]) is null, until REQ-VAL-121 records it; once recorded, the arm fails
//! when its worst over every move and seed, over the in-ball subset, is above it, and that verdict joins the gate's
//! ([`arm_verdict`]). It is never read by REQ-VAL-021's verdict, except in its control ([`RandomiseArm::fed`]): fed
//! in, the arm's draws join the verdict's population, which is then not the gated distribution's, `g₀·D(z)`'s alone,
//! and the gate fails on that, whatever the arm's values (R-551; RQ-822 point 2, on a physics consult: the arm's
//! maximum, 7.16×10⁻¹⁵ over seeds 1 and 2, is within 1.6×10⁻¹⁴ since `z_β` is periodic, R-898). *Was:* the fed arm
//! failed when its maximum was above REQ-VAL-021's bound.

use serde::Deserialize;

use kernel::canon::{canonicalise, inertia};
use kernel::decode::descriptor::pi_image;
use kernel::decode::{self, mass, Ic, Latent};
use kernel::encode::blocks::invert;
use kernel::encode::encode;
use kernel::generated::links::{Defaults, Link, Selection};
use kernel::shape::shape;

use crate::decode_f32_eps::SplitMix;
use crate::eps_phys::{EncodeKind, Mismatched};
use crate::gate::report::{GateReport, RegionCount, Regions, Verdict};
use crate::gate::{ArmBound, Gate, GateConfig, Population};
use crate::gauge::{uniform, Gauge};
use crate::oklab::quantile;

/// The handles gate's name, its directory under `fixtures/gates/`.
pub const HANDLES: &str = "inspector-handles";

/// The round-trip gate's name.
pub const ROUNDTRIP: &str = "inspector-roundtrip";

/// The canonical CoM's bound, REQ-VAL-022's own value: `‖Σ mᵢrᵢ‖ ≤ 1.7×10⁻¹⁶` on `C`'s output.
pub const COM_BOUND: f64 = 1.7e-16;

/// The pole's bound, `max |w − 1|` on `C(x)` over the equal-mass equilateral family: proposed under REQ-VAL-121 (R-71)
/// by TASK-M2-50 from the Rust measurement, provisional until the human confirms it at the M2 gate. It is `2⁻⁵¹`, two
/// ulps of 1, exactly twice the worst measured `2⁻⁵²`: just above 1, `|w − 1|` takes only multiples of `2⁻⁵²`.
pub const POLE_BOUND: f64 = 2.0 * f64::EPSILON;

/// The equator's bound, `max |w|` on `C(x)` over the collinear family: proposed under REQ-VAL-121 (R-71) by TASK-M2-50
/// from the Rust measurement, provisional until the human confirms it at the M2 gate.
pub const EQUATOR_BOUND: f64 = 2.5e-13;

/// The collinear tolerance, the bound on `|λ̃_y|` on `C(x)` over the collinear members not judged bit for bit
/// (R-1018, the module's note, its criterion written before the run): `5×10⁻¹²`, 4 × the maximum measured on the named
/// run, `8.68×10⁻¹³` (seed 1, 2000 states; median `8.78×10⁻¹⁷`, 99th percentile `1.72×10⁻¹⁴`), rounded up to the next
/// `k·10ⁿ`, `k ∈ {1, 2, 5}`. Proposed under REQ-VAL-121 (R-71), provisional until the owner confirms it at the M2
/// gate. Other seeds reach above the criterion's `10⁻¹²` expectation and stay under this bound (seed 2:
/// `2.73×10⁻¹²`), which the module's note reports for the physics review.
pub const COLLINEAR_TOL: f64 = 5e-12;

const PI: f64 = std::f64::consts::PI;

/// `‖a − b‖`, the Euclidean norm on the latent space, `z_β`'s difference taken on the circle, the nearest of
/// `z_β + 2πk` (R-898: `z_β` a periodic angle, `periodic_beta`'s, so `z` and `z + 2π·e_β` are one point). *Was:* the
/// Euclidean norm on ℝ⁸, when `z_β` was a σ-type link's control on the line.
pub fn z_gap(a: [f64; 8], b: [f64; 8]) -> f64 {
    let tau = std::f64::consts::TAU;
    a.iter()
        .zip(b)
        .enumerate()
        .map(|(k, (x, y))| {
            let d = x - y;
            let d = if k == 1 {
                d - tau * (d / tau).round()
            } else {
                d
            };
            d * d
        })
        .sum::<f64>()
        .sqrt()
}

/// A `z` uniform in the ball `‖z‖ < radius`, by rejection from the cube `[−radius, radius)⁸`. `radius` is finite and
/// positive (each gate refuses another, [`radius_refusal`]); about 1.6 % of the cube's draws are kept.
pub fn ball(rng: &mut SplitMix, radius: f64) -> [f64; 8] {
    loop {
        let z: [f64; 8] = std::array::from_fn(|_| uniform(rng, -radius, radius));
        if z.iter().map(|x| x * x).sum::<f64>() < radius * radius {
            return z;
        }
    }
}

/// The refusal of a ball radius that is not finite and positive, on which [`ball`] would never return; `None` for one
/// that is.
pub fn radius_refusal(radius: f64) -> Option<String> {
    if radius.is_finite() && radius > 0.0 {
        None
    } else {
        Some(format!(
            "refused: the radius {radius} is not finite and positive"
        ))
    }
}

/// `D(z)`, the free decode under the defaults links.
pub fn decode_z(z: [f64; 8]) -> Ic<f64> {
    decode::decode::<Defaults, f64>(&Latent::new(z)).ic
}

/// The four whole-system handles, in the order of § "Whole-system handles".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Translate-all: every position moved by one offset.
    Translate,
    /// Boost-all: every velocity moved by one `u`, `pᵢ += mᵢu`.
    Boost,
    /// Rotate-all: positions and momenta turned together.
    Rotate,
    /// Scale-all: the similarity, `r → s·r`, `p → s^{−1/2}·p`.
    Scale,
}

impl Handle {
    /// The four, in order.
    pub const ALL: [Handle; 4] = [
        Handle::Translate,
        Handle::Boost,
        Handle::Rotate,
        Handle::Scale,
    ];

    /// The handle's name.
    pub fn word(self) -> &'static str {
        match self {
            Handle::Translate => "translate-all",
            Handle::Boost => "boost-all",
            Handle::Rotate => "rotate-all",
            Handle::Scale => "scale-all",
        }
    }

    /// This handle as a gauge element, its size drawn from `rng` in proportion to a state of scale `s0` (the module's
    /// note): every other component the identity's.
    pub fn draw(self, rng: &mut SplitMix, s0: f64, span: f64, octaves: f64) -> Gauge {
        let id = Gauge::identity();
        let mut pair = |k: f64| [uniform(rng, -span, span) * k, uniform(rng, -span, span) * k];
        match self {
            Handle::Translate => Gauge { a: pair(s0), ..id },
            Handle::Boost => Gauge {
                u: pair(1.0 / s0.sqrt()),
                ..id
            },
            Handle::Rotate => Gauge {
                theta: uniform(rng, -PI, PI),
                ..id
            },
            Handle::Scale => Gauge {
                s: uniform(rng, -octaves, octaves).exp2(),
                ..id
            },
        }
    }
}

/// One of `C`'s steps dropped from the encode: a gauge fixing that leaks, for the handles gate's negative inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leak {
    /// None: `E` itself.
    None,
    /// Step 0's `I` taken about the origin, not in the CoM frame (R-23's order broken): translate-all moves `z`.
    Com,
    /// Step 1b dropped, the total momentum left in: boost-all moves `z`.
    Boost,
    /// Step 2 dropped, `ρ̃` not pinned to `+x`: rotate-all moves `z`.
    Rotate,
    /// Step 0's momentum factor `I^{1/4}` dropped: scale-all moves `z`.
    Scale,
}

/// `R(φ)·v`.
fn turn(v: [f64; 2], phi: f64) -> [f64; 2] {
    let (s, c) = phi.sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1]]
}

/// `E(x)` under the defaults with `leak`'s step dropped: `C`'s output with that step undone, then the block inverses.
pub fn encode_leaky(x: &Ic<f64>, leak: Leak) -> [f64; 8] {
    let c = canonicalise(x);
    let mut ic = c.ic;
    let i_in = c.i_in;
    match leak {
        Leak::None => return encode::<Defaults, f64>(x).z.z,
        Leak::Com => {
            // Step 0 at `I₀ = Σ mᵢ‖rᵢ‖²` about the origin: the momenta by `(I₀/I_in)^{1/4}` more. The positions'
            // factor `√(I_in/I₀)` is left out, as `z` reads them only through `α` and `β`, which are scale-free.
            let k = (inertia(x.m, x.r) / i_in).sqrt().sqrt();
            ic.p = ic.p.map(|v| v.map(|w| w * k));
        }
        Leak::Boost => {
            let total = [0, 1].map(|k| x.p.iter().map(|p| p[k]).sum::<f64>());
            let t = turn(total, -c.phi).map(|w| w * i_in.sqrt().sqrt());
            for (p, m) in ic.p.iter_mut().zip(x.m) {
                *p = [p[0] + m * t[0], p[1] + m * t[1]];
            }
        }
        Leak::Rotate => {
            ic.r = ic.r.map(|v| turn(v, c.phi));
            ic.p = ic.p.map(|v| turn(v, c.phi));
        }
        Leak::Scale => {
            ic.p = ic.p.map(|v| v.map(|w| w / i_in.sqrt().sqrt()));
        }
    }
    invert::<Defaults, f64>(&ic).z
}

/// A handles input, `fixtures/gates/inspector-handles/<input>.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandlesInput {
    /// What the input is.
    pub description: String,
    /// The seed every draw comes from.
    pub seed: u64,
    /// The random ICs.
    pub ics: u32,
    /// The ball's radius in `z`.
    pub radius: f64,
    /// The offsets' and boosts' half-width, in units of the state's own size.
    pub span: f64,
    /// The scales' half-width, in octaves.
    pub octaves: f64,
    /// The step of `C` dropped, `none` for `E` itself.
    pub leak: Leak,
    /// The Randomise arm, if the input runs it (REQ-VAL-193).
    #[serde(default)]
    pub randomise: Option<RandomiseArm>,
}

/// The Randomise arm of the handles gate (REQ-VAL-193).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RandomiseArm {
    /// The seeds, each drawn and reported on its own.
    pub seeds: Vec<u64>,
    /// The draws per seed.
    pub ics: u32,
    /// The control (R-176): the arm's maximum fed into REQ-VAL-021's verdict, which must then fail, caught by the
    /// verdict's population (the module's note).
    #[serde(default)]
    pub fed: bool,
}

/// The Inspector's Rotate button, 15°.
pub const BUTTON_TURN: f64 = PI / 12.0;

/// The Inspector's Scale button, ×1.25.
pub const BUTTON_SCALE: f64 = 1.25;

/// The Randomise arm's moves, in [`randomise_moves`]' order: each handle at a random size, and the two buttons that
/// have a size. Translate-all (body-dragging) and boost-all ("Boost →", to which the corpus gives no size) are drawn
/// only.
pub const MOVES: [&str; 6] = [
    "translate-all, random",
    "boost-all, random",
    "rotate-all, random",
    "rotate-all at 15°",
    "scale-all, random",
    "scale-all at ×1.25",
];

/// The Inspector's Randomise: masses on `[0.4, 1.8]`, normalised so that `Σmᵢ = 1` (the last `1 − m₀ − m₁`),
/// positions on `±0.9`, velocities on `±0.6`, `pᵢ = mᵢvᵢ`; the CoM and the total momentum as drawn.
pub fn randomise_ic(rng: &mut SplitMix) -> Ic<f64> {
    let raw: [f64; 3] = std::array::from_fn(|_| uniform(rng, 0.4, 1.8));
    let total: f64 = raw.iter().sum();
    let (m0, m1) = (raw[0] / total, raw[1] / total);
    let m = [m0, m1, 1.0 - m0 - m1];
    let r: [[f64; 2]; 3] =
        std::array::from_fn(|_| [uniform(rng, -0.9, 0.9), uniform(rng, -0.9, 0.9)]);
    let v: [[f64; 2]; 3] =
        std::array::from_fn(|_| [uniform(rng, -0.6, 0.6), uniform(rng, -0.6, 0.6)]);
    let p = std::array::from_fn(|i| [m[i] * v[i][0], m[i] * v[i][1]]);
    Ic { m, r, p }
}

/// The six moves of [`MOVES`] on a Randomise IC, drawn on the canvas's own scales (applied per R-369): the offset on
/// `[−0.9, 0.9)²`, the boost on `[−0.6, 0.6)²` (the Randomise velocity scale), the turn on `[−π, π)`, the factor on
/// `2^[−octaves, octaves)`; and the buttons, 15° and ×1.25.
pub fn randomise_moves(rng: &mut SplitMix, octaves: f64) -> [Gauge; 6] {
    let id = Gauge::identity();
    let mut pair = |k: f64| [uniform(rng, -k, k), uniform(rng, -k, k)];
    let a = pair(0.9);
    let u = pair(0.6);
    let theta = uniform(rng, -PI, PI);
    let s = uniform(rng, -octaves, octaves).exp2();
    [
        Gauge { a, ..id },
        Gauge { u, ..id },
        Gauge { theta, ..id },
        Gauge {
            theta: BUTTON_TURN,
            ..id
        },
        Gauge { s, ..id },
        Gauge {
            s: BUTTON_SCALE,
            ..id
        },
    ]
}

/// One seed of the Randomise arm, measured under `E` with `leak`'s step dropped: per draw, `‖E(h·x) − E(x)‖` for each
/// move of [`MOVES`], and whether `x` is in the ball, `‖E(x)‖ < radius`.
#[derive(Clone, Debug, PartialEq)]
pub struct RandomiseSeed {
    /// The seed.
    pub seed: u64,
    /// Per draw, the six moves' `‖Δz‖`.
    pub gaps: Vec<[f64; 6]>,
    /// Per draw, whether `‖E(x)‖ < radius`.
    pub in_ball: Vec<bool>,
}

/// The Randomise arm's `ics` draws from `seed`, measured (see [`RandomiseSeed`]).
pub fn randomise_seed(seed: u64, ics: u32, radius: f64, octaves: f64, leak: Leak) -> RandomiseSeed {
    let mut rng = SplitMix::new(seed);
    let mut out = RandomiseSeed {
        seed,
        gaps: Vec::new(),
        in_ball: Vec::new(),
    };
    for _ in 0..ics {
        let x = randomise_ic(&mut rng);
        let moves = randomise_moves(&mut rng, octaves);
        let z0 = encode_leaky(&x, leak);
        out.in_ball.push(inside(z0, radius));
        out.gaps
            .push(moves.map(|g| z_gap(z0, encode_leaky(&g.act(&x), leak))));
    }
    out
}

/// Whether `z` is in the open ball `‖z‖ < radius`, the norm [`z_gap`]'s, `z_β` read on the circle (R-898): every
/// [`ball`] draw is inside, its `z_β` on the line no nearer 0 than on the circle.
pub fn inside(z: [f64; 8], radius: f64) -> bool {
    z_gap(z, [0.0; 8]) < radius
}

/// The worst of move `k` over `seed`'s draws, all of them or the in-ball subset only; and how many draws that is.
pub fn randomise_worst(seed: &RandomiseSeed, k: usize, ball_only: bool) -> (f64, usize) {
    let v: Vec<f64> = seed
        .gaps
        .iter()
        .zip(&seed.in_ball)
        .filter(|(_, &inside)| inside || !ball_only)
        .map(|(g, _)| g[k])
        .collect();
    (worst(&v).0, v.len())
}

/// The Randomise arm's lines, one per move, each its maximum over all the draws and over the in-ball subset, overall
/// and by seed; and its worst over every move and draw.
fn randomise_lines(seeds: &[RandomiseSeed], radius: f64) -> (Vec<String>, f64) {
    let mut lines = Vec::new();
    let mut all_worst = Vec::new();
    for (k, word) in MOVES.iter().enumerate() {
        let per = |ball: bool| -> (f64, usize, String) {
            let each: Vec<(f64, usize)> =
                seeds.iter().map(|s| randomise_worst(s, k, ball)).collect();
            let w = worst(&each.iter().map(|e| e.0).collect::<Vec<_>>()).0;
            let n = each.iter().map(|e| e.1).sum();
            let by: Vec<String> = seeds
                .iter()
                .zip(&each)
                .map(|(s, e)| format!("{} {:.3e}", s.seed, e.0))
                .collect();
            (w, n, by.join(", "))
        };
        let (w, n, by) = per(false);
        let (wb, nb, byb) = per(true);
        all_worst.push(w);
        lines.push(format!(
            "Randomise arm (REQ-VAL-193), reported: {word}: max ‖Δz‖ {w:.3e} over {n} draws (by seed: {by}); in the \
             ball ‖E(x)‖ < {radius}, {nb} of {n}: max {wb:.3e} (by seed: {byb})"
        ));
    }
    (lines, worst(&all_worst).0)
}

/// The worst of every move over every seed's draws in `population`, and how many draws that is.
pub fn population_worst(seeds: &[RandomiseSeed], population: Population) -> (f64, usize) {
    let ball_only = match population {
        Population::InBall => true,
    };
    let per: Vec<(f64, usize)> = seeds
        .iter()
        .flat_map(|s| (0..MOVES.len()).map(move |k| randomise_worst(s, k, ball_only)))
        .collect();
    let w = worst(&per.iter().map(|e| e.0).collect::<Vec<_>>()).0;
    let n = seeds
        .iter()
        .map(|s| randomise_worst(s, 0, ball_only).1)
        .sum();
    (w, n)
}

/// The Randomise arm's own verdict and its line (REQ-VAL-193): with `bound`'s value null, reported only, a pass, its
/// worst `arm_worst` over all the draws beside its worst over `bound`'s population; with it recorded, a fail when the
/// worst over the population is above it, or when the population is empty.
pub fn arm_verdict(seeds: &[RandomiseSeed], arm_worst: f64, bound: &ArmBound) -> (Verdict, String) {
    let (w, n) = population_worst(seeds, bound.population);
    let req = &bound.requirement;
    match bound.value {
        None => (
            Verdict::Pass,
            format!(
                "the Randomise arm: its verdict separate, reported until {req} records its bound; its worst, \
                 {arm_worst:.3e}, is not read by REQ-VAL-021's verdict (R-551); over the in-ball subset, {n} draws, \
                 {w:.3e}"
            ),
        ),
        Some(b) if n == 0 => (
            Verdict::Fail,
            format!(
                "the Randomise arm, gated at its recorded bound {b:.3e} ({req}): no draw in the in-ball subset, so \
                 it is not measured, and fails"
            ),
        ),
        Some(b) => {
            let v = verdict(w, b);
            let word = match v {
                Verdict::Pass => "passes",
                Verdict::Fail => "fails",
            };
            (
                v,
                format!(
                    "the Randomise arm, gated at its recorded bound {b:.3e} ({req}) over the in-ball subset, {n} \
                     draws: its worst, {w:.3e}, {word}; its own verdict, not read by REQ-VAL-021's (R-551)"
                ),
            )
        }
    }
}

/// One random IC and its four handles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandleSample {
    /// The IC, `g₀·D(z)`.
    pub ic: Ic<f64>,
    /// The four handles, in [`Handle::ALL`]'s order.
    pub handles: [Gauge; 4],
}

/// The input's ICs and handles, in draw order.
pub fn handle_samples(input: &HandlesInput) -> Vec<HandleSample> {
    let mut rng = SplitMix::new(input.seed);
    (0..input.ics)
        .map(|_| {
            let x = decode_z(ball(&mut rng, input.radius));
            let mut g0 = Gauge::random(&mut rng, input.span, input.octaves);
            g0.a = g0.a.map(|a| a * g0.s);
            g0.u = g0.u.map(|u| u / g0.s.sqrt());
            let handles = Handle::ALL.map(|h| h.draw(&mut rng, g0.s, input.span, input.octaves));
            HandleSample {
                ic: g0.act(&x),
                handles,
            }
        })
        .collect()
}

/// `‖E(h·x) − E(x)‖` for each of the sample's four handles, `E` with `leak`'s step dropped.
pub fn handle_gaps(sample: &HandleSample, leak: Leak) -> [f64; 4] {
    let z0 = encode_leaky(&sample.ic, leak);
    sample
        .handles
        .map(|h| z_gap(z0, encode_leaky(&h.act(&sample.ic), leak)))
}

/// The verdict on a worst value against its bound: a pass at or below it, a NaN a fail.
pub fn verdict(worst: f64, bound: f64) -> Verdict {
    if worst <= bound {
        Verdict::Pass
    } else {
        Verdict::Fail
    }
}

/// The largest of `v`, a NaN anywhere giving NaN; and its first index.
pub fn worst(v: &[f64]) -> (f64, usize) {
    let mut out = (0.0f64, 0usize);
    for (k, &x) in v.iter().enumerate() {
        if x.is_nan() {
            return (f64::NAN, k);
        }
        if x > out.0 {
            out = (x, k);
        }
    }
    out
}

/// "max … at sample k; median …, p99 …, over n".
fn summary(what: &str, v: &[f64]) -> String {
    let (w, at) = worst(v);
    let q = |x| quantile(v, x).unwrap_or(f64::NAN);
    format!(
        "{what}: max {w:.3e} at sample {at}; median {:.3e}, p99 {:.3e}, over {} samples",
        q(0.5),
        q(0.99),
        v.len()
    )
}

/// "margin …×" on a pass, "k of n beyond …" on a fail.
fn outcome(what: &str, v: &[f64], bound: f64) -> (Verdict, String) {
    let (w, at) = worst(v);
    let over = v
        .iter()
        .filter(|&&x| verdict(x, bound) == Verdict::Fail)
        .count();
    match verdict(w, bound) {
        Verdict::Pass => (
            Verdict::Pass,
            format!(
                "{what}: 0 of {} beyond {bound:.3e}; margin {:.2}×",
                v.len(),
                bound / w
            ),
        ),
        Verdict::Fail => (
            Verdict::Fail,
            format!(
                "{what}: {over} of {} beyond {bound:.3e}; the worst, {w:.3e} at sample {at}, fails",
                v.len()
            ),
        ),
    }
}

fn regions(config: &GateConfig, n: usize) -> Result<Option<Regions>, String> {
    Ok(Some(Regions {
        count: RegionCount::Recorded(u32::try_from(n).map_err(|e| e.to_string())?),
        minimum: config.min_regions.clone(),
    }))
}

/// The `inspector-handles` gate.
pub struct InspectorHandlesGate;

impl InspectorHandlesGate {
    /// Measures `input` and judges it against `config`'s threshold, or refuses it.
    pub fn judge(
        config: &GateConfig,
        name: &str,
        input: &HandlesInput,
    ) -> Result<GateReport, String> {
        if input.ics == 0 {
            return Err("refused: no ICs".to_owned());
        }
        if input
            .randomise
            .as_ref()
            .is_some_and(|arm| arm.seeds.is_empty() || arm.ics == 0)
        {
            return Err("refused: a Randomise arm with no seeds or no draws".to_owned());
        }
        let arm_bound = match (&input.randomise, &config.randomise_bound) {
            (Some(_), None) => {
                return Err(
                    "refused: gate.json names no bound for the Randomise arm, not even null (REQ-VAL-193)"
                        .to_owned(),
                )
            }
            (_, bound) => bound,
        };
        if let Some(refusal) = radius_refusal(input.radius) {
            return Err(refusal);
        }
        let bound = config.threshold.value;
        let gaps: Vec<[f64; 4]> = handle_samples(input)
            .iter()
            .map(|s| handle_gaps(s, input.leak))
            .collect();
        let mut scatter = Vec::new();
        let mut negative = Vec::new();
        let mut all = Verdict::Pass;
        for (k, h) in Handle::ALL.iter().enumerate() {
            let v: Vec<f64> = gaps.iter().map(|g| g[k]).collect();
            scatter.push(summary(&format!("{}: ‖Δz‖", h.word()), &v));
            let (verdict, line) = outcome(h.word(), &v, bound);
            if verdict == Verdict::Fail {
                all = Verdict::Fail;
            }
            negative.push(line);
        }
        if input.leak != Leak::None {
            negative.push(format!(
                "measured with C's {:?} step dropped (PIT-3: its own handle must fail)",
                input.leak
            ));
        }
        if let Some(arm) = &input.randomise {
            let seeds: Vec<RandomiseSeed> = arm
                .seeds
                .iter()
                .map(|&s| randomise_seed(s, arm.ics, input.radius, input.octaves, input.leak))
                .collect();
            let (lines, arm_worst) = randomise_lines(&seeds, input.radius);
            scatter.extend(lines);
            if let Some(arm_bound) = arm_bound {
                let (v, line) = arm_verdict(&seeds, arm_worst, arm_bound);
                if v == Verdict::Fail {
                    all = Verdict::Fail;
                }
                negative.push(line);
            }
            if arm.fed {
                // Caught by the verdict's population, not by the arm's values: the arm's maximum is within the bound
                // since `z_β` is periodic (R-898), and a draw past the bound need not exist (RQ-822 point 2).
                let drawn: usize = seeds.iter().map(|s| s.gaps.len()).sum();
                let named: Vec<String> = seeds.iter().map(|s| s.seed.to_string()).collect();
                negative.push(format!(
                    "REQ-VAL-021's verdict, the Randomise arm fed in, reads {drawn} draws of the Randomise \
                     distribution (seed {}) beside its {} of g₀·D(z): not the gated distribution's population \
                     (R-551), so it fails",
                    named.join(", "),
                    input.ics
                ));
                all = Verdict::Fail;
                let line = format!(
                    "the Randomise arm's maximum, {arm_worst:.3e}, fed into REQ-VAL-021's verdict at {bound:.3e} \
                     (R-176: it must fail)"
                );
                negative.push(line);
            }
        }
        Ok(GateReport {
            gate: HANDLES.to_owned(),
            input: name.to_owned(),
            description: input.description.clone(),
            verdict: all,
            threshold: config.threshold.clone(),
            scatter,
            regions: regions(config, gaps.len())?,
            negative_results: negative,
        })
    }
}

impl Gate for InspectorHandlesGate {
    fn name(&self) -> &'static str {
        HANDLES
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let input = HandlesInput::deserialize(fixture)
            .map_err(|e| format!("refused: {name} is not an {HANDLES} input: {e}"))?;
        Self::judge(config, name, &input)
    }
}

/// A round-trip input, `fixtures/gates/inspector-roundtrip/<input>.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundtripInput {
    /// What the input is.
    pub description: String,
    /// The seed every draw comes from.
    pub seed: u64,
    /// The random `z`.
    pub samples: u32,
    /// The ball's radius.
    pub radius: f64,
    /// The encode: the defaults, or every link swapped.
    pub encode: EncodeKind,
    /// An offset added to every coordinate of `C`'s output before its CoM is read: 0, or the CoM control's.
    pub shift: f64,
    /// The draws of each shape family, equilateral and collinear; 0 for none.
    pub shapes: u32,
    /// The in-clamp-band control (RQ-624): each collinear state's body 2 moved off the line by this many ulps of 1,
    /// before its gauge element; 0 for on the line.
    #[serde(default)]
    pub off_line: u32,
    /// The bit-for-bit control (RQ-624; R-1018): each collinear member judged bit for bit has its `z_β` moved one ulp
    /// off its encoded value before it is compared.
    #[serde(default)]
    pub beta_nudge: bool,
    /// The bounds the shape checks are judged against.
    #[serde(default)]
    pub bounds: ShapeBounds,
    /// A control of the equilateral line (R-1018), or none.
    #[serde(default)]
    pub pole: PoleControl,
    /// The `β`-clamp control (R-1018): a clamp on `β`, the collinear states' `lookup_clamped` bit for `z_β` set as a
    /// clamping encode would, so the check that `β` flags nothing must fail.
    #[serde(default)]
    pub beta_clamp: bool,
}

/// A control of the equilateral line (R-1018; R-176), each of which must fail it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoleControl {
    /// None: `|w − w_in|`, `w_in` the input's own orientation.
    #[default]
    Own,
    /// `L⁻` read against `+1`: `w_in = +1` for every input, so an `L⁻` input's `|w − 1|` is about 2.
    PlusOne,
    /// A decoder that still mirrors: `C(x)`'s `w` read as `|w|`, so an `L⁻` input lands at `w = +1`.
    Mirrors,
}

/// The bounds the shape checks are judged against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeBounds {
    /// [`POLE_BOUND`] and [`EQUATOR_BOUND`].
    #[default]
    Proposed,
    /// The control (R-176): each bound the largest float below its own measurement, so both checks must fail.
    BelowMeasurement,
    /// The control (R-176): the collinear tolerance the largest float below its own measurement, so the collinear
    /// members not judged bit for bit must fail it.
    CollinearBelowMeasurement,
}

/// The largest float below a measured `w ≥ 0`: one ulp down, or below 0 at 0.
pub fn below(w: f64) -> f64 {
    if w > 0.0 {
        f64::from_bits(w.to_bits() - 1)
    } else {
        -f64::from_bits(1)
    }
}

/// `(s, e)` with `s + e = a + b` exactly.
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}

/// `‖Σ mᵢrᵢ‖`, each sum formed without rounding but the last (products by `fma`, sums by an exact two-sum), so the CoM
/// read is the state's own, not the reading's rounding.
pub fn com(x: &Ic<f64>) -> f64 {
    let axis = |k: usize| {
        let (mut s, mut e) = (0.0f64, 0.0f64);
        for (m, r) in x.m.iter().zip(&x.r) {
            let p = m * r[k];
            let (t, f) = two_sum(s, p);
            s = t;
            e += f + m.mul_add(r[k], -p);
        }
        s + e
    };
    axis(0).hypot(axis(1))
}

/// One round trip from `z`: `‖z − E(D(z))‖`, and the CoM of `C(D(z))` moved by `shift`.
pub fn round_trip(z: [f64; 8], kind: EncodeKind, shift: f64) -> (f64, f64) {
    let x = decode_z(z);
    let back = match kind {
        EncodeKind::Defaults => encode::<Defaults, f64>(&x).z.z,
        EncodeKind::Mismatched => encode::<Mismatched, f64>(&x).z.z,
    };
    let mut c = canonicalise(&x).ic;
    c.r = c.r.map(|v| v.map(|w| w + shift));
    (z_gap(z, back), com(&c))
}

/// The input's `z`, in draw order.
pub fn latents(input: &RoundtripInput) -> Vec<[f64; 8]> {
    let mut rng = SplitMix::new(input.seed);
    (0..input.samples)
        .map(|_| ball(&mut rng, input.radius))
        .collect()
}

/// RQ-475's families, measured (see [`shape_families`]): `[equilateral, collinear]` in each count.
#[derive(Clone, Debug, PartialEq)]
pub struct Shapes {
    /// The equilateral states' `|w − w_in|` on `C(x)`, `w_in` the input's own orientation (R-1018).
    pub pole: Vec<f64>,
    /// How many equilateral inputs are `L⁺` (`w_in = +1`) and how many `L⁻` (`w_in = −1`).
    pub orientations: [usize; 2],
    /// The collinear states' `|w|` on `C(x)`: the `n` in a random gauge, then the `n` of the axis sub-family, as in
    /// every collinear field here.
    pub equator: Vec<f64>,
    /// The collinear states' `|w|` on `D(E(x))`: reported, not judged (R-1018).
    pub round: Vec<f64>,
    /// How many of each family have `z_β`'s clamp bit set.
    pub beta_bit: [usize; 2],
    /// The collinear members judged bit for bit, by their index in the family (`n + i` for the axis sub-family's
    /// member `i`): those whose `C(x)` has `λ̃_y` exactly `±0` (R-1018 (a2)).
    pub exact: Vec<usize>,
    /// How many of [`Shapes::exact`] have `z_β` bit for bit at the encode's value for `β = 0` or `β = π̂`.
    pub exact_at_image: usize,
    /// How many of [`Shapes::exact`] are at the value for `β = 0`, and for `β = π̂` ([`beta_images`]' order).
    pub images: [usize; 2],
    /// The other collinear members' measure, `|λ̃_y|` on `C(x)` (the collinear tolerance's, the module's note).
    pub line: Vec<f64>,
    /// The collinear states' masses.
    pub masses: Vec<[f64; 3]>,
}

impl Shapes {
    /// How many states each family has: the equilateral family's count, which is also each collinear sub-family's.
    pub fn n(&self) -> usize {
        self.pole.len()
    }

    /// How many of the axis sub-family's members are judged bit for bit: all of them when the states are on the line.
    pub fn axis_exact(&self) -> usize {
        let n = self.n();
        self.exact.iter().filter(|&&i| i >= n).count()
    }
}

/// The encode's `z_β` for the two collinear orientations under the defaults' link, `β = 0` (body 2 on the `+x` side)
/// and `β = π̂` (on the `−x` side): the link's inverse at each (R-1020: `−π/2` and `π̂ − π/2`).
pub fn beta_images() -> [f64; 2] {
    type BetaLink = <Defaults as Selection>::BetaLink;
    [0.0, pi_image::<f64>()].map(|b| BetaLink::inverse([b])[0])
}

/// What [`shape_families`] is told to break, each a control (R-176).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShapeControls {
    /// Body 2 moved off the line by this many ulps of 1, before the gauge element.
    pub off_line: u32,
    /// Each bit-for-bit member's `z_β` moved one ulp before it is compared.
    pub beta_nudge: bool,
    /// The equilateral line's control.
    pub pole: PoleControl,
    /// The collinear states' clamp bit for `z_β` set.
    pub beta_clamp: bool,
}

/// A gauge element that keeps a state on the `x`-axis there exactly: no turn and an offset along `x` only, so every
/// `y` stays `0`; the scale, the parity, the offset's `x` and the boost drawn as [`Gauge::random`] draws them.
fn axis_gauge(rng: &mut SplitMix, span: f64, scale_octaves: f64) -> Gauge {
    Gauge {
        a: [uniform(rng, -span, span), 0.0],
        u: [uniform(rng, -span, span), uniform(rng, -span, span)],
        theta: 0.0,
        s: uniform(rng, -scale_octaves, scale_octaves).exp2(),
        mirror: rng.next_u64() & 1 == 1,
    }
}

/// The axis sub-family's stream, apart from `seed`'s own, so the random-gauge families are the draws they were before
/// the sub-family was added (the collinear tolerance's measurement among them).
const AXIS_STREAM: u64 = 0xA715_5EED_0000_0001;

/// RQ-475's families, `n` of each from `seed`: the equal-mass unit equilateral triangle, and three bodies on the
/// `x`-axis with masses from the mass block at `z_μ` on `[−4, 4)²`; each at rest, then through a random gauge element
/// (either parity, so `L⁺` and `L⁻` both). Each collinear state then goes once more through a gauge element that
/// keeps it on the axis ([`axis_gauge`]), the axis sub-family, the collinear family's members `n` to `2n − 1`: on the
/// line their `C(x)` has `λ̃_y` exactly `±0`, which no member in a random gauge has. `w` is read through
/// `kernel::shape::shape` on `C(x)`, the canonical state `E` reads, and on `D(E(x))`; `w_in` on the input `x` itself,
/// its sign. A collinear member is judged bit for bit where the encode's `λ̃_y`, on `C(x)`, is `±0`, its `z_β`
/// compared with [`beta_images`]; every other collinear member's `|λ̃_y|` is kept for the tolerance. Neither `w` nor
/// `z_β` reads the momenta.
pub fn shape_families(seed: u64, n: u32, controls: ShapeControls) -> Shapes {
    let mut rng = SplitMix::new(seed);
    let mut axis_rng = SplitMix::new(seed ^ AXIS_STREAM);
    let images = beta_images();
    let equal = mass::decode::<Defaults, f64>([0.0, 0.0]).m;
    let triangle = [[0.0, 0.0], [1.0, 0.0], [0.5, 3f64.sqrt() / 2.0]];
    let lift = f64::from(controls.off_line) * f64::EPSILON;
    let mut out = Shapes {
        pole: Vec::new(),
        orientations: [0; 2],
        equator: Vec::new(),
        round: Vec::new(),
        beta_bit: [0; 2],
        exact: Vec::new(),
        exact_at_image: 0,
        images: [0; 2],
        line: Vec::new(),
        masses: Vec::new(),
    };
    // One collinear member, `index` in the family, from its gauged state `x`.
    let collinear = |out: &mut Shapes, index: usize, x: &Ic<f64>| {
        let e = encode::<Defaults, f64>(x);
        let w = shape(e.canonical.ic.r, x.m)[2];
        let clamp = e.report.clamped_controls & 2 != 0 || controls.beta_clamp;
        out.equator.push(w.abs());
        let back = decode_z(e.z.z);
        out.round.push(shape(back.r, back.m)[2].abs());
        out.masses.push(x.m);
        let lambda_y = e.blocks.jacobi.lambda_t[1];
        if lambda_y == 0.0 {
            out.exact.push(index);
            let mut z_beta = e.z.z[1];
            if controls.beta_nudge {
                z_beta = f64::from_bits(z_beta.to_bits() + 1);
            }
            if let Some(at) = images.iter().position(|b| b.to_bits() == z_beta.to_bits()) {
                out.exact_at_image += 1;
                out.images[at] += 1;
            }
        } else {
            out.line.push(lambda_y.abs());
        }
        out.beta_bit[1] += usize::from(clamp);
    };
    let mut lines = Vec::new();
    for i in 0..n as usize {
        let z_mu = [uniform(&mut rng, -4.0, 4.0), uniform(&mut rng, -4.0, 4.0)];
        let line: [f64; 3] = std::array::from_fn(|_| uniform(&mut rng, -1.0, 1.0));
        let mut r = line.map(|t| [t, 0.0]);
        r[2][1] = lift;
        let tri = Ic {
            m: equal,
            r: triangle,
            p: [[0.0; 2]; 3],
        };
        let on_line = Ic {
            m: mass::decode::<Defaults, f64>(z_mu).m,
            r,
            p: [[0.0; 2]; 3],
        };
        let x = Gauge::random(&mut rng, 2.0, 4.0).act(&tri);
        let e = encode::<Defaults, f64>(&x);
        let w = shape(e.canonical.ic.r, x.m)[2];
        let own = shape(x.r, x.m)[2].signum();
        out.orientations[usize::from(own < 0.0)] += 1;
        let (w, w_in) = match controls.pole {
            PoleControl::Own => (w, own),
            PoleControl::PlusOne => (w, 1.0),
            PoleControl::Mirrors => (w.abs(), own),
        };
        out.pole.push((w - w_in).abs());
        out.beta_bit[0] += usize::from(e.report.clamped_controls & 2 != 0);
        let x = Gauge::random(&mut rng, 2.0, 4.0).act(&on_line);
        collinear(&mut out, i, &x);
        lines.push(on_line);
    }
    for (i, on_line) in lines.iter().enumerate() {
        let x = axis_gauge(&mut axis_rng, 2.0, 4.0).act(on_line);
        collinear(&mut out, n as usize + i, &x);
    }
    out
}

/// The shape checks' verdict and lines on `input`'s families (R-1018): the equilateral line's `|w − w_in|` and the
/// collinear line's `|w|` on `C(x)`; the collinear members bit for bit at their `z_β` image where `C(x)`'s `λ̃_y` is
/// `±0`, the axis sub-family's every member among them unless the input moves the states off the line, every other
/// within [`COLLINEAR_TOL`] on `|λ̃_y|`; no `lookup_clamped` bit set by `β`; `D(E(x))`'s `|w|` reported.
fn shape_checks(input: &RoundtripInput) -> (Verdict, Vec<String>, Vec<String>) {
    let controls = ShapeControls {
        off_line: input.off_line,
        beta_nudge: input.beta_nudge,
        pole: input.pole,
        beta_clamp: input.beta_clamp,
    };
    let s = shape_families(input.seed, input.shapes, controls);
    let n = input.shapes as usize;
    let scatter = vec![
        summary(
            "|w − w_in| on C(x), equal-mass equilateral (L⁺ and L⁻)",
            &s.pole,
        ),
        summary("|w| on C(x), collinear", &s.equator),
        summary(
            "|λ̃_y| on C(x), collinear, the members not judged bit for bit",
            &s.line,
        ),
        summary("|w| on D(E(x)), collinear, reported, not judged", &s.round),
    ];
    let flags = if s.beta_bit == [0, 0] {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
    // On the line, every axis member has `λ̃_y` exactly `±0`: one that has not would leave the bit-for-bit check
    // with nothing to judge, so it fails it.
    let axis_judged = input.off_line > 0 || s.axis_exact() == n;
    let exact = if s.exact_at_image == s.exact.len() && axis_judged {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
    let (pole_bound, equator_bound, line_bound) = match input.bounds {
        ShapeBounds::Proposed => (POLE_BOUND, EQUATOR_BOUND, COLLINEAR_TOL),
        ShapeBounds::BelowMeasurement => (
            below(worst(&s.pole).0),
            below(worst(&s.equator).0),
            COLLINEAR_TOL,
        ),
        ShapeBounds::CollinearBelowMeasurement => {
            (POLE_BOUND, EQUATOR_BOUND, below(worst(&s.line).0))
        }
    };
    let (pole, pole_line) = outcome("the pole's |w − w_in| on C(x)", &s.pole, pole_bound);
    let (equator, equator_line) = outcome("the equator's |w| on C(x)", &s.equator, equator_bound);
    let (line, line_line) = outcome(
        "the collinear line's |λ̃_y| on C(x), off the bit-for-bit members",
        &s.line,
        line_bound,
    );
    let pass_fail = |v: Verdict| {
        if v == Verdict::Pass {
            "passes"
        } else {
            "fails"
        }
    };
    let mut negative = vec![
        format!(
            "β flags nothing: the clamp bit set in {} of {} collinear and {} of {n} equilateral states; {}",
            s.beta_bit[1],
            s.equator.len(),
            s.beta_bit[0],
            pass_fail(flags)
        ),
        format!(
            "z_β bit for bit: {} of {} collinear members have λ̃_y exactly ±0 on C(x) ({} of {n} in a random gauge, {} \
             of {n} on the axis), {} of them at the encode's value for β = 0 and {} at π̂'s; {}",
            s.exact.len(),
            s.equator.len(),
            s.exact.len() - s.axis_exact(),
            s.axis_exact(),
            s.images[0],
            s.images[1],
            pass_fail(exact)
        ),
        format!(
            "the equilateral inputs: {} L⁺ and {} L⁻",
            s.orientations[0], s.orientations[1]
        ),
        pole_line,
        equator_line,
        line_line,
    ];
    negative.push(match input.bounds {
        ShapeBounds::Proposed => format!(
            "the shape bounds, |w − w_in| ≤ {POLE_BOUND:e}, |w| ≤ {EQUATOR_BOUND:e} and |λ̃_y| ≤ \
             {COLLINEAR_TOL:e}: proposed, provisional (REQ-VAL-121, R-71)"
        ),
        ShapeBounds::BelowMeasurement => {
            "the pole's and the equator's bounds each one ulp below its own measurement (R-176: both must fail)"
                .to_owned()
        }
        ShapeBounds::CollinearBelowMeasurement => {
            "the collinear tolerance one ulp below its own measurement (R-176: it must fail)".to_owned()
        }
    });
    if input.off_line > 0 {
        negative.push(format!(
            "every collinear state moved {} ulps of 1 off the line (R-176: the |w| check must fail it)",
            input.off_line
        ));
    }
    if input.beta_nudge {
        negative.push(
            "every bit-for-bit member's z_β moved one ulp off its encoded value (R-176: the bit-for-bit check must \
             fail)"
                .to_owned(),
        );
    }
    match input.pole {
        PoleControl::Own => {}
        PoleControl::PlusOne => negative.push(
            "every equilateral input read against w_in = +1 (R-176: the L⁻ inputs must fail)"
                .to_owned(),
        ),
        PoleControl::Mirrors => negative.push(
            "C(x)'s w read as |w|, a decoder that still mirrors (R-176: the L⁻ inputs must fail)"
                .to_owned(),
        ),
    }
    if input.beta_clamp {
        negative.push(
            "a clamp on β: every collinear state's z_β clamp bit set (R-176: β flags nothing must fail)".to_owned(),
        );
    }
    let all = [flags, exact, pole, equator, line]
        .into_iter()
        .all(|v| v == Verdict::Pass);
    (
        if all { Verdict::Pass } else { Verdict::Fail },
        scatter,
        negative,
    )
}

/// The `inspector-roundtrip` gate.
pub struct InspectorRoundtripGate;

impl InspectorRoundtripGate {
    /// Measures `input` and judges it against `config`'s threshold and [`COM_BOUND`], or refuses it.
    pub fn judge(
        config: &GateConfig,
        name: &str,
        input: &RoundtripInput,
    ) -> Result<GateReport, String> {
        if input.samples == 0 {
            return Err("refused: no samples".to_owned());
        }
        let control = input.off_line > 0
            || input.beta_nudge
            || input.bounds != ShapeBounds::Proposed
            || input.pole != PoleControl::Own
            || input.beta_clamp;
        if input.shapes == 0 && control {
            return Err("refused: a shape control with no shapes".to_owned());
        }
        if let Some(refusal) = radius_refusal(input.radius) {
            return Err(refusal);
        }
        let bound = config.threshold.value;
        let trips: Vec<(f64, f64)> = latents(input)
            .into_iter()
            .map(|z| round_trip(z, input.encode, input.shift))
            .collect();
        let gaps: Vec<f64> = trips.iter().map(|t| t.0).collect();
        let coms: Vec<f64> = trips.iter().map(|t| t.1).collect();
        let mut scatter = vec![
            summary("‖z − E(D(z))‖", &gaps),
            summary("‖Σ mᵢrᵢ‖ of C(D(z))", &coms),
        ];
        let (v_gap, line_gap) = outcome("the round trip", &gaps, bound);
        let (v_com, line_com) = outcome("the canonical CoM (REQ-VAL-022)", &coms, COM_BOUND);
        let mut negative = vec![line_gap, line_com];
        if input.encode == EncodeKind::Mismatched {
            negative.push(
                "encoded under every link of the defaults swapped (PIT-3: it must fail)".to_owned(),
            );
        }
        if input.shift != 0.0 {
            negative.push(format!(
                "C's output moved by {:e} before its CoM is read (PIT-3: the CoM check must fail)",
                input.shift
            ));
        }
        let mut v_shape = Verdict::Pass;
        if input.shapes > 0 {
            let (v, lines, negatives) = shape_checks(input);
            v_shape = v;
            scatter.extend(lines);
            negative.extend(negatives);
        }
        let pass = v_gap == Verdict::Pass && v_com == Verdict::Pass && v_shape == Verdict::Pass;
        Ok(GateReport {
            gate: ROUNDTRIP.to_owned(),
            input: name.to_owned(),
            description: input.description.clone(),
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            threshold: config.threshold.clone(),
            scatter,
            regions: regions(config, gaps.len())?,
            negative_results: negative,
        })
    }
}

impl Gate for InspectorRoundtripGate {
    fn name(&self) -> &'static str {
        ROUNDTRIP
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let input = RoundtripInput::deserialize(fixture)
            .map_err(|e| format!("refused: {name} is not an {ROUNDTRIP} input: {e}"))?;
        Self::judge(config, name, &input)
    }
}
