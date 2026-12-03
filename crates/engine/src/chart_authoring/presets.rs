//! Each paper's frame as a preset over the registry (composition design § 20): a pair of registered axes, the frame's map
//! onto the third-body plane `(ξ, η)` (§ 8.8's ratio form: affine for most, a Möbius map for Breen's, § 8.3's side
//! ratios for Parischewsky's), the mask that cuts the paper's domain, and the symmetry filter's declaration.
//!
//! **Directions.** [`PaperFrame::inverse`] reads a point in the paper's own coordinates onto the plane (what an import
//! does); [`PaperFrame::forward`] writes a plane point in the paper's coordinates (what the chart's axes show). The
//! maps are rational (and one square root), so they run at any float: f64 and f32 alike.
//!
//! **Not built, and why** (each target that needs one reads "not scored" with the gap named):
//! - Tanikawa `D₁₁`: the printed frame has bodies 2, 3 at `(∓½, 0)` and body 1 at `(x, y)`, and whether `D₁₁` is the
//!   paper's or the mirror is open.
//! - Tanikawa–Mikkola's fixed-`k` chart, Hristov's `(px, py)`, Martynova's `(k, φ)`, Boyd & McMillan, Hut, Heggie & Sweatman's
//!   full setup, Hénon's `A` and the L/M/A/H boundaries: the paper's definition is not held or not read.
//! - The polar and log-polar pairs about a base point (AAOS 1994a, TM-1) and Valtonen 2005's `w`: they need the polar pair
//!   on `BodyPlane` and the rotating family's papers, not committed.
//!
//! Each preset's home values (base point, centre, window) are the saved view's: the view reads 1× and zoom is relative.
//!
//! The plan is unclear here; chose to print Breen's pole as `(1, 0)`, where the printed formula's denominator vanishes
//! (`x₂ = x₁`), because `(−½, 0)` (`x₂ = x₃`) maps to the finite `(½, 0)`.

use kernel::chart::Float;

/// The registered pair a frame is a preset of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
    /// The third body's position against the other two at `(∓½, 0)`.
    ThirdBody,
    /// A body's position in the centre-of-mass frame (Breen's `(a, b)`).
    BodyPlane,
    /// Side ratios `(S₁/S₂, S₁/S₃)`, a registered closed pair under § 8.3's remap.
    SideRatios,
}

/// The frame's map between the paper's coordinates `p` and the plane's `(ξ, η)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Map {
    /// `(ξ, η) = (x, y)`.
    Identity,
    /// `(ξ, η) = (x − ½, y)`: the longest side from `(0, 0)` to `(1, 0)`.
    ShiftHalf,
    /// `(ξ, η) = (x/2, y/2)`: the longest side from `(−1, 0)` to `(1, 0)`.
    HalfScale,
    /// `ξ + iη = −(3/2)(1 + a + ib)/(a − 1 + ib)`.
    Mobius,
    /// `(ξ, η) = (Δx, √3 + Δy)/2`: side 2, the third body about the Lagrange apex.
    ApexAtSide2,
    /// `a = q/p`, `b = q`, then `ξ = (a² − b²)/2`, `η = √(a² − (ξ + ½)²)`: `η ≥ 0` only, chirality lost.
    SideRatios,
}

/// The mask that cuts the paper's domain, in the paper's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mask {
    /// The whole plane.
    None,
    /// Region D: `x ≥ 0`, `y ≥ 0`, `(x + ½)² + y² ≤ 1`.
    D,
    /// Anosova 1969's half-disc: `y ≥ 0`, `x² + y² ≤ radius²`.
    HalfDisc {
        /// The disc's radius, in the paper's units.
        radius: f64,
    },
    /// Tanikawa's `D₁₂`: `y > 0`, inside the circle about `(½, 0)`, outside that about `(−½, 0)`.
    D12,
    /// Lehto's lens: `|P| ≤ 1`, `|P − (1, 0)| ≤ 1`.
    Lens,
}

/// Anosova 1969's domain `D′`: a semicircle of radius 10 about the origin.
pub fn anosova_1969_radius() -> f64 {
    10.0
}

/// One paper's frame as a preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperFrame {
    /// The frame's short name.
    pub id: &'static str,
    /// The paper it is read from.
    pub source: &'static str,
    /// The registered pair.
    pub pair: Pair,
    /// The frame's map.
    pub map: Map,
    /// The mask, in the paper's coordinates.
    pub mask: Mask,
    /// Whether the symmetry filter is declared on (§ 10.4): every paper frame declares it.
    pub filter: bool,
    /// Where the map is undefined, in the paper's coordinates.
    pub pole: Option<[f64; 2]>,
}

/// Every frame built, in the order of § 20's table.
pub fn frames() -> [PaperFrame; 8] {
    [
        PaperFrame {
            id: "agekyan_anosova",
            source: "Agekyan & Anosova 1968, Table 1",
            pair: Pair::ThirdBody,
            map: Map::Identity,
            mask: Mask::D,
            filter: true,
            pole: None,
        },
        PaperFrame {
            id: "anosova_1969",
            source: "Anosova 1969, Astrophysics 5, pp. 81-82",
            pair: Pair::ThirdBody,
            map: Map::Identity,
            mask: Mask::HalfDisc {
                radius: anosova_1969_radius(),
            },
            filter: true,
            pole: None,
        },
        PaperFrame {
            id: "tanikawa_d12",
            source: "Tanikawa & Mikkola 2008, Fig. 3 right",
            pair: Pair::ThirdBody,
            map: Map::Identity,
            mask: Mask::D12,
            filter: true,
            pole: None,
        },
        PaperFrame {
            id: "lehto_lens",
            source: "Lehto et al. 2008, section 2",
            pair: Pair::ThirdBody,
            map: Map::ShiftHalf,
            mask: Mask::Lens,
            filter: true,
            pole: None,
        },
        PaperFrame {
            id: "valtonen_book",
            source: "Valtonen et al. 2016, Fig. 4.1",
            pair: Pair::ThirdBody,
            map: Map::HalfScale,
            mask: Mask::None,
            filter: true,
            pole: None,
        },
        PaperFrame {
            id: "breen",
            source: "Breen et al. 2020, Fig. 1",
            pair: Pair::BodyPlane,
            map: Map::Mobius,
            mask: Mask::None,
            filter: true,
            pole: Some([1.0, 0.0]),
        },
        PaperFrame {
            id: "lagrange_apex",
            source: "Heggie 1974, Table III",
            pair: Pair::ThirdBody,
            map: Map::ApexAtSide2,
            mask: Mask::None,
            filter: true,
            pole: None,
        },
        PaperFrame {
            id: "parischewsky",
            source: "Parischewsky, Trani & Leigh 2023, sections 2-3",
            pair: Pair::SideRatios,
            map: Map::SideRatios,
            mask: Mask::None,
            filter: true,
            pole: None,
        },
    ]
}

fn two<R: Float>() -> R {
    R::one() + R::one()
}

fn half<R: Float>() -> R {
    R::one() / two::<R>()
}

fn three_halves<R: Float>() -> R {
    R::one() + half::<R>()
}

/// `√3`, the apex's height at side 1.
fn root3<R: Float>() -> R {
    (two::<R>() + R::one()).sqrt()
}

/// `u/v` for complex `u`, `v`.
fn quotient<R: Float>(u: [R; 2], v: [R; 2]) -> [R; 2] {
    let n = v[0] * v[0] + v[1] * v[1];
    [
        (u[0] * v[0] + u[1] * v[1]) / n,
        (u[1] * v[0] - u[0] * v[1]) / n,
    ]
}

impl PaperFrame {
    /// The plane point of the paper's coordinates `p`.
    pub fn inverse<R: Float>(&self, p: [R; 2]) -> [R; 2] {
        let h = half::<R>();
        match self.map {
            Map::Identity => p,
            Map::ShiftHalf => [p[0] - h, p[1]],
            Map::HalfScale => [p[0] * h, p[1] * h],
            Map::Mobius => {
                let w = quotient([R::one() + p[0], p[1]], [p[0] - R::one(), p[1]]);
                [-three_halves::<R>() * w[0], -three_halves::<R>() * w[1]]
            }
            Map::ApexAtSide2 => [p[0] * h, p[1] * h],
            Map::SideRatios => {
                let (ratio_p, q) = (p[0], p[1]);
                let (a, b) = (q / ratio_p, q);
                let xi = (a * a - b * b) * h;
                let e = a * a - (xi + h) * (xi + h);
                [xi, e.sqrt()]
            }
        }
    }

    /// The paper's coordinates of the plane point `q`.
    pub fn forward<R: Float>(&self, q: [R; 2]) -> [R; 2] {
        let h = half::<R>();
        match self.map {
            Map::Identity => q,
            Map::ShiftHalf => [q[0] + h, q[1]],
            Map::HalfScale => [q[0] * two::<R>(), q[1] * two::<R>()],
            Map::Mobius => {
                let c = three_halves::<R>();
                quotient([q[0] - c, q[1]], [q[0] + c, q[1]])
            }
            Map::ApexAtSide2 => [q[0] * two::<R>(), q[1] * two::<R>()],
            Map::SideRatios => {
                let a = ((q[0] + h) * (q[0] + h) + q[1] * q[1]).sqrt();
                let b = ((q[0] - h) * (q[0] - h) + q[1] * q[1]).sqrt();
                [b / a, b]
            }
        }
    }

    /// Whether the paper's point `p` lies in the frame's mask.
    pub fn contains(&self, p: [f64; 2]) -> bool {
        let [x, y] = p;
        let d2 = |cx: f64| (x - cx) * (x - cx) + y * y;
        match self.mask {
            Mask::None => true,
            Mask::D => x >= 0.0 && y >= 0.0 && d2(-0.5) <= 1.0,
            Mask::HalfDisc { radius } => y >= 0.0 && d2(0.0) <= radius * radius,
            Mask::D12 => y > 0.0 && d2(0.5) <= 1.0 && d2(-0.5) > 1.0,
            Mask::Lens => d2(0.0) <= 1.0 && d2(1.0) <= 1.0,
        }
    }

    /// Whether the plane offset `offset` of a row from its base point is below the float's resolution `eps` at
    /// `scale`: a CPU batch rounds once to that float, so such a chart would integrate one start. The row then carries
    /// the label `offset below float resolution`, not a tolerance. A zero offset is the base point itself.
    pub fn offset_below_resolution(offset: f64, scale: f64, eps: f64) -> bool {
        offset != 0.0 && offset.abs() < eps * scale
    }

    /// The Lagrange apex's plane height at side 2, `√3/2`, and the paper's apex height at side 2, `√3`, as the paper
    /// enters it.
    pub fn apex_height<R: Float>() -> R {
        root3::<R>() * half::<R>()
    }
}
