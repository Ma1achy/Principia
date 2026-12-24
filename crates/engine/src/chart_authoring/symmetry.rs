//! The symmetry filter's maths (design `principia_chart_composition.md` § 10.4): which pixels of a view are the
//! symmetry image of a start that is also shown, so a display can draw them transparent. Display only: nothing here
//! takes a payload, a sim key or a statistic, so none can change.
//!
//! **Declared per chart, extensible.** A chart's list of [`Symmetry`] entries ([`Declaration`]) is the only thing the
//! filter reads of a chart's symmetries: a new entry is a new [`Symmetry`] value, with no change to the filter. An entry
//! is a map on states (`g`) and a map on the fields of a pixel; the entries are involutions.
//!
//! **The partner check** ([`partners`]). For a chart point `u`: form `g·D(φ(u))`, take it through signed `C`
//! ([`canon::canonicalise`], no mirror step), find where the chart shows it with the chart's own axis inverse
//! ([`Frame::locate`], never the contract's `C` or `Enc`, whose mirror would make every pixel its own partner), and keep
//! a point `u'` only if it is in the chart's domain and signed `C` of `D(φ(u'))` is signed `C` of `g·D(φ(u))` within the
//! tolerance. So a symmetry the chart breaks (fixed velocities that are not their own mirror image, unequal masses under
//! a swap) has no partner and blanks nothing, and a partner outside the view but inside the domain still counts.
//!
//! **The canonical representative.** A pixel's orbit is the closure of its point under the declared symmetries, each
//! hop through the partner check. A point `u` is blank iff it is not the greatest member of its orbit in the order
//! on chart points `(v, u)` of the frame's own window coordinates, row `v` first and then column `u` (rows are found first, and coordinates
//! within `distinct` of the next in sorted order share a row): not a pixel index,
//! so pan, zoom and the picture's size do not change it. The greatest member of each orbit is kept; an orbit of more than two
//! members, and a fold's several points, are covered; a self-partner (a member within `distinct` of `u`) is the same
//! point and is kept.

use kernel::canon;
use kernel::chart::burrau_acute::{decode_delta_m, decode_theta_k_lz, decode_theta_lz};
use kernel::chart::side_ratio::ratios_of;
use kernel::chart::third_body::{plane_at, ThirdBody};
use kernel::chart::{
    BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, Chart, ChartDecode, ShapeSphere, SideRatio,
    ValidationResult,
};
use kernel::decode::Ic;
use kernel::encode::by_kind::{invariants, warp_inverse};
use kernel::encode::curve::closed_form;
use kernel::encode::place::{blocks, Place, Settings};
use kernel::generated::links::Defaults;
use kernel::shape::shape;

use crate::path::blend::{Blend, Leaves, Pixel};

/// The fields of one pixel the filter reads: an outcome code, a body-indexed outcome (the escaper, the binary pair's
/// member), and a signed field. Under a swap the body index is permuted and the rest equal; under the mirror the signed
/// field flips and the rest are equal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fields {
    /// An outcome code, equal under every symmetry.
    pub outcome: u32,
    /// A body-indexed outcome: permuted by a swap.
    pub body: u8,
    /// A signed field: flipped by the mirror.
    pub signed: f64,
}

/// One declared symmetry.
#[derive(Clone, Copy, Debug)]
pub struct Symmetry {
    /// Its name, in the legend.
    pub name: &'static str,
    /// The image of a state.
    pub image: fn(&Ic<f64>) -> Ic<f64>,
    /// The image of a pixel's fields.
    pub fields: fn(Fields) -> Fields,
}

fn mirror_image(ic: &Ic<f64>) -> Ic<f64> {
    Ic {
        m: ic.m,
        r: ic.r.map(|r| [r[0], -r[1]]),
        p: ic.p.map(|p| [p[0], -p[1]]),
    }
}

fn swap_image<const A: usize, const B: usize>(ic: &Ic<f64>) -> Ic<f64> {
    let mut out = *ic;
    out.m.swap(A, B);
    out.r.swap(A, B);
    out.p.swap(A, B);
    out
}

fn swap_fields<const A: usize, const B: usize>(f: Fields) -> Fields {
    let body = match usize::from(f.body) {
        b if b == A => B,
        b if b == B => A,
        b => b,
    };
    Fields {
        body: body as u8,
        ..f
    }
}

/// The mirror: the whole system, positions and velocities, `(x, y) → (x, −y)`.
pub const MIRROR: Symmetry = Symmetry {
    name: "mirror",
    image: mirror_image,
    fields: |f| Fields {
        signed: -f.signed,
        ..f
    },
};
/// The body-label swap of bodies 0 and 1.
pub fn swap_01() -> Symmetry {
    Symmetry {
        name: "swap 0-1",
        image: swap_image::<0, 1>,
        fields: swap_fields::<0, 1>,
    }
}
/// The body-label swap of bodies 0 and 2.
pub fn swap_02() -> Symmetry {
    Symmetry {
        name: "swap 0-2",
        image: swap_image::<0, 2>,
        fields: swap_fields::<0, 2>,
    }
}
/// The body-label swap of bodies 1 and 2.
pub fn swap_12() -> Symmetry {
    Symmetry {
        name: "swap 1-2",
        image: swap_image::<1, 2>,
        fields: swap_fields::<1, 2>,
    }
}

fn leg_swap_image(ic: &Ic<f64>) -> Ic<f64> {
    mirror_image(&swap_image::<1, 2>(ic))
}

/// The acute-angle Burrau charts' leg swap, `θ ↦ π/2 − θ`: bodies 1 and 2 exchanged (each mass the side opposite its
/// body, so the legs swap with them), then mirrored, since exchanging two vertices reverses the triangle's
/// orientation. Signed `C` keeps orientation, so neither [`swap_12`] nor [`MIRROR`] alone has a partner on these charts,
/// and the filter's orbit cannot compose them, the swapped state between being on no chart.
pub fn leg_swap() -> Symmetry {
    Symmetry {
        name: "leg swap",
        image: leg_swap_image,
        fields: |f| Fields {
            signed: -f.signed,
            ..swap_fields::<1, 2>(f)
        },
    }
}

/// The side-ratio plane's reflection in its diagonal, `(p, q) ↦ (q, p)`: the state map of [`leg_swap`], for its reason.
pub fn side_swap() -> Symmetry {
    Symmetry {
        name: "swap 2-3, mirrored",
        ..leg_swap()
    }
}

/// A chart's declared symmetries, off the sim key.
#[derive(Clone, Debug, Default)]
pub struct Declaration(pub Vec<Symmetry>);

impl Declaration {
    /// The third-body plane's declaration: the mirror always, and the three swaps only at equal masses and exact rest
    /// (eq. 3's near-rest start has `ẋ ≠ 0`, which the swap's turn by `π` reverses, so no swap's image is on the chart).
    pub fn third_body(chart: &ThirdBody<f64>) -> Self {
        let equal = chart.m[0] == chart.m[1] && chart.m[1] == chart.m[2];
        // -0.0 reads as not at rest: harmless, the swaps are then simply not declared.
        let rest = chart.q.iter().all(|q| q.to_bits() == 0);
        let mut list = vec![MIRROR];
        if equal && rest {
            list.extend([swap_01(), swap_02(), swap_12()]);
        }
        Declaration(list)
    }

    /// The shape sphere's declaration: the mirror; the check says where it holds.
    pub fn shape_sphere() -> Self {
        Declaration(vec![MIRROR])
    }

    /// The acute-angle Burrau charts' declaration: the leg swap, whatever the chart's parameters; the check says where it
    /// holds (a held `L_z` the mirror reverses, or a δm target unequal in bodies 1 and 2, leaves it no partner).
    pub fn burrau_acute() -> Self {
        Declaration(vec![leg_swap()])
    }
}

/// A chart, or a blend frame, as the filter reads it.
pub trait Frame {
    /// The signed state shown at the chart point `u`, `None` where nothing is shown.
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>>;
    /// The chart points that may show `state`: the chart's own axis inverses, or `place`. Not validated; `near` is the
    /// point the question comes from, a seed where the route needs one.
    fn locate(&self, state: &Ic<f64>, near: [f64; 2]) -> Vec<[f64; 2]>;
    /// Whether `u` is in the chart's domain.
    fn in_domain(&self, u: [f64; 2]) -> bool {
        u.iter().all(|x| (0.0..=1.0).contains(x))
    }
}

/// The third-body plane as a frame; `lens` restricts the domain to the lens of region D's four images.
pub struct ThirdBodyFrame {
    /// The chart.
    pub chart: ThirdBody<f64>,
    /// The domain is the lens `(|ξ| + ½)² + η² ≤ 1`, not the whole window.
    pub lens: bool,
}

impl Frame for ThirdBodyFrame {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        let ic = self.chart.decode_at::<Defaults, f64>(u[0], u[1]).ic;
        ic_finite(&ic).then_some(ic)
    }

    fn locate(&self, state: &Ic<f64>, _near: [f64; 2]) -> Vec<[f64; 2]> {
        let c = canon::canonicalise(state).ic;
        let [xi, eta] = plane_at(&c);
        let (centre, half) = (self.chart.centre, self.chart.half);
        vec![[
            (xi - (centre[0] - half[0])) / (half[0] + half[0]),
            (eta - (centre[1] - half[1])) / (half[1] + half[1]),
        ]]
    }

    fn in_domain(&self, u: [f64; 2]) -> bool {
        let inside = u.iter().all(|x| (0.0..=1.0).contains(x));
        let [xi, eta] = self.chart.point::<f64>(u[0], u[1]);
        inside && (!self.lens || (xi.abs() + 0.5).powi(2) + eta * eta <= 1.0)
    }
}

/// The spherical shape sphere over `(s, t) ∈ [0, 1]²` as a frame: its whole domain, whatever the view.
pub struct ShapeSphereFrame(pub ShapeSphere<f64>);

// `locate` reads the point back through the default spherical orientation, so it holds only for a chart that has it;
// a chart with another map, axes or phase needs its own frame.

impl Frame for ShapeSphereFrame {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        let ic = self.0.decode_at::<Defaults, f64>(u[0], u[1]).ic;
        ic_finite(&ic).then_some(ic)
    }

    fn locate(&self, state: &Ic<f64>, _near: [f64; 2]) -> Vec<[f64; 2]> {
        let c = canon::canonicalise(state).ic;
        let n = shape(c.r, c.m);
        let turn = core::f64::consts::TAU;
        let s = libm::atan2(n[1], n[0]).rem_euclid(turn) / turn;
        // Don't use `acos(n[2])`: its error grows as `ε / sin θ`, so the pole rows lose their partner at a few hundred rows.
        let t = 1.0 - libm::atan2(libm::hypot(n[0], n[1]), n[2]) / core::f64::consts::PI;
        vec![[s, t]]
    }
}

/// One of the acute-angle Burrau charts as a frame (chart_reference §4.5): its domain the unit square where the chart's
/// own validation finds a system, located by the charts' own axis inverses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BurrauAcuteFrame {
    /// `Φ_θ,K`, under the construction at the held `L_z` (0 untilted).
    ThetaK {
        /// The chart.
        chart: BurrauThetaK<f64>,
        /// The held `L_z`.
        lz: f64,
    },
    /// `Φ_θ,L_z`.
    ThetaLz(BurrauThetaLz<f64>),
    /// The δm strip.
    DeltaM(BurrauThetaDeltaM<f64>),
}

impl BurrauAcuteFrame {
    fn theta_range(&self) -> [f64; 2] {
        match self {
            BurrauAcuteFrame::ThetaK { chart, .. } => chart.theta_range,
            BurrauAcuteFrame::ThetaLz(c) => c.theta_range,
            BurrauAcuteFrame::DeltaM(c) => c.theta_range,
        }
    }
}

impl Frame for BurrauAcuteFrame {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        let ic = match self {
            BurrauAcuteFrame::ThetaK { chart, lz } => {
                decode_theta_k_lz(chart, u[0], *lz, chart.kinetic(u[1]))
                    .0
                    .ic
            }
            BurrauAcuteFrame::ThetaLz(c) => decode_theta_lz(c, u[0], u[1]).0.ic,
            BurrauAcuteFrame::DeltaM(c) => decode_delta_m(c, u[0], u[1]).ic,
        };
        ic_finite(&ic).then_some(ic)
    }

    /// `θ` off the triangle (`atan2` of its legs, the right angle at body 0), then the vertical axis's own inverse: `K`'s
    /// warp, `L_z`'s band, or the δm blend's least squares. A state that is no chart point lands somewhere the partner
    /// check refuses.
    fn locate(&self, state: &Ic<f64>, _near: [f64; 2]) -> Vec<[f64; 2]> {
        let c = canon::canonicalise(state).ic;
        let theta = closed_form(&c).theta;
        let [lo, hi] = self.theta_range();
        let u = (theta - lo) / (hi - lo);
        let inv = invariants(&c);
        let v = match self {
            BurrauAcuteFrame::ThetaK { chart, .. } => {
                warp_inverse(chart.k_max, chart.gamma_k, &inv).1
            }
            BurrauAcuteFrame::ThetaLz(chart) => {
                let width = chart.lz_max::<f64>();
                if width == 0.0 {
                    0.5
                } else {
                    (inv.lz / width + 1.0) / 2.0
                }
            }
            BurrauAcuteFrame::DeltaM(chart) => {
                let mb = chart.masses(u, 0.0);
                let dt: [f64; 3] = core::array::from_fn(|i| chart.m_target[i] - mb[i]);
                let dm: [f64; 3] = core::array::from_fn(|i| c.m[i] - mb[i]);
                let span2: f64 = dt.iter().map(|x| x * x).sum();
                if span2 == 0.0 {
                    0.0
                } else {
                    (0..3).map(|i| dm[i] * dt[i]).sum::<f64>() / span2
                }
            }
        };
        vec![[u, v]]
    }

    /// The unit square where the chart's validation finds a system: `θ` inside `(0, π/2)`, the vertical axis's
    /// constraint and the decode's layer 3.
    fn in_domain(&self, u: [f64; 2]) -> bool {
        let inside = u.iter().all(|x| (0.0..=1.0).contains(x));
        let valid = match self {
            BurrauAcuteFrame::ThetaK { chart, .. } => chart.validate(u[0], u[1]),
            BurrauAcuteFrame::ThetaLz(c) => c.validate(u[0], u[1]),
            BurrauAcuteFrame::DeltaM(c) => c.validate(u[0], u[1]),
        };
        inside && valid == ValidationResult::Valid
    }
}

/// A blend frame: decoded by the blend, located by its nearest-point route ([`BlendMap`]) from a lattice of seeds.
pub struct BlendFrame<'a, L, A, B> {
    /// The frame.
    pub blend: &'a Blend,
    /// The resolver of its leaves.
    pub leaves: &'a L,
    /// The end charts, for `s = 0` and `s = 1`.
    pub ends: (&'a A, &'a B),
    /// The central-difference step of the blend's slopes.
    pub step: f64,
    /// `place`'s settings.
    pub settings: Settings,
}

impl<L: Leaves, A: Place, B: Place> Frame for BlendFrame<'_, L, A, B> {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        match self.blend.decode(self.leaves, u) {
            Ok(Pixel::State { decoded, .. }) => ic_finite(&decoded.ic).then_some(decoded.ic),
            _ => None,
        }
    }

    fn locate(&self, state: &Ic<f64>, near: [f64; 2]) -> Vec<[f64; 2]> {
        // Seeds: the point the question comes from, then a 3 × 5 lattice of cell centres.
        let mut seeds = [near; 16];
        for (k, seed) in seeds.iter_mut().skip(1).enumerate() {
            *seed = [((k % 3) as f64 + 0.5) / 3.0, ((k / 3) as f64 + 0.5) / 5.0];
        }
        let placed = crate::blend_place::place_blend::<Defaults, _, _, _, 16>(
            self.blend,
            self.leaves,
            self.ends,
            self.step,
            state,
            &seeds,
            &self.settings,
        );
        placed.points[..placed.count].to_vec()
    }
}

fn ic_finite(ic: &Ic<f64>) -> bool {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.p.iter().flatten())
        .all(|x| x.is_finite())
}

/// The tolerances of a filter run: the caller's.
#[derive(Clone, Copy, Debug)]
pub struct Tolerances {
    /// The partner check's tolerance: signed `C` of the two states, in the nine block coordinates `place` measures in.
    pub partner: f64,
    /// Two chart points nearer than this are one point.
    pub distinct: f64,
}

/// `max |a − b|` over the nine block coordinates of two canonical states; a non-finite coordinate gives NaN, which no
/// tolerance accepts (`f64::max` would drop it and read a broken state as a match).
fn block_distance(a: &Ic<f64>, b: &Ic<f64>) -> f64 {
    blocks(a)
        .iter()
        .zip(blocks(b))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, |m: f64, d| {
            if m.is_nan() || d.is_nan() {
                f64::NAN
            } else {
                m.max(d)
            }
        })
}

/// The chart points `u'` that the symmetry `g` maps `u` to: in the domain, with signed `C` of `D(φ(u'))` equal to signed
/// `C` of `g·D(φ(u))` within the tolerance. Empty where the chart breaks the symmetry at `u`.
pub fn partners<F: Frame>(frame: &F, g: &Symmetry, u: [f64; 2], tol: &Tolerances) -> Vec<[f64; 2]> {
    let Some(state) = frame.decode(u) else {
        return Vec::new();
    };
    let image = (g.image)(&state);
    let want = canon::canonicalise(&image).ic;
    let mut found: Vec<[f64; 2]> = Vec::new();
    for v in frame.locate(&image, u) {
        let ok = frame.in_domain(v)
            && frame
                .decode(v)
                .is_some_and(|d| block_distance(&canon::canonicalise(&d).ic, &want) <= tol.partner);
        if ok && !found.iter().any(|w| same(*w, v, tol)) {
            found.push(v);
        }
    }
    found
}

/// Whether the partner relation of `g` at `u` is symmetric at the tolerance: every partner `v` of `u` has `u` among its own.
pub fn relation_symmetric<F: Frame>(
    frame: &F,
    g: &Symmetry,
    u: [f64; 2],
    tol: &Tolerances,
) -> bool {
    partners(frame, g, u, tol)
        .into_iter()
        .all(|v| partners(frame, g, v, tol).iter().any(|w| same(*w, u, tol)))
}

fn same(a: [f64; 2], b: [f64; 2], tol: &Tolerances) -> bool {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) <= tol.distinct
}

/// The index of the greatest point of `points` in the order row `v` first, then column `u`: the half `η ≥ 0`, then
/// `ξ ≥ 0`, so the filtered lens of region D is D. Rows are found first: points
/// sorted by `v` start a new row where the gap to the previous is over `distinct`, so a partner an inverse landed a
/// rounding off its image's row joins that row, and the column decides. The rows depend on the set of points, not the
/// order they are given in, so the answer is the same for every permutation: don't compare pairs with a tolerance
/// instead, which is not transitive (a chain of points each within `distinct` of the next can cycle) and then keeps
/// whichever point the fold meets last. Raw `v` breaks a tie in `u`, so equal columns do not leave the pick to the
/// input order.
pub fn greatest(points: &[[f64; 2]], tol: &Tolerances) -> usize {
    let mut by_row: Vec<usize> = (0..points.len()).collect();
    by_row.sort_by(|&a, &b| points[a][1].total_cmp(&points[b][1]));
    let mut row = vec![0usize; points.len()];
    for w in by_row.windows(2) {
        let next = points[w[1]][1] - points[w[0]][1] > tol.distinct;
        row[w[1]] = row[w[0]] + usize::from(next);
    }
    (0..points.len())
        .max_by(|&a, &b| {
            row[a]
                .cmp(&row[b])
                .then(points[a][0].total_cmp(&points[b][0]))
                .then(points[a][1].total_cmp(&points[b][1]))
        })
        .unwrap_or(0)
}

/// The orbit of `u` under the declaration, each hop through the partner check: the members with the chain of symmetry
/// indices from `u`, `u` itself first. Bounded, since a custom entry need not be a finite group.
pub fn orbit<F: Frame>(
    frame: &F,
    decl: &Declaration,
    u: [f64; 2],
    tol: &Tolerances,
    limit: usize,
) -> Vec<([f64; 2], Vec<usize>)> {
    let mut members = vec![(u, Vec::new())];
    let mut next = 0;
    while next < members.len() && members.len() < limit {
        let (at, chain) = members[next].clone();
        for (k, g) in decl.0.iter().enumerate() {
            for v in partners(frame, g, at, tol) {
                if members.len() < limit && !members.iter().any(|(w, _)| same(*w, v, tol)) {
                    let mut c = chain.clone();
                    c.push(k);
                    members.push((v, c));
                }
            }
        }
        next += 1;
    }
    members
}

/// The pixel grid of a view: `width × height` centres over the chart-point rectangle `x × y`, row by row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The chart `u` range shown.
    pub x: [f64; 2],
    /// The chart `v` range shown.
    pub y: [f64; 2],
    /// Pixels across.
    pub width: usize,
    /// Pixels down.
    pub height: usize,
}

impl View {
    /// The whole unit square.
    pub fn unit(width: usize, height: usize) -> Self {
        View {
            x: [0.0, 1.0],
            y: [0.0, 1.0],
            width,
            height,
        }
    }

    /// The chart point at pixel `k`'s centre.
    pub fn centre(&self, k: usize) -> [f64; 2] {
        let (i, j) = (k % self.width, k / self.width);
        [
            self.x[0] + (self.x[1] - self.x[0]) * (i as f64 + 0.5) / self.width as f64,
            self.y[0] + (self.y[1] - self.y[0]) * (j as f64 + 0.5) / self.height as f64,
        ]
    }

    /// The pixel whose cell holds `u`, `None` outside the view.
    pub fn pixel_of(&self, u: [f64; 2]) -> Option<usize> {
        let fx = (u[0] - self.x[0]) / (self.x[1] - self.x[0]) * self.width as f64;
        let fy = (u[1] - self.y[0]) / (self.y[1] - self.y[0]) * self.height as f64;
        let ok = fx >= 0.0 && fy >= 0.0 && fx < self.width as f64 && fy < self.height as f64;
        ok.then(|| fy as usize * self.width + fx as usize)
    }
}

/// How a blank pixel is restored from the kept one: the pixel and the chain of symmetries from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Restore {
    /// The kept pixel.
    pub from: usize,
    /// The symmetries from the kept member to this pixel, in the order the orbit reached the kept member from here.
    pub chain: Vec<usize>,
}

/// The filter's mask: which pixels are blank, and how each is restored.
#[derive(Clone, Debug)]
pub struct Mask {
    /// The view.
    pub view: View,
    /// Blank pixels, row by row.
    pub blank: Vec<bool>,
    /// For each blank pixel whose kept member is a pixel of the view, how to restore it.
    pub restore: Vec<Option<Restore>>,
    /// The declared symmetries' names, for the legend.
    pub declared: Vec<&'static str>,
    /// For each pixel, the members of its orbit that fall in a pixel of the view: the pixel and the chart point.
    /// The pixel's own point is first. [`count`] reads it, so a start is counted once whatever its orbit holds.
    pub orbit: Vec<Vec<(usize, [f64; 2])>>,
    /// The tolerances the mask was built with.
    pub tolerances: Tolerances,
}

impl Mask {
    /// The mask of `view` on `frame` under `decl`.
    pub fn build<F: Frame>(frame: &F, decl: &Declaration, view: View, tol: &Tolerances) -> Mask {
        let n = view.width * view.height;
        let mut blank = vec![false; n];
        let mut restore = vec![None; n];
        let mut in_view = Vec::with_capacity(n);
        let limit = 4 * (decl.0.len() + 1) * (decl.0.len() + 1);
        for k in 0..n {
            let u = view.centre(k);
            let members = orbit(frame, decl, u, tol, limit);
            let points: Vec<[f64; 2]> = members.iter().map(|m| m.0).collect();
            let kept = &members[greatest(&points, tol)];
            in_view.push(members_in_view(&view, k, &members));
            if same(kept.0, u, tol) {
                continue;
            }
            blank[k] = true;
            restore[k] = view.pixel_of(kept.0).map(|from| Restore {
                from,
                chain: kept.1.clone(),
            });
        }
        Mask {
            view,
            blank,
            restore,
            declared: decl.0.iter().map(|g| g.name).collect(),
            orbit: in_view,
            tolerances: *tol,
        }
    }

    /// How many pixels are blank.
    pub fn blanked(&self) -> usize {
        self.blank.iter().filter(|b| **b).count()
    }

    /// The legend's line: the rule, or "no duplicates in this chart" where nothing is blanked.
    pub fn legend(&self) -> String {
        if self.blanked() == 0 {
            return "no duplicates in this chart".to_owned();
        }
        canonical_statement(&self.declared)
    }

    /// Fills each blank pixel's fields from its kept pixel's, through the symmetries between them.
    pub fn fill(&self, decl: &Declaration, fields: &mut [Fields]) {
        for (k, r) in self.restore.iter().enumerate() {
            if let Some(r) = r {
                let mut f = fields[r.from];
                // The orbit reached the kept member from here by `chain`, so the way back is the chain reversed.
                for &g in r.chain.iter().rev() {
                    f = (decl.0[g].fields)(f);
                }
                fields[k] = f;
            }
        }
    }
}

/// The free-fall plane as the real field holds it: the chart's own coordinates are `(ξ, η)` (the field's chart has the
/// identity window, the key's window being the view), and its domain is the whole plane wherever the decode gives a
/// system, so a partner outside the key's window still counts.
pub struct FreeFallFrame(pub ThirdBodyFrame);

// The plan is unclear here; chose the whole plane as the free-fall chart's domain because the key's window moves with
// every pan and a domain that moved would change which pixel of a pair is kept as the view pans.

impl Frame for FreeFallFrame {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        self.0.decode(u)
    }

    fn locate(&self, state: &Ic<f64>, near: [f64; 2]) -> Vec<[f64; 2]> {
        self.0.locate(state, near)
    }

    fn in_domain(&self, u: [f64; 2]) -> bool {
        u.iter().all(|x| x.is_finite()) && self.0.decode(u).is_some()
    }
}

/// The side-ratio plane as the real field holds it: the chart's own coordinates are the two ratios, and its domain every
/// triangle, whatever the key's window, for [`FreeFallFrame`]'s reason.
pub struct SideRatioFrame(pub SideRatio<f64>);

impl Frame for SideRatioFrame {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        let d = self.0.decode_at::<Defaults, f64>(u[0], u[1]);
        (d.degenerate.is_none() && ic_finite(&d.ic)).then_some(d.ic)
    }

    fn locate(&self, state: &Ic<f64>, _near: [f64; 2]) -> Vec<[f64; 2]> {
        let s = ratios_of(state);
        let (centre, half) = (self.0.centre, self.0.half);
        vec![[0, 1].map(|k| (s[k] - (centre[k] - half[k])) / (half[k] + half[k]))]
    }

    fn in_domain(&self, u: [f64; 2]) -> bool {
        self.0.validate(u[0], u[1]) == ValidationResult::Valid
    }
}

/// The frame of a real chart the filter declares symmetries on.
pub enum ChartFrame {
    /// The free-fall plane.
    FreeFall(FreeFallFrame),
    /// The side-ratio plane.
    SideRatio(SideRatioFrame),
    /// An acute-angle Burrau chart.
    BurrauAcute(BurrauAcuteFrame),
}

impl Frame for ChartFrame {
    fn decode(&self, u: [f64; 2]) -> Option<Ic<f64>> {
        match self {
            ChartFrame::FreeFall(f) => f.decode(u),
            ChartFrame::SideRatio(f) => f.decode(u),
            ChartFrame::BurrauAcute(f) => f.decode(u),
        }
    }

    fn locate(&self, state: &Ic<f64>, near: [f64; 2]) -> Vec<[f64; 2]> {
        match self {
            ChartFrame::FreeFall(f) => f.locate(state, near),
            ChartFrame::SideRatio(f) => f.locate(state, near),
            ChartFrame::BurrauAcute(f) => f.locate(state, near),
        }
    }

    fn in_domain(&self, u: [f64; 2]) -> bool {
        match self {
            ChartFrame::FreeFall(f) => f.in_domain(u),
            ChartFrame::SideRatio(f) => f.in_domain(u),
            ChartFrame::BurrauAcute(f) => f.in_domain(u),
        }
    }
}

/// Whether the chart `sim` names declares symmetries for the filter: the free-fall plane, the side-ratio plane and the
/// acute-angle Burrau charts. A declaring chart may still have no pair to show once ([`frame_of`] `None`, or a mask
/// that blanks nothing): its toggle then reads "no duplicates in this chart" rather than vanishing.
pub fn declares(sim: &crate::contract::sim_config::SimConfig) -> bool {
    use crate::contract::sim_config::ChartId;
    matches!(
        sim.chart.id,
        ChartId::ThirdBody { .. }
            | ChartId::SideRatio { .. }
            | ChartId::BurrauThetaK { .. }
            | ChartId::BurrauThetaLz { .. }
            | ChartId::BurrauThetaDeltaM { .. }
    )
}

/// Whether the filter opens on for `sim`'s chart: its preset's default ([`Preset::symmetry_filter`]), off on a chart
/// that is no preset.
///
/// [`Preset::symmetry_filter`]: crate::outcome_presets::Preset::symmetry_filter
pub fn opens_on(sim: &crate::contract::sim_config::SimConfig) -> bool {
    crate::outcome_presets::Preset::of(sim)
        .is_some_and(crate::outcome_presets::Preset::symmetry_filter)
}

/// The frame and the declaration of the chart `sim` names, where the filter has one, its parameters narrowed to f32 and
/// widened back as the field holds them, so the mask reads the decode the field computed: the free-fall plane at the
/// key's masses under the mirror, the side-ratio plane under its diagonal swap, and the acute-angle Burrau charts under
/// the leg swap. `None` on every other chart, on the free-fall plane and the δm strip under a held nonzero `L_z`, which
/// have no twins, and on a tilted view.
pub fn frame_of(sim: &crate::contract::sim_config::SimConfig) -> Option<(ChartFrame, Declaration)> {
    use crate::contract::sim_config::ChartId;
    // A tilt adds a hidden offset that grows away from the pivot, so a pixel and its mirrored twin get different offsets
    // (a held `L_z` or `K`, a momentum control) and are different systems. The frame below is the untilted chart's:
    // don't build it for a tilted view, or the mask blanks pixels that have no duplicate.
    if sim.chart.id.tilt().is_some_and(|t| !t.untilted()) {
        return None;
    }
    let f = |x: f64| f64::from(x as f32);
    let frame = match sim.chart.id {
        // A held `L_z ≠ 0` starts every pixel as the rigid rotation at that `L_z`; the mirror reverses it, so no pixel
        // has a twin on the chart. Don't build the rest frame here: it would blank half a field with no duplicates.
        ChartId::ThirdBody { .. } if sim.chart.lz_star.is_some_and(|h| h != 0.0) => return None,
        ChartId::ThirdBody { masses } => {
            // Rescaled to unit total as the δm strip's masses are below.
            let m = masses.map(f);
            let total: f64 = m.iter().sum();
            let chart = crate::field::chart::third_body(masses);
            let chart = ThirdBody {
                m: m.map(|x| x / total),
                q: chart.q.map(f64::from),
                centre: chart.centre.map(f64::from),
                half: chart.half.map(f64::from),
            };
            // The mirror only, as Anosova's preset declares (design § 10.4): with the three swaps on this whole-plane
            // domain the greatest-(v, u) rule keeps the region outside the lens and blanks all of region D, so the
            // swaps wait for a frame whose domain is the lens.
            let decl = Declaration(vec![MIRROR]);
            let frame = ThirdBodyFrame { chart, lens: false };
            return Some((ChartFrame::FreeFall(FreeFallFrame(frame)), decl));
        }
        ChartId::SideRatio { masses } => {
            let m = masses.map(f);
            let total: f64 = m.iter().sum();
            let chart = SideRatio {
                m: m.map(|x| x / total),
                centre: [0.5; 2],
                half: [0.5; 2],
            };
            // The swap of bodies 2 and 3 only, whose reflected half is as large as its own. The other two swaps send
            // the ratios of the window to ones past it (p to 1/p): with them the greatest-(v, u) rule keeps the far region
            // and blanks most of the preset's window.
            let decl = Declaration(vec![side_swap()]);
            return Some((ChartFrame::SideRatio(SideRatioFrame(chart)), decl));
        }
        ChartId::BurrauThetaK {
            theta_range,
            k_max,
            gamma_k,
            ..
        } => BurrauAcuteFrame::ThetaK {
            chart: BurrauThetaK {
                theta_range: theta_range.map(f),
                k_max: f(k_max),
                gamma_k: f(gamma_k),
            },
            lz: sim.chart.lz_star.map_or(0.0, f),
        },
        ChartId::BurrauThetaLz {
            theta_range,
            k,
            lz_fraction,
            ..
        } => BurrauAcuteFrame::ThetaLz(BurrauThetaLz {
            theta_range: theta_range.map(f),
            k: f(k),
            lz_fraction: f(lz_fraction),
        }),
        // A held `L_z ≠ 0` starts every pixel as the rigid rotation at that `L_z`; the leg swap's mirror reverses it, so
        // no pixel has a twin on the chart. Don't build the unheld rest frame here: it would find twins everywhere and
        // blank half a field that has no duplicates.
        ChartId::BurrauThetaDeltaM { .. } if sim.chart.lz_star.is_some_and(|h| h != 0.0) => {
            return None
        }
        ChartId::BurrauThetaDeltaM {
            theta_range,
            m_target,
            ..
        } => {
            // Rescaled to unit total: f32's ⅓ thrice is 1 + 3e-8, and `C` and the closed form read a state whose masses
            // sum to 1; off it, a twin lands 1e-8 from where the decode puts it and the partner check refuses it.
            let m = m_target.map(f);
            let total: f64 = m.iter().sum();
            BurrauAcuteFrame::DeltaM(BurrauThetaDeltaM {
                theta_range: theta_range.map(f),
                m_target: m.map(|x| x / total),
            })
        }
        _ => return None,
    };
    Some((ChartFrame::BurrauAcute(frame), Declaration::burrau_acute()))
}

/// The filter's mask of `view`, a rectangle of the chart's own `(u, v)`, on the chart `sim` names: the pixels the
/// display draws transparent with the filter on. `None` on a chart [`frame_of`] has no frame for. The partner tolerance
/// is the register's `ε_phys` in `ε`; two chart points within 1e-9 are one.
pub fn view_mask(sim: &crate::contract::sim_config::SimConfig, view: View) -> Option<Mask> {
    let (frame, decl) = frame_of(sim)?;
    Some(Mask::build(&frame, &decl, view, &chart_tolerances()))
}

/// The tolerances of a real chart's filter: the partner check at the register's `ε_phys` in `ε`, two chart points
/// within 1e-9 one point.
fn chart_tolerances() -> Tolerances {
    Tolerances {
        partner: ledger::constants::EPS_PHYS.number() * f64::EPSILON,
        distinct: 1e-9,
    }
}

/// Whether some pixel centre of `view` on the chart `sim` names has a partner other than itself under a declared
/// symmetry; `None` on a chart [`frame_of`] has no frame for. Don't read a mask's blank count for this: a view wholly
/// on the kept side blanks nothing although every pixel there has a partner in the domain.
pub fn has_partners(sim: &crate::contract::sim_config::SimConfig, view: View) -> Option<bool> {
    let (frame, decl) = frame_of(sim)?;
    let tol = chart_tolerances();
    Some((0..view.width * view.height).any(|k| {
        let u = view.centre(k);
        decl.0.iter().any(|g| {
            partners(&frame, g, u, &tol)
                .iter()
                .any(|p| !same(*p, u, &tol))
        })
    }))
}

/// The canonical choice under the symmetries `declared`, as the legend and the export's sidecar state it.
pub fn canonical_statement(declared: &[&str]) -> String {
    format!(
        "symmetry pairs shown once ({}): the greatest (row v, then column u) of each orbit kept",
        declared.join(", ")
    )
}

/// The legend's statement of the filter: the mask's canonical choice while the filter is on, nothing while it is off
/// (the whole chart is drawn).
pub fn legend_line(mask: Option<&Mask>, on: bool) -> Option<String> {
    mask.filter(|_| on)
        .map(|m| canonical_statement(&m.declared))
}

/// The statistic's options: "mirror pairs counted once" is off by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatisticOption {
    /// Count each pair of starts once.
    pub paired: bool,
}

/// What the optional statistic reads aloud, in the legend and the export's sidecar.
pub const PAIRED_STATEMENT: &str =
    "mirror pairs counted once: a start and its symmetry image are one start";

impl StatisticOption {
    /// The legend's statement of the statistic.
    pub fn legend(&self) -> String {
        if self.paired {
            PAIRED_STATEMENT.to_owned()
        } else {
            "every start counted".to_owned()
        }
    }

    /// The sidecar's line.
    pub fn sidecar(&self) -> String {
        format!("statistic: {}", self.legend())
    }
}

/// The members of an orbit that fall in a pixel of `view`, `k`'s own point first.
fn members_in_view(
    view: &View,
    k: usize,
    members: &[([f64; 2], Vec<usize>)],
) -> Vec<(usize, [f64; 2])> {
    let mut found = vec![(k, members[0].0)];
    for (point, _) in &members[1..] {
        if let Some(pixel) = view.pixel_of(*point) {
            if !found.iter().any(|f| f.0 == pixel) {
                found.push((pixel, *point));
            }
        }
    }
    found
}

/// The number of starts in `inside`: every start by default; under `option.paired` one per orbit, the greatest (by
/// the filter's order) of its members that are counted pixels of the view. An orbit with no member in `inside` adds
/// nothing, and one whose kept member is not counted is counted at its next member, so a partial view or a class a swap
/// does not preserve counts each start once; don't drop a pixel for its kept member alone, which loses the start when
/// that member is not counted and counts it twice when the orbit holds more than a pair. Each pixel decides from its
/// own centre's orbit, so on a grid that is not symmetric about the mirror line two starts whose images land in one cell
/// are both dropped against it: the count there is every start on the kept side plus the blank side's starts with no
/// counted partner in view.
pub fn count(mask: &Mask, inside: &[bool], option: StatisticOption) -> u64 {
    (0..inside.len())
        .filter(|&k| {
            if !inside[k] {
                return false;
            }
            if !option.paired {
                return true;
            }
            let counted: Vec<(usize, [f64; 2])> = mask.orbit[k]
                .iter()
                .copied()
                .filter(|m| inside[m.0])
                .collect();
            let points: Vec<[f64; 2]> = counted.iter().map(|m| m.1).collect();
            // An orbit list with no counted member (a hand-built mask) counts the start itself.
            counted
                .get(greatest(&points, &mask.tolerances))
                .is_none_or(|m| m.0 == k)
        })
        .count() as u64
}
