//! The tilt of a view on the chart path: the stored angles, the map and the two targets give the rotation `R(τ₁, τ₂)`
//! in the space `(a, b, d_X, d_Y)`, and on the latent chart the decoder's basis edit.
//!
//! **The rotation** ([`TiltSpec::columns`]). The stored angles `τ₁`, `τ₂` (degrees, as set), the targets `X`, `Y` and
//! the map give `R`'s two columns `R·e_a` and `R·e_b` in the space `(a, b, d_X, d_Y)`:
//! - **Lean each axis** ([`TiltMap::Lean`]): `û₁ = cos τ₁ e_a + sin τ₁ e_X`, `û₂ = cos τ₂ e_b + sin τ₂ e_Y`; with
//!   `X ≠ Y` it is the contract's two-target form, `(cos τ₁·u, cos τ₂·v, sin τ₁·u, sin τ₂·v)`, which both maps give.
//! - **Tip as sheet** ([`TiltMap::Sheet`], the default), with one target and both angles set: `m = √(τ₁² + τ₂²)`, the
//!   rotation by `m` about the in-plane axis `k = (τ₂ e_a − τ₁ e_b)/m` (Rodrigues). Past `m = 180°` the angles
//!   are wrapped in total tip, `τ·(m − 360)/m`, and the one path then runs on the wrapped angles, so a view stored at
//!   `m` and one stored at the wrap's output turn alike, bit for bit; never folded onto the 180° partner. A single
//!   tilt is the same under both maps, so it takes Lean's closed form under either, and the two give
//!   bitwise the same columns there.
//!
//! **Repeats and the rank-losing corner.** A repeat (past a period, over a pole) is the same system only where the type
//! group's map leaves `d` unchanged, decided exactly on the stored angles ([`TiltSpec::normal_zero`], [`TiltSpec::strip`]).
//! Under Lean each axis with one target at `|τ₁| = |τ₂| = 90°`, decided exactly on the stored angles, the window maps onto
//! one line of systems: `ray-degenerate`, every pixel's area weight 0 and every share undefined ([`share`]). Elsewhere
//! the per-pixel area weight is Lean's Gram factor `√(|û₁|²|û₂|² − (û₁·û₂)²)` with one target, and 1 under Tip as sheet
//! or with two targets, whose bases are orthonormal.
//!
//! **On the latent chart** the tilt is the decoder's basis edit, with no scale: [`latent_basis`], the columns placed on
//! the axes `e_a`, `e_b` and the targets, turned by `γ` and scaled by `σ` as the GUI's `View::basis` does.

use kernel::chart::{Float, Latent, SystemImage};
use kernel::Real;

use crate::contract::sim_config::TiltMap;

/// `|τ|` at the dead zone of Lean each axis, in degrees: the register's `tilt_right_angle`.
const RIGHT_ANGLE: f64 = kernel::generated::constants::TILT_RIGHT_ANGLE;
/// The total tip past which Tip as sheet wraps, in degrees: the register's `tilt_half_turn`.
const HALF_TURN: f64 = kernel::generated::constants::TILT_HALF_TURN;
/// A whole turn, in degrees: the register's `tilt_turn`.
const TURN: f64 = kernel::generated::constants::TILT_TURN;

/// A view's stored tilt: the angles as set, in degrees, the map, and the hidden coordinates `τ₁` and `τ₂` tilt into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TiltSpec {
    /// `τ₁`, tilting the horizontal axis into `x`, in degrees.
    pub tau1: f64,
    /// `τ₂`, tilting the vertical axis into `y`, in degrees.
    pub tau2: f64,
    /// The map.
    pub map: TiltMap,
    /// `τ₁`'s target, a hidden coordinate's index.
    pub x: u32,
    /// `τ₂`'s target.
    pub y: u32,
}

impl TiltSpec {
    /// Whether both stored angles are 0: the chart takes no tilt path.
    #[inline]
    pub fn untilted(&self) -> bool {
        self.tau1 == 0.0 && self.tau2 == 0.0
    }

    /// Whether each angle has its own target, `X ≠ Y`.
    #[inline]
    pub fn two_targets(&self) -> bool {
        self.x != self.y
    }

    /// The rank-losing corner, decided exactly on the stored angles: Lean each axis, one target, `|τ₁| = |τ₂| = 90°`.
    #[inline]
    pub fn rank_loss(&self) -> bool {
        self.map == TiltMap::Lean
            && !self.two_targets()
            && Float::abs(self.tau1) == RIGHT_ANGLE
            && Float::abs(self.tau2) == RIGHT_ANGLE
    }

    /// `R·e_a` and `R·e_b` in `(a, b, d_X, d_Y)` (the module's note): Tip as sheet's rotation only with one target and
    /// both angles set, Lean's closed form otherwise.
    pub fn columns(&self) -> [[f64; 4]; 2] {
        let sheet = self.map == TiltMap::Sheet
            && !self.two_targets()
            && self.tau1 != 0.0
            && self.tau2 != 0.0;
        if sheet {
            tip_as_sheet(self.tau1, self.tau2)
        } else {
            lean(self.tau1, self.tau2, self.two_targets())
        }
    }

    /// `R·e_X` and `R·e_Y` in `(a, b, d_X, d_Y)`: where the tilt sends an offset on each target.
    /// - With two targets, each axis turned toward its own: `(−sin τ₁, 0, cos τ₁, 0)` and `(0, −sin τ₂, 0, cos τ₂)`.
    /// - Tip as sheet with one target and both angles set, Rodrigues' image of `e_X`: `(k_b sin m, −k_a sin m, cos m, 0)`,
    ///   its first two entries read off the columns, `R_aX = −R_Xa` and `R_bX = −R_Xb` exactly (the axis `k` lies in the
    ///   plane, `k_X = 0`), and `cos m` at the total tip, which a wrap by 360° leaves unchanged.
    /// - Lean each axis with one target and both angles set, whose skewed columns are no rotation's: the saved plane's
    ///   unit normal `t̂ = (û₁ × û₂)/|û₁ × û₂|`, its sign toward `+e_X`, so `R = [û₁ û₂ t̂]`.
    ///   The cross product is `(−sin τ₁ cos τ₂, −cos τ₁ sin τ₂, cos τ₁ cos τ₂)` and its length the Gram factor; where
    ///   its `e_X` entry is not negative, at the edge of Lean's range (`|τ₁|` or `|τ₂|` = 90° with the other set)
    ///   included, `t̂` takes the cross product's own sign. At the rank-losing corner, `|τ₁| = |τ₂| = 90°`, there is no
    ///   frame (`ray-degenerate`): `None`.
    /// - A single angle under either map, the turn in its own axis's plane: `(−sin τ₁, 0, cos τ₁, 0)` for `τ₁`,
    ///   `(0, −sin τ₂, cos τ₂, 0)` for `τ₂`; untilted, `e_X`.
    ///
    /// With one target `d_Y` is unused, and `R·e_Y` is `e_Y`.
    pub fn inputs(&self) -> Option<[[f64; 4]; 2]> {
        let (s1, c1) = Real::sine_cosine(Float::to_radians(self.tau1));
        let (s2, c2) = Real::sine_cosine(Float::to_radians(self.tau2));
        let e_y = [0.0, 0.0, 0.0, 1.0];
        if self.two_targets() {
            Some([[-s1, 0.0, c1, 0.0], [0.0, -s2, 0.0, c2]])
        } else if self.tau1 != 0.0 && self.tau2 != 0.0 {
            if self.map == TiltMap::Sheet {
                let [r1, r2] = self.columns();
                let total = Float::sqrt(self.tau1 * self.tau1 + self.tau2 * self.tau2);
                let cm = Real::cosine(Float::to_radians(total));
                Some([[-r1[2], -r2[2], cm, 0.0], e_y])
            } else if self.rank_loss() {
                None
            } else {
                Some([lean_normal(self.columns()), e_y])
            }
        } else if self.tau2 == 0.0 {
            Some([[-s1, 0.0, c1, 0.0], e_y])
        } else {
            Some([[0.0, -s2, c2, 0.0], e_y])
        }
    }

    /// `[N_a = 0, N_b = 0]` for chart_reference §3.3's normal `N ∝ (R·e_a) × (R·e_b)`, decided exactly on the stored
    /// angles from each map's closed form: whether the view's hidden offsets keep their value as `a`, or `b`,
    /// moves, so that a repeat along that axis is the same system.
    /// - Untilted, `[true, true]`.
    /// - At the rank-losing corner, `[false, false]`: there is no normal, and no fold is applied.
    /// - With two targets, per hidden offset, `d_X = sin τ₁·u` and `d_Y = sin τ₂·v`: `[sin τ₁ = 0, sin τ₂ = 0]`, each
    ///   angle in `{0, ±180}`.
    /// - Tip as sheet with one target and both angles set, `N_a = −τ₁ sin m/m` and `N_b = −τ₂ sin m/m`: both at
    ///   `m == 180` exactly, neither elsewhere.
    /// - Otherwise Lean's closed form, which a single angle takes under either map:
    ///   `N ∝ (−sin τ₁ cos τ₂, −cos τ₁ sin τ₂, cos τ₁ cos τ₂)`.
    pub fn normal_zero(&self) -> [bool; 2] {
        let sin_zero = |t: f64| t == 0.0 || Float::abs(t) == HALF_TURN;
        let cos_zero = |t: f64| Float::abs(t) == RIGHT_ANGLE;
        let (t1, t2) = (self.tau1, self.tau2);
        if self.rank_loss() {
            [false, false]
        } else if self.two_targets() {
            [sin_zero(t1), sin_zero(t2)]
        } else if self.map == TiltMap::Sheet && t1 != 0.0 && t2 != 0.0 {
            let half = Float::sqrt(t1 * t1 + t2 * t2) == HALF_TURN;
            [half, half]
        } else {
            [sin_zero(t1) || cos_zero(t2), cos_zero(t1) || sin_zero(t2)]
        }
    }

    /// The lattice of repeats past `t`'s period 2 (chart_decoder_contract § "Repeats and the canonical
    /// point"): where the integers `(k, j)` with `N_a·k + 2·N_b·j = 0` are the multiples of one generator
    /// `(k₀, j₀)` with `j₀ ≠ 0`, the canonical strip of `w = (k₀, 2j₀)`; `None` where there is none, decided exactly on the
    /// stored angles, never by a tolerance on a computed `N`.
    /// - `N_a = 0` (θ's period, with the pole maps where `N_b = 0` too) and the rank-losing corner (no fold): `None`,
    ///   the rule of [`TiltSpec::normal_zero`] governing.
    /// - `N_b = 0` alone: `t`'s period, `w = (0, 2)`, under either map and with one target or two.
    /// - Two targets, both offsets moving: `None`, `d_X` moving with `a` alone and `d_Y` with `b` alone.
    /// - Tip as sheet with both angles set: `N_a/N_b = τ₁/τ₂`, a ratio of two doubles and so always rational; `w` is
    ///   read exactly from their binary expansions.
    /// - Lean each axis with both angles set: `N_a/N_b = tan τ₁/tan τ₂`, which for angles rational in degrees is
    ///   rational only at `τ₁ ≡ ±τ₂` (mod 180°), the ratio `±1`, or with one angle `≡ ±30°` and the other `≡ ±60°`,
    ///   the ratio `±1/3` or `±3` (Mann's theorem on vanishing sums of roots of unity).
    pub fn strip(&self) -> Option<Strip> {
        let [na, nb] = self.normal_zero();
        let (t1, t2) = (self.tau1, self.tau2);
        if na || self.rank_loss() {
            None
        } else if nb {
            Some(Strip::new([0.0, 1.0], 1.0))
        } else if self.two_targets() {
            None
        } else if self.map == TiltMap::Sheet {
            Some(Strip::new([t2, -t1], sheet_half(t1, t2)))
        } else {
            lean_ratio(t1, t2).map(|[p, q]| Strip::new([q, -p], Real::hypotenuse(q, p)))
        }
    }

    /// Each pixel's area weight: 0 at the corner, Lean's Gram factor with one target, 1 otherwise.
    pub fn area_weight(&self) -> f64 {
        if self.rank_loss() {
            0.0
        } else if self.map == TiltMap::Lean && !self.two_targets() {
            gram(self.columns())
        } else {
            1.0
        }
    }

    /// The tilted view's `system_image`: `ray-degenerate` at the corner, else the untilted chart's `untilted`.
    #[inline]
    pub fn system_image(&self, untilted: SystemImage) -> SystemImage {
        image(self.rank_loss(), untilted)
    }
}

/// `ray-degenerate` where the view loses rank, else `untilted`.
#[inline]
fn image(rank_loss: bool, untilted: SystemImage) -> SystemImage {
    if rank_loss {
        SystemImage::RayDegenerate
    } else {
        untilted
    }
}

/// The canonical strip of a lattice of repeats generated by `w = (k₀, 2j₀)` in the chart's `(a, b)`, `j₀ ≠ 0`
/// ([`TiltSpec::strip`]): a chart point is its own canonical point iff its offset from the square's centre
/// `(½, ½)` along `w` lies in `[−|w|/2, |w|/2)`. Each orbit of the lattice has exactly one point in it, and the square
/// lies inside it, since `|k₀| + 2|j₀| < k₀² + 4j₀²`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    /// The unit vector along `w`.
    pub dir: [f64; 2],
    /// `|w|/2`, infinite where `w` lies past the doubles' range.
    pub half: f64,
}

impl Strip {
    /// The strip of a generator along `along`, a positive multiple of it that the doubles hold, and `|w|/2 = half`. A
    /// length below the normal doubles would round on the subnormal grid and leave `dir` off unit length, so `along` is
    /// first scaled by `2⁵²`, exactly, onto normal doubles; any other `along` is divided as it stands, bit for bit.
    fn new(along: [f64; 2], half: f64) -> Self {
        let scale = if Real::hypotenuse(along[0], along[1]) < f64::MIN_POSITIVE {
            1.0 / f64::EPSILON
        } else {
            1.0
        };
        let (x, y) = (along[0] * scale, along[1] * scale);
        let len = Real::hypotenuse(x, y);
        Strip {
            dir: [x / len, y / len],
            half,
        }
    }

    /// Whether the chart point `(a, b)` is its own canonical point.
    #[inline]
    pub fn canonical(&self, a: f64, b: f64) -> bool {
        let p = (a - 0.5) * self.dir[0] + (b - 0.5) * self.dir[1];
        -self.half <= p && p < self.half
    }
}

/// `x`, finite and non-zero, as `o·2^e` with `o` odd: its bits read exactly.
fn dyadic(x: f64) -> (u64, i32) {
    let bits = x.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & 0x000f_ffff_ffff_ffff;
    let (m, e) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction + (1 << 52), biased - 1075)
    };
    let zeros = m.trailing_zeros();
    (m >> zeros, e + zeros as i32)
}

/// The greatest common divisor of `a` and `b`.
fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// `|w|/2` for Tip as sheet's generator `w = (k₀, 2j₀)` with both angles set, `k₀` and `j₀` the least integers with
/// `τ₁·k₀ + 2·τ₂·j₀ = 0` (`w` points along `(τ₂, −τ₁)`), read from `|τ₁| = o₁·2^e₁` and `|τ₂| = o₂·2^e₂` with the odd
/// parts reduced by their divisor `g` and `E = min(e₁, e₂ + 1)`: `|k₀| = (o₂/g)·2^(e₂+1−E)` and
/// `|2j₀| = (o₁/g)·2^(e₁+1−E)`, each exact in a double, or infinite past its range.
fn sheet_half(tau1: f64, tau2: f64) -> f64 {
    let (o1, e1) = dyadic(tau1);
    let (o2, e2) = dyadic(tau2);
    let g = gcd(o1, o2);
    let e = Ord::min(e1, e2 + 1);
    let k = (o2 / g) as f64 * Float::powi(2.0, e2 + 1 - e);
    let j2 = (o1 / g) as f64 * Float::powi(2.0, e1 + 1 - e);
    Real::hypotenuse(k, j2) / 2.0
}

/// Whether `x ≡ y` (mod 180°), decided exactly: the remainders `p = x % 180` and `q = y % 180` are exact, and they
/// differ by 0 or ±180 exactly. `s`, the double nearest `p − q`, is `p − q` exactly iff Knuth's two-sum leaves no
/// remainder, `p − p' = q − q'` for its parts `p' = s + q'` and `q' = p − s`.
fn congruent(x: f64, y: f64) -> bool {
    let (p, q) = (x % HALF_TURN, y % HALF_TURN);
    let s = p - q;
    let qv = p - s;
    let pv = s + qv;
    p - pv == q - qv && (s == 0.0 || Float::abs(s) == HALF_TURN)
}

/// `(tan² τ = 3, tan τ > 0)` where `τ ≡ ±30°` or `±60°` (mod 180°), decided exactly; `None` elsewhere.
fn sixth(t: f64) -> Option<(bool, bool)> {
    let third = HALF_TURN / 6.0;
    [(third, false), (2.0 * third, true)]
        .into_iter()
        .find_map(|(at, three)| {
            if congruent(t, at) {
                Some((three, true))
            } else if congruent(t, -at) {
                Some((three, false))
            } else {
                None
            }
        })
}

/// `1` where two signs agree, else `−1`.
fn sign(same: bool) -> f64 {
    if same {
        1.0
    } else {
        -1.0
    }
}

/// `[p, q]` with `tan τ₁/tan τ₂ = p/q` in least terms where that ratio is rational, for angles with every sine and
/// cosine non-zero; `None` where it is irrational. The angles are rational in degrees, and with `u = e^{2iτ₁}`,
/// `v = e^{2iτ₂}` the ratio `p/q` is the vanishing sum of roots of unity `(q − p)uv + (q + p)u − (q + p)v − (q − p)`.
/// At `p/q = ±1` it is `τ₁ ≡ ±τ₂` (mod 180°); otherwise its four terms are distinct, it has no vanishing part of two
/// (that would make `u` or `v` real), and by Mann's theorem (1965) a minimal vanishing sum of four roots of unity has
/// sixth roots for its ratios, so `τ₁` and `τ₂` are multiples of 30°: the ratio is `±3` or `±1/3`, one angle `≡ ±30°`
/// and the other `≡ ±60°`.
fn lean_ratio(tau1: f64, tau2: f64) -> Option<[f64; 2]> {
    if congruent(tau1, tau2) {
        Some([1.0, 1.0])
    } else if congruent(tau1, -tau2) {
        Some([-1.0, 1.0])
    } else {
        match (sixth(tau1), sixth(tau2)) {
            (Some((false, s1)), Some((true, s2))) => Some([sign(s1 == s2), 3.0]),
            (Some((true, s1)), Some((false, s2))) => Some([sign(s1 == s2) * 3.0, 1.0]),
            _ => None,
        }
    }
}

/// Lean each axis's columns at the angles in degrees, with one target or two.
fn lean(tau1: f64, tau2: f64, two: bool) -> [[f64; 4]; 2] {
    let (s1, c1) = Real::sine_cosine(Float::to_radians(tau1));
    let (s2, c2) = Real::sine_cosine(Float::to_radians(tau2));
    if two {
        [[c1, 0.0, s1, 0.0], [0.0, c2, 0.0, s2]]
    } else {
        [[c1, 0.0, s1, 0.0], [0.0, c2, s2, 0.0]]
    }
}

/// Tip as sheet's columns at the angles in degrees, both non-zero: the angles wrapped in total tip past 180°, then
/// Rodrigues' rotation by `m` about `k = (τ₂ e_a − τ₁ e_b)/m`, `v ↦ v cos m + (k × v) sin m + k (k·v)(1 − cos m)`.
fn tip_as_sheet(tau1: f64, tau2: f64) -> [[f64; 4]; 2] {
    let total = Float::sqrt(tau1 * tau1 + tau2 * tau2);
    let wrap = (total - TURN) / total;
    let (t1, t2) = if total > HALF_TURN {
        (tau1 * wrap, tau2 * wrap)
    } else {
        (tau1, tau2)
    };
    let (m, ka, kb) = sheet_axis(t1, t2);
    let (sm, cm) = Real::sine_cosine(Float::to_radians(m));
    let w = 1.0 - cm;
    [
        [cm + ka * ka * w, ka * kb * w, -kb * sm, 0.0],
        [ka * kb * w, cm + kb * kb * w, ka * sm, 0.0],
    ]
}

/// `m = √(τ₁² + τ₂²)` and the in-plane axis `k = (τ₂ e_a − τ₁ e_b)/m` for angles not both 0. Squares that underflow past
/// the normal doubles leave `m` zero or short and `k` infinite or off its length, though `m` itself is representable, so
/// there `m` is the hypotenuse, which squares nothing; a normal sum of squares keeps the formula as written, bit for bit.
fn sheet_axis(t1: f64, t2: f64) -> (f64, f64, f64) {
    let sum = t1 * t1 + t2 * t2;
    let m = if sum < f64::MIN_POSITIVE {
        Real::hypotenuse(t1, t2)
    } else {
        Float::sqrt(sum)
    };
    (m, t2 / m, -t1 / m)
}

/// The Gram factor of one-target Lean's columns, `√(|û₁|²|û₂|² − (û₁·û₂)²)`, taken as `|û₁ × û₂|` (Lagrange's
/// identity), which no rounding makes negative. The columns are `û₁ = (cos τ₁, 0, sin τ₁)` and
/// `û₂ = (0, cos τ₂, sin τ₂)` in `(a, b, d_X)`, so the cross product's components are `−û₁[d]û₂[b]`, `−û₁[a]û₂[d]` and
/// `û₁[a]û₂[b]`.
fn gram([u1, u2]: [[f64; 4]; 2]) -> f64 {
    let x = u1[2] * u2[1];
    let y = u1[0] * u2[2];
    let z = u1[0] * u2[1];
    Float::sqrt(x * x + y * y + z * z)
}

/// One-target Lean's unit normal `t̂ = (û₁ × û₂)/|û₁ × û₂|` in `(a, b, d_X, d_Y)`, its sign toward `+e_X`:
/// the cross product's components as [`gram`] forms them, divided by [`gram`]'s length, and negated where the `e_X`
/// entry is negative. The columns must not be the rank-losing corner, where the length is no frame's.
fn lean_normal(columns: [[f64; 4]; 2]) -> [f64; 4] {
    let [u1, u2] = columns;
    let cross = [-(u1[2] * u2[1]), -(u1[0] * u2[2]), u1[0] * u2[1]];
    let length = gram(columns);
    let flip = cross[2] < 0.0;
    let unit = |x: f64| if flip { -x / length } else { x / length };
    [unit(cross[0]), unit(cross[1]), unit(cross[2]), 0.0]
}

/// A share of an area statistic: `part` of `total`, undefined (`None`) where the total is 0, never 0.
#[inline]
pub fn share(part: f64, total: f64) -> Option<f64> {
    if total == 0.0 {
        None
    } else {
        Some(part / total)
    }
}

// ── The latent chart: the basis edit ──────────────────────────────────────────────────────────────────────────────────

/// A latent view's untilted frame, as the GUI's `View` holds it: the axes `e_a`, `e_b`, the rotation `γ` (radians) and
/// the zoom's scale `σ`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatentFrame {
    /// The horizontal axis's latent index `a`.
    pub a: u32,
    /// The vertical axis's latent index `b`.
    pub b: u32,
    /// The scale `σ`.
    pub scale: f64,
    /// The rotation `γ`, in radians.
    pub gamma: f64,
}

impl LatentFrame {
    /// Whether the latent dimension `k` is a hidden coordinate of the frame: one of the six off its axes.
    #[inline]
    pub fn hidden(&self, k: u32) -> bool {
        k < 8 && k != self.a && k != self.b
    }

    /// The latent chart sliced along the hidden dimension `k` to `value`: `z₀`'s component `k` set, nothing else; `None`
    /// where `k` is not hidden.
    pub fn sliced(&self, chart: &Latent<f64>, k: u32, value: f64) -> Option<Latent<f64>> {
        self.hidden(k).then(|| {
            let mut z0 = chart.z0;
            z0[k as usize] = value;
            Latent { z0, ..*chart }
        })
    }
}

/// The tilted basis `(q₁, q₂)` of a latent view (the basis edit): `û₁ = R e_a`, `û₂ = R e_b` placed on
/// `e_a`, `e_b` and the targets, then `q₁ = σ(cos γ û₁ + sin γ û₂)` and `q₂ = σ(cos γ û₂ − sin γ û₁)`, as the GUI's
/// `View::basis`. `None` where a target is not one of the frame's hidden dimensions.
pub fn latent_basis(frame: &LatentFrame, spec: &TiltSpec) -> Option<([f64; 8], [f64; 8])> {
    if !(frame.hidden(spec.x)
        && frame.hidden(spec.y)
        && frame.a < 8
        && frame.b < 8
        && frame.a != frame.b)
    {
        return None;
    }
    let place = |c: [f64; 4]| {
        let mut u = [0.0; 8];
        u[frame.a as usize] += c[0];
        u[frame.b as usize] += c[1];
        u[spec.x as usize] += c[2];
        u[spec.y as usize] += c[3];
        u
    };
    let [c1, c2] = spec.columns();
    let (u1, u2) = (place(c1), place(c2));
    let (sg, cg) = Real::sine_cosine(frame.gamma);
    let s = frame.scale;
    let mut q1 = [0.0; 8];
    let mut q2 = [0.0; 8];
    for i in 0..8 {
        q1[i] = u1[i] * cg * s + sg * s * u2[i];
        q2[i] = u2[i] * cg * s + -sg * s * u1[i];
    }
    Some((q1, q2))
}
