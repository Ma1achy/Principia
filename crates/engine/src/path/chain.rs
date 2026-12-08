//! A chain of tilts: a saved curved chart tilted again, saved again, tilted again (`R·R′·R″`).
//!
//! **The chain** ([`Chain`]). A saved curved chart is its parent under a tilt about a centre. Tilted again, its own
//! window is the plane the new tilt turns, and its hidden coordinates are the parent's, except that a hidden coordinate
//! the saved tilt turned into is no longer the parent's `e_X`: it is where that tilt sends an offset on `X`, `R·e_X`
//! ([`TiltSpec::inputs`]), a direction with in-plane components. So each level is a linear map `F` on the space
//! `(a, b, four hidden slots)`, in the slider units of its targets: `F·e_a`, `F·e_b` are the tilt's columns, `F·e_X`,
//! `F·e_Y` its [`TiltSpec::inputs`], every other slot the identity. A window point goes through the last level, lands on a
//! point of the saved chart's window, goes through the one before, and so on to the parent's point: `z ← C′ + F·(z − C)`
//! with `C` the level's pivot, which is `R·(R′·(ũ, ṽ, 0))` where the pivots are the origin. Don't add a later level's
//! offset on a shared target beside the earlier one's: it goes through `R`, and a sum on the coordinate is wrong by the
//! turn. One [`Shift`] carries the offsets, on at most four distinct hidden coordinates; a chain that reaches a fifth is
//! refused, in words ([`Chain::new`]). An untilted level is the identity and is left out, so one tilt places a pixel as
//! [`Pivoted`] does, bit for bit.
//!
//! **What a chain refuses.** A level at Lean's rank-losing corner has no frame to tilt again, and a Lean each axis tilt
//! with one target and both angles set has a skewed pair, so its `X` has no orthonormal frame either; tilting either again
//! into its own target is refused, in words. Tilted again into another coordinate, neither needs a frame.
//!
//! **Area weight and the ray-degenerate flag.** The composed map takes the window's two directions to
//! `m_u = F₁⋯F_n·e_a`, `m_v = F₁⋯F_n·e_b`. The pixel's weight is `|m_u × m_v|`, the root of the sum of squared 2×2 minors
//! (Lagrange's identity, which no rounding makes negative). It is 0, and the chain `ray-degenerate`, exactly where every
//! minor is exactly 0. That is decided on the stored angles, never by a tolerance: a closed form's structural zeros
//! (`cos 90°`, `sin 0°`, `sin 180°`) are set to 0 before the minors are formed ([`snapped`]), so a level at Lean's corner
//! sends both columns along one line and every minor vanishes whatever the levels beside it do. Don't read `cos(90°)` as
//! it computes (6e−17): the corner would then weigh a rounding error, not 0. One tilt answers with
//! [`TiltSpec::area_weight`] itself, so the single case is today's, bit for bit.
//!
//! **Repeats.** A repeat past a period of the parent's `a` or `b` is the same system only where the move leaves every
//! hidden offset unchanged: the axis's unit vector lies in the composed plane ([`Chain::normal_zero`]). With the axis's
//! row removed, the two columns must have rank at most 1: all their 2×2 minors vanish. Minors that vanish only by
//! cancellation of two different roundings are not found, so a chain never claims a repeat it cannot show exactly: the
//! pixel is its own system and is counted. A repeat along `b` alone is `t`'s period, the strip of [`TiltSpec::strip`].
//! A slanted lattice, neither axis alone repeating, is folded only for one tilt, whose angles decide it exactly; a chain
//! leaves such pixels unfolded and counted.
//!
//! The view's own tilt is the last level of a saved chart's chain ([`Chain::of_view`]); saving the view again appends it
//! ([`Segment::save_view_again`]).

use kernel::chart::hidden::Shift;
use kernel::chart::shape_sphere::{pixel_centre, PixelCount};
use kernel::chart::{ShapeMap, ShapeSphere, SystemImage};
use kernel::generated::constants::{TILT_HALF_TURN, TILT_RIGHT_ANGLE};

use super::lock::Pivoted;
use super::saved::{Level, Saved};
use super::tilt::{Strip, TiltSpec};
use super::{Map, PathError, Segment, View};
use crate::contract::sim_config::TiltMap;

/// The refusal of a chain that reaches more than four hidden coordinates.
const TOO_WIDE: &str =
    "a chain of tilts reaches more than four hidden coordinates: untilt one level first";

/// The refusal of a later tilt into a coordinate a level at Lean's rank-losing corner turned: it has no frame.
const NO_FRAME_CORNER: &str =
    "a level at the rank-losing corner has no frame to tilt again into its own target: untilt it first";

/// The refusal of a later tilt into the target of a Lean each axis level with one target and both angles set.
const NO_FRAME_SKEWED: &str =
    "a Lean each axis level with one target and both angles set has a skewed pair: tilting it again into its own target is not built";

/// The refusal of a chain whose levels give one hidden coordinate two slider spans.
const SPAN_CLASH: &str = "two levels of a chain give one hidden coordinate different slider spans";

/// One tilt of a chain: the stored tilt, the pivot it turns about and the targets' slider spans.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    /// The stored tilt.
    pub spec: TiltSpec,
    /// The pivot's window point.
    pub at: [f64; 2],
    /// The chart point the pivot is placed at.
    pub point: [f64; 2],
    /// The hidden offsets the pivot is placed at.
    pub d0: [f64; 2],
    /// The targets' slider spans.
    pub span: [f64; 2],
}

impl Link {
    /// A saved level: its tilt turns about its own centre with no offset.
    pub fn saved(l: &Level) -> Self {
        Link {
            spec: l.tilt,
            at: l.centre,
            point: l.centre,
            d0: [-0.0, -0.0],
            span: l.span,
        }
    }

    fn pivoted(&self) -> Pivoted {
        Pivoted::new(&self.spec, self.at, self.point, self.d0, self.span)
    }
}

/// How a pixel of a chain over the shape sphere counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixel {
    /// Its own system, counted.
    System,
    /// On the exponential map's `r = π`: the one system `−n₀`, counted once for all such pixels.
    Antipode,
    /// Past the square along an axis that repeats: the same system as a pixel inside, not counted.
    Repeat,
    /// Past the exponential map's `r = π`: the domain's end.
    DomainEnd,
}

/// Whether the chart repeats a pixel past the square on `axis` as the same system: the spherical map wraps `s` and
/// crosses the pole in `t`; the exponential map's cap is counted by its own rule ([`ShapeSphere::exp_pixel`]).
fn axis_repeats(map: ShapeMap, _axis: usize) -> bool {
    map == ShapeMap::Spherical
}

/// A level as a linear map on `(a, b, four hidden slots)`: `0..6` columns of six rows.
type Frame = [[f64; 6]; 6];

/// The identity frame.
fn identity() -> Frame {
    std::array::from_fn(|c| std::array::from_fn(|r| if r == c { 1.0 } else { 0.0 }))
}

/// `F·x`.
fn apply(f: &Frame, x: &[f64; 6]) -> [f64; 6] {
    std::array::from_fn(|r| (0..6).map(|c| f[c][r] * x[c]).sum())
}

/// `F·G`: `G` first.
fn compose(f: &Frame, g: &Frame) -> Frame {
    std::array::from_fn(|c| apply(f, &g[c]))
}

/// A chain of tilts, outermost (on the parent) first, untilted levels left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    tilts: Vec<Link>,
    /// The hidden coordinates the offsets land on, in first-appearance order; `u32::MAX` where unused.
    slots: [u32; 4],
    /// The slots' slider spans.
    spans: [f64; 4],
    /// Each level's map as it computes, and with its structural zeros set to 0.
    frames: Vec<(Frame, Frame)>,
}

/// `t` is exactly one of `0`, `±180` (a sine's zeros) when `sin`, else exactly `±90` (a cosine's), in degrees.
fn zero_of(t: f64, sin: bool) -> bool {
    if sin {
        t == 0.0 || t.abs() == TILT_HALF_TURN
    } else {
        t.abs() == TILT_RIGHT_ANGLE
    }
}

/// The columns and the images of `e_X`, `e_Y` of `spec`, with each closed form's structural zeros set to 0 where
/// `snap` (the module's note). Tip as sheet with one target and both angles set is a rotation whose entries have no
/// such zeros, and stays as it computes.
fn snapped(spec: &TiltSpec, snap: bool) -> ([[f64; 4]; 2], Option<[[f64; 4]; 2]>) {
    let mut c = spec.columns();
    let mut i = spec.inputs();
    let rotation =
        spec.map == TiltMap::Sheet && !spec.two_targets() && spec.tau1 != 0.0 && spec.tau2 != 0.0;
    let both_one_target = !spec.two_targets() && spec.tau1 != 0.0 && spec.tau2 != 0.0;
    if snap && !rotation {
        let hidden = if spec.two_targets() { 3 } else { 2 };
        let (z1c, z1s) = (zero_of(spec.tau1, false), zero_of(spec.tau1, true));
        let (z2c, z2s) = (zero_of(spec.tau2, false), zero_of(spec.tau2, true));
        if z1c {
            c[0][0] = 0.0;
        }
        if z1s {
            c[0][2] = 0.0;
        }
        if z2c {
            c[1][1] = 0.0;
        }
        if z2s {
            c[1][hidden] = 0.0;
        }
        if let Some(i) = i.as_mut().filter(|_| !both_one_target) {
            // `R·e_X` is `(−sin τ₁, 0, cos τ₁, 0)` for τ₁'s turn or the one angle set, `(0, −sin τ₂, 0, cos τ₂)` for τ₂'s
            // with two targets, `(0, −sin τ₂, cos τ₂, 0)` for the lone τ₂.
            let on_two = spec.two_targets();
            if spec.tau2 == 0.0 || on_two {
                (i[0][0], i[0][2]) = (
                    if z1s { 0.0 } else { i[0][0] },
                    if z1c { 0.0 } else { i[0][2] },
                );
            } else {
                (i[0][1], i[0][2]) = (
                    if z2s { 0.0 } else { i[0][1] },
                    if z2c { 0.0 } else { i[0][2] },
                );
            }
            if on_two {
                (i[1][1], i[1][3]) = (
                    if z2s { 0.0 } else { i[1][1] },
                    if z2c { 0.0 } else { i[1][3] },
                );
            }
        }
    }
    (c, i)
}

/// The root of the sum of squared 2×2 minors of the columns `m_u`, `m_v`: `|m_u × m_v|`.
fn gram(m: &[[f64; 6]; 2]) -> f64 {
    let mut sum = 0.0;
    for i in 0..6 {
        for j in (i + 1)..6 {
            let minor = m[0][i] * m[1][j] - m[0][j] * m[1][i];
            sum += minor * minor;
        }
    }
    sum.sqrt()
}

impl Chain {
    /// The chain of `links`, outermost first; refused where its tilted levels reach more than four distinct hidden
    /// coordinates, give one coordinate two slider spans, or tilt a level with no orthonormal frame again into its own
    /// target (the module's note).
    pub fn new(links: &[Link]) -> Result<Self, PathError> {
        let kept: Vec<Link> = links
            .iter()
            .filter(|l| !l.spec.untilted())
            .copied()
            .collect();
        let mut slots = [u32::MAX; 4];
        let mut spans = [f64::NAN; 4];
        let mut take = |k: u32, span: f64| -> Result<(), PathError> {
            for (slot, s) in slots.iter_mut().zip(&mut spans) {
                if *slot == k {
                    return (s.to_bits() == span.to_bits())
                        .then_some(())
                        .ok_or(PathError::Refused(SPAN_CLASH));
                }
                if *slot == u32::MAX {
                    (*slot, *s) = (k, span);
                    return Ok(());
                }
            }
            Err(PathError::Refused(TOO_WIDE))
        };
        for l in &kept {
            take(l.spec.x, l.span[0])?;
            if l.spec.two_targets() {
                take(l.spec.y, l.span[1])?;
            }
        }
        let slot = |k: u32| 2 + slots.iter().position(|s| *s == k).unwrap_or(0);
        let mut frames = Vec::new();
        for (n, l) in kept.iter().enumerate() {
            let later = |k: u32| {
                kept[n + 1..]
                    .iter()
                    .any(|m| m.spec.x == k || (m.spec.two_targets() && m.spec.y == k))
            };
            let (x, y) = (l.spec.x, l.spec.y);
            let two = l.spec.two_targets();
            let needs = later(x) || (two && later(y));
            if needs && l.spec.rank_loss() {
                return Err(PathError::Refused(NO_FRAME_CORNER));
            }
            if needs
                && l.spec.map == TiltMap::Lean
                && !two
                && l.spec.tau1 != 0.0
                && l.spec.tau2 != 0.0
            {
                return Err(PathError::Refused(NO_FRAME_SKEWED));
            }
            let mut pair = [identity(), identity()];
            for (which, snap) in [false, true].into_iter().enumerate() {
                let (c, i) = snapped(&l.spec, snap);
                let f = &mut pair[which];
                let mut put = |col: usize, v: [f64; 4]| {
                    f[col] = [0.0; 6];
                    f[col][0] = v[0];
                    f[col][1] = v[1];
                    f[col][slot(x)] += v[2];
                    if two {
                        f[col][slot(y)] += v[3];
                    }
                };
                put(0, c[0]);
                put(1, c[1]);
                if needs {
                    let i = i.ok_or(PathError::Refused(NO_FRAME_CORNER))?;
                    put(slot(x), i[0]);
                    if two {
                        put(slot(y), i[1]);
                    }
                }
            }
            let [f, g] = pair;
            frames.push((f, g));
        }
        Ok(Chain {
            tilts: kept,
            slots,
            spans,
            frames,
        })
    }

    /// The chain a view shows: a saved curved chart's levels, then the view's own tilt about its pivot; a kernel
    /// map's tilt alone. [`PathError::WrongMap`] elsewhere.
    pub fn of_view(view: &View) -> Result<Self, PathError> {
        let mut links = match &view.map {
            Map::Saved(saved) => match **saved {
                Saved::Curved(c) => c.levels().iter().map(Link::saved).collect(),
                Saved::Oblique(_) => return Err(PathError::WrongMap),
            },
            Map::Kernel(_) => Vec::new(),
            Map::Latent | Map::Blend(_) => return Err(PathError::WrongMap),
        };
        if let Some(tilt) = view.tilt.filter(|t| !t.spec().untilted()) {
            let (at, point, d0) = view.placement()?.pivot();
            links.push(Link {
                spec: tilt.spec(),
                at,
                point,
                d0,
                span: tilt.span,
            });
        }
        Chain::new(&links)
    }

    /// How many tilted levels the chain has.
    pub fn len(&self) -> usize {
        self.tilts.len()
    }

    /// Whether every level is untilted: the parent's own placement.
    pub fn is_empty(&self) -> bool {
        self.tilts.is_empty()
    }

    /// The chart point and the hidden offsets the chain places the window point `(u, v)` at (the module's note). One
    /// level is [`Pivoted::place`]'s own.
    pub fn place(&self, u: f64, v: f64) -> ([f64; 2], Shift<f64>) {
        let slot = |k: u32| self.slots.iter().position(|s| *s == k).unwrap_or(0);
        if let [l] = self.tilts.as_slice() {
            let placed = l.pivoted().place(u, v);
            let mut d = [0.0; 4];
            d[slot(l.spec.x)] = placed.offsets[0];
            if l.spec.two_targets() {
                d[slot(l.spec.y)] = placed.offsets[1];
            }
            return (placed.point, Shift::new(self.slots, d));
        }
        let mut z = [u, v, 0.0, 0.0, 0.0, 0.0];
        for (l, (f, _)) in self.tilts.iter().zip(&self.frames).rev() {
            let from = [l.at[0], l.at[1], 0.0, 0.0, 0.0, 0.0];
            let rel: [f64; 6] = std::array::from_fn(|r| z[r] - from[r]);
            let turned = apply(f, &rel);
            z = std::array::from_fn(|r| turned[r]);
            z[0] += l.point[0];
            z[1] += l.point[1];
            for (k, id) in [l.spec.x, l.spec.y].into_iter().enumerate() {
                let d0 = l.d0[k];
                if d0 != 0.0 && (k == 0 || l.spec.two_targets()) {
                    z[2 + slot(id)] += d0 / l.span[k];
                }
            }
        }
        let d = std::array::from_fn(|k| z[2 + k] * self.spans[k]);
        ([z[0], z[1]], Shift::new(self.slots, d))
    }

    /// The composed columns `m_u`, `m_v` in `(a, b, slot₀…slot₃)`, the hidden rows in the targets' slider units.
    fn columns(&self) -> [[f64; 6]; 2] {
        let total = self
            .frames
            .iter()
            .fold(identity(), |acc, (_, snapped)| compose(&acc, snapped));
        [total[0], total[1]]
    }

    /// Each pixel's area weight (the module's note): one tilt's own, 1 for none, else `|m_u × m_v|`.
    pub fn area_weight(&self) -> f64 {
        match self.tilts.as_slice() {
            [] => 1.0,
            [one] => one.spec.area_weight(),
            _ => gram(&self.columns()),
        }
    }

    /// Whether the chain's window maps onto a line of systems, so that every pixel's weight is 0.
    pub fn ray_degenerate(&self) -> bool {
        self.area_weight() == 0.0
    }

    /// The chain's `system_image`: `ray-degenerate` where it loses rank, else the parent's `untilted`.
    pub fn system_image(&self, untilted: SystemImage) -> SystemImage {
        if self.ray_degenerate() {
            SystemImage::RayDegenerate
        } else {
            untilted
        }
    }

    /// `[N_a = 0, N_b = 0]`: whether a repeat along the parent's `a`, or `b`, leaves every hidden offset unchanged, so
    /// that it is the same system (the module's note). One tilt's is decided on its stored angles
    /// ([`TiltSpec::normal_zero`]).
    pub fn normal_zero(&self) -> [bool; 2] {
        match self.tilts.as_slice() {
            [] => [true, true],
            [one] => one.spec.normal_zero(),
            _ if self.ray_degenerate() => [false, false],
            _ => {
                let m = self.columns();
                [0, 1].map(|axis| {
                    let rest: Vec<usize> = (0..6).filter(|r| *r != axis).collect();
                    rest.iter().enumerate().all(|(n, &i)| {
                        rest[n + 1..]
                            .iter()
                            .all(|&j| m[0][i] * m[1][j] - m[0][j] * m[1][i] == 0.0)
                    })
                })
            }
        }
    }

    /// The canonical strip of the repeats: one tilt's ([`TiltSpec::strip`]); for a chain only `t`'s period, where
    /// `N_b = 0` alone, and none otherwise (the module's note).
    pub fn strip(&self) -> Option<Strip> {
        match self.tilts.as_slice() {
            [] => None,
            [one] => one.spec.strip(),
            _ => {
                let [na, nb] = self.normal_zero();
                (!na && nb).then_some(Strip {
                    dir: [0.0, 1.0],
                    half: 1.0,
                })
            }
        }
    }

    /// How the pixel at the window point `(u, v)` counts on the shape sphere `chart`. The exponential map counts by its
    /// own rule at the placed point ([`ShapeSphere::exp_pixel`]); the spherical map is the whole sphere over `[0,1]²`,
    /// each pixel inside its own system, a pixel past the square a repeat where every axis it crosses repeats
    /// ([`Chain::normal_zero`]), and otherwise its own system, counted.
    pub fn pixel(&self, chart: &ShapeSphere<f64>, u: f64, v: f64) -> Pixel {
        let ([a, b], _) = self.place(u, v);
        match chart.map {
            ShapeMap::Exponential => match chart.exp_pixel(a, b) {
                PixelCount::System => Pixel::System,
                PixelCount::Antipode => Pixel::Antipode,
                PixelCount::DomainEnd => Pixel::DomainEnd,
            },
            ShapeMap::Spherical => {
                let outside = [!(0.0..=1.0).contains(&a), !(0.0..=1.0).contains(&b)];
                let repeats = self.normal_zero();
                let crossed = outside.iter().any(|o| *o);
                if crossed
                    && (0..2).all(|i| !outside[i] || (repeats[i] && axis_repeats(chart.map, i)))
                {
                    Pixel::Repeat
                } else {
                    Pixel::System
                }
            }
        }
    }

    /// The counted total over the `nx` × `ny` pixels of the window `[0,1]²`, each at its centre: one per
    /// [`Pixel::System`], plus one where any pixel is an [`Pixel::Antipode`].
    pub fn counted_total(&self, chart: &ShapeSphere<f64>, nx: u32, ny: u32) -> u64 {
        let mut total = 0u64;
        let mut antipode = false;
        for j in 0..ny {
            for i in 0..nx {
                match self.pixel(chart, pixel_centre(i, nx), pixel_centre(j, ny)) {
                    Pixel::System => total += 1,
                    Pixel::Antipode => antipode = true,
                    Pixel::Repeat | Pixel::DomainEnd => {}
                }
            }
        }
        total + u64::from(antipode)
    }
}

impl Segment {
    /// Save view as chart of a saved curved chart tilted again: its chain `R·R′`, the view's own tilt `R′` appended as
    /// the next level, about the pivot's own point. The same pixels, another map: reopened at zero tilt it decodes the
    /// view bit for bit. Refused where the chain is full, the view holds no tilt,
    /// or its pivot sits off its own point or holds an offset (untilt it first, as [`Segment::save_view_curved`]).
    pub fn save_view_again(a: &View) -> Result<Self, PathError> {
        let Map::Saved(saved) = &a.map else {
            return Err(PathError::WrongMap);
        };
        let Saved::Curved(curved) = **saved else {
            return Err(PathError::WrongMap);
        };
        let tilt = a
            .tilt
            .filter(|t| !t.spec().untilted())
            .ok_or(PathError::Refused("the view holds no tilt to save"))?;
        let (at, point, d0) = a.placement()?.pivot();
        let about_own_point = at.map(f64::to_bits) == point.map(f64::to_bits);
        if !about_own_point || d0.iter().any(|d| *d != 0.0) {
            return Err(PathError::NotBuilt(
                "Save view as chart of a view pivoted off its own point: untilt it first",
            ));
        }
        let again = curved
            .saved_again(Level {
                tilt: tilt.spec(),
                centre: at,
                span: tilt.span,
            })
            .ok_or(PathError::Refused(
                "a saved chart holds no more later tilts: its chain is full",
            ))?;
        // Refuse a chain the placement cannot carry before it is saved, never on reopening.
        Chain::new(&again.levels().iter().map(Link::saved).collect::<Vec<_>>())?;
        Ok(Self::committed(a, Saved::Curved(again)))
    }
}
